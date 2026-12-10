//! The tornado on the server: each world tick it samples columns of its damage disk, tests the
//! top block of each against its wind, and tears off what the wind beats: leaves and plants
//! first, then wood and soil, stone only under the strongest. Grass is scoured to dirt; the
//! natural ground loses a layer or two at most, so that the scar follows the path and does not
//! become a trench. What is torn off flies (`debris`) or vanishes.

use bevy::math::{IVec2, IVec3, Vec3};
use bevy::platform::collections::HashMap;
use rand::Rng;
use shared::world::disasters::debris::{DebrisLaunch, DebrisMode};
use shared::world::disasters::{tearing_speed, tornado, DisasterSpec};
use shared::world::{BlockId, BlockTransparency, ChunkMap};

use super::edits::{Edit, EditStream};

/// The columns of the damage disk sampled each world tick.
const SAMPLES: usize = 420;
/// The most blocks launched as flying blocks in a world tick.
const LAUNCHES_PER_TICK: usize = 14;

/// What a tornado remembers: the layers of natural ground it took from each column.
#[derive(Debug, Default)]
pub struct TornadoState {
    scoured: HashMap<IVec2, u8>,
}

/// The blocks of the natural ground: a tornado scours them only a layer or two deep.
pub fn natural_ground(id: BlockId) -> bool {
    matches!(
        id.name().unwrap_or_default(),
        "dirt"
            | "grass"
            | "grass_block"
            | "sand"
            | "red_sand"
            | "gravel"
            | "stone"
            | "deepslate"
            | "clay"
            | "sandstone"
            | "snow_block"
            | "podzol"
            | "coarse_dirt"
            | "mud"
            | "cobblestone"
            | "andesite"
            | "diorite"
            | "granite"
            | "tuff"
            | "calcite"
            | "basalt"
            | "volcanic_ash"
            | "cinder"
    )
}

/// The highest block of the column (x, z) between `low` and `high`, and its height, skipping
/// nothing but air: `None` if the column is empty there or not loaded.
pub fn top_block(world: &ChunkMap, x: i32, z: i32, low: i32, high: i32) -> Option<(i32, BlockId)> {
    (low..=high).rev().find_map(|y| {
        world
            .get_block(IVec3::new(x, y, z))
            .map(|block| (y, block.id))
    })
}

/// The ground of the column (x, z) near `around`: the highest solid block within 48 blocks
/// above and below it.
pub fn ground_height(world: &ChunkMap, x: i32, z: i32, around: i32) -> Option<i32> {
    ((around - 48)..=(around + 48)).rev().find(|&y| {
        world
            .get_block(IVec3::new(x, y, z))
            .is_some_and(|block| block.id.get_visibility() == BlockTransparency::Solid)
    })
}

/// The layers of natural ground a tornado of `power` takes from a column.
fn deepest_scour(power: u8) -> u8 {
    match power {
        0..=3 => 0,
        4 => 1,
        _ => 2,
    }
}

/// One world tick of a tornado at `seconds`: the edits of its damage, and the blocks it throws
/// (at most `room` of them).
pub fn step(
    spec: &DisasterSpec,
    path: &tornado::TornadoPath,
    state: &mut TornadoState,
    world: &ChunkMap,
    seconds: f32,
    tick: u64,
    room: usize,
    edits: &mut EditStream,
    launches: &mut Vec<DebrisLaunch>,
    next_id: &mut u32,
    rng: &mut impl Rng,
) {
    if !tornado::touching(spec, seconds) {
        return;
    }
    let (_, width) = tornado::strength(spec, seconds);
    let radius = tornado::damage_radius(spec) * width;
    let centre = path.centre(seconds);
    let ground = spec.origin.y;
    let room = room.min(LAUNCHES_PER_TICK);
    for _ in 0..SAMPLES {
        // uniform over the disk
        let angle = rng.gen_range(0.0..std::f32::consts::TAU);
        let distance = radius * rng.gen_range(0.0f32..1.0).sqrt();
        let x = (centre.x + angle.cos() * distance).floor() as i32;
        let z = (centre.y + angle.sin() * distance).floor() as i32;
        let Some((y, id)) = top_block(world, x, z, ground - 24, ground + 56) else {
            continue;
        };
        // the wind tears nothing off water or lava
        if id.get_visibility() == BlockTransparency::Liquid {
            continue;
        }
        let pos = IVec3::new(x, y, z);
        let at = pos.as_vec3() + Vec3::new(0.5, 1.0, 0.5);
        let wind = tornado::wind(spec, path, at, seconds);
        let speed = Vec3::new(wind.x, wind.y * 0.5, wind.z).length();
        if id == BlockId::Grass && speed > tearing_speed(0.3) && rng.gen_bool(0.5) {
            edits.push(pos, Edit::put(BlockId::Dirt).only_if(Some(BlockId::Grass)));
            continue;
        }
        let Some(resistance) = id.blast_resistance() else {
            continue;
        };
        let threshold = tearing_speed(resistance);
        if speed <= threshold {
            continue;
        }
        let chance = ((speed - threshold) / threshold * 2.0).min(1.0) * 0.55;
        if !rng.gen_bool(f64::from(chance)) {
            continue;
        }
        if natural_ground(id) {
            let column = IVec2::new(x, z);
            let taken = state.scoured.entry(column).or_default();
            if *taken >= deepest_scour(spec.power) {
                continue;
            }
            *taken += 1;
        }
        edits.push(pos, Edit::break_block(false).only_if(Some(id)));
        if launches.len() < room && rng.gen_bool(0.35) {
            *next_id += 1;
            let spin = Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
            )
            .normalize_or(Vec3::X)
                * rng.gen_range(2.0..9.0);
            launches.push(DebrisLaunch {
                id: *next_id,
                disaster: spec.id,
                block: id,
                from: pos.as_vec3() + Vec3::splat(0.5),
                velocity: wind * 0.5 + Vec3::Y * rng.gen_range(4.0..10.0),
                spin,
                tick,
                mode: DebrisMode::Carried,
            });
        }
    }
}

