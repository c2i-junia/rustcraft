//! Explosions: which cells a blast breaks, and how hard it hits a body, as Minecraft's. The
//! server blows things up (`server::world::explosion`): the TNT once primed, and the mods
//! (`world.explode`). A blast throws rays from its centre in every direction, each weakened by
//! the blocks it crosses (their `BlockId::blast_resistance`) and by the distance; a cell a ray
//! reaches with strength left breaks. A body is hurt and thrown by how near it is and how much
//! of it the blast sees through the blocks between them (`exposure`).

use bevy::math::{IVec3, Vec3};
use bevy_platform::collections::HashSet;
use rand::Rng;

use super::{BlockData, BlockHitbox, BlockId, Chunk, ChunkMap};

/// The power of a TNT's blast: the cells it breaks lie within about this many blocks of it, and
/// it reaches the bodies within twice as far.
pub const TNT_POWER: f32 = 4.0;
/// The ticks between the lighting of a TNT and its blast: 4 seconds.
pub const TNT_FUSE_TICKS: u32 = 80;
/// The fuse of a TNT another blast lit, shorter and random, as Minecraft's: half a second to a
/// second and a half.
pub const CHAIN_FUSE_TICKS: std::ops::Range<u32> = 10..30;
/// A blast resistance from which a block is never broken, whatever the power: obsidian's
/// hardness (50) is past it, and a ray loses more on one such cell than a power of 4 has.
pub const BLAST_PROOF: f32 = 50.0;
/// How far a ray moves at each step, and what it loses at each step, as Minecraft's.
const RAY_STEP: f32 = 0.3;
const RAY_DECAY: f32 = 0.225;
/// The rays a blast throws: toward each cell of the surface of a cube of this many cells a side.
const RAYS_PER_SIDE: i32 = 16;
/// How fast a blast throws a body it hits fully, at its centre, in blocks per second.
pub const BLAST_THROW: f32 = 20.0;
/// The level of a TNT block lit by a player or by the signal, before the server primes it
/// (`server::world::explosion`): it reaches the clients as any other block, which still draw it.
pub const LIT_TNT: u8 = 1;

/// The cell a ray of `blast_cells` is in: its block and that block's blast resistance (`None`
/// for air), and whether `may_break` allows it, once asked.
#[derive(Clone, Copy)]
struct Here<'a> {
    cell: IVec3,
    held: Option<(&'a BlockData, f32)>,
    breaks: Option<bool>,
}

/// The cells a blast of `power` at `centre` breaks, each once, nearest rays first: those its
/// rays reach with strength left, holding a block that `may_break` allows. A cell `may_break`
/// refuses still weakens the rays through it. A ray stops at a block with no blast resistance
/// (bedrock, a liquid) or that `stops`, and at a chunk not loaded.
pub fn blast_cells(
    world: &ChunkMap,
    centre: Vec3,
    power: f32,
    rng: &mut impl Rng,
    may_break: impl Fn(IVec3, &BlockData) -> bool,
    stops: impl Fn(&BlockData) -> bool,
) -> Vec<IVec3> {
    let mut cells = Vec::new();
    let mut seen: HashSet<IVec3> = HashSet::default();
    if power.is_nan() || power <= 0.0 || !centre.is_finite() {
        return cells;
    }
    let last = RAYS_PER_SIDE - 1;
    for x in 0..RAYS_PER_SIDE {
        for y in 0..RAYS_PER_SIDE {
            for z in 0..RAYS_PER_SIDE {
                let on_surface = [x, y, z].iter().any(|&v| v == 0 || v == last);
                if !on_surface {
                    continue;
                }
                let toward = IVec3::new(x, y, z).as_vec3() / last as f32 * 2.0 - Vec3::ONE;
                let direction = toward.normalize();
                let mut strength = power * rng.gen_range(0.7..1.3);
                let mut at = centre;
                // A ray takes about 3 steps a cell and crosses few chunks: it looks its chunk
                // up as it enters it, and the block of its cell as it enters that cell.
                let mut chunk: Option<(IVec3, &Chunk)> = None;
                let mut here: Option<Here> = None;
                while strength > 0.0 {
                    let cell = at.floor().as_ivec3();
                    let mut current = match here {
                        Some(here) if here.cell == cell => here,
                        _ => {
                            let chunk_pos = super::global_block_to_chunk_pos(&cell);
                            let loaded = match chunk {
                                Some((pos, loaded)) if pos == chunk_pos => loaded,
                                _ => match world.chunk(chunk_pos) {
                                    Some(loaded) => {
                                        chunk = Some((chunk_pos, loaded));
                                        loaded
                                    }
                                    None => break,
                                },
                            };
                            let held = match loaded.get(super::to_local_pos(&cell)) {
                                Some(block) => {
                                    match block.id.blast_resistance().filter(|_| !stops(block)) {
                                        Some(resistance) => Some((block, resistance)),
                                        None => break,
                                    }
                                }
                                None => None,
                            };
                            Here {
                                cell,
                                held,
                                breaks: None,
                            }
                        }
                    };
                    if let Some((block, resistance)) = current.held {
                        strength -= (resistance + RAY_STEP) * RAY_STEP;
                        if strength > 0.0
                            && *current.breaks.get_or_insert_with(|| may_break(cell, block))
                            && seen.insert(cell)
                        {
                            cells.push(cell);
                        }
                    }
                    here = Some(current);
                    at += direction * RAY_STEP;
                    strength -= RAY_DECAY;
                }
            }
        }
    }
    cells
}

