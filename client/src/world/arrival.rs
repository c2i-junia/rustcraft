//! The arrival in a world: the player never stands in a void while the chunks around them are
//! meshed. The loading card stays until the terrain around the player is shown
//! (`check_pre_loading_complete`), the chunks being meshed under it, and a far teleport in the
//! game covers the screen likewise until the terrain around the player's new place is shown.
//! Meanwhile (`Arriving`) the meshes are shown as fast as they are made, whatever the frame.
//! The world shows once the renderer has also made the pipelines those meshes and the shaders
//! draw with (`RenderReadiness`): until then, it drew the terrain black for about a second with
//! the shaders at Ultra. They are made in the menus beforehand (`warm_up`), so that the card
//! rarely waits for them.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use web_time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{CachedPipeline, PipelineCache, PipelineDescriptor};
use bevy::render::{Render, RenderApp, RenderSystems};
use shared::players::Player;
use shared::world::{vertical_render_distance, world_position_to_chunk_position};
use shared::SPAWN_CHUNK_RADIUS;

use crate::i18n::tr;
use crate::player::CurrentPlayerMarker;
use crate::portal::approach::Approach;
use crate::portal::held::shows;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::background::menu_background;
use crate::ui::theme;
use crate::world::{
    granted_render_distance, ClientWorldMap, RenderDistance, ServerRenderDistanceLimit,
};

/// How far around the player, in chunks, the terrain is shown before the player sees it, within
/// the render distance the server grants.
pub const ARRIVAL_RADIUS: i32 = 2;

/// The longest the terrain around the player is waited for, from when its chunks are in (or
/// from a teleport): a world whose meshes never come is entered all the same.
pub const ARRIVAL_WAIT: Duration = Duration::from_secs(3);

/// How many frames the renderer must have drawn after the terrain around the player was shown,
/// each with no pipeline still being made, before the world shows: the meshes shown in a frame
/// ask for their pipelines a frame or two later, as they reach the renderer.
pub(crate) const QUIET_FRAMES: u64 = 6;

/// A move of the local player across more than this many chunks between two frames is a far
/// teleport (a respawn, `/tp`, a round's start), which may land where nothing is shown yet.
const FAR_JUMP: i32 = 2;

/// Exists while the world is hidden for the player's arrival: while the game loads, and while a
/// far teleport is covered. The meshing then shows its meshes as soon as they are made.
#[derive(Resource)]
pub struct Arriving {
    since: Instant,
    /// The frame of the renderer (`RenderReadiness::frame`) when the terrain around the player
    /// was found shown, if it still is.
    shown_at: Option<u64>,
}

impl Arriving {
    fn now() -> Self {
        Self {
            since: Instant::now(),
            shown_at: None,
        }
    }
}

/// When the player asked for the world being entered: Play, Join, or a transfer. The arrival
/// tells how long the player waited for the world, in the log and the performance report.
#[derive(Resource)]
pub struct EntryClock(pub Instant);

/// What the renderer tells the main world of its pipelines, shared by both: the frames it drew,
/// and how many of the last of them it made no pipeline in. Bevy makes a pipeline in the
/// background the first time something is drawn with it, and draws nothing with it meanwhile.
#[derive(Resource, Clone, Default)]
pub struct RenderReadiness(Arc<Readiness>);

#[derive(Default)]
struct Readiness {
    /// Whether a renderer counts: without one (in tests), nothing waits for it.
    running: AtomicBool,
    frame: AtomicU64,
    quiet: AtomicU64,
}

impl RenderReadiness {
    /// Whether the renderer drew `QUIET_FRAMES` frames with no pipeline being made, all of them
    /// after its frame `since`.
    pub(crate) fn settled_since(&self, since: u64) -> bool {
        let readiness = &self.0;
        if !readiness.running.load(Ordering::Relaxed) {
            return true;
        }
        let frame = readiness.frame.load(Ordering::Relaxed);
        let quiet = readiness.quiet.load(Ordering::Relaxed);
        quiet >= QUIET_FRAMES && frame >= since + QUIET_FRAMES
    }

