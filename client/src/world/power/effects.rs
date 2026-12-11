//! What the busy electrical devices near the camera throw into the air
//! (`docs/rfcs/electricity.md`, Client): smoke over a generator that burns, dust and sparks at
//! the head of a drill at work, sparks off a rod still hot from a strike, a pale breath out of the
//! vent of an air regenerator at work. The devices are found as the rotors are
//! (`rotors::nearest_rotors`): every `SCAN_SECONDS`, or at once when a block of a busy kind
//! changes, looking only in the chunks whose palette may hold one. The hums of `sound` come from
//! the same list.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rand::Rng;
use shared::world::power::{state, PowerKind};
use shared::world::rooms::generator_cell;
use shared::world::{global_block_to_chunk_pos, BlockData, BlockId, ChunkMap};
use shared::CHUNK_SIZE;

use crate::camera::CameraController;
use crate::portal::particles::spawn_particle;
use crate::ui::hud::minimap::colors::MinimapColors;
use crate::world::{BlockChanged, ClientWorldMap};

/// How far from the camera the busy devices are looked for, in blocks, and how many at most, the
/// nearest.
pub const BUSY_DISTANCE: f32 = 32.0;
pub const MAX_BUSY: usize = 32;
/// How often they are looked for again, in seconds.
const SCAN_SECONDS: f32 = 0.5;
/// How far down from a drill its pipe is followed to its head, in blocks.
const MOST_PIPE: i32 = 512;

/// Puffs of smoke a second over a generator that burns, specks of dust and sparks a second at a
/// drill's head, sparks a second off a hot rod, wisps of air a second out of a regenerator.
const SMOKE_RATE: f32 = 4.0;
const DUST_RATE: f32 = 14.0;
const DRILL_SPARK_RATE: f32 = 6.0;
const ROD_SPARK_RATE: f32 = 12.0;
const BREATH_RATE: f32 = 5.0;

const SMOKE: [u8; 3] = [78, 76, 74];
/// The sparks of a drill grinding rock, and the cyan sparks of a rod's charge.
const GRIND: [u8; 3] = [255, 190, 90];
const CHARGE: [u8; 3] = [150, 235, 255];
/// The air a regenerator breathes into its room.
const BREATH: [u8; 3] = [215, 240, 245];

/// What a busy device near the camera is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    /// A generator that burns.
    Burning,
    /// An induction furnace that smelts.
    Smelting,
    /// A drill at work, its head (the cell under its lowest pipe) there.
    Digging { head: IVec3 },
    /// A rod still hot from a strike.
    Hot,
    /// An air regenerator at work (`docs/rfcs/electricity-aboard.md`, A12).
    Breathing,
}

impl Busy {
    /// What `block` is doing, if it is a device of a busy kind at work: its head found for a
    /// drill by following its pipe down in `world` from `at`.
    pub fn of(world: &ChunkMap, at: IVec3, block: &BlockData) -> Option<Self> {
        match block.id {
            BlockId::LitCombustionGenerator => Some(Self::Burning),
            BlockId::LitInductionFurnace => Some(Self::Smelting),
            BlockId::HotLightningRod => Some(Self::Hot),
            BlockId::Drill if block.level & state::WORKING != 0 => Some(Self::Digging {
                head: drill_head(world, at),
            }),
            BlockId::AirRegenerator if block.level & state::WORKING != 0 => Some(Self::Breathing),
            _ => None,
        }
    }

    /// Whether it hums: a machine at work, not a rod (a regenerator with a loop of its own,
    /// `sound::hum_sound`).
    pub fn hums(self) -> bool {
        !matches!(self, Self::Hot)
    }
}

/// The cell a drill at `at` digs in: the first under it that is not its pipe.
fn drill_head(world: &ChunkMap, at: IVec3) -> IVec3 {
    let mut head = at - IVec3::Y;
    while at.y - head.y < MOST_PIPE
        && world
            .get_block(head)
            .is_some_and(|block| block.id == BlockId::DrillPipe)
    {
        head -= IVec3::Y;
    }
    head
}