/// Whether a block in `cell` stops what a blast throws toward a body: one with a hitbox.
fn blocks_sight(world: &ChunkMap, cell: IVec3) -> bool {
    world
        .get_block(cell)
        .is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None))
}

/// Whether the segment from `from` to `to` crosses no cell that blocks the sight, but those of
/// its ends' own cells: a voxel walk.
fn in_sight(world: &ChunkMap, from: Vec3, to: Vec3) -> bool {
    let target = to.floor().as_ivec3();
    let mut cell = from.floor().as_ivec3();
    let delta = to - from;
    let step = delta.signum().as_ivec3();
    let next_edge = |v: f32, s: i32, c: i32| {
        if s > 0 {
            (c + 1) as f32 - v
        } else {
            v - c as f32
        }
    };
    let t_delta = Vec3::new(
        if delta.x != 0.0 {
            1.0 / delta.x.abs()
        } else {
            f32::INFINITY
        },
        if delta.y != 0.0 {
            1.0 / delta.y.abs()
        } else {
            f32::INFINITY
        },
        if delta.z != 0.0 {
            1.0 / delta.z.abs()
        } else {
            f32::INFINITY
        },
    );
    let mut t_max = Vec3::new(
        next_edge(from.x, step.x, cell.x) * t_delta.x,
        next_edge(from.y, step.y, cell.y) * t_delta.y,
        next_edge(from.z, step.z, cell.z) * t_delta.z,
    );
    // a walk of at most the cells of the segment's box
    let most = (target - cell).abs().element_sum() + 1;
    for _ in 0..most {
        if cell == target {
            return true;
        }
        if t_max.x <= t_max.y && t_max.x <= t_max.z {
            cell.x += step.x;
            t_max.x += t_delta.x;
        } else if t_max.y <= t_max.z {
            cell.y += step.y;
            t_max.y += t_delta.y;
        } else {
            cell.z += step.z;
            t_max.z += t_delta.z;
        }
        if cell != target && blocks_sight(world, cell) {
            return false;
        }
    }
    true
}

