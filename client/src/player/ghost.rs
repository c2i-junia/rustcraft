//! The ghosts a mod plays to this player (`ghosts.play`, `docs/MODS.md`): the way of a player,
//! recorded by the server, shown again as its model, translucent and tinted with the colour the
//! mod chose, its name over it ("Ghost: Alice"), with no collision and no shadow. The server
//! sends a frame each tick (`ServerToClientMessage::GhostFrames`); the ghost eases from the one
//! before to it over the tick, and its limbs move as a player's do, its arm striking at its
//! blows and at the uses of its hands.
//!
//! A replay (`ghosts.play-replay`, `GhostStyle::Replay`) shows the player itself as it was: its
//! model opaque in its skin, casting its shadow, its name over it, what it held in each hand and
//! the armour it wore (`GhostFrame::gear`), and a red flash at each hurt (`ReplayFlash`), as a
//! player's. Neither is a player: nothing collides with it, nothing aims at it.

use std::f32::consts::{PI, TAU};

use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::messages::{GhostFrame, GhostGear, GhostStyle, GhostView};
use shared::players::PLAYER_HEIGHT;

use super::armour::Worn;
use super::hand::ItemHolder;
use super::model::{
    apply_pose, skin_material, spawn_player_model, BodyPart, Look, Motion, PlayerAnimation,
    PlayerModelRoot,
};
use super::off_hand::OffHandHolder;
use super::skin::skin_texture;
use super::{body_transform, PlayerLabel, LABEL_START_POSITION, PLAYER_LABEL_FONT_SIZE};
use crate::i18n::trf;
use crate::state::GameState;
use crate::ui::assets::MONO_FONT_PATH;

/// What the server tells of the ghosts, as the network hands it over.
#[derive(Message, Clone, Debug)]
pub enum GhostUpdate {
    Start(GhostView),
    Frames(Vec<GhostFrame>),
    Stop(u64),
}

/// How opaque a ghost is.
pub const GHOST_ALPHA: f32 = 0.45;
/// The seconds of a tick of the server, over which a ghost eases to its next frame.
const TICK_SECS: f32 = 0.05;
/// A move longer than this between two frames is a teleport: the ghost jumps there.
const TELEPORT: f32 = 4.0;
/// The acts of a moment, shown once each (`GhostFrame::acts`).
const ONCE: u8 = GhostFrame::USED_MAIN | GhostFrame::USED_OFF | GhostFrame::HURT;

/// A ghost shown, by the id of its playback: the frame it eases from, the one it eases to, and
/// how far it is between them, from 0 to 1; how it is drawn, the acts of a moment of the frames
/// come since it was last moved, and what it holds and wears.
#[derive(Component, Debug)]
pub struct Ghost {
    pub id: u64,
    from: GhostFrame,
    to: GhostFrame,
    t: f32,
    /// Whether a frame came: until then it is hidden.
    seen: bool,
    pub style: GhostStyle,
    acts: u8,
    pub gear: GhostGear,
}

impl Ghost {
    fn new(id: u64, style: GhostStyle) -> Self {
        Self {
            id,
            from: GhostFrame::default(),
            to: GhostFrame::default(),
            t: 1.0,
            seen: false,
            style,
            acts: 0,
            gear: GhostGear::default(),
        }
    }

    /// Whether a frame of it came: until then it is hidden.
    pub fn seen(&self) -> bool {
        self.seen
    }

    /// Where it is shown now, between its two frames.
    pub fn shown(&self) -> GhostFrame {
        let (from, to) = (self.from, self.to);
        let t = self.t.clamp(0.0, 1.0);
        if from.position.distance(to.position) > TELEPORT {
            return to;
        }
        let turn = (to.yaw - from.yaw + PI).rem_euclid(TAU) - PI;
        GhostFrame {
            position: from.position.lerp(to.position, t),
            yaw: from.yaw + turn * t,
            pitch: from.pitch + (to.pitch - from.pitch) * t,
            ..to
        }
    }

    /// The next frame of the server: the ghost eases to it from where it is shown, does what it
    /// did, and holds and wears what it says.
    pub fn push(&mut self, frame: GhostFrame) {
        self.from = if self.seen { self.shown() } else { frame };
        self.to = frame;
        self.t = 0.0;
        self.seen = true;
        self.acts |= frame.acts & ONCE;
        if let Some(gear) = frame.gear {
            self.gear = gear;
        }
    }

