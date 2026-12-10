//! The players a mod draws frozen (`SceneryChange::Frozen`): each is shut in a block of ice that
//! glows, its edges bright enough to be seen across a room, crystals jutting from it, frost
//! drifting off it; its body stands stiff (`PoseHold`) and pale. Frost rushes in as it freezes,
//! with a chime. Over its last second the ice shakes and flickers, then it shatters into shards.
//! The frozen local player sees frost close in over its screen, which flashes and clears as the
//! ice breaks.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use rand::Rng;
use shared::players::{Player, ViewMode};

use super::Scenery;
use crate::audio::PlayNamedSound;
use crate::camera::staging::CameraAway;
use crate::camera::ViewSettings;
use crate::player::blows::PoseHold;
use crate::player::hand::SkinMaterial;
use crate::player::CurrentPlayerMarker;
use crate::portal::particles::spawn_particle;
use crate::state::GameState;
use crate::world::tnt::CameraShake;

/// How long the ice takes to grow round the body, and how long it warns that it will break,
/// in seconds.
const GROW_SECONDS: f32 = 0.22;
const CRACK_SECONDS: f32 = 1.0;
/// How far the ice stands out of the body, on each side, in blocks.
const ICE_MARGIN: f32 = 0.18;
/// The width of the bright edges of the ice, in blocks.
const EDGE: f32 = 0.09;
/// The motes of frost the ice sheds, a second.
const FROST_RATE: f32 = 14.0;
/// How long the frost over the local screen takes to come and to go, in seconds.
const VEIL_IN_SECONDS: f32 = 0.25;
const VEIL_OUT_SECONDS: f32 = 0.45;

/// The colours of the ice: its body, the light of its edges, and the tint of the skin within.
const ICE: Color = Color::srgba(0.72, 0.9, 1.0, 0.34);
const ICE_GLOW: LinearRgba = LinearRgba::rgb(0.12, 0.42, 0.8);
const EDGE_GLOW: LinearRgba = LinearRgba::rgb(1.6, 3.6, 6.0);
const SKIN_TINT: Color = Color::srgb(0.55, 0.78, 1.0);
const SKIN_GLOW: LinearRgba = LinearRgba::rgb(0.04, 0.12, 0.22);
const FROST: Color = Color::srgb(0.75, 0.93, 1.0);

/// A player drawn frozen: how long since it froze and how long it lasts, in seconds, its ice,
/// and whether the ice already broke (its time was up before the server said so).
#[derive(Component, Debug)]
pub struct Frozen {
    pub elapsed: f32,
    pub seconds: f32,
    pub shell: Entity,
    pub broken: bool,
}

/// The ice round the frozen player `player`, which follows it: not a child of its entity, so that
/// the red flash of a hurt, which dresses the whole model (`mob::hurt`), leaves the ice alone. With
/// the materials it flickers.
#[derive(Component)]
pub struct IceShell {
    player: Entity,
    ice: Handle<StandardMaterial>,
    edges: Handle<StandardMaterial>,
}

/// The frost over the local screen.
#[derive(Component)]
pub struct FrostVeil;

/// How much frost covers the local screen, from 0 to 1, and the flash of the ice breaking.
#[derive(Resource, Default, Debug)]
pub struct FrostOnScreen {
    pub strength: f32,
    pub flash: f32,
}

/// The cube of every piece of ice and the looks of the frost and of the shards, made once.
#[derive(Resource)]
pub struct FrostLooks {
    cube: Handle<Mesh>,
    frost: Handle<StandardMaterial>,
    shard: Handle<StandardMaterial>,
}