/// How much of a body whose box goes from `min` to `max` a blast at `centre` sees, from 0 to 1:
/// the share of the points of a grid over its box from which nothing blocks the way to the
/// centre, as Minecraft's. A body behind a wall is not hurt.
pub fn exposure(world: &ChunkMap, centre: Vec3, min: Vec3, max: Vec3) -> f32 {
    let size = max - min;
    let steps = (size * 2.0 + Vec3::ONE).recip();
    if !steps.is_finite() || !centre.is_finite() {
        return 0.0;
    }
    let count = |step: f32| (1.0 / step).floor() as u32;
    let (nx, ny, nz) = (count(steps.x), count(steps.y), count(steps.z));
    let (mut seen, mut all) = (0u32, 0u32);
    for i in 0..=nx {
        for j in 0..=ny {
            for k in 0..=nz {
                let point = min
                    + size * Vec3::new(i as f32 * steps.x, j as f32 * steps.y, k as f32 * steps.z);
                all += 1;
                seen += u32::from(in_sight(world, point, centre));
            }
        }
    }
    if all == 0 {
        0.0
    } else {
        seen as f32 / all as f32
    }
}

/// How hard a blast of `power` hits a body `distance` blocks from it, of which it sees
/// `exposure`: from 1, fully seen at the centre, down to 0 at twice the power and beyond.
pub fn impact(distance: f32, power: f32, exposure: f32) -> f32 {
    let reach = power * 2.0;
    if reach.is_nan() || reach <= 0.0 || distance.is_nan() || distance >= reach {
        return 0.0;
    }
    (1.0 - distance / reach).clamp(0.0, 1.0) * exposure.clamp(0.0, 1.0)
}

/// The points of health a hit of `impact` by a blast of `power` takes, as Minecraft's: 0 for no
/// hit, 57 for a TNT at point blank, which kills a player in any armour but the best.
pub fn blast_damage(impact: f32, power: f32) -> u32 {
    if impact.is_nan() || impact <= 0.0 {
        return 0;
    }
    ((impact * impact + impact) / 2.0 * 7.0 * power * 2.0 + 1.0) as u32
}

/// The velocity a hit of `impact` by a blast at `centre` gives a body whose centre is at
/// `body`, in blocks per second: away from the centre, a little up.
pub fn blast_push(centre: Vec3, body: Vec3, impact: f32) -> Vec3 {
    let away = (body - centre).normalize_or(Vec3::Y);
    (away + Vec3::Y * 0.2).normalize() * BLAST_THROW * impact
}