    pub(crate) fn frame(&self) -> u64 {
        self.0.frame.load(Ordering::Relaxed)
    }

    /// Whether a renderer counts its frames: not before its first one, nor in the tests.
    pub(crate) fn running(&self) -> bool {
        self.0.running.load(Ordering::Relaxed)
    }

    /// A renderer that drew `frame` frames, the last `quiet` of them with no pipeline being
    /// made, for the tests.
    #[cfg(test)]
    pub(crate) fn pretend(&self, frame: u64, quiet: u64) {
        let readiness = &self.0;
        readiness.running.store(true, Ordering::Relaxed);
        readiness.frame.store(frame, Ordering::Relaxed);
        readiness.quiet.store(quiet, Ordering::Relaxed);
    }
}

/// The shaders of the pipelines the world is not waited for: those of the things in it (the
/// players, the mobs, the items, the labels: Bevy's meshes, their shadows and their prepass),
/// and of the gizmos and the interface, which show as soon as their pipelines are made, a
/// fraction of a second after the world. The world shows once the terrain, the water, the sky
/// and the effects can be drawn: in the lobby, the cover waited 0.3 to 1.2 s more for the
/// pipelines of the other players and of the mobs.
const NOT_WAITED_FOR: [&str; 5] = [
    "embedded://bevy_pbr/render/mesh.wgsl",
    "embedded://bevy_pbr/prepass/prepass.wgsl",
    "embedded://bevy_gizmos_render/",
    "embedded://bevy_ui_render/",
    "embedded://bevy_sprite_render/",
];

/// Whether the world waits for `pipeline` to be made before it shows (`NOT_WAITED_FOR`).
fn waited_for(pipeline: &CachedPipeline) -> bool {
    let shader = match &pipeline.descriptor {
        PipelineDescriptor::RenderPipelineDescriptor(descriptor) => &descriptor.vertex.shader,
        PipelineDescriptor::ComputePipelineDescriptor(_) => return true,
    };
    let path = shader
        .path()
        .map(|path| path.to_string())
        .unwrap_or_default();
    !NOT_WAITED_FOR.iter().any(|prefix| path.starts_with(prefix))
}

/// Counts, in the renderer, the frames it drew and those of the last in a row it made no
/// pipeline the world waits for in (`waited_for`).
fn count_pipelines_made(cache: Res<PipelineCache>, readiness: Res<RenderReadiness>) {
    let readiness = &readiness.0;
    readiness.running.store(true, Ordering::Relaxed);
    let mut waiting = cache.waiting_pipelines().peekable();
    let making = waiting.peek().is_some() && {
        let pipelines: Vec<&CachedPipeline> = cache.pipelines().collect();
        waiting.any(|id| {
            pipelines
                .get(id)
                .is_none_or(|pipeline| waited_for(pipeline))
        })
    };
    if making {
        readiness.quiet.store(0, Ordering::Relaxed);
    } else {
        readiness.quiet.fetch_add(1, Ordering::Relaxed);
    }
    readiness.frame.fetch_add(1, Ordering::Relaxed);
}

/// What hides the world until it is drawn (`lift_the_cover`): the loading card, kept over the
/// first frames of the game, or the cover of a far teleport.
#[derive(Component)]
pub struct ArrivalCover;

/// Where the covers stand: over the HUD, under the menus and the results of a round.
pub const ARRIVAL_COVER_Z: i32 = 2;

/// The terrain around the local player, and whether it is shown.
#[derive(SystemParam)]
pub struct ArrivalArea<'w, 's> {
    world: Res<'w, ClientWorldMap>,
    player: Query<'w, 's, &'static Transform, With<CurrentPlayerMarker>>,
    render_distance: Res<'w, RenderDistance>,
    server_limit: Option<Res<'w, ServerRenderDistanceLimit>>,
    readiness: Option<Res<'w, RenderReadiness>>,
}