impl FromWorld for FrostLooks {
    fn from_world(world: &mut World) -> Self {
        let cube = world
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::from_length(1.0));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let frost = materials.add(StandardMaterial {
            base_color: FROST,
            emissive: LinearRgba::rgb(0.6, 1.2, 2.0),
            unlit: true,
            ..default()
        });
        let shard = materials.add(StandardMaterial {
            base_color: Color::srgba(0.8, 0.95, 1.0, 0.75),
            emissive: LinearRgba::rgb(0.5, 1.4, 2.6),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        Self { cube, frost, shard }
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<FrostOnScreen>()
        .init_resource::<FrostLooks>()
        .add_systems(OnEnter(GameState::Game), spawn_frost_veil)
        .add_systems(OnExit(GameState::Game), clear_frost_on_screen)
        .add_systems(
            Update,
            (freeze_players, crack_the_ice, show_frost_veil)
                .chain()
                .run_if(in_state(GameState::Game)),
        );
}

/// How big the ice is round a body `height` high and `width` wide.
pub fn ice_size(height: f32, width: f32) -> Vec3 {
    Vec3::new(width, height, width) + Vec3::splat(2.0 * ICE_MARGIN)
}

/// How big the ice is `elapsed` seconds after it began to grow, as a share of its size: it
/// springs out past it and settles.
pub fn grown(elapsed: f32) -> f32 {
    let t = (elapsed / GROW_SECONDS).clamp(0.0, 1.0);
    // an ease out with an overshoot
    let back = 2.2;
    let u = t - 1.0;
    1.0 + (back + 1.0) * u.powi(3) + back * u.powi(2)
}

/// How near the ice is to breaking, from 0 until its last second to 1 at its end.
pub fn cracking(elapsed: f32, seconds: f32) -> f32 {
    ((elapsed - (seconds - CRACK_SECONDS)) / CRACK_SECONDS).clamp(0.0, 1.0)
}

/// Shuts in ice the players the scenery says are frozen, and breaks the ice of those it no
/// longer names, or whose time is up.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn freeze_players(
    mut commands: Commands,
    scenery: Res<Scenery>,
    mut players: Query<(
        Entity,
        &Player,
        &GlobalTransform,
        Option<&mut Frozen>,
        Option<&SkinMaterial>,
        Option<&mut PoseHold>,
        Has<CurrentPlayerMarker>,
    )>,
    shells: Query<&GlobalTransform, With<IceShell>>,
    looks: Res<FrostLooks>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: MessageWriter<PlayNamedSound>,
    mut on_screen: ResMut<FrostOnScreen>,
    mut shake: Option<ResMut<CameraShake>>,
    settings: Option<Res<ViewSettings>>,
) {
    let still = settings.is_some_and(|settings| settings.reduce_motion);
    let mut rng = rand::thread_rng();
    for (entity, player, at, frozen, skin, hold, local) in &mut players {
        let wanted = scenery.frozen.get(&player.id).copied();
        let centre = at.translation();
        match (wanted, frozen) {
            (Some(ms), None) => {
                let seconds = ms as f32 / 1000.0;
                let shell = spawn_shell(
                    &mut commands,
                    entity,
                    ice_size(player.height, player.width),
                    &looks,
                    &mut materials,
                    &mut rng,
                );
                commands.entity(entity).insert(Frozen {
                    elapsed: 0.0,
                    seconds,
                    shell,
                    broken: false,
                });
                tint(skin, &mut materials, true);
                // the body stands stiff for as long as it is frozen
                match hold {
                    Some(mut hold) => hold.0.start(ms, 0),
                    None => {
                        let mut hold = PoseHold::default();
                        hold.0.start(ms, 0);
                        commands.entity(entity).insert(hold);
                    }
                }
                // frost rushes in from all about
                for _ in 0..28 {
                    let dir = random_dir(&mut rng);
                    let from = centre + dir * rng.gen_range(1.4..2.2);
                    commands.queue(spawn_particle(
                        looks.cube.clone(),
                        looks.frost.clone(),
                        from,
                        rng.gen_range(0.25..0.4),
                        rng.gen_range(0.1..0.2),
                        -dir * rng.gen_range(6.0..9.0),
                    ));
                }
                sounds.write(sound("spells/frost_burst", centre, 0.9, 1.15));
                if local {
                    on_screen.flash = 1.0;
                    if let (Some(shake), false) = (shake.as_mut(), still) {
                        shake.trauma = (shake.trauma + 0.45).min(1.0);
                    }
                }
            }
            (Some(_), Some(mut frozen)) => {
                if !frozen.broken && frozen.elapsed >= frozen.seconds {
                    frozen.broken = true;
                    let at = shells.get(frozen.shell).map_or(centre, |s| s.translation());
                    shatter(&mut commands, &frozen, at, &looks, &mut sounds, &mut rng);
                    thaw(skin, hold, &mut materials);
                    if local {
                        on_screen.flash = 1.0;
                    }
                }
            }
            (None, Some(frozen)) => {
                if !frozen.broken {
                    let at = shells.get(frozen.shell).map_or(centre, |s| s.translation());
                    shatter(&mut commands, &frozen, at, &looks, &mut sounds, &mut rng);
                    thaw(skin, hold, &mut materials);
                    if local {
                        on_screen.flash = 1.0;
                    }
                }
                commands.entity(entity).remove::<Frozen>();
            }
            (None, None) => {}
        }
    }
}

/// The ice round the player `entity`: a block of `size` that glows, bright bars along its twelve
/// edges, and crystals jutting from its faces.
fn spawn_shell(
    commands: &mut Commands,
    entity: Entity,
    size: Vec3,
    looks: &FrostLooks,
    materials: &mut Assets<StandardMaterial>,
    rng: &mut impl Rng,
) -> Entity {
    let ice = materials.add(StandardMaterial {
        base_color: ICE,
        emissive: ICE_GLOW,
        perceptual_roughness: 0.05,
        reflectance: 0.8,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let edges = materials.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.95, 1.0),
        emissive: EDGE_GLOW,
        unlit: true,
        ..default()
    });
    let piece = |transform: Transform, material: &Handle<StandardMaterial>| {
        (
            Mesh3d(looks.cube.clone()),
            MeshMaterial3d(material.clone()),
            transform,
            NotShadowCaster,
        )
    };
    let shell = commands
        .spawn((
            IceShell {
                player: entity,
                ice: ice.clone(),
                edges: edges.clone(),
            },
            Transform::from_scale(Vec3::splat(grown(0.0).max(0.01))),
            Visibility::default(),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    commands.entity(shell).with_children(|shell| {
        shell.spawn(piece(Transform::from_scale(size), &ice));
        let half = size / 2.0;
        // the twelve edges, four along each axis
        for axis in 0..3 {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for (sa, sb) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                let mut at = Vec3::ZERO;
                at[a] = sa * half[a];
                at[b] = sb * half[b];
                let mut scale = Vec3::splat(EDGE);
                scale[axis] = size[axis] + EDGE;
                shell.spawn(piece(
                    Transform::from_translation(at).with_scale(scale),
                    &edges,
                ));
            }
        }
        // crystals jutting out of the sides and the top, slanted outward
        for i in 0..7 {
            let angle = i as f32 / 7.0 * std::f32::consts::TAU + rng.gen_range(-0.3..0.3);
            let out = Vec3::new(angle.cos(), 0.0, angle.sin());
            let height = rng.gen_range(-0.35..0.4) * size.y;
            let foot = Vec3::new(out.x * half.x, height, out.z * half.z);
            let tilt = Quat::from_rotation_arc(Vec3::Y, (out + Vec3::Y * 0.6).normalize());
            let long = rng.gen_range(0.35..0.6);
            shell.spawn(piece(
                Transform::from_translation(foot)
                    .with_rotation(tilt * Quat::from_rotation_y(std::f32::consts::FRAC_PI_4))
                    .with_scale(Vec3::new(0.14, long, 0.14)),
                &ice,
            ));
        }
        for _ in 0..3 {
            let foot = Vec3::new(
                rng.gen_range(-0.6..0.6) * half.x,
                half.y,
                rng.gen_range(-0.6..0.6) * half.z,
            );
            let lean = Vec3::new(rng.gen_range(-0.4..0.4), 1.0, rng.gen_range(-0.4..0.4));
            shell.spawn(piece(
                Transform::from_translation(foot)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, lean.normalize()))
                    .with_scale(Vec3::new(0.12, rng.gen_range(0.3..0.5), 0.12)),
                &ice,
            ));
        }
    });
    shell
}

