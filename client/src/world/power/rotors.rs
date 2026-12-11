//! The rotors of the wind turbines and the wheels of the water wheels (`docs/rfcs/electricity.md`,
//! D7): the client draws them as entities near the camera, turning at a speed it reads itself
//! from the same pure functions as the server (`shared::world::power::world`): the wind of the
//! weather, the tick and the place, and the water around a wheel. No message makes one turn.
//!
//! At most `MAX_ROTORS`, the nearest within `ROTOR_DISTANCE` of the camera, found again every
//! `SCAN_SECONDS` or at once when a turbine or a wheel is placed or broken, looking only in the
//! chunks whose palette may hold one. What each reads of the blocks around it (whether its rotor's
//! disk is free, the water around its wheel, the signal) is read when it is found, and again at
//! once when a block near it changes; a scan reads it again only if some of the chunks around it
//! were not there to read. Blades turning fast are drawn as a blurred disk; a turbine whose disk
//! is blocked shows its hub alone, never blades through the blocks in their way.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use shared::features::ids;
use shared::world::power::world::{
    rotor_blocked, water_score, wind_factor, MAX_WATER_SCORE, ROTOR_RADIUS,
};
use shared::world::power::PowerKind;
use shared::world::{global_block_to_chunk_pos, signal, BlockData, ChunkMap, WeatherKind};
use shared::CHUNK_SIZE;

use crate::camera::CameraController;
use crate::features::feature_enabled;
use crate::state::{GameSet, GameState};
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::{BlockChanged, ClientWorldMap};

/// How far from the camera the rotors are drawn, in blocks, and how many at most, the nearest.
pub const ROTOR_DISTANCE: f32 = 96.0;
pub const MAX_ROTORS: usize = 64;
/// How often the rotors near the camera are looked for again, in seconds.
const SCAN_SECONDS: f32 = 1.0;

/// How fast blades turn in the whole wind (a `wind_factor` of 1), and a wheel in all the water
/// it can take (`MAX_WATER_SCORE`), in radians a second.
const BLADES_SPEED: f32 = 3.0;
const WHEEL_SPEED: f32 = 2.0;
/// Past this speed, in radians a second, blades are drawn as a blurred disk: in a storm.
const BLUR_SPEED: f32 = 3.6;
/// How long a rotor takes to reach most of a new speed, in seconds: it slows down and speeds up,
/// never stops or starts at once.
const EASE_SECONDS: f32 = 0.8;

/// A blade: from the hub to past the rim of the cells of the disk the server keeps free.
const BLADE_LENGTH: f32 = ROTOR_RADIUS as f32 + 0.3;
const BLADE_WIDTH: f32 = 0.35;
const BLADE_THICKNESS: f32 = 0.06;
/// The hub, a cube, and the shaft from the nacelle's face to it.
const HUB: f32 = 0.3;
const SHAFT: f32 = 0.12;
/// A paddle of a wheel: from the axle's block to the rim, as deep as the block along the axle.
const WHEEL_RADIUS: f32 = 1.5;
const PADDLE_DEPTH: f32 = 0.85;
const PADDLE_THICKNESS: f32 = 0.1;
const PADDLES: usize = 8;

const BLADE_WHITE: Color = Color::srgb(0.9, 0.91, 0.93);
const BLUR_WHITE: Color = Color::srgba(0.9, 0.91, 0.93, 0.3);
const OAK: Color = Color::srgb(0.6, 0.45, 0.27);

/// What turns: a wind turbine's blades, or a water wheel's paddles, with what it read around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RotorKind {
    /// Whether another block or another rotor takes the blades' room (`world::rotor_blocked`).
    Blades { blocked: bool },
    /// The points of the water around the wheel (`world::water_score`).
    Paddles { water: u32 },
}

/// The rotor of the turbine or the wheel at `at`, turned toward `facing`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotor {
    pub at: IVec3,
    pub facing: IVec3,
    pub kind: RotorKind,
    /// Whether its block receives the signal, which stops it on the server: it stands still.
    pub stopped: bool,
}

impl Rotor {
    /// The rotor of `block` at `at`, if it is a turbine or a wheel, with what it reads around it
    /// in `world` and whether the signal stops it.
    pub fn read(world: &ChunkMap, at: IVec3, block: &BlockData) -> Option<Self> {
        let facing = block.direction.offset();
        let kind = match block.id.power()? {
            PowerKind::Wind => RotorKind::Blades {
                blocked: rotor_blocked(world, at, facing),
            },
            PowerKind::WaterWheel => RotorKind::Paddles {
                water: water_score(world, at, facing),
            },
            _ => return None,
        };
        Some(Self {
            at,
            facing,
            kind,
            stopped: signal::power_at(world, at) > 0,
        })
    }