impl ArrivalArea<'_, '_> {
    /// The chunk of the local player, if it spawned.
    fn player_chunk(&self) -> Option<IVec3> {
        let player = self.player.single().ok()?;
        Some(world_position_to_chunk_position(player.translation))
    }

    /// How far around the player the terrain is waited for: `ARRIVAL_RADIUS`, within what the
    /// server sends.
    fn radius(&self) -> i32 {
        let granted =
            granted_render_distance(Some(&self.render_distance), self.server_limit.as_deref());
        ARRIVAL_RADIUS.min(granted as i32).max(SPAWN_CHUNK_RADIUS)
    }

    /// Whether the player spawned and the terrain around them is shown.
    pub fn shown(&self) -> bool {
        self.player_chunk()
            .is_some_and(|chunk| area_shown(&self.world, chunk, self.radius()))
    }

    /// Whether the world may be shown to the player arriving (`arriving`): the terrain around
    /// them is shown, and the renderer has made what it draws it with since.
    pub fn ready(&self, arriving: Option<&mut Arriving>) -> bool {
        if !self.shown() {
            if let Some(arriving) = arriving {
                arriving.shown_at = None;
            }
            return false;
        }
        let (Some(readiness), Some(arriving)) = (self.readiness.as_deref(), arriving) else {
            return true;
        };
        let since = *arriving.shown_at.get_or_insert(readiness.frame());
        readiness.settled_since(since)
    }
}

/// Whether every chunk within `radius` of the chunk `center`, the render distance's shape, is
/// held and shown.
pub fn area_shown(world: &ClientWorldMap, center: IVec3, radius: i32) -> bool {
    let vertical = vertical_render_distance(radius);
    (-radius..=radius).all(|x| {
        (-radius..=radius)
            .all(|z| (-vertical..=vertical).all(|y| shows(world, center + IVec3::new(x, y, z))))
    })
}

pub fn arrival_plugin(app: &mut App) {
    let readiness = RenderReadiness::default();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .insert_resource(readiness.clone())
            .add_systems(Render, count_pipelines_made.in_set(RenderSystems::Cleanup));
    }
    app.insert_resource(readiness);
    app.add_systems(
        OnEnter(GameState::PreGameLoading),
        |backstage: Option<Res<crate::network::prepare::Backstage>>, mut commands: Commands| {
            commands.insert_resource(Arriving::now());
            // a session loaded behind the menus is asked for when it is played
            if backstage.is_none() {
                commands.insert_resource(EntryClock(Instant::now()));
            }
        },
    )
    // The world is drawn for the first time: what it draws with is waited for from now
    .add_systems(
        OnEnter(GameState::Game),
        |arriving: Option<ResMut<Arriving>>| {
            if let Some(mut arriving) = arriving {
                *arriving = Arriving::now();
            }
        },
    )
    .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
        commands.remove_resource::<Arriving>();
    })
    .add_systems(
        Update,
        (cover_far_teleports, lift_the_cover)
            .chain()
            .after(crate::state::GameSet::Camera)
            .run_if(in_state(GameState::Game)),
    );
}