/// Breaks the ice of `frozen`, at `at`: shards fly out, frost spills, it rings.
fn shatter(
    commands: &mut Commands,
    frozen: &Frozen,
    at: Vec3,
    looks: &FrostLooks,
    sounds: &mut MessageWriter<PlayNamedSound>,
    rng: &mut impl Rng,
) {
    commands.entity(frozen.shell).try_despawn();
    for _ in 0..36 {
        let dir = random_dir(rng);
        let from = at + Vec3::new(dir.x * 0.5, dir.y * 1.0, dir.z * 0.5);
        commands.queue(spawn_particle(
            looks.cube.clone(),
            looks.shard.clone(),
            from,
            rng.gen_range(0.5..0.9),
            rng.gen_range(0.1..0.24),
            dir * rng.gen_range(4.0..9.0),
        ));
    }
    for _ in 0..20 {
        let dir = random_dir(rng);
        commands.queue(spawn_particle(
            looks.cube.clone(),
            looks.frost.clone(),
            at + dir * 0.4,
            rng.gen_range(0.7..1.3),
            rng.gen_range(0.05..0.1),
            dir * rng.gen_range(1.0..3.0),
        ));
    }
    sounds.write(sound("break/glass1", at, 1.0, 0.8));
    sounds.write(sound("spells/thaw", at, 0.8, 1.0));
}