    /// The cube of the blocks whose change may change what it reads, as its centre and its
    /// half side: the room of its blades and of another turbine's next to them, or around its
    /// wheel; and the blocks that give it the signal, up to two blocks away (a lever on a block
    /// beside it, `signal::power_at`).
    fn reach(&self) -> (IVec3, i32) {
        match self.kind {
            RotorKind::Blades { .. } => (self.at + self.facing, 2 * ROTOR_RADIUS + 2),
            RotorKind::Paddles { .. } => (self.at, 2),
        }
    }

    /// Whether a block changed at `pos` may change what it reads.
    fn reaches(&self, pos: IVec3) -> bool {
        let (centre, reach) = self.reach();
        (pos - centre).abs().max_element() <= reach
    }

    /// Whether what it read still holds for `block` in `world` while no block near it changed:
    /// `block` is still that rotor, and every chunk it reads was there to read.
    fn holds_for(&self, world: &ChunkMap, block: &BlockData) -> bool {
        let same = matches!(
            (self.kind, block.id.power()),
            (RotorKind::Blades { .. }, Some(PowerKind::Wind))
                | (RotorKind::Paddles { .. }, Some(PowerKind::WaterWheel))
        );
        let (centre, reach) = self.reach();
        let low = global_block_to_chunk_pos(&(centre - IVec3::splat(reach)));
        let high = global_block_to_chunk_pos(&(centre + IVec3::splat(reach)));
        same && self.facing == block.direction.offset()
            && (low.x..=high.x).all(|x| {
                (low.y..=high.y)
                    .all(|y| (low.z..=high.z).all(|z| world.chunk(IVec3::new(x, y, z)).is_some()))
            })
    }

    /// Where it turns about: the centre of the cell ahead of a turbine, of a wheel's axle.
    fn centre(&self) -> Vec3 {
        let cell = match self.kind {
            RotorKind::Blades { .. } => self.at + self.facing,
            RotorKind::Paddles { .. } => self.at,
        };
        cell.as_vec3() + Vec3::splat(0.5)
    }

    /// Whether `other` is drawn as it is: the same kind of rotor, at the same place, turned
    /// the same way.
    fn drawn_as(&self, other: &Rotor) -> bool {
        self.at == other.at
            && self.facing == other.facing
            && std::mem::discriminant(&self.kind) == std::mem::discriminant(&other.kind)
    }
}

/// How fast `rotor` turns in `weather` at the world tick `tick`, in radians a second: blades with
/// the wind at their height (`wind_factor`), not at all when blocked; paddles with the water;
/// neither while the signal stops it.
pub fn rotor_speed(rotor: &Rotor, weather: WeatherKind, tick: u64) -> f32 {
    if rotor.stopped {
        return 0.0;
    }
    match rotor.kind {
        RotorKind::Blades { blocked: true } => 0.0,
        RotorKind::Blades { blocked: false } => BLADES_SPEED * wind_factor(rotor.at, weather, tick),
        RotorKind::Paddles { water } => {
            WHEEL_SPEED * water.min(MAX_WATER_SCORE) as f32 / MAX_WATER_SCORE as f32
        }
    }
}

/// Which of a turbine's blades and their blur `rotor`, turning at `speed`, shows: its blades, or
/// their blur past `BLUR_SPEED`; neither while its disk is blocked, so that no blade is drawn
/// through the blocks in its way: it shows its hub alone.
fn blade_parts_shown(rotor: &Rotor, speed: f32) -> (bool, bool) {
    if matches!(rotor.kind, RotorKind::Blades { blocked: true }) {
        return (false, false);
    }
    let blurred = speed > BLUR_SPEED;
    (!blurred, blurred)
}

/// The visibility of a part shown or not.
fn shown_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// Whether a block of `id` has a rotor.
fn has_rotor(block: &BlockData) -> bool {
    matches!(
        block.id.power(),
        Some(PowerKind::Wind | PowerKind::WaterWheel)
    )
}

