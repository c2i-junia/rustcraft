//! The trees of the shapes of the content (`TreeShape`, `Tree::Shape`): one generator for all
//! of them, each tree decided from the random of its column alone, as the other structures.
//!
//! A tree is its trunk, from the root up (from `WIDE_TRUNK_SINK` under it for a trunk 2 wide,
//! which the ground outranks where there is ground), bent by its lean; its branches, logs going
//! out and up with a blob of leaves at their tip; and its crown around the top log. A leaf never
//! takes the cell of a log of its tree, nor goes under its root.

use std::collections::HashSet;

use bevy::prelude::*;
use shared::world::tree::{in_ring, WIDE_TRUNK_SINK};
use shared::world::{BlockDirection, Crown, TreeShape};

use super::{Blocks, ColumnRandom, SALT_TRUNK_HEIGHT};

const SALT_LEAN_AMOUNT: u64 = 0x4000;
const SALT_LEAN_DIRECTION: u64 = 0x4001;
const SALT_BRANCH_COUNT: u64 = 0x4002;
const SALT_FROND_TURN: u64 = 0x4003;
/// Each branch uses 3 salts from here, 4 apart from one branch to the next.
const SALT_SHAPE_BRANCH: u64 = 0x4010;
/// One salt per cell around the top of the trunk, from each of these (`cell_salt`).
const SALT_CROWN_EDGE: u64 = 0x10_0000;
const SALT_HANG: u64 = 0x20_0000;

/// The eight directions a tree leans, a branch or a frond goes toward, a turn apart.
const DIRECTIONS: [IVec2; 8] = [
    IVec2::new(1, 0),
    IVec2::new(1, 1),
    IVec2::new(0, 1),
    IVec2::new(-1, 1),
    IVec2::new(-1, 0),
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(1, -1),
];

/// The share of the leaves on the edge of a ring of a round or flat crown that are left out.
const EDGE_GAP: f32 = 0.25;

/// A number from `low` to `high`, both included.
fn between(random: &ColumnRandom, salt: u64, (low, high): (i32, i32)) -> i32 {
    low + random.below(salt, (high - low + 1) as u64)
}

/// The salt of the cell at `offset` from the root, from `base`.
fn cell_salt(base: u64, offset: IVec3) -> u64 {
    let (x, y, z) = (
        (offset.x + 32) as u64,
        (offset.y + 64) as u64,
        (offset.z + 32) as u64,
    );
    base + (y * 64 + x) * 64 + z
}

/// The column of the trunk 2 wide a branch or a frond going toward `toward` leaves from: the
/// one on that side.
fn anchor(toward: IVec2, wide: bool) -> IVec2 {
    if wide {
        toward.max(IVec2::ZERO)
    } else {
        IVec2::ZERO
    }
}

/// The blocks of a tree being grown, relative to its root, each once, in the order they grew.
#[derive(Default)]
struct Grown {
    logs: Vec<IVec3>,
    leaves: Vec<IVec3>,
    taken: HashSet<IVec3>,
}

impl Grown {
    fn log(&mut self, at: IVec3) {
        if self.taken.insert(at) {
            self.logs.push(at);
        }
    }

    /// Logs from `from` to `to`, along x, then z, then y, each cell touching the one before.
    fn logs_between(&mut self, from: IVec3, to: IVec3) {
        let mut at = from;
        self.log(at);
        for axis in [0, 2, 1] {
            while at[axis] != to[axis] {
                at[axis] += (to[axis] - at[axis]).signum();
                self.log(at);
            }
        }
    }

    /// A leaf, unless a log or another leaf took the cell. The trunk and the branches grow
    /// before the leaves.
    fn leaf(&mut self, at: IVec3) {
        if at.y >= 0 && self.taken.insert(at) {
            self.leaves.push(at);
        }
    }