/// A lightning strike of the storm around a tornado, due now and then while it lives: the
/// column it falls on, 20 to 110 blocks from the funnel.
pub fn strike(
    spec: &DisasterSpec,
    path: &tornado::TornadoPath,
    world: &ChunkMap,
    seconds: f32,
    rng: &mut impl Rng,
) -> Option<IVec3> {
    let (strength, _) = tornado::strength(spec, seconds);
    // about one every 4 s at the peak, rarer as the storm forms and dies
    if strength <= 0.05 || !rng.gen_bool(f64::from(0.012 * (0.3 + strength))) {
        return None;
    }
    let centre = path.centre(seconds);
    let angle = rng.gen_range(0.0..std::f32::consts::TAU);
    let distance = rng.gen_range(20.0..110.0);
    let x = (centre.x + angle.cos() * distance).floor() as i32;
    let z = (centre.y + angle.sin() * distance).floor() as i32;
    let y = top_block(world, x, z, spec.origin.y - 40, spec.origin.y + 80)
        .map_or(spec.origin.y, |(y, _)| y);
    Some(IVec3::new(x, y, z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::disasters::{DisasterId, DisasterKind, Phase};

    fn spec(power: u8) -> DisasterSpec {
        DisasterSpec {
            id: DisasterId(1),
            kind: DisasterKind::Tornado,
            seed: 9,
            origin: IVec3::new(0, 10, 0),
            heading: bevy::math::Vec2::X,
            power,
            start_tick: 0,
        }
    }

    /// Where each block of the world, at the top of its own column, is torn off by a tornado
    /// at its peak passing over them for a while.
    fn torn_after_a_while(power: u8, blocks: &[BlockId]) -> Vec<usize> {
        let spec = spec(power);
        let path = tornado::TornadoPath::of(&spec);
        let seconds = spec.phase_start(Phase::Peak) + 5.0;
        let centre = path.centre(seconds);
        let (cx, cz) = (centre.x.floor() as i32, centre.y.floor() as i32);
        let mut world = ChunkMap::with_loaded_region(
            IVec3::new(cx - 40, 0, cz - 40),
            IVec3::new(cx + 40, 40, cz + 40),
        );
        // stripes of each block over the whole disk, one block thick on stone
        world.fill_box(
            IVec3::new(cx - 40, 9, cz - 40),
            IVec3::new(cx + 40, 9, cz + 40),
            BlockId::Bedrock,
        );
        for x in cx - 40..=cx + 40 {
            let block = blocks[(x - cx + 40) as usize % blocks.len()];
            world.fill_box(
                IVec3::new(x, 10, cz - 40),
                IVec3::new(x, 10, cz + 40),
                block,
            );
        }
        let mut state = TornadoState::default();
        let mut edits = EditStream::default();
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(3);
        let mut launches = Vec::new();
        let mut next = 0;
        for tick in 0..40 {
            step(
                &spec,
                &path,
                &mut state,
                &world,
                seconds,
                tick,
                0,
                &mut edits,
                &mut launches,
                &mut next,
                &mut rng,
            );
        }
        let torn = edits.torn();
        blocks
            .iter()
            .map(|block| {
                torn.iter()
                    .filter(|pos| world.get_block(**pos).map(|b| b.id) == Some(*block))
                    .count()
            })
            .collect()
    }

    #[test]
    fn leaves_go_before_stone_under_the_same_wind() {
        let leaves = BlockId::OakLeaves;
        let torn = torn_after_a_while(3, &[leaves, BlockId::Stone]);
        assert!(torn[0] > 0, "the leaves stayed");
        assert!(torn[0] > torn[1], "{torn:?}");
    }
}