/// The rotors of `world` within `radius` blocks of `eye`, the nearest first, `most` at most, with
/// what each reads around it: what it read in `known`, the rotors found before, while that still
/// holds (`Rotor::holds_for`), read again else. Looks only in the chunks about `eye` whose palette
/// may hold one.
pub fn nearest_rotors(
    world: &ChunkMap,
    eye: Vec3,
    radius: f32,
    most: usize,
    known: &[Rotor],
) -> Vec<Rotor> {
    let reach = (radius / CHUNK_SIZE as f32).ceil() as i32;
    let centre = global_block_to_chunk_pos(&eye.floor().as_ivec3());
    let mut found: Vec<(f32, IVec3, BlockData)> = Vec::new();
    for x in -reach..=reach {
        for y in -reach..=reach {
            for z in -reach..=reach {
                let chunk_pos = centre + IVec3::new(x, y, z);
                let Some(chunk) = world
                    .chunk(chunk_pos)
                    .filter(|chunk| chunk.may_hold(|block| block.is_some_and(has_rotor)))
                else {
                    continue;
                };
                let base = chunk_pos * CHUNK_SIZE;
                for (local, block) in chunk.iter().filter(|(_, block)| has_rotor(block)) {
                    let at = base + local;
                    let distance = (at.as_vec3() + 0.5).distance(eye);
                    if distance <= radius {
                        found.push((distance, at, *block));
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.truncate(most);
    found
        .into_iter()
        .filter_map(|(_, at, block)| {
            let kept = known
                .iter()
                .find(|rotor| rotor.at == at && rotor.holds_for(world, &block));
            kept.copied().or_else(|| Rotor::read(world, at, &block))
        })
        .collect()
}

/// The rotors near the camera, the nearest first: `MAX_ROTORS` at most, within
/// `ROTOR_DISTANCE`.
#[derive(Resource, Default, Debug)]
pub struct NearRotors(pub Vec<Rotor>);

/// The meshes and the materials of the rotors, shared by all.
#[derive(Resource)]
struct RotorLooks {
    hub: Handle<Mesh>,
    blades: Handle<Mesh>,
    blur: Handle<Mesh>,
    paddles: Handle<Mesh>,
    white: Handle<StandardMaterial>,
    blur_white: Handle<StandardMaterial>,
    oak: Handle<StandardMaterial>,
}

/// A rotor near the camera, and how it turns: its angle and its speed, eased toward
/// `rotor_speed`.
#[derive(Component, Debug)]
pub struct RotorTurning {
    pub rotor: Rotor,
    angle: f32,
    speed: f32,
    /// A turbine's blades and their blur, one shown at a time.
    blades: Option<(Entity, Entity)>,
}

impl RotorTurning {
    /// How fast it turns now, in radians a second.
    pub fn speed(&self) -> f32 {
        self.speed
    }
}

pub(super) fn rotors_plugin(app: &mut App) {
    app.init_resource::<NearRotors>()
        .add_systems(Startup, setup_looks)
        // the rotors go with the game: found again on coming back
        .add_systems(OnExit(GameState::Game), |mut near: ResMut<NearRotors>| {
            near.0.clear()
        })
        .add_systems(
            Update,
            (find_rotors, sync_rotors, turn_rotors)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game))
                .run_if(feature_enabled(ids::ELECTRICITY)),
        );
}

fn setup_looks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let plain = |color: Color| StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.8,
        ..default()
    };
    commands.insert_resource(RotorLooks {
        hub: meshes.add(hub_mesh()),
        blades: meshes.add(blades_mesh()),
        blur: meshes.add(
            Mesh::from(Cylinder::new(BLADE_LENGTH, BLADE_THICKNESS))
                .rotated_by(Quat::from_rotation_x(TAU / 4.0)),
        ),
        paddles: meshes.add(paddles_mesh()),
        white: materials.add(plain(BLADE_WHITE)),
        blur_white: materials.add(StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..plain(BLUR_WHITE)
        }),
        oak: materials.add(plain(OAK)),
    });
}

/// The meshes of `cuboids`, each `(size, centre)` turned by `turn`, as one.
fn merged(cuboids: impl IntoIterator<Item = (Vec3, Vec3, Quat)>) -> Mesh {
    let mut mesh: Option<Mesh> = None;
    for (size, centre, turn) in cuboids {
        let part = Mesh::from(Cuboid::from_size(size))
            .translated_by(centre)
            .rotated_by(turn);
        match &mut mesh {
            Some(mesh) => {
                mesh.merge(&part).expect("cuboids share their attributes");
            }
            None => mesh = Some(part),
        }
    }
    mesh.expect("a rotor has parts")
}