    /// The acts of a moment (a use of a hand, a hurt) come since the last call.
    pub fn take_acts(&mut self) -> u8 {
        std::mem::take(&mut self.acts)
    }
}

/// The red flash of the body of a replay: the time since it was hurt, while it lasts
/// (`mob::hurt::flash_hurt_replays`).
#[derive(Component, Debug, Default)]
pub struct ReplayFlash {
    pub seconds: Option<f32>,
}

/// The label of a ghost: shown in first person too, unlike a player's.
#[derive(Component, Debug)]
pub struct GhostLabel;

/// Marks a ghost whose meshes were told to cast and take no shadow.
#[derive(Component)]
pub struct Unshaded;

/// The material of a ghost: its skin, lightened toward `color` (`0xRRGGBB`), see-through, and
/// glowing a little with it.
pub fn ghost_material(texture: Handle<Image>, color: u32) -> StandardMaterial {
    let [_, r, g, b] = color.to_be_bytes();
    let tint = Color::srgb_u8(r, g, b);
    let base = Color::WHITE.mix(&tint, 0.6).with_alpha(GHOST_ALPHA);
    StandardMaterial {
        base_color: base,
        base_color_texture: Some(texture),
        alpha_mode: AlphaMode::Blend,
        emissive: LinearRgba::from(tint) * 0.35,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        ..default()
    }
}

/// Spawns, moves and takes away the ghosts as the server says.
pub fn apply_ghost_updates(
    mut commands: Commands,
    mut updates: MessageReader<GhostUpdate>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    assets: Res<AssetServer>,
    mut ghosts: Query<(Entity, &mut Ghost)>,
    labels: Query<(Entity, &PlayerLabel), With<GhostLabel>>,
) {
    for update in updates.read() {
        match update {
            GhostUpdate::Start(view) => {
                if ghosts.iter().any(|(_, ghost)| ghost.id == view.id) {
                    continue;
                }
                let texture = skin_texture(&view.skin, &assets, &mut images);
                let replay = view.style == GhostStyle::Replay;
                let material = materials.add(if replay {
                    skin_material(texture)
                } else {
                    ghost_material(texture, view.color)
                });
                let kind = if replay { "Replay" } else { "Ghost" };
                let mut ghost = commands.spawn((
                    DespawnOnExit(GameState::Game),
                    Transform::default(),
                    Visibility::Hidden,
                    Ghost::new(view.id, view.style),
                    PlayerAnimation::default(),
                    Name::new(format!("{kind} {}", view.name)),
                ));
                if replay {
                    ghost.insert((Worn::default(), ReplayFlash::default()));
                }
                let ghost = ghost
                    .with_children(|parent| {
                        parent
                            .spawn((body_transform(PLAYER_HEIGHT, 1.0), Visibility::default()))
                            .with_children(|body| {
                                spawn_player_model(
                                    body,
                                    &mut meshes,
                                    material,
                                    PLAYER_HEIGHT,
                                    RenderLayers::layer(0),
                                );
                            });
                    })
                    .id();
                spawn_label(&mut commands, &assets, ghost, view);
            }
            GhostUpdate::Frames(frames) => {
                for frame in frames {
                    if let Some((_, mut ghost)) =
                        ghosts.iter_mut().find(|(_, ghost)| ghost.id == frame.id)
                    {
                        ghost.push(*frame);
                    }
                }
            }
            GhostUpdate::Stop(id) => {
                for (entity, ghost) in &ghosts {
                    if ghost.id == *id {
                        commands.entity(entity).despawn();
                        for (label, of) in &labels {
                            if of.entity == entity {
                                commands.entity(label).despawn();
                            }
                        }
                    }
                }
            }
        }
    }
}