/// Covers the world when the local player lands far from where they were, on chunks not shown
/// yet. Never through a portal: the area around the twin approached was meshed for the crossing
/// (`Approach`), and a hole left there is in the fog, as seen through the portal before. Nor
/// for a player no one teleported (`Player::teleport_epoch`), aboard a vehicle or on its own: it
/// went into another frame of the solar system, or fast on a slow frame. Nor in the open space,
/// where there is nothing to show.
fn cover_far_teleports(
    area: ArrivalArea,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut last: Local<Option<(IVec3, u16)>>,
    arriving: Option<Res<Arriving>>,
    approach: Option<Res<Approach>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Some(chunk) = area.player_chunk() else {
        return;
    };
    let Ok(player) = player.single() else {
        return;
    };
    let epoch = player.teleport_epoch;
    let jumped = last.is_some_and(|(last, before)| {
        let gap = (chunk - last).abs();
        epoch != before && gap.x.max(gap.y).max(gap.z) > FAR_JUMP
    });
    *last = Some((chunk, epoch));
    let solar = area.world.blocks.solar();
    let open = player.deck.is_some() || solar.is_some_and(|solar| solar.is_open(chunk));
    let through_a_portal = approach.is_some_and(|approach| {
        approach.twins.iter().any(|&twin| {
            let gap = (chunk - twin).abs();
            gap.x.max(gap.y).max(gap.z) <= approach.radius + FAR_JUMP
        })
    });
    if !jumped || open || through_a_portal || arriving.is_some() || area.shown() {
        return;
    }
    commands.insert_resource(Arriving::now());
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            ArrivalCover,
            menu_background(&assets),
            GlobalZIndex(ARRIVAL_COVER_Z),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ChildOf(root),
        children![(
            Text::new(tr("connecting.terrain")),
            TextFont {
                font: font.into(),
                font_size: px(theme::font_l()).into(),
                ..default()
            },
            TextColor(theme::text()),
        )],
    ));
}