/// A turbine's hub, and its shaft back to the nacelle's face, along −Z (the rotor faces +Z).
fn hub_mesh() -> Mesh {
    merged([
        (Vec3::splat(HUB), Vec3::ZERO, Quat::IDENTITY),
        (
            Vec3::new(SHAFT, SHAFT, 0.5),
            Vec3::new(0.0, 0.0, -0.25),
            Quat::IDENTITY,
        ),
    ])
}

/// Three blades across Z, a third of a turn apart.
fn blades_mesh() -> Mesh {
    merged((0..3).map(|k| {
        (
            Vec3::new(BLADE_WIDTH, BLADE_LENGTH, BLADE_THICKNESS),
            Vec3::Y * BLADE_LENGTH / 2.0,
            Quat::from_rotation_z(k as f32 * TAU / 3.0),
        )
    }))
}

/// Eight paddles across Z, from the axle's block to the rim, as deep as the block along Z.
fn paddles_mesh() -> Mesh {
    let length = WHEEL_RADIUS - 0.5;
    merged((0..PADDLES).map(|k| {
        (
            Vec3::new(PADDLE_THICKNESS, length, PADDLE_DEPTH),
            Vec3::Y * (0.5 + length / 2.0),
            Quat::from_rotation_z(k as f32 * TAU / PADDLES as f32),
        )
    }))
}

/// The turn that brings +Z, the axle of a rotor's meshes, onto `facing`.
fn facing_turn(facing: IVec3) -> Quat {
    Quat::from_rotation_arc(Vec3::Z, facing.as_vec3().normalize_or(Vec3::Z))
}

/// Looks for the rotors near the camera again every `SCAN_SECONDS`, or at once when a turbine or
/// a wheel was placed or broken; between, a rotor near a block that changed reads its
/// surroundings again.
fn find_rotors(
    time: Res<Time>,
    mut since: Local<f32>,
    mut changed: MessageReader<BlockChanged>,
    world: Res<ClientWorldMap>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut near: ResMut<NearRotors>,
) {
    *since += time.delta_secs();
    let mut scan = *since >= SCAN_SECONDS;
    let mut touched = Vec::new();
    for change in changed.read() {
        let rotor = |block: Option<BlockData>| block.is_some_and(|block| has_rotor(&block));
        scan |= rotor(change.before) || rotor(change.after);
        touched.push(change.position);
    }
    if !scan {
        if touched.is_empty() {
            return;
        }
        let fresh: Vec<(usize, Rotor)> = near
            .0
            .iter()
            .enumerate()
            .filter(|(_, rotor)| touched.iter().any(|&pos| rotor.reaches(pos)))
            .filter_map(|(i, rotor)| {
                let read = world
                    .blocks
                    .get_block(rotor.at)
                    .and_then(|block| Rotor::read(&world.blocks, rotor.at, block))?;
                (read != *rotor).then_some((i, read))
            })
            .collect();
        for (i, read) in fresh {
            near.0[i] = read;
        }
        return;
    }
    let Ok(camera) = camera.single() else {
        return;
    };
    *since = 0.0;
    shared::perf_scope!("client.power.rotors.find");
    // what a rotor near a block that changed read, it reads again
    let known: Vec<Rotor> = near
        .0
        .iter()
        .filter(|rotor| !touched.iter().any(|&pos| rotor.reaches(pos)))
        .copied()
        .collect();
    let found = nearest_rotors(
        &world.blocks,
        camera.translation(),
        ROTOR_DISTANCE,
        MAX_ROTORS,
        &known,
    );
    if near.0 != found {
        near.0 = found;
    }
}