/// "Ghost: name" over the ghost `ghost`, in its colour; the name alone over a replay's body.
fn spawn_label(commands: &mut Commands, assets: &AssetServer, ghost: Entity, view: &GhostView) {
    let name = match view.style {
        GhostStyle::Ghost => trf("ghost.label", &[("0", &view.name)]),
        GhostStyle::Replay => view.name.clone(),
    };
    let [_, r, g, b] = view.color.to_be_bytes();
    let colour = Color::WHITE.mix(&Color::srgb_u8(r, g, b), 0.7);
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            PlayerLabel {
                entity: ghost,
                name: name.clone(),
            },
            GhostLabel,
            // hidden until `player_labels_system` places it: unplaced, it sits in the top-left corner
            Visibility::Hidden,
            Transform::from_translation(LABEL_START_POSITION),
            DespawnOnExit(GameState::Game),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(name),
                TextFont {
                    font: assets.load(MONO_FONT_PATH).into(),
                    font_size: PLAYER_LABEL_FONT_SIZE.into(),
                    ..default()
                },
                TextColor(colour),
                TextLayout::default().with_no_wrap(),
            ));
        });
}

/// The parts of a ghost's body that `move_ghosts` changes beside its own.
type GhostParts<'a> = (
    Option<&'a mut Worn>,
    Option<&'a mut ReplayFlash>,
    &'a Children,
);

/// Eases each ghost toward its last frame, and moves its limbs as a player's, striking at its
/// blows and uses; a replay's body holds and wears what its player did, and flashes at a hurt.
#[allow(clippy::type_complexity)]
pub fn move_ghosts(
    time: Res<Time>,
    mut ghosts: Query<
        (
            Entity,
            &mut Ghost,
            &mut Transform,
            &mut Visibility,
            &mut PlayerAnimation,
            GhostParts,
        ),
        (Without<BodyPart>, Without<PlayerModelRoot>),
    >,
    children: Query<&Children>,
    mut roots: Query<&mut Transform, (With<PlayerModelRoot>, Without<BodyPart>)>,
    mut parts: Query<(&BodyPart, &mut Transform), Without<PlayerModelRoot>>,
    mut holders: Query<(&mut ItemHolder, Has<OffHandHolder>)>,
) {
    let delta = time.delta_secs();
    for (entity, mut ghost, mut transform, mut visibility, mut animation, body) in &mut ghosts {
        let (worn, flash, ghost_children) = body;
        if !ghost.seen {
            continue;
        }
        let replay = ghost.style == GhostStyle::Replay;
        let acts = ghost.take_acts();
        let gear = ghost.gear;
        visibility.set_if_neq(Visibility::Inherited);
        ghost.t = (ghost.t + delta / TICK_SECS).min(1.0);
        let shown = ghost.shown();
        transform.translation = shown.position;
        let motion = Motion {
            look: Look {
                yaw: shown.yaw,
                pitch: shown.pitch,
            },
            velocity: animation.measure(shown.position, Gravity::Down, delta),
            on_ground: shown.has(GhostFrame::ON_GROUND),
            is_sneaking: shown.has(GhostFrame::SNEAKING),
            is_swimming: shown.has(GhostFrame::SWIMMING),
            is_flying: shown.has(GhostFrame::FLYING),
            // a rider faces where it looks
            mount_heading: shown.has(GhostFrame::RIDING).then_some(shown.yaw - PI),
            is_swinging: shown.does(GhostFrame::SWINGING),
            is_drawing: shown.does(GhostFrame::DRAWING),
            used: [
                acts & GhostFrame::USED_MAIN != 0,
                acts & GhostFrame::USED_OFF != 0,
            ],
            holds: [
                replay && gear.held.is_some(),
                replay && gear.off_hand.is_some(),
            ],
            ..default()
        };
        let pose = animation.advance(motion, delta, time.elapsed_secs());
        apply_pose(
            &pose,
            PLAYER_HEIGHT,
            ghost_children,
            &children,
            &mut roots,
            &mut parts,
        );
        if !replay {
            continue;
        }
        // What it holds in each hand, what it wears, and its flash at a hurt
        for descendant in children.iter_descendants(entity) {
            let Ok((mut holder, off)) = holders.get_mut(descendant) else {
                continue;
            };
            let held = if off { gear.off_hand } else { gear.held };
            let wanted = (
                held.map(|held| held.item),
                held.is_some_and(|h| h.enchanted),
            );
            if (holder.wanted, holder.enchanted) != wanted {
                (holder.wanted, holder.enchanted) = wanted;
            }
        }
        if let Some(mut worn) = worn {
            worn.set_if_neq(Worn(gear.worn));
        }
        if let Some(mut flash) = flash.filter(|_| acts & GhostFrame::HURT != 0) {
            flash.seconds = Some(0.0);
        }
    }
}