/// Tints the skin of a frozen player pale and cold, or gives it its colours back.
fn tint(skin: Option<&SkinMaterial>, materials: &mut Assets<StandardMaterial>, frozen: bool) {
    let Some(mut material) = skin.and_then(|skin| materials.get_mut(&skin.0)) else {
        return;
    };
    if frozen {
        material.base_color = SKIN_TINT;
        material.emissive = SKIN_GLOW;
    } else {
        material.base_color = Color::WHITE;
        material.emissive = LinearRgba::BLACK;
    }
}

/// The player thaws: its colours back, its body free to move.
fn thaw(
    skin: Option<&SkinMaterial>,
    hold: Option<Mut<PoseHold>>,
    materials: &mut Assets<StandardMaterial>,
) {
    tint(skin, materials, false);
    if let Some(mut hold) = hold {
        *hold = PoseHold::default();
    }
}

/// Grows the ice, makes it breathe, sheds its frost, and shakes and flickers it over its last
/// second; the ice follows its player, and goes with a player gone. The local player's own ice
/// is hidden from its eyes in first person: the frost over its screen stands for it.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn crack_the_ice(
    mut commands: Commands,
    time: Res<Time>,
    mut frozen: Query<(&mut Frozen, &Transform, Has<CurrentPlayerMarker>), Without<IceShell>>,
    mut shells: Query<(Entity, &IceShell, &mut Transform, &mut Visibility), Without<Frozen>>,
    looks: Res<FrostLooks>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    settings: Option<Res<ViewSettings>>,
    view: Option<Res<ViewMode>>,
    away: Option<Res<CameraAway>>,
) {
    let still = settings.is_some_and(|settings| settings.reduce_motion);
    let first_person =
        view.is_some_and(|view| view.is_first_person()) && !away.is_some_and(|away| away.0);
    let delta = time.delta_secs();
    let now = time.elapsed_secs();
    let mut rng = rand::thread_rng();
    for (mut frozen, _, _) in &mut frozen {
        frozen.elapsed += delta;
    }
    for (entity, shell, mut transform, mut visibility) in &mut shells {
        let Ok((frozen, at, local)) = frozen.get(shell.player) else {
            commands.entity(entity).despawn();
            continue;
        };
        let crack = cracking(frozen.elapsed, frozen.seconds);
        let shake = if crack > 0.0 && !still {
            let amp = 0.015 + 0.05 * crack;
            Vec3::new(
                rng.gen_range(-amp..amp),
                rng.gen_range(-amp..amp),
                rng.gen_range(-amp..amp),
            )
        } else {
            Vec3::ZERO
        };
        let centre = at.translation;
        *transform = Transform {
            translation: centre + shake,
            rotation: at.rotation,
            scale: Vec3::splat(grown(frozen.elapsed).max(0.01)),
        };
        visibility.set_if_neq(if local && first_person {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        // the edges breathe, then flicker faster and brighter as it is about to break
        let breath = 0.8 + 0.2 * (now * 3.0).sin();
        let flicker = if crack > 0.0 {
            1.0 + crack * (1.5 + 1.5 * (now * (20.0 + 30.0 * crack)).sin())
        } else {
            1.0
        };
        if let Some(mut edges) = materials.get_mut(&shell.edges) {
            edges.emissive = EDGE_GLOW * (breath * flicker);
        }
        if let Some(mut ice) = materials.get_mut(&shell.ice) {
            ice.emissive = ICE_GLOW * (breath * (1.0 + crack));
        }
        // frost drifts off it, and bits of ice fall from it as it cracks
        let rate = FROST_RATE * (1.0 + 2.0 * crack);
        let count = (rate * delta + rng.gen_range(0.0..1.0)) as usize;
        for _ in 0..count {
            let dir = random_dir(&mut rng);
            let material = if crack > 0.0 && rng.gen_bool(0.5) {
                looks.shard.clone()
            } else {
                looks.frost.clone()
            };
            commands.queue(spawn_particle(
                looks.cube.clone(),
                material,
                centre + Vec3::new(dir.x * 0.55, dir.y * 1.05, dir.z * 0.55),
                rng.gen_range(0.8..1.5),
                rng.gen_range(0.04..0.09),
                dir * rng.gen_range(0.3..0.9),
            ));
        }
    }
}

fn spawn_frost_veil(mut commands: Commands) {
    commands.spawn((
        FrostVeil,
        Name::new("Frost veil"),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        veil_gradient(0.0, 0.0),
        // under the HUD: the time, the score and the hearts stay readable
        GlobalZIndex(-1),
        Visibility::Hidden,
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// The colours of the frost over the screen: clear in the middle, rime toward the edges, as
/// thick as `strength`, whitened by `flash`.
fn veil_gradient(strength: f32, flash: f32) -> BackgroundGradient {
    let rime = |alpha: f32| Color::srgba(0.8, 0.93, 1.0, (alpha * strength + flash).min(1.0));
    BackgroundGradient::from(RadialGradient {
        stops: vec![
            ColorStop::percent(Color::srgba(0.85, 0.95, 1.0, 0.35 * flash), 0),
            ColorStop::percent(
                Color::srgba(0.8, 0.93, 1.0, 0.05 * strength + 0.4 * flash),
                38,
            ),
            ColorStop::percent(rime(0.3), 66),
            ColorStop::percent(rime(0.62), 88),
            ColorStop::percent(rime(0.82), 100),
        ],
        ..default()
    })
}

/// Brings the frost over the screen of the local player while it is frozen, flickers it as the
/// ice is about to break, and clears it after a white flash.
pub fn show_frost_veil(
    time: Res<Time>,
    local: Query<&Frozen, With<CurrentPlayerMarker>>,
    mut on_screen: ResMut<FrostOnScreen>,
    mut veil: Query<(&mut BackgroundGradient, &mut Visibility), With<FrostVeil>>,
) {
    let delta = time.delta_secs();
    let target = match local.single() {
        Ok(frozen) if !frozen.broken => {
            let crack = cracking(frozen.elapsed, frozen.seconds);
            1.0 - 0.35 * crack * (0.5 + 0.5 * (time.elapsed_secs() * 28.0).sin())
        }
        _ => 0.0,
    };
    let rate = if target > on_screen.strength {
        1.0 / VEIL_IN_SECONDS
    } else {
        1.0 / VEIL_OUT_SECONDS
    };
    on_screen.strength = if target > on_screen.strength {
        (on_screen.strength + rate * delta).min(target)
    } else {
        (on_screen.strength - rate * delta).max(target)
    };
    on_screen.flash = (on_screen.flash - delta / 0.3).max(0.0);
    let Ok((mut gradient, mut visibility)) = veil.single_mut() else {
        return;
    };
    if on_screen.strength <= 0.0 && on_screen.flash <= 0.0 {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    *gradient = veil_gradient(on_screen.strength, 0.55 * on_screen.flash);
    *visibility = Visibility::Inherited;
}

fn clear_frost_on_screen(mut on_screen: ResMut<FrostOnScreen>) {
    *on_screen = FrostOnScreen::default();
}

fn sound(name: &str, at: Vec3, volume: f32, pitch: f32) -> PlayNamedSound {
    PlayNamedSound {
        name: name.into(),
        at: Some(at),
        volume,
        pitch: Some(pitch),
    }
}

/// A random direction.
fn random_dir(rng: &mut impl Rng) -> Vec3 {
    Vec3::new(
        rng.gen_range(-1.0..1.0),
        rng.gen_range(-1.0..1.0),
        rng.gen_range(-1.0..1.0),
    )
    .try_normalize()
    .unwrap_or(Vec3::Y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_message::<PlayNamedSound>()
            .init_resource::<Scenery>()
            .init_resource::<FrostOnScreen>()
            .init_resource::<FrostLooks>()
            .add_systems(Update, (freeze_players, crack_the_ice).chain());
        app
    }

    fn set(app: &mut App, ms: Option<u32>) {
        app.world_mut().resource_mut::<Scenery>().apply(vec![
            shared::messages::SceneryChange::Frozen { player: 7, ms },
        ]);
        app.update();
    }

    fn shells(app: &mut App) -> Vec<Entity> {
        let mut q = app.world_mut().query::<&IceShell>();
        q.iter(app.world()).map(|shell| shell.player).collect()
    }

    #[test]
    fn a_frozen_player_is_shut_in_ice_held_still_and_freed_when_it_thaws() {
        let mut app = app();
        let player = app
            .world_mut()
            .spawn((Player { id: 7, ..default() }, Transform::default()))
            .id();
        set(&mut app, Some(3000));
        assert_eq!(shells(&mut app), [player], "the ice is round the player");
        let ice = app.world().get::<Frozen>(player).unwrap().shell;
        assert!(
            app.world().get::<ChildOf>(ice).is_none(),
            "out of the model, which the red of a hurt dresses whole"
        );
        assert!(app.world().get::<Frozen>(player).is_some());
        let hold = app.world().get::<PoseHold>(player).copied();
        assert!(
            hold.is_some_and(|hold| !hold.0.is_over()),
            "the body is stiff"
        );
        set(&mut app, None);
        assert!(shells(&mut app).is_empty(), "the ice shattered");
        assert!(app.world().get::<Frozen>(player).is_none());
        let hold = app.world().get::<PoseHold>(player).copied();
        assert!(
            hold.is_some_and(|hold| hold.0.is_over()),
            "the body moves again"
        );
    }

    #[test]
    fn the_ice_breaks_of_itself_when_its_time_is_up_and_does_not_grow_again() {
        let mut app = app();
        let player = app
            .world_mut()
            .spawn((Player { id: 7, ..default() }, Transform::default()))
            .id();
        set(&mut app, Some(3000));
        assert_eq!(shells(&mut app).len(), 1);
        app.world_mut().get_mut::<Frozen>(player).unwrap().elapsed = 3.5;
        app.update();
        app.update();
        assert!(shells(&mut app).is_empty(), "broken at its end");
        // the server's thaw comes after: nothing grows back meanwhile
        app.update();
        assert!(shells(&mut app).is_empty());
        set(&mut app, None);
        assert!(app.world().get::<Frozen>(player).is_none());
    }

    #[test]
    fn the_ice_goes_with_a_player_gone() {
        let mut app = app();
        let player = app
            .world_mut()
            .spawn((Player { id: 7, ..default() }, Transform::default()))
            .id();
        set(&mut app, Some(3000));
        assert_eq!(shells(&mut app).len(), 1);
        app.world_mut().despawn(player);
        app.update();
        assert!(shells(&mut app).is_empty());
    }

    #[test]
    fn the_ice_springs_out_then_settles_and_cracks_only_at_its_end() {
        assert!(grown(0.0) < 0.1);
        assert!(grown(GROW_SECONDS * 0.6) > 1.0, "it overshoots");
        assert!((grown(GROW_SECONDS) - 1.0).abs() < 1e-4);
        assert_eq!(cracking(0.5, 3.0), 0.0);
        assert!(cracking(2.5, 3.0) > 0.0 && cracking(2.5, 3.0) < 1.0);
        assert_eq!(cracking(3.0, 3.0), 1.0);
    }
}