/// Gives each rotor near the camera its entity, and takes away those of the others.
fn sync_rotors(
    mut commands: Commands,
    near: Res<NearRotors>,
    looks: Res<RotorLooks>,
    mut shown: Query<(Entity, &mut RotorTurning)>,
) {
    if !near.is_changed() {
        return;
    }
    let mut wanted: HashMap<IVec3, Rotor> = near.0.iter().map(|r| (r.at, *r)).collect();
    for (entity, mut turning) in &mut shown {
        match wanted.remove(&turning.rotor.at) {
            // what it reads changed only: it turns on
            Some(rotor) if rotor.drawn_as(&turning.rotor) => turning.rotor = rotor,
            Some(rotor) => {
                commands.entity(entity).despawn();
                wanted.insert(rotor.at, rotor);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for rotor in wanted.into_values() {
        let transform =
            Transform::from_translation(rotor.centre()).with_rotation(facing_turn(rotor.facing));
        match rotor.kind {
            RotorKind::Blades { .. } => {
                let (blades_shown, blur_shown) = blade_parts_shown(&rotor, 0.0);
                let blades = commands
                    .spawn((
                        Mesh3d(looks.blades.clone()),
                        MeshMaterial3d(looks.white.clone()),
                        shown_if(blades_shown),
                    ))
                    .id();
                let blur = commands
                    .spawn((
                        Mesh3d(looks.blur.clone()),
                        MeshMaterial3d(looks.blur_white.clone()),
                        shown_if(blur_shown),
                        NotShadowCaster,
                    ))
                    .id();
                commands
                    .spawn((
                        Name::new("Wind turbine rotor"),
                        RotorTurning {
                            rotor,
                            angle: 0.0,
                            speed: 0.0,
                            blades: Some((blades, blur)),
                        },
                        Mesh3d(looks.hub.clone()),
                        MeshMaterial3d(looks.white.clone()),
                        transform,
                        DespawnOnExit(GameState::Game),
                    ))
                    .add_children(&[blades, blur]);
            }
            RotorKind::Paddles { .. } => {
                commands.spawn((
                    Name::new("Water wheel"),
                    RotorTurning {
                        rotor,
                        angle: 0.0,
                        speed: 0.0,
                        blades: None,
                    },
                    Mesh3d(looks.paddles.clone()),
                    MeshMaterial3d(looks.oak.clone()),
                    transform,
                    DespawnOnExit(GameState::Game),
                ));
            }
        }
    }
}

/// Turns each rotor at its speed, eased toward what the wind or the water gives it now, blurs
/// blades turning fast, and hides those of a turbine whose disk is blocked.
fn turn_rotors(
    time: Res<Time>,
    weather: Option<Res<ClientWeather>>,
    clock: Option<Res<ClientTime>>,
    mut rotors: Query<(&mut RotorTurning, &mut Transform)>,
    mut parts: Query<&mut Visibility>,
) {
    let dt = time.delta_secs();
    let ease = 1.0 - (-dt / EASE_SECONDS).exp();
    let weather = weather.map_or(WeatherKind::Clear, |weather| weather.kind);
    let tick = clock.map_or(0, |clock| clock.0);
    for (mut turning, mut transform) in &mut rotors {
        let target = rotor_speed(&turning.rotor, weather, tick);
        turning.speed += (target - turning.speed) * ease;
        turning.angle = (turning.angle + turning.speed * dt).rem_euclid(TAU);
        transform.rotation =
            facing_turn(turning.rotor.facing) * Quat::from_rotation_z(turning.angle);
        let Some((blades, blur)) = turning.blades else {
            continue;
        };
        let (blades_shown, blur_shown) = blade_parts_shown(&turning.rotor, turning.speed);
        for (part, shown) in [(blades, blades_shown), (blur, blur_shown)] {
            if let Ok(mut visibility) = parts.get_mut(part) {
                visibility.set_if_neq(shown_if(shown));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::power::world::WIND_FULL_HEIGHT;
    use shared::world::{BlockDirection, BlockId, SEA_LEVEL};

    #[test]
    fn a_rotor_turns_faster_in_a_storm_and_not_at_all_when_blocked() {
        let at = IVec3::new(3, SEA_LEVEL + WIND_FULL_HEIGHT, -8);
        let free = Rotor {
            at,
            facing: IVec3::NEG_Z,
            kind: RotorKind::Blades { blocked: false },
            stopped: false,
        };
        let blocked = Rotor {
            kind: RotorKind::Blades { blocked: true },
            ..free
        };
        for tick in [0, 300, 12_345] {
            let clear = rotor_speed(&free, WeatherKind::Clear, tick);
            assert!(clear > 0.0);
            assert!(rotor_speed(&free, WeatherKind::Thunder, tick) > clear);
            assert_eq!(rotor_speed(&blocked, WeatherKind::Thunder, tick), 0.0);
        }
        // a wheel turns with its water, and not at all without
        let wheel = |water| Rotor {
            kind: RotorKind::Paddles { water },
            ..free
        };
        assert_eq!(rotor_speed(&wheel(0), WeatherKind::Clear, 0), 0.0);
        assert!(
            rotor_speed(&wheel(MAX_WATER_SCORE), WeatherKind::Clear, 0)
                > rotor_speed(&wheel(1), WeatherKind::Clear, 0)
        );
    }

    /// The server stops a turbine or a wheel that receives the signal: its rotor stands still.
    #[test]
    fn a_rotor_given_the_signal_stands_still() {
        use shared::world::liquid::MAX_FLOW_LEVEL;
        use shared::world::signal::state::ON;
        let high = SEA_LEVEL + WIND_FULL_HEIGHT;
        let mut world = ChunkMap::with_loaded_region(
            IVec3::new(-16, high - 16, -16),
            IVec3::new(15, high + 15, 15),
        );
        let north = BlockDirection::Front;
        let turbine = IVec3::new(0, high, 0);
        let wheel = IVec3::new(8, high, 0);
        world.set_block(turbine, BlockData::new(BlockId::WindTurbine, north));
        world.set_block(wheel, BlockData::new(BlockId::WaterWheel, north));
        let flowing = BlockData {
            level: MAX_FLOW_LEVEL / 2,
            ..BlockData::new(BlockId::Water, north)
        };
        world.set_block(wheel + IVec3::Y, flowing);
        let speed = |world: &ChunkMap, at: IVec3| {
            let rotor = Rotor::read(world, at, world.get_block(at).unwrap()).unwrap();
            rotor_speed(&rotor, WeatherKind::Clear, 0)
        };
        assert!(speed(&world, turbine) > 0.0);
        assert!(speed(&world, wheel) > 0.0);
        // a lever on, behind each
        let lever = BlockData {
            level: ON,
            ..BlockData::new(BlockId::Lever, north)
        };
        for at in [turbine, wheel] {
            world.set_block(at - north.offset(), lever);
        }
        assert_eq!(speed(&world, turbine), 0.0);
        assert_eq!(speed(&world, wheel), 0.0);
    }

    /// A lever fixed on a block beside a wheel gives it the signal from two blocks away: a
    /// change there makes the wheel read again whether it is stopped.
    #[test]
    fn a_wheel_reads_again_when_a_lever_two_blocks_away_changes() {
        use shared::world::signal::state::{ON, ON_WALL};
        let high = SEA_LEVEL + WIND_FULL_HEIGHT;
        let mut world = ChunkMap::with_loaded_region(
            IVec3::new(-16, high - 16, -16),
            IVec3::new(15, high + 15, 15),
        );
        let north = BlockDirection::Front;
        let wheel = IVec3::new(0, high, 0);
        world.set_block(wheel, BlockData::new(BlockId::WaterWheel, north));
        world.set_block(wheel - IVec3::X, BlockData::new(BlockId::Stone, north));
        let read = |world: &ChunkMap| Rotor::read(world, wheel, world.get_block(wheel).unwrap());
        let known = read(&world).unwrap();
        assert!(!known.stopped);
        // on the west side of the stone, facing east into it
        let lever = IVec3::new(-2, 0, 0) + wheel;
        let on_wall = BlockData {
            level: ON | ON_WALL,
            ..BlockData::new(BlockId::Lever, BlockDirection::Right)
        };
        world.set_block(lever, on_wall);
        assert!(read(&world).unwrap().stopped);
        assert!(known.reaches(lever));
    }

    #[test]
    fn the_rotors_near_the_camera_are_found_the_nearest_first_with_what_they_read() {
        let high = SEA_LEVEL + WIND_FULL_HEIGHT;
        let mut world = ChunkMap::with_loaded_region(
            IVec3::new(-64, high - 16, -16),
            IVec3::new(63, high + 15, 15),
        );
        let eye = Vec3::new(0.5, high as f32 + 0.5, 0.5);
        let north = BlockDirection::Front;
        let near = IVec3::new(10, high, 0);
        let blocked = IVec3::new(-20, high, 0);
        let wheel = IVec3::new(30, high, 0);
        for at in [near, blocked] {
            world.set_block(at, BlockData::new(BlockId::WindTurbine, north));
        }
        world.set_block(wheel, BlockData::new(BlockId::WaterWheel, north));
        world.set_block(
            blocked + north.offset(),
            BlockData::new(BlockId::Stone, north),
        );
        // beyond the radius
        world.set_block(
            IVec3::new(60, high, 0),
            BlockData::new(BlockId::WindTurbine, north),
        );

        let found = nearest_rotors(&world, eye, 40.0, MAX_ROTORS, &[]);
        let at: Vec<IVec3> = found.iter().map(|rotor| rotor.at).collect();
        assert_eq!(at, [near, blocked, wheel]);
        assert_eq!(found[0].kind, RotorKind::Blades { blocked: false });
        assert_eq!(found[1].kind, RotorKind::Blades { blocked: true });
        assert_eq!(found[2].kind, RotorKind::Paddles { water: 0 });
        assert_eq!(found[0].facing, north.offset());
        // the nearest only
        let nearest = nearest_rotors(&world, eye, 40.0, 1, &[]);
        assert_eq!(nearest, found[..1]);
    }

    /// A scan keeps what a rotor it finds again read (a block changed near it reads it again
    /// in between), unless its block is not that rotor any more or some of the chunks around it
    /// were not there to read.
    #[test]
    fn a_rotor_found_again_keeps_what_it_read_and_a_new_one_reads_it() {
        let high = SEA_LEVEL + WIND_FULL_HEIGHT;
        let mut world = ChunkMap::with_loaded_region(
            IVec3::new(-64, high - 16, -16),
            IVec3::new(63, high + 15, 15),
        );
        let eye = Vec3::new(0.5, high as f32 + 0.5, 0.5);
        let north = BlockDirection::Front;
        let kept = IVec3::new(10, high, 0);
        let turned = IVec3::new(-10, high, 0);
        let new = IVec3::new(20, high, 0);
        // at the edge of the loaded chunks: the blocks around it in the next chunk are not there
        let edge = IVec3::new(0, high, 14);
        for at in [kept, turned, new, edge] {
            world.set_block(at, BlockData::new(BlockId::WindTurbine, north));
        }
        // what each was known to read: all wrong, all free in the world
        let stale = |at: IVec3, facing: IVec3| Rotor {
            at,
            facing,
            kind: RotorKind::Blades { blocked: true },
            stopped: false,
        };
        let known = [
            stale(kept, north.offset()),
            stale(turned, IVec3::X),
            stale(edge, north.offset()),
        ];
        let found = nearest_rotors(&world, eye, 40.0, MAX_ROTORS, &known);
        let kind = |at: IVec3| found.iter().find(|rotor| rotor.at == at).unwrap().kind;
        assert_eq!(kind(kept), RotorKind::Blades { blocked: true });
        assert_eq!(kind(turned), RotorKind::Blades { blocked: false });
        assert_eq!(kind(new), RotorKind::Blades { blocked: false });
        assert_eq!(kind(edge), RotorKind::Blades { blocked: false });
    }

    /// A turbine whose disk is blocked (by the ground, a wall, another rotor) stands still: its
    /// blades, drawn, would cut through the blocks in their way. It shows its hub alone; a free
    /// one its blades, or their blur in a storm.
    #[test]
    fn a_blocked_turbine_shows_its_hub_and_no_blades_and_a_free_one_its_blades() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_systems(Startup, setup_looks)
            .add_systems(Update, (sync_rotors, turn_rotors).chain());
        let rotor = |x: i32, blocked: bool| Rotor {
            at: IVec3::new(x, SEA_LEVEL, 0),
            facing: IVec3::NEG_Z,
            kind: RotorKind::Blades { blocked },
            stopped: false,
        };
        let (free, blocked) = (rotor(0, false), rotor(10, true));
        app.insert_resource(NearRotors(vec![free, blocked]));
        app.update();
        app.update();

        let shown = |app: &mut App, at: IVec3| -> Vec<bool> {
            let world = app.world_mut();
            let turning = world
                .query::<&RotorTurning>()
                .iter(world)
                .find(|turning| turning.rotor.at == at)
                .expect("a rotor drawn");
            let (blades, blur) = turning.blades.expect("a turbine has blades");
            [blades, blur]
                .map(|part| world.get::<Visibility>(part) != Some(&Visibility::Hidden))
                .to_vec()
        };
        assert_eq!(shown(&mut app, free.at), [true, false], "its blades");
        assert_eq!(shown(&mut app, blocked.at), [false, false], "its hub alone");

        // a block taken away from its disk: it shows its blades again, at once
        let freed = Rotor {
            at: blocked.at,
            ..free
        };
        app.insert_resource(NearRotors(vec![free, freed]));
        app.update();
        assert_eq!(shown(&mut app, freed.at), [true, false]);
    }
}