/// A ghost casts no shadow and takes none: its meshes are told once they are spawned. A
/// replay's body casts its shadow as a player's.
pub fn unshade_ghosts(
    mut commands: Commands,
    ghosts: Query<(Entity, &Ghost, &Children), Without<Unshaded>>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    for (ghost, kind, ghost_children) in &ghosts {
        if kind.style == GhostStyle::Replay {
            continue;
        }
        let mut found = false;
        for child in ghost_children {
            for descendant in children.iter_descendants(*child) {
                if meshes.contains(descendant) {
                    commands
                        .entity(descendant)
                        .insert((NotShadowCaster, NotShadowReceiver));
                    found = true;
                }
            }
        }
        if found {
            commands.entity(ghost).insert(Unshaded);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::Held;
    use shared::world::ItemId;

    fn frame(x: f32, yaw: f32) -> GhostFrame {
        GhostFrame {
            id: 1,
            position: Vec3::new(x, 65.0, 0.0),
            yaw,
            pitch: 0.0,
            pose: GhostFrame::ON_GROUND,
            ..default()
        }
    }

    #[test]
    fn a_ghost_eases_from_where_it_is_shown_to_its_next_frame() {
        let mut ghost = Ghost::new(1, GhostStyle::Ghost);
        ghost.push(frame(0.0, 0.0));
        assert_eq!(ghost.shown().position.x, 0.0, "the first frame at once");
        ghost.push(frame(1.0, 0.2));
        ghost.t = 0.5;
        let half = ghost.shown();
        assert!((half.position.x - 0.5).abs() < 1e-5);
        assert!((half.yaw - 0.1).abs() < 1e-5);
        // the next one eases on from where it was shown, the short way round
        ghost.push(frame(2.0, TAU - 0.1));
        assert!((ghost.shown().position.x - 0.5).abs() < 1e-5);
        ghost.t = 0.5;
        assert!(
            (ghost.shown().yaw - 0.0).abs() < 1e-5,
            "{:?}",
            ghost.shown()
        );
        // a teleport is a jump
        ghost.push(frame(50.0, 0.0));
        assert_eq!(ghost.shown().position.x, 50.0);
    }

    #[test]
    fn a_ghost_is_see_through_and_tinted() {
        let material = ghost_material(Handle::default(), 0x5FE1FF);
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        let base = material.base_color.to_srgba();
        assert!((base.alpha - GHOST_ALPHA).abs() < 1e-6);
        assert!(base.blue > base.red, "lightened toward the Givre: {base:?}");
    }

    /// An app that spawns and moves the ghosts, with a replay of the playback 3 shown.
    fn app_with_a_replay() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_asset::<Font>()
            .add_message::<GhostUpdate>()
            .add_systems(Update, (apply_ghost_updates, move_ghosts).chain());
        app.world_mut().write_message(GhostUpdate::Start(GhostView {
            id: 3,
            name: "Alice".into(),
            color: 0xFF6A1A,
            style: GhostStyle::Replay,
            ..default()
        }));
        app.update();
        app
    }

    fn replay(app: &mut App) -> (Entity, &Ghost) {
        let world = app.world_mut();
        let mut ghosts = world.query::<(Entity, &Ghost)>();
        let (entity, _) = ghosts.single(world).unwrap();
        (entity, app.world().get::<Ghost>(entity).unwrap())
    }

    /// The items the hands of the replay's body hold: the right, then the left.
    fn held(app: &mut App) -> [Option<ItemId>; 2] {
        let world = app.world_mut();
        let mut holders = world.query::<(&ItemHolder, Has<OffHandHolder>)>();
        let mut hands = [None; 2];
        for (holder, off) in holders.iter(world) {
            hands[usize::from(off)] = holder.wanted;
        }
        hands
    }

    #[test]
    fn a_replay_is_the_player_itself_holding_what_it_held_and_striking() {
        let mut app = app_with_a_replay();
        let (entity, ghost) = replay(&mut app);
        assert_eq!(ghost.style, GhostStyle::Replay);
        // opaque, in its skin: no ghost's tint
        let world = app.world_mut();
        let mut meshes = world.query::<&MeshMaterial3d<StandardMaterial>>();
        let material = meshes.iter(world).next().unwrap().0.clone();
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&material)
            .unwrap();
        assert_eq!(material.alpha_mode, AlphaMode::Mask(0.5));

        // a sword in hand, a shield in the other, a chestplate; it swings and uses its sword
        let mut gear = GhostGear {
            held: Some(Held {
                item: ItemId::IronSword,
                enchanted: false,
            }),
            off_hand: Some(Held {
                item: ItemId::Shield,
                enchanted: false,
            }),
            ..default()
        };
        gear.worn.0[1] = Some(ItemId::IronChestplate);
        let first = GhostFrame {
            id: 3,
            position: Vec3::new(0.5, 65.9, 0.5),
            pose: GhostFrame::ON_GROUND,
            acts: GhostFrame::SWINGING | GhostFrame::USED_MAIN,
            gear: Some(gear),
            ..default()
        };
        app.world_mut()
            .write_message(GhostUpdate::Frames(vec![first]));
        app.update();
        assert_eq!(
            held(&mut app),
            [Some(ItemId::IronSword), Some(ItemId::Shield)]
        );
        let world = app.world();
        assert_eq!(
            world.get::<Visibility>(entity),
            Some(&Visibility::Inherited)
        );
        assert_eq!(world.get::<Worn>(entity).unwrap().0, gear.worn);
        let animation = world.get::<PlayerAnimation>(entity).unwrap();
        assert!(animation.swing.is_some(), "the arm strikes");
        assert!(animation.use_swings[0].is_some(), "the use of the sword");
        assert_eq!(world.get::<ReplayFlash>(entity).unwrap().seconds, None);

        // hurt, the sword put away: it flashes, its hand empty, the shield kept
        app.world_mut()
            .write_message(GhostUpdate::Frames(vec![GhostFrame {
                acts: GhostFrame::HURT,
                gear: Some(GhostGear { held: None, ..gear }),
                ..first
            }]));
        app.update();
        assert_eq!(held(&mut app), [None, Some(ItemId::Shield)]);
        let flash = app.world().get::<ReplayFlash>(entity).unwrap();
        assert_eq!(flash.seconds, Some(0.0));
        // a frame with no gear keeps what it holds, and no new hurt
        app.world_mut()
            .write_message(GhostUpdate::Frames(vec![GhostFrame {
                acts: 0,
                gear: None,
                ..first
            }]));
        app.world_mut()
            .get_mut::<ReplayFlash>(entity)
            .unwrap()
            .seconds = Some(0.2);
        app.update();
        assert_eq!(held(&mut app), [None, Some(ItemId::Shield)]);
        assert_eq!(
            app.world().get::<ReplayFlash>(entity).unwrap().seconds,
            Some(0.2)
        );
    }

    #[test]
    fn a_ghost_of_a_race_holds_nothing_and_stays_see_through() {
        let mut app = app_with_a_replay();
        app.world_mut().write_message(GhostUpdate::Start(GhostView {
            id: 4,
            name: "Bea".into(),
            ..default()
        }));
        app.update();
        let frame = GhostFrame {
            id: 4,
            gear: Some(GhostGear {
                held: Some(Held {
                    item: ItemId::IronSword,
                    enchanted: false,
                }),
                ..default()
            }),
            ..default()
        };
        app.world_mut()
            .write_message(GhostUpdate::Frames(vec![frame]));
        app.update();
        let world = app.world_mut();
        let mut ghosts = world.query::<(Entity, &Ghost)>();
        let (entity, ghost) = ghosts.iter(world).find(|(_, g)| g.id == 4).unwrap();
        assert_eq!(ghost.style, GhostStyle::Ghost);
        assert!(world.get::<Worn>(entity).is_none());
        let mut holders = world.query::<(&ItemHolder, &ChildOf)>();
        let holding = holders
            .iter(world)
            .filter(|(h, _)| h.wanted.is_some())
            .count();
        assert_eq!(holding, 0, "a ghost holds nothing");
    }
}