    /// A ball of leaves of radius `radius` around `centre`.
    fn ball(&mut self, centre: IVec3, radius: i32) {
        let bound = (radius * radius) as f32 + 0.8 * radius as f32;
        for dx in -radius..=radius {
            for dy in -radius..=radius {
                for dz in -radius..=radius {
                    if radius > 0 && (dx * dx + dy * dy + dz * dz) as f32 <= bound {
                        self.leaf(centre + IVec3::new(dx, dy, dz));
                    }
                }
            }
        }
    }
}

/// Every block of the tree of `shape` rooted at `root`, the block above the surface of its
/// column whose random `random` is.
pub(super) fn shape_blocks(
    shape: &TreeShape,
    root: IVec3,
    random: &ColumnRandom,
    blocks: &mut Blocks,
) {
    let mut tree = Grown::default();
    let height = between(random, SALT_TRUNK_HEIGHT, shape.trunk);
    let top = height - 1;

    // the trunk, leaning more and more toward its top
    let lean = random.below(SALT_LEAN_AMOUNT, shape.lean as u64 + 1);
    let toward = DIRECTIONS[random.below(SALT_LEAN_DIRECTION, 8) as usize];
    let offset = |y: i32| {
        let y = y.clamp(0, top);
        if top == 0 {
            IVec2::ZERO
        } else {
            toward * (lean * y * y / (top * top))
        }
    };
    let width = if shape.wide { 2 } else { 1 };
    let bottom = if shape.wide { -WIDE_TRUNK_SINK } else { 0 };
    let mut below = offset(bottom);
    for y in bottom..height {
        let here = offset(y);
        for corner in (0..width).flat_map(|x| (0..width).map(move |z| IVec2::new(x, z))) {
            let (from, to) = (below + corner, here + corner);
            tree.logs_between(IVec3::new(from.x, y, from.y), IVec3::new(to.x, y, to.y));
        }
        below = here;
    }

    // the branches, each rising one block every two logs
    let branches = shape.branches;
    let count = between(random, SALT_BRANCH_COUNT, branches.count);
    let mut tips = Vec::with_capacity(count as usize);
    for branch in 0..count as u64 {
        let salt = SALT_SHAPE_BRANCH + 4 * branch;
        let band = (branches.height.0.min(top), branches.height.1.min(top));
        let start = between(random, salt, band);
        let toward = DIRECTIONS[random.below(salt + 1, 8) as usize];
        let length = between(random, salt + 2, branches.length);
        let base = offset(start) + anchor(toward, shape.wide);
        let mut from = IVec3::new(base.x, start, base.y);
        for step in 1..=length {
            let out = base + toward * step;
            let to = IVec3::new(out.x, start + step / 2, out.y);
            tree.logs_between(from, to);
            from = to;
        }
        tips.push(from);
    }
    for tip in tips {
        tree.ball(tip, branches.tip);
    }

    // the crown, around the top log
    let centre = offset(top);
    let at = |dx: i32, k: i32, dz: i32| IVec3::new(centre.x + dx, top + k, centre.y + dz);
    match shape.crown {
        Crown::Palm { fronds, length } => {
            for corner in (0..width).flat_map(|x| (0..width).map(move |z| (x, z))) {
                tree.leaf(at(corner.0, 1, corner.1));
            }
            let turn = random.below(SALT_FROND_TURN, 8);
            for frond in 0..fronds {
                let toward = DIRECTIONS[((turn + frond * 8 / fronds) % 8) as usize];
                let base = anchor(toward, shape.wide);
                for step in 1..=length {
                    let out = base + toward * step;
                    let k = 1 - (step - (length + 1) / 2).max(0);
                    tree.leaf(at(out.x, k, out.y));
                }
            }
        }
        crown => {
            let rings = crown.rings();
            let ragged = matches!(
                crown,
                Crown::Blob { .. } | Crown::Drooping { .. } | Crown::Flat { .. }
            );
            let lowest = rings.iter().map(|&(k, _)| k).min();
            for &(k, radius) in &rings {
                let reach = radius.ceil() as i32 + 1;
                for dx in -reach..=reach + 1 {
                    for dz in -reach..=reach + 1 {
                        if !in_ring(dx, dz, radius, shape.wide) {
                            continue;
                        }
                        let edge = radius >= 1.0 && !in_ring(dx, dz, radius - 1.0, shape.wide);
                        let cell = at(dx, k, dz);
                        if edge
                            && ragged
                            && random.unit(cell_salt(SALT_CROWN_EDGE, cell)) < EDGE_GAP
                        {
                            continue;
                        }
                        tree.leaf(cell);
                        // a willow's strands hang from the edge of its lowest ring
                        if let (Crown::Drooping { hang, .. }, true) = (crown, edge) {
                            if Some(k) == lowest {
                                let salt = cell_salt(SALT_HANG, cell);
                                let length = random.below(salt, hang as u64 + 1);
                                for down in 1..=length {
                                    tree.leaf(cell - IVec3::Y * down);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    for log in &tree.logs {
        blocks.push((root + *log, shape.log, BlockDirection::Front));
    }
    for leaf in &tree.leaves {
        blocks.push((root + *leaf, shape.leaves, BlockDirection::Front));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::sync::Arc;

    use shared::world::tree::{TREE_HEIGHT, TREE_REACH};
    use shared::world::{
        vanilla, BiomeSet, Biomes, BlockId, Branches, Chance, Tree, WorldGenSettings,
    };
    use shared::CHUNK_SIZE;

    use super::super::{
        column_blocks, column_decorations, precedence, random_of, Decoration, PositionRandom,
        WorldGenerator,
    };
    use super::*;

    /// A shape of oak, straight and without branches but for what `change` makes of it.
    fn oak(crown: Crown, change: impl FnOnce(&mut TreeShape)) -> TreeShape {
        let mut shape = TreeShape {
            key: "test:tree".into(),
            log: BlockId::OakLog,
            leaves: BlockId::OakLeaves,
            trunk: (4, 7),
            wide: false,
            lean: 0,
            branches: Branches::default(),
            crown,
        };
        change(&mut shape);
        shape
    }

    /// The shapes of the content, and one of each crown, trunk and branches it may not have.
    fn shapes() -> Vec<TreeShape> {
        let mut shapes = shared::content::content().trees.clone();
        shapes.extend([
            oak(
                Crown::Blob {
                    radius: 2,
                    height: 4,
                },
                |shape| {
                    shape.lean = 1;
                    shape.branches = Branches {
                        count: (1, 3),
                        length: (1, 1),
                        height: (1, 4),
                        tip: 1,
                    };
                },
            ),
            oak(
                Crown::Flat {
                    radius: 3,
                    height: 2,
                },
                |shape| {
                    shape.branches = Branches {
                        count: (0, 2),
                        length: (1, 2),
                        height: (3, 9),
                        tip: 0,
                    };
                },
            ),
            oak(
                Crown::Flat {
                    radius: 2,
                    height: 2,
                },
                |shape| shape.wide = true,
            ),
            oak(
                Crown::Drooping {
                    radius: 3,
                    height: 3,
                    hang: 4,
                },
                |_| (),
            ),
            oak(
                Crown::Palm {
                    fronds: 6,
                    length: 2,
                },
                |shape| {
                    shape.lean = 1;
                    shape.trunk = (6, 10);
                },
            ),
            oak(
                Crown::Palm {
                    fronds: 8,
                    length: 2,
                },
                |shape| shape.wide = true,
            ),
            oak(
                Crown::Column {
                    radius: 1,
                    height: 8,
                },
                |shape| shape.trunk = (8, 12),
            ),
            oak(
                Crown::Blob {
                    radius: 1,
                    height: 3,
                },
                |shape| {
                    shape.wide = true;
                    shape.lean = 1;
                    shape.trunk = (10, 14);
                },
            ),
        ]);
        shapes
    }

    /// The trees of `shape` rooted on a few hundred columns, each as `(logs, leaves)` relative
    /// to its root.
    fn grown(shape: &TreeShape) -> Vec<(Vec<IVec3>, Vec<IVec3>)> {
        let mut trees = Vec::new();
        for seed in [0, 42, u32::MAX] {
            for x in 0..12 {
                for z in 0..12 {
                    let random = PositionRandom {
                        seed,
                        coords: [x, z],
                    };
                    let mut blocks = Blocks::new();
                    shape_blocks(shape, IVec3::ZERO, &random, &mut blocks);
                    let of = |wanted: BlockId| {
                        blocks
                            .iter()
                            .filter(|(_, block, _)| *block == wanted)
                            .map(|(pos, ..)| *pos)
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(
                        blocks.len(),
                        blocks
                            .iter()
                            .map(|(pos, ..)| *pos)
                            .collect::<HashSet<_>>()
                            .len(),
                        "{}: two blocks in a cell",
                        shape.key
                    );
                    trees.push((of(shape.log), of(shape.leaves)));
                }
            }
        }
        trees
    }

    /// The cells of `cells` reached from `start` through neighbours `steps` away.
    fn reached(cells: &HashSet<IVec3>, start: &[IVec3], steps: &[IVec3]) -> HashSet<IVec3> {
        let mut seen: HashSet<IVec3> = start.iter().copied().collect();
        let mut queue: VecDeque<IVec3> = start.iter().copied().collect();
        while let Some(cell) = queue.pop_front() {
            for step in steps {
                let next = cell + *step;
                if cells.contains(&next) && seen.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        seen
    }

    fn faces() -> Vec<IVec3> {
        vec![
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ]
    }

    fn around() -> Vec<IVec3> {
        let span = -1..=1;
        span.clone()
            .flat_map(|x| {
                span.clone()
                    .flat_map(move |y| (-1..=1).map(move |z| (x, y, z)))
            })
            .filter(|&offset| offset != (0, 0, 0))
            .map(|(x, y, z)| IVec3::new(x, y, z))
            .collect()
    }

    #[test]
    fn every_shape_grows_whole_within_its_bounds() {
        for shape in shapes() {
            let key = &shape.key;
            assert_eq!(shape.flaw(), None, "{key}");
            let (reach, height) = (shape.reach(), shape.height());
            assert!(reach <= TREE_REACH && height <= TREE_HEIGHT, "{key}");
            let roots: Vec<IVec3> = if shape.wide {
                [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .map(|(x, z)| IVec3::new(x, 0, z))
                    .to_vec()
            } else {
                vec![IVec3::ZERO]
            };
            for (logs, leaves) in grown(&shape) {
                // within the bounds: the root is the block above the surface
                for pos in logs.iter().chain(&leaves) {
                    assert!(pos.x.abs().max(pos.z.abs()) <= reach, "{key}: {pos}");
                    assert!(pos.y < height, "{key}: {pos}");
                }
                assert!(leaves.iter().all(|leaf| leaf.y >= 0), "{key}");
                let sink = if shape.wide { WIDE_TRUNK_SINK } else { 0 };
                assert!(logs.iter().all(|log| log.y >= -sink), "{key}");
                // a trunk as tall as the shape says, standing on its root
                let top = logs.iter().map(|log| log.y).max().unwrap();
                assert!(top + 1 >= shape.trunk.0, "{key}: {top}");
                for root in &roots {
                    assert!(logs.contains(root), "{key}: no log at {root}");
                }
                // a trunk two wide holds four logs on each of its layers
                if shape.wide {
                    for y in -sink..shape.trunk.0 {
                        let layer = logs.iter().filter(|log| log.y == y).count();
                        assert!(layer >= 4, "{key}: {layer} logs at {y}");
                    }
                }
                // every log holds to the root, every leaf to a log
                let log_cells: HashSet<IVec3> = logs.iter().copied().collect();
                let held = reached(&log_cells, &roots, &faces());
                assert_eq!(held.len(), log_cells.len(), "{key}: a log holds to nothing");
                let mut all = log_cells.clone();
                all.extend(&leaves);
                let held = reached(&all, &logs, &around());
                assert_eq!(held.len(), all.len(), "{key}: a leaf floats");
                assert!(!leaves.is_empty(), "{key}: no leaves");
            }
        }
    }

    #[test]
    fn a_tree_of_a_shape_is_the_same_whatever_asks_for_it() {
        for shape in shapes() {
            assert_eq!(grown(&shape), grown(&shape), "{}", shape.key);
        }
    }

    #[test]
    fn the_woods_of_the_tree_shapes_rank_as_logs_and_leaves() {
        for shape in &shared::content::content().trees {
            assert_eq!(
                precedence(shape.log),
                precedence(BlockId::OakLog),
                "{}",
                shape.key
            );
            assert_eq!(
                precedence(shape.leaves),
                precedence(BlockId::OakLeaves),
                "{}",
                shape.key
            );
        }
    }

    /// The generator of the world of `seed` of the Classic biomes, whose forests grow `shape`
    /// instead of their oaks.
    fn forests_of(seed: u32, shape: &TreeShape) -> WorldGenerator {
        let mut defs = vanilla::definitions();
        defs[vanilla::FOREST.0 as usize].flora.trees =
            vec![(Tree::Shape(Box::new(shape.clone())), Chance::flat(0.05))];
        let settings = WorldGenSettings {
            biomes: BiomeSet::Classic,
            ..Default::default()
        };
        WorldGenerator::with(seed, &settings, Arc::new(Biomes::from_defs(defs).unwrap()))
    }

    #[test]
    fn a_biome_grows_its_shapes_whole_across_the_borders_of_chunks() {
        let seed = 42;
        for shape in &shared::content::content().trees {
            let generator = forests_of(seed, shape);
            // the forest of the seed 42 around the chunk (54, -50)
            let mut straddling = 0;
            for x in 54 * CHUNK_SIZE - 8..55 * CHUNK_SIZE + 8 {
                for z in -50 * CHUNK_SIZE - 8..-49 * CHUNK_SIZE + 8 {
                    let column = generator.column(x, z);
                    let decorations = column_decorations(&column, &random_of(seed, &column));
                    let Some(Decoration::Shape { height, .. }) = decorations.last().copied() else {
                        continue;
                    };
                    let blocks = column_blocks(seed, &column);
                    for (pos, ..) in &blocks {
                        assert!(pos.y - column.height <= height, "{}: {pos}", shape.key);
                    }
                    let chunks: HashSet<IVec3> = blocks
                        .iter()
                        .map(|(pos, ..)| pos.div_euclid(IVec3::splat(CHUNK_SIZE)))
                        .collect();
                    if chunks
                        .iter()
                        .map(|chunk| chunk.xz())
                        .collect::<HashSet<_>>()
                        .len()
                        < 2
                    {
                        continue;
                    }
                    straddling += 1;
                    let generated: HashMap<IVec3, _> = chunks
                        .iter()
                        .map(|&chunk| (chunk, generator.generate_chunk(chunk)))
                        .collect();
                    for (pos, block, _) in &blocks {
                        let chunk = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
                        let local = pos.rem_euclid(IVec3::splat(CHUNK_SIZE));
                        let actual = generated[&chunk].get(local).map(|b| b.id);
                        // the ground or another tree may outrank a block of it, never the reverse
                        let actual =
                            actual.unwrap_or_else(|| panic!("{pos} ({block:?}) is missing"));
                        assert!(
                            precedence(actual) >= precedence(*block),
                            "{}: {pos}: {actual:?} instead of {block:?}",
                            shape.key
                        );
                    }
                    if straddling >= 3 {
                        break;
                    }
                }
            }
            assert!(straddling > 0, "{}: no tree across a border", shape.key);
        }
    }
}