/// Whether `block` is a TNT another blast lights.
pub fn is_tnt(block: &BlockData) -> bool {
    block.id == BlockId::Tnt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockDirection;
    use rand::{rngs::StdRng, SeedableRng};

    const CENTRE: Vec3 = Vec3::new(8.5, 8.5, 8.5);

    fn world_of(id: BlockId) -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        world.fill_box(IVec3::splat(-16), IVec3::splat(47), id);
        world
    }

    fn cells(world: &ChunkMap, power: f32, seed: u64) -> Vec<IVec3> {
        blast_cells(
            world,
            CENTRE,
            power,
            &mut StdRng::seed_from_u64(seed),
            |_, _| true,
            |_| false,
        )
    }

    fn farthest(cells: &[IVec3]) -> f32 {
        cells
            .iter()
            .map(|c| (c.as_vec3() + Vec3::splat(0.5)).distance(CENTRE))
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_tnt_blast_breaks_a_rough_sphere_of_dirt_and_less_of_stone() {
        let dirt = cells(&world_of(BlockId::Dirt), TNT_POWER, 1);
        let stone = cells(&world_of(BlockId::Stone), TNT_POWER, 1);
        // dirt: a ball of about the power's radius, never past 1.3 times the power
        assert!(dirt.len() > 100, "{} cells of dirt", dirt.len());
        assert!(
            farthest(&dirt) <= TNT_POWER * 1.3 + 1.0,
            "{}",
            farthest(&dirt)
        );
        assert!(farthest(&dirt) >= TNT_POWER * 0.7, "{}", farthest(&dirt));
        // stone resists: a smaller hole, still a hole
        assert!(!stone.is_empty());
        assert!(stone.len() < dirt.len() / 2, "{} of stone", stone.len());
        assert!(farthest(&stone) < farthest(&dirt));
        // each once
        let mut unique = dirt.clone();
        unique.sort_by_key(|c| (c.x, c.y, c.z));
        unique.dedup();
        assert_eq!(unique.len(), dirt.len());
    }

    #[test]
    fn a_bigger_blast_reaches_farther() {
        let small = cells(&world_of(BlockId::Dirt), 2.0, 3);
        let big = cells(&world_of(BlockId::Dirt), 6.0, 3);
        assert!(big.len() > small.len() * 3);
        assert!(farthest(&big) > farthest(&small));
        assert!(cells(&world_of(BlockId::Dirt), 0.0, 3).is_empty());
    }

    #[test]
    fn obsidian_bedrock_and_water_are_never_broken_and_shield_what_is_behind() {
        for proof in [BlockId::Obsidian, BlockId::Bedrock, BlockId::Water] {
            assert_eq!(proof.blast_resistance(), None, "{proof:?}");
            let mut world = world_of(BlockId::Dirt);
            // a shell of the proof block around the centre's cell, dirt beyond
            world.fill_box(IVec3::splat(7), IVec3::splat(9), proof);
            world.remove_block(IVec3::splat(8));
            let broken = cells(&world, TNT_POWER, 5);
            assert!(broken.is_empty(), "{proof:?}: {broken:?}");
        }
    }

    #[test]
    fn a_stone_wall_takes_the_blast_and_what_is_behind_it_stays() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        // a wall of stone 3 thick on the +x side, a column of dirt behind it
        world.fill_box(IVec3::new(10, 0, 0), IVec3::new(12, 16, 16), BlockId::Stone);
        world.fill_box(IVec3::new(13, 8, 8), IVec3::new(13, 8, 8), BlockId::Dirt);
        // the same dirt with nothing in front of it breaks
        world.fill_box(IVec3::new(5, 8, 8), IVec3::new(5, 8, 8), BlockId::Dirt);
        for seed in 0..20 {
            let broken = cells(&world, TNT_POWER, seed);
            assert!(!broken.contains(&IVec3::new(13, 8, 8)), "seed {seed}");
            assert!(broken.contains(&IVec3::new(5, 8, 8)), "seed {seed}");
            assert!(broken.contains(&IVec3::new(10, 8, 8)), "seed {seed}");
        }
    }

    #[test]
    fn a_refused_cell_is_not_broken_but_still_weakens_the_blast() {
        let world = world_of(BlockId::Dirt);
        let kept = IVec3::new(9, 8, 8);
        let broken = blast_cells(
            &world,
            CENTRE,
            TNT_POWER,
            &mut StdRng::seed_from_u64(1),
            |cell, _| cell != kept,
            |_| false,
        );
        assert!(!broken.contains(&kept));
        assert!(broken.contains(&IVec3::new(7, 8, 8)));
    }

    #[test]
    fn a_block_a_blast_is_told_stops_it_stops_it_as_bedrock_does() {
        let mut world = world_of(BlockId::Dirt);
        world.fill_box(IVec3::splat(7), IVec3::splat(9), BlockId::Glass);
        world.remove_block(IVec3::splat(8));
        let through = cells(&world, TNT_POWER, 5);
        assert!(through
            .iter()
            .any(|c| world.get_block(*c).unwrap().id == BlockId::Dirt));
        let stopped = blast_cells(
            &world,
            CENTRE,
            TNT_POWER,
            &mut StdRng::seed_from_u64(5),
            |_, block| block.id != BlockId::Glass,
            |block| block.id == BlockId::Glass,
        );
        assert!(stopped.is_empty(), "{stopped:?}");
    }

    #[test]
    fn the_damage_falls_with_the_distance_and_ends_at_twice_the_power() {
        let full = blast_damage(impact(0.0, TNT_POWER, 1.0), TNT_POWER);
        assert_eq!(full, 57);
        let mut last = full;
        for distance in 1..8 {
            let damage = blast_damage(impact(distance as f32, TNT_POWER, 1.0), TNT_POWER);
            assert!(damage < last, "{distance}: {damage} after {last}");
            last = damage;
        }
        assert_eq!(blast_damage(impact(8.0, TNT_POWER, 1.0), TNT_POWER), 0);
        assert_eq!(blast_damage(impact(20.0, TNT_POWER, 1.0), TNT_POWER), 0);
        // half seen, half as hard
        assert!(impact(2.0, TNT_POWER, 0.5) < impact(2.0, TNT_POWER, 1.0));
        assert_eq!(blast_damage(impact(2.0, TNT_POWER, 0.0), TNT_POWER), 0);
    }

    #[test]
    fn a_body_behind_a_wall_is_not_seen_and_one_in_the_open_is() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        let body = |x: f32| (Vec3::new(x - 0.3, 8.0, 8.2), Vec3::new(x + 0.3, 9.8, 8.8));
        let (min, max) = body(12.5);
        assert_eq!(exposure(&world, CENTRE, min, max), 1.0);
        world.fill_box(IVec3::new(10, 0, 0), IVec3::new(10, 16, 16), BlockId::Stone);
        assert_eq!(exposure(&world, CENTRE, min, max), 0.0);
        // a wall that hides only its feet
        let mut low = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        low.fill_box(IVec3::new(10, 0, 0), IVec3::new(10, 8, 16), BlockId::Stone);
        let half = exposure(&low, CENTRE + Vec3::Y, min, max);
        assert!(half > 0.0 && half < 1.0, "{half}");
        // a torch hides nothing
        let mut torch = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        torch.set_block(
            IVec3::new(10, 8, 8),
            BlockData::new(BlockId::Torch, BlockDirection::Front),
        );
        assert_eq!(exposure(&torch, CENTRE, min, max), 1.0);
    }

    #[test]
    fn the_push_is_away_from_the_blast_and_grows_with_the_impact() {
        let push = blast_push(Vec3::ZERO, Vec3::X * 2.0, 0.5);
        assert!(push.x > 0.0 && push.y > 0.0);
        assert!(blast_push(Vec3::ZERO, Vec3::X, 1.0).length() > push.length());
        // a body at the very centre goes up
        assert!(blast_push(Vec3::ZERO, Vec3::ZERO, 1.0).y > 0.0);
    }

    #[test]
    fn tnt_is_blown_away_by_anything_and_a_blast_finds_the_tnt_around() {
        assert_eq!(BlockId::Tnt.blast_resistance(), Some(0.0));
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        let tnt = IVec3::new(11, 8, 8);
        world.set_block(tnt, BlockData::new(BlockId::Tnt, BlockDirection::Front));
        let broken = cells(&world, TNT_POWER, 2);
        assert_eq!(broken, vec![tnt]);
        assert!(is_tnt(world.get_block(tnt).unwrap()));
    }

    /// A world of every kind of cell a ray meets: air, soft and hard blocks, blast-proof ones,
    /// liquids, TNT, and chunks not loaded, drawn from `seed`.
    fn mixed_terrain(seed: u64) -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        let mut rng = StdRng::seed_from_u64(seed);
        let kinds = [
            None,
            None,
            None,
            Some(BlockId::Dirt),
            Some(BlockId::Dirt),
            Some(BlockId::Stone),
            Some(BlockId::Glass),
            Some(BlockId::Water),
            Some(BlockId::Obsidian),
            Some(BlockId::Tnt),
        ];
        for x in -16..48 {
            for y in -16..48 {
                for z in -16..48 {
                    if let Some(id) = kinds[rng.gen_range(0..kinds.len())] {
                        world.set_block(
                            IVec3::new(x, y, z),
                            BlockData::new(id, BlockDirection::Front),
                        );
                    }
                }
            }
        }
        world.remove_chunk(IVec3::new(1, 0, 1));
        world.remove_chunk(IVec3::new(0, 1, 0));
        world
    }

    /// `blast_cells` as first written: a map lookup at each step of each ray.
    fn blast_cells_stepwise(
        world: &ChunkMap,
        centre: Vec3,
        power: f32,
        rng: &mut impl Rng,
        may_break: impl Fn(IVec3, &BlockData) -> bool,
        stops: impl Fn(&BlockData) -> bool,
    ) -> Vec<IVec3> {
        let mut cells = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if power.is_nan() || power <= 0.0 || !centre.is_finite() {
            return cells;
        }
        let last = RAYS_PER_SIDE - 1;
        for x in 0..RAYS_PER_SIDE {
            for y in 0..RAYS_PER_SIDE {
                for z in 0..RAYS_PER_SIDE {
                    if ![x, y, z].iter().any(|&v| v == 0 || v == last) {
                        continue;
                    }
                    let toward = IVec3::new(x, y, z).as_vec3() / last as f32 * 2.0 - Vec3::ONE;
                    let direction = toward.normalize();
                    let mut strength = power * rng.gen_range(0.7..1.3);
                    let mut at = centre;
                    while strength > 0.0 {
                        let cell = at.floor().as_ivec3();
                        if !world.is_chunk_loaded(crate::world::global_block_to_chunk_pos(&cell)) {
                            break;
                        }
                        if let Some(block) = world.get_block(cell) {
                            let Some(resistance) =
                                block.id.blast_resistance().filter(|_| !stops(block))
                            else {
                                break;
                            };
                            strength -= (resistance + RAY_STEP) * RAY_STEP;
                            if strength > 0.0 && may_break(cell, block) && seen.insert(cell) {
                                cells.push(cell);
                            }
                        }
                        at += direction * RAY_STEP;
                        strength -= RAY_DECAY;
                    }
                }
            }
        }
        cells
    }

    #[test]
    fn a_blast_breaks_the_same_cells_in_the_same_order_as_a_lookup_at_each_step() {
        // some stone refused, the glass stopping the rays
        let may_break = |cell: IVec3, block: &BlockData| {
            block.id != BlockId::Stone || (cell.x + cell.y + cell.z) % 3 != 0
        };
        let stops = |block: &BlockData| block.id == BlockId::Glass;
        let mut broken = 0;
        for seed in 0..4 {
            let world = mixed_terrain(seed);
            let mut place = StdRng::seed_from_u64(seed + 100);
            for _ in 0..12 {
                // anywhere, chunk borders and the chunks not loaded included
                let centre = Vec3::new(
                    place.gen_range(-12.0..44.0),
                    place.gen_range(-12.0..44.0),
                    place.gen_range(-12.0..44.0),
                );
                for power in [1.0, TNT_POWER, 7.5] {
                    let mut a = StdRng::seed_from_u64(seed);
                    let mut b = StdRng::seed_from_u64(seed);
                    let cells = blast_cells(&world, centre, power, &mut a, may_break, stops);
                    assert_eq!(
                        cells,
                        blast_cells_stepwise(&world, centre, power, &mut b, may_break, stops),
                        "seed {seed}, centre {centre}, power {power}"
                    );
                    // the same draws, so that what follows the blast stays the same
                    assert_eq!(a.gen::<u64>(), b.gen::<u64>());
                    broken += cells.len();
                }
            }
        }
        assert!(broken > 0);
    }

    #[test]
    #[ignore = "benchmark: run it in release with --ignored"]
    fn bench_blast_cells() {
        use std::hint::black_box;
        use std::time::Instant;
        let world = mixed_terrain(7);
        let centres: Vec<Vec3> = (0..64)
            .map(|i| {
                Vec3::new(
                    8.5 + (i % 4) as f32 * 4.0,
                    8.5 + (i / 4 % 4) as f32 * 4.0,
                    8.5 + (i / 16) as f32 * 4.0,
                )
            })
            .collect();
        let mut rng = StdRng::seed_from_u64(1);
        let mut run = || {
            for &centre in &centres {
                black_box(blast_cells(
                    &world,
                    centre,
                    TNT_POWER,
                    &mut rng,
                    |_, _| true,
                    |_| false,
                ));
            }
        };
        run();
        let rounds = 20;
        let start = Instant::now();
        for _ in 0..rounds {
            run();
        }
        let each = start.elapsed().as_secs_f64() * 1e6 / (rounds * centres.len()) as f64;
        println!("blast_cells, power {TNT_POWER} in mixed terrain: {each:.1} µs a blast");
    }
}
