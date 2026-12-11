//! The busy electrical devices near the camera (`docs/rfcs/electricity.md`, Client): a generator
//! that burns, an induction furnace that smelts, a drill at work and its head, a rod still hot
//! from a strike. They are found as the rotors are (`rotors::nearest_rotors`): every
//! `SCAN_SECONDS`, or at once when a block of a busy kind changes, looking only in the chunks
//! whose palette may hold one. The machines among them hum (`sound`).

use bevy::prelude::*;
use shared::world::power::{state, PowerKind};
use shared::world::{global_block_to_chunk_pos, BlockData, BlockId, ChunkMap};
use shared::CHUNK_SIZE;

use crate::camera::CameraController;
use crate::world::{BlockChanged, ClientWorldMap};

/// How far from the camera the busy devices are looked for, in blocks, and how many at most, the
/// nearest.
pub const BUSY_DISTANCE: f32 = 32.0;
pub const MAX_BUSY: usize = 32;
/// How often they are looked for again, in seconds.
const SCAN_SECONDS: f32 = 0.5;
/// How far down from a drill its pipe is followed to its head, in blocks.
const MOST_PIPE: i32 = 512;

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
            _ => None,
        }
    }

    /// Whether it hums: a machine at work, not a rod.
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
        Some(PowerKind::Generator | PowerKind::Induction | PowerKind::Drill | PowerKind::Rod)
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
    let touched = changed
        .read()
        .any(|change| busy_kind(change.before) || busy_kind(change.after));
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