/// Whether a block of `id` may be busy: a change of it may make a device busy or idle.
fn may_be_busy(id: BlockId) -> bool {
    matches!(
        id.power(),
        Some(
            PowerKind::Generator
                | PowerKind::Induction
                | PowerKind::Drill
                | PowerKind::Rod
                | PowerKind::Regenerator
        )
    )
}

/// The busy devices of `world` within `radius` blocks of `eye`, the nearest first, `most` at
/// most. Looks only in the chunks about `eye` whose palette may hold one.
pub fn busy_devices(world: &ChunkMap, eye: Vec3, radius: f32, most: usize) -> Vec<(IVec3, Busy)> {
    let reach = (radius / CHUNK_SIZE as f32).ceil() as i32;
    let centre = global_block_to_chunk_pos(&eye.floor().as_ivec3());
    let mut found: Vec<(f32, IVec3, BlockData)> = Vec::new();
    for x in -reach..=reach {
        for y in -reach..=reach {
            for z in -reach..=reach {
                let chunk_pos = centre + IVec3::new(x, y, z);
                let Some(chunk) = world.chunk(chunk_pos).filter(|chunk| {
                    chunk.may_hold(|block| block.is_some_and(|b| may_be_busy(b.id)))
                }) else {
                    continue;
                };
                let base = chunk_pos * CHUNK_SIZE;
                for (local, block) in chunk.iter().filter(|(_, b)| may_be_busy(b.id)) {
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
    found
        .into_iter()
        .filter_map(|(_, at, block)| Some((at, Busy::of(world, at, &block)?)))
        .take(most)
        .collect()
}

/// The busy devices near the camera, the nearest first: `MAX_BUSY` at most, within
/// `BUSY_DISTANCE`.
#[derive(Resource, Default, Debug)]
pub struct NearBusy(pub Vec<(IVec3, Busy)>);

/// Looks for the busy devices near the camera again every `SCAN_SECONDS`, or at once when a block
/// of a busy kind changed.
pub fn find_busy(
    time: Res<Time>,
    mut since: Local<f32>,
    mut changed: MessageReader<BlockChanged>,
    world: Res<ClientWorldMap>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut near: ResMut<NearBusy>,
) {
    *since += time.delta_secs();
    let busy_kind = |block: Option<BlockData>| block.is_some_and(|block| may_be_busy(block.id));
    // all of them read, so that none is left to touch the next frame
    let touched = changed.read().fold(false, |touched, change| {
        touched || busy_kind(change.before) || busy_kind(change.after)
    });
    if !touched && *since < SCAN_SECONDS {
        return;
    }
    let Ok(camera) = camera.single() else {
        return;
    };
    *since = 0.0;
    shared::perf_scope!("client.power.busy.find");
    let found = busy_devices(&world.blocks, camera.translation(), BUSY_DISTANCE, MAX_BUSY);
    if near.0 != found {
        near.0 = found;
    }
}

/// The mesh and the materials of the particles, made once.
#[derive(Default)]
pub struct Looks {
    cube: Option<Handle<Mesh>>,
    colours: HashMap<([u8; 3], bool), Handle<StandardMaterial>>,
}

impl Looks {
    fn cube(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.cube
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone()
    }

    /// A plain material of `colour`, or one that glows of its own light.
    fn material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        colour: [u8; 3],
        glows: bool,
    ) -> Handle<StandardMaterial> {
        self.colours
            .entry((colour, glows))
            .or_insert_with(|| {
                let base_color = Color::srgb_u8(colour[0], colour[1], colour[2]);
                materials.add(StandardMaterial {
                    base_color,
                    emissive: if glows {
                        base_color.to_linear() * 4.0
                    } else {
                        LinearRgba::BLACK
                    },
                    perceptual_roughness: 1.0,
                    unlit: glows,
                    ..default()
                })
            })
            .clone()
    }
}

/// How many particles to throw this frame at `rate` a second: the whole ones, and one more by
/// chance for what is left.
fn count(rate: f32, secs: f32, rng: &mut impl Rng) -> usize {
    let expected = (rate * secs).max(0.0);
    let whole = expected.floor();
    whole as usize + usize::from(rng.gen_range(0.0..1.0) < expected - whole)
}

/// A direction about at random, its parts in -1..1, `up` the least it goes up.
fn scatter(rng: &mut impl Rng, up: f32) -> Vec3 {
    Vec3::new(
        rng.gen_range(-1.0..1.0),
        rng.gen_range(up..1.0),
        rng.gen_range(-1.0..1.0),
    )
}

/// Throws the smoke, the dust and the sparks of the busy devices near the camera.
pub fn throw_particles(
    mut commands: Commands,
    time: Res<Time>,
    near: Res<NearBusy>,
    world: Res<ClientWorldMap>,
    colours: Option<Res<MinimapColors>>,
    mut looks: Local<Looks>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let secs = time.delta_secs();
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    for &(at, busy) in &near.0 {
        let centre = at.as_vec3() + Vec3::splat(0.5);
        match busy {
            // out of its top, rising and drifting
            Busy::Burning => {
                let smoke = looks.material(&mut materials, SMOKE, false);
                for _ in 0..count(SMOKE_RATE, secs, &mut rng) {
                    let drift = scatter(&mut rng, 0.0).with_y(0.0) * 0.3;
                    commands.queue(spawn_particle(
                        cube.clone(),
                        smoke.clone(),
                        centre + Vec3::Y * 0.6 + drift * 0.5,
                        rng.gen_range(1.4..2.2),
                        rng.gen_range(0.14..0.26),
                        Vec3::Y * rng.gen_range(1.0..1.6) + drift,
                    ));
                }
            }
            // dust of what it digs, and sparks, thrown up from the top of the cell it digs
            Busy::Digging { head } => {
                let top = head.as_vec3() + Vec3::new(0.5, 1.0, 0.5);
                let ground = world.blocks.get_block(head).map(|block| block.id);
                let dust_colour = match (ground, colours.as_deref()) {
                    (Some(id), Some(colours)) => colours.get(id),
                    _ => [130, 120, 110],
                };
                let dust = looks.material(&mut materials, dust_colour, false);
                for _ in 0..count(DUST_RATE, secs, &mut rng) {
                    let spread = scatter(&mut rng, 0.2);
                    commands.queue(spawn_particle(
                        cube.clone(),
                        dust.clone(),
                        top + spread.with_y(0.0) * 1.2,
                        rng.gen_range(0.5..1.0),
                        rng.gen_range(0.06..0.12),
                        spread * 1.2,
                    ));
                }
                let sparks = looks.material(&mut materials, GRIND, true);
                for _ in 0..count(DRILL_SPARK_RATE, secs, &mut rng) {
                    let spread = scatter(&mut rng, 0.3);
                    commands.queue(spawn_particle(
                        cube.clone(),
                        sparks.clone(),
                        top + spread.with_y(0.0) * 0.4,
                        rng.gen_range(0.2..0.4),
                        rng.gen_range(0.04..0.07),
                        spread * 4.0,
                    ));
                }
            }
            // off its tip, every way
            Busy::Hot => {
                let sparks = looks.material(&mut materials, CHARGE, true);
                for _ in 0..count(ROD_SPARK_RATE, secs, &mut rng) {
                    let spread = scatter(&mut rng, -0.5);
                    commands.queue(spawn_particle(
                        cube.clone(),
                        sparks.clone(),
                        centre + Vec3::Y * 0.45,
                        rng.gen_range(0.25..0.5),
                        rng.gen_range(0.04..0.08),
                        spread * 3.0,
                    ));
                }
            }
            // out of its vent into the room, slowing as it spreads
            Busy::Breathing => {
                let Some(vent) = generator_cell(&world.blocks, at) else {
                    continue;
                };
                let out = (vent - at).as_vec3();
                let air = looks.material(&mut materials, BREATH, false);
                for _ in 0..count(BREATH_RATE, secs, &mut rng) {
                    let spread = scatter(&mut rng, -1.0) * (Vec3::ONE - out.abs());
                    commands.queue(spawn_particle(
                        cube.clone(),
                        air.clone(),
                        centre + out * 0.55 + spread * 0.3,
                        rng.gen_range(0.6..1.1),
                        rng.gen_range(0.04..0.09),
                        out * rng.gen_range(0.7..1.3) + spread * 0.2,
                    ));
                }
            }
            Busy::Smelting => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::BlockDirection;

    fn world() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-32, -32, -32), IVec3::new(31, 31, 31))
    }

    fn put(world: &mut ChunkMap, at: IVec3, id: BlockId, level: u8) {
        let block = BlockData {
            level,
            ..BlockData::new(id, BlockDirection::Front)
        };
        world.set_block(at, block);
    }

    #[test]
    fn only_the_devices_at_work_are_busy_the_nearest_first() {
        let mut world = world();
        let lit = IVec3::new(2, 0, 0);
        let smelting = IVec3::new(-4, 0, 0);
        let hot = IVec3::new(0, 6, 0);
        let digging = IVec3::new(0, 0, 9);
        put(&mut world, lit, BlockId::LitCombustionGenerator, 0);
        put(&mut world, smelting, BlockId::LitInductionFurnace, 0);
        put(&mut world, hot, BlockId::HotLightningRod, 0);
        put(&mut world, digging, BlockId::Drill, state::WORKING);
        // idle ones, near
        put(
            &mut world,
            IVec3::new(1, 0, 0),
            BlockId::CombustionGenerator,
            0,
        );
        put(
            &mut world,
            IVec3::new(0, 1, 0),
            BlockId::InductionFurnace,
            0,
        );
        put(&mut world, IVec3::new(0, 0, 1), BlockId::LightningRod, 0);
        put(&mut world, IVec3::new(-1, 0, 0), BlockId::Drill, 0);
        // beyond the radius
        put(
            &mut world,
            IVec3::new(25, 0, 0),
            BlockId::LitCombustionGenerator,
            0,
        );

        let eye = Vec3::splat(0.5);
        let found = busy_devices(&world, eye, 20.0, MAX_BUSY);
        let at: Vec<IVec3> = found.iter().map(|(at, _)| *at).collect();
        assert_eq!(at, [lit, smelting, hot, digging]);
        assert_eq!(found[0].1, Busy::Burning);
        assert_eq!(found[1].1, Busy::Smelting);
        assert_eq!(found[2].1, Busy::Hot);
        assert!(matches!(found[3].1, Busy::Digging { .. }));
        // the machines hum, the rod does not
        assert!(found[..2]
            .iter()
            .chain(&found[3..])
            .all(|(_, busy)| busy.hums()));
        assert!(!Busy::Hot.hums());
        // the nearest only
        assert_eq!(busy_devices(&world, eye, 20.0, 1), found[..1]);
    }

    #[test]
    fn a_drill_digs_under_its_lowest_pipe() {
        let mut world = world();
        let drill = IVec3::new(0, 10, 0);
        put(&mut world, drill, BlockId::Drill, state::WORKING);
        let busy = |world: &ChunkMap| Busy::of(world, drill, world.get_block(drill).unwrap());
        assert_eq!(
            busy(&world),
            Some(Busy::Digging {
                head: drill - IVec3::Y
            })
        );
        for depth in 1..=5 {
            put(&mut world, drill - IVec3::Y * depth, BlockId::DrillPipe, 0);
        }
        assert_eq!(
            busy(&world),
            Some(Busy::Digging {
                head: drill - IVec3::Y * 6
            })
        );
    }
}