/// Shows the world again once the terrain around the player is shown (`ArrivalArea::ready`), or
/// after `ARRIVAL_WAIT`.
fn lift_the_cover(
    area: ArrivalArea,
    arriving: Option<ResMut<Arriving>>,
    covers: Query<Entity, With<ArrivalCover>>,
    entry: Option<Res<EntryClock>>,
    recorder: Option<ResMut<crate::perf_report::recorder::Recorder>>,
    mut commands: Commands,
) {
    let Some(mut arriving) = arriving else {
        return;
    };
    let waited = arriving.since.elapsed();
    let shown = area.ready(Some(&mut arriving));
    if !shown && waited < ARRIVAL_WAIT {
        return;
    }
    if !covers.is_empty() {
        info!(
            "The world drawn {} ms after it was covered or entered{}",
            waited.as_millis(),
            if shown { "" } else { ", not ready" }
        );
    }
    // the first arrival of a session: how long the player waited for the world
    if let Some(entry) = entry {
        let ms = entry.0.elapsed().as_millis();
        info!("The world shown {ms} ms after it was asked for");
        if let Some(mut recorder) = recorder {
            let t = recorder.t(Instant::now());
            recorder.push_event(
                t,
                crate::perf_report::recorder::EventKind::State(format!(
                    "the world shown {ms} ms after it was asked for"
                )),
            );
        }
        commands.remove_resource::<EntryClock>();
    }
    commands.remove_resource::<Arriving>();
    for cover in &covers {
        commands.entity(cover).despawn();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bevy::state::app::StatesPlugin;
    use shared::world::Chunk;

    use super::*;

    /// Holds and shows every chunk within `radius` of `center` in `world`.
    pub(crate) fn show_area(world: &mut ClientWorldMap, center: IVec3, radius: i32) {
        let vertical = vertical_render_distance(radius);
        for x in -radius..=radius {
            for z in -radius..=radius {
                for y in -vertical..=vertical {
                    let chunk = center + IVec3::new(x, y, z);
                    world.blocks.insert_chunk(chunk, Chunk::new());
                    world.chunk_arrived(chunk);
                }
            }
        }
        for render in world.render.values_mut() {
            render.meshed = true;
        }
    }

    #[test]
    fn the_area_is_shown_once_every_chunk_of_it_is_held_and_meshed() {
        let mut world = ClientWorldMap::default();
        let center = IVec3::new(3, -2, 7);
        assert!(!area_shown(&world, center, 2));
        show_area(&mut world, center, 2);
        assert!(area_shown(&world, center, 2));
        assert!(!area_shown(&world, center, 3));

        // A chunk that arrives again is not shown until its group is meshed again
        world.chunk_arrived(center + IVec3::new(2, 2, -2));
        assert!(!area_shown(&world, center, 2));
    }

    fn app_in_game() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_asset::<Image>()
            .insert_state(GameState::Game)
            .init_resource::<ClientWorldMap>()
            .insert_resource(RenderDistance { distance: 8 })
            .add_systems(Update, (cover_far_teleports, lift_the_cover).chain());
        app
    }

    fn covered(app: &mut App) -> bool {
        let covers = app
            .world_mut()
            .query_filtered::<(), With<ArrivalCover>>()
            .iter(app.world())
            .count();
        assert_eq!(covers > 0, app.world().contains_resource::<Arriving>());
        covers > 0
    }

    /// The local player after `teleports` teleports.
    fn player_of(teleports: u16) -> (CurrentPlayerMarker, Player) {
        let player = Player {
            teleport_epoch: teleports,
            ..default()
        };
        (CurrentPlayerMarker {}, player)
    }

    #[test]
    fn a_far_teleport_is_covered_until_the_terrain_there_is_shown() {
        let mut app = app_in_game();
        let mut world = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut world, IVec3::ZERO, ARRIVAL_RADIUS);
        let player = app
            .world_mut()
            .spawn((player_of(0), Transform::from_xyz(8.0, 8.0, 8.0)))
            .id();
        app.update();
        assert!(!covered(&mut app));

        // A walk to the next chunk is no teleport
        app.world_mut()
            .entity_mut(player)
            .insert(Transform::from_xyz(24.0, 8.0, 8.0));
        app.update();
        assert!(!covered(&mut app));

        // Far away, where nothing is held yet
        let far = IVec3::new(40, 2, -30);
        app.world_mut().entity_mut(player).insert((
            player_of(1),
            Transform::from_translation((far * 16 + 8).as_vec3()),
        ));
        app.update();
        assert!(covered(&mut app));
        app.update();
        assert!(covered(&mut app));

        let mut world = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut world, far, ARRIVAL_RADIUS);
        app.update();
        assert!(!covered(&mut app));
    }

    #[test]
    fn a_crossing_through_a_portal_is_never_covered() {
        let mut app = app_in_game();
        let mut world = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut world, IVec3::ZERO, ARRIVAL_RADIUS);
        let twin = IVec3::new(60, 1, 0);
        app.insert_resource(Approach {
            radius: 2,
            twins: vec![twin],
        });
        let player = app
            .world_mut()
            .spawn((player_of(0), Transform::from_xyz(8.0, 8.0, 8.0)))
            .id();
        app.update();
        // Out of the twin, by a chunk of nothing shown yet
        app.world_mut().entity_mut(player).insert((
            player_of(1),
            Transform::from_translation(((twin + IVec3::X) * 16 + 8).as_vec3()),
        ));
        app.update();
        assert!(!covered(&mut app));
    }

    #[test]
    fn a_teleport_to_a_shown_place_is_not_covered() {
        let mut app = app_in_game();
        let mut world = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut world, IVec3::ZERO, ARRIVAL_RADIUS);
        let far = IVec3::new(-20, 0, 0);
        show_area(&mut world, far, ARRIVAL_RADIUS);
        let player = app
            .world_mut()
            .spawn((player_of(0), Transform::from_xyz(8.0, 8.0, 8.0)))
            .id();
        app.update();
        app.world_mut().entity_mut(player).insert((
            player_of(1),
            Transform::from_translation((far * 16 + 8).as_vec3()),
        ));
        app.update();
        assert!(!covered(&mut app));
    }

    /// The bug caught: the loading card over a ship that crosses into another frame of the
    /// solar system, or that went far in one slow frame.
    #[test]
    fn a_player_no_one_teleported_is_never_covered() {
        let mut app = app_in_game();
        let mut world = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut world, IVec3::ZERO, ARRIVAL_RADIUS);
        let player = app
            .world_mut()
            .spawn((player_of(0), Transform::from_xyz(8.0, 8.0, 8.0)))
            .id();
        app.update();
        app.world_mut()
            .entity_mut(player)
            .insert(Transform::from_xyz(9000.0, 8.0, 8.0));
        app.update();
        assert!(!covered(&mut app));
    }
}
