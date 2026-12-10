//! What the giants break as they go (`docs/rfcs/giants.md`, Crush): the blocks a foot comes
//! down on and its leg goes through (`footfall`), the plants, leaves and wood its body walks
//! into (`body`), and in a fight what a slam, a fist or a charge goes through (`ball`, `boxed`).
//! What a giant may break grows with its size (`crushed_from`); nothing drops. The fires of a
//! wyrm's breath (`ignite`) and the stones of a titan's cairn (`place`) go the same way. The
//! cells are queued (`Backlog`) and at most `CRUSH_CELLS_PER_TICK` of them change in a tick for
//! all the giants together, the rest on the next ticks.

use std::collections::VecDeque;

use bevy::math::{IVec3, Quat, Vec3};
use shared::world::fire::fire_can_stay;
use shared::world::{BlockData, BlockDirection, BlockHitbox, BlockId, ChunkMap, ToolKind};

/// The most cells the giants change in a tick, all of them together.
pub const CRUSH_CELLS_PER_TICK: usize = 1024;
/// The most cells waiting (`Backlog`): beyond, a footfall crushes nothing more until the queue
/// went down.
const MAX_BACKLOG: usize = 1 << 18;
/// The size from which a giant crushes the soil (what a shovel digs).
pub const SOIL_SIZE: f32 = 24.0;
/// The size from which a giant crushes stone (the rest, up to `HARDEST`).
pub const STONE_SIZE: f32 = 48.0;
/// The hardest block a giant crushes: obsidian and the like stand.
const HARDEST: f32 = 5.0;
/// Below this hardness a block is crushed by any giant, whatever digs it.
const BRITTLE: f32 = 0.2;
/// From these sizes a footprint sinks one block, then two (`sink`).
const SINK_SIZES: [f32; 2] = [40.0, 80.0];

/// Whether any giant goes through `block`, which never holds it up: a plant, leaves, wood,
/// glass, what breaks at a touch. The ground of a giant is what is not (`super::ground`).
pub fn is_soft(block: BlockId) -> bool {
    crushed_from(block) == Some(0.0)
}

/// The smallest giant that crushes `block`, in blocks of size; `None` for what no giant breaks:
/// what has no hardness (bedrock, the liquids), what holds something (chests, furnaces: what
/// `boss::melt` keeps) and what is harder than `HARDEST`.
pub fn crushed_from(block: BlockId) -> Option<f32> {
    let hardness = block.get_hardness()?;
    if block.is_container() || block.holds_furnace() || block == BlockId::Bedrock {
        return None;
    }
    let soft = matches!(block.get_hitbox(), BlockHitbox::None)
        || block.is_glass()
        || block.is_mined_faster_by(ToolKind::Axe)
        || block.is_mined_faster_by(ToolKind::Hoe)
        || hardness <= BRITTLE;
    if soft {
        Some(0.0)
    } else if block.is_mined_faster_by(ToolKind::Shovel) || hardness <= 1.0 {
        Some(SOIL_SIZE)
    } else if hardness <= HARDEST {
        Some(STONE_SIZE)
    } else {
        None
    }
}

/// How many blocks the footprint of a giant of `size` sinks into the ground.
pub fn sink(size: f32) -> i32 {
    SINK_SIZES.iter().filter(|&&from| size >= from).count() as i32
}

/// What happens to a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    /// Broken by a giant of this size, if it still may be when its turn comes.
    Break(f32),
    /// Grass trodden into dirt.
    Tread,
    /// Set alight: a fire in the cell, if it is empty or holds a plant, and a fire stays there.
    Ignite,
    /// Filled with this block, if it is empty or holds what any giant goes through, and no
    /// player stands in it.
    Place(BlockId),
}

/// The cells the giants are to change, in the order they came, carried from tick to tick.
#[derive(Default)]
pub struct Backlog {
    cells: VecDeque<(IVec3, Change)>,
}

impl Backlog {
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Forgets every cell: the rule `giant_breaking` was turned off.
    pub fn clear(&mut self) {
        self.cells.clear();
    }

    fn push(&mut self, cell: IVec3, change: Change) {
        if self.cells.len() < MAX_BACKLOG {
            self.cells.push_back((cell, change));
        }
    }

    /// Changes the first `CRUSH_CELLS_PER_TICK` cells, but those `kept` keeps (the cells of the
    /// portals, the shields against the blasts) and those that changed since into what the
    /// giant may not break; a block is placed in no cell `occupied` says a player stands in.
    /// Returns how many it changed.
    pub fn run(
        &mut self,
        chunks: &mut ChunkMap,
        kept: impl Fn(IVec3) -> bool,
        occupied: impl Fn(IVec3) -> bool,
    ) -> usize {
        let mut changed = 0;
        for _ in 0..CRUSH_CELLS_PER_TICK.min(self.cells.len()) {
            let Some((cell, change)) = self.cells.pop_front() else {
                break;
            };
            if kept(cell) {
                continue;
            }
            let block = chunks.get_block(cell).map(|block| block.id);
            // the changes that fill a cell want it empty, or holding a plant
            let free = block.is_none_or(|block| {
                is_soft(block) && matches!(block.get_hitbox(), BlockHitbox::None)
            });
            match change {
                Change::Ignite => {
                    if free && block != Some(BlockId::Fire) && fire_can_stay(chunks, cell) {
                        chunks
                            .set_block(cell, BlockData::new(BlockId::Fire, BlockDirection::Front));
                        changed += 1;
                    }
                    continue;
                }
                Change::Place(placed) => {
                    let room = free || block.is_some_and(is_soft);
                    if room && !occupied(cell) {
                        chunks.set_block(cell, BlockData::new(placed, BlockDirection::Front));
                        changed += 1;
                    }
                    continue;
                }
                Change::Break(_) | Change::Tread => {}
            }
            let Some(block) = block else {
                continue;
            };
            match change {
                Change::Break(size) => {
                    if crushed_from(block).is_some_and(|from| from <= size) {
                        chunks.remove_block(cell);
                        changed += 1;
                    }
                }
                Change::Tread => {
                    if block == BlockId::Grass {
                        chunks
                            .set_block(cell, BlockData::new(BlockId::Dirt, BlockDirection::Front));
                        changed += 1;
                    }
                }
                Change::Ignite | Change::Place(_) => {}
            }
        }
        changed
    }

    /// Sets `cell` alight when its turn comes (`Change::Ignite`).
    pub fn ignite(&mut self, cell: IVec3) {
        self.push(cell, Change::Ignite);
    }

    /// Fills `cell` with `block` when its turn comes (`Change::Place`).
    pub fn place(&mut self, cell: IVec3, block: BlockId) {
        self.push(cell, Change::Place(block));
    }
}

/// A foot of a giant of `size` comes down at `at` (its centre, on the ground, `super::ground`):
/// in each column within `radius` of it, what stands from the ground up to `knee` blocks above it
/// is crushed (what the giant may break), then the ground sinks (`sink`) where it may, and the
/// grass left on top is trodden into dirt.
pub fn footfall(
    chunks: &ChunkMap,
    backlog: &mut Backlog,
    at: Vec3,
    (radius, knee): (f32, f32),
    size: f32,
) {
    let reach = radius.ceil() as i32;
    let base = at.floor().as_ivec3();
    let top = base.y + knee.ceil() as i32;
    // the ground of a column may lie a little lower than the centre of the foot
    let bottom = base.y - 3 - sink(size);
    for dx in -reach..=reach {
        for dz in -reach..=reach {
            let (x, z) = (base.x + dx, base.z + dz);
            let off = Vec3::new(x as f32 + 0.5 - at.x, 0.0, z as f32 + 0.5 - at.z);
            if off.length_squared() > radius * radius {
                continue;
            }
            for y in (bottom..=top).rev() {
                let cell = IVec3::new(x, y, z);
                let Some(block) = chunks.get_block(cell).map(|block| block.id) else {
                    continue;
                };
                if is_soft(block) {
                    backlog.push(cell, Change::Break(size));
                    continue;
                }
                if block.get_hardness().is_none() && matches!(block.get_hitbox(), BlockHitbox::None)
                {
                    // water, lava: the foot goes through to the ground under them
                    continue;
                }
                // a bump the foot comes down on, above the ground under its centre: broken when
                // the size breaks it, else the foot stands on it
                if y >= base.y && crushed_from(block).is_some_and(|from| from <= size) {
                    backlog.push(cell, Change::Break(size));
                    continue;
                }
                // the ground of the column
                let mut sunk = 0;
                while sunk < sink(size) {
                    let below = cell - IVec3::Y * sunk;
                    let breaks = chunks
                        .get_block(below)
                        .and_then(|block| crushed_from(block.id))
                        .is_some_and(|from| from <= size);
                    if !breaks {
                        break;
                    }
                    backlog.push(below, Change::Break(size));
                    sunk += 1;
                }
                backlog.push(cell - IVec3::Y * sunk, Change::Tread);
                break;
            }
        }
    }
}

/// The body of a giant of `size` fills the box `low..=high`: the soft blocks in it (`is_soft`)
/// are crushed, the trees it walks into, never the ground.
pub fn body(chunks: &ChunkMap, backlog: &mut Backlog, (low, high): (Vec3, Vec3), size: f32) {
    let (low, high) = (low.floor().as_ivec3(), high.floor().as_ivec3());
    for x in low.x..=high.x {
        for z in low.z..=high.z {
            for y in low.y..=high.y {
                let cell = IVec3::new(x, y, z);
                if chunks
                    .get_block(cell)
                    .is_some_and(|block| is_soft(block.id))
                {
                    backlog.push(cell, Change::Break(size));
                }
            }
        }
    }
}

/// Whether a giant of `size` crushes the block of `cell`: there is one, and its size breaks it.
fn crushes(chunks: &ChunkMap, cell: IVec3, size: f32) -> bool {
    chunks
        .get_block(cell)
        .and_then(|block| crushed_from(block.id))
        .is_some_and(|from| from <= size)
}

/// A blow of a giant of `size` fills the ball of `radius` about `centre`: what its size breaks in
/// it is crushed (`crushed_from`), soil and stone as well as the plants: the crater of a slam,
/// the way of a fist.
pub fn ball(chunks: &ChunkMap, backlog: &mut Backlog, centre: Vec3, radius: f32, size: f32) {
    let reach = radius.ceil() as i32;
    let base = centre.floor().as_ivec3();
    for dx in -reach..=reach {
        for dy in -reach..=reach {
            for dz in -reach..=reach {
                let cell = base + IVec3::new(dx, dy, dz);
                let off = cell.as_vec3() + Vec3::splat(0.5) - centre;
                if off.length_squared() <= radius * radius && crushes(chunks, cell, size) {
                    backlog.push(cell, Change::Break(size));
                }
            }
        }
    }
}

/// A box turned about the vertical: its centre, its turn, and its half sizes along its own
/// axes (its left, up and front).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub centre: Vec3,
    pub rotation: Quat,
    pub half: Vec3,
}

impl Region {
    /// The cells whose centre lies inside it.
    pub fn cells(&self) -> impl Iterator<Item = IVec3> + '_ {
        let reach = (self.half.x.powi(2) + self.half.z.powi(2)).sqrt();
        let extent = Vec3::new(reach, self.half.y, reach);
        let (low, high) = (
            (self.centre - extent).floor().as_ivec3(),
            (self.centre + extent).floor().as_ivec3(),
        );
        let inverse = self.rotation.inverse();
        (low.x..=high.x).flat_map(move |x| {
            (low.z..=high.z).flat_map(move |z| {
                (low.y..=high.y).filter_map(move |y| {
                    let cell = IVec3::new(x, y, z);
                    let local = inverse * (cell.as_vec3() + Vec3::splat(0.5) - self.centre);
                    (local.abs().cmple(self.half).all()).then_some(cell)
                })
            })
        })
    }

    /// Whether `point` lies inside it, or within `margin` of it.
    pub fn holds(&self, point: Vec3, margin: f32) -> bool {
        let local = self.rotation.inverse() * (point - self.centre);
        local.abs().cmple(self.half + Vec3::splat(margin)).all()
    }
}

/// A giant of `size` drives through `region`: what its size breaks in it is crushed
/// (`crushed_from`), the road of a charge.
pub fn boxed(chunks: &ChunkMap, backlog: &mut Backlog, region: &Region, size: f32) {
    for cell in region.cells() {
        if crushes(chunks, cell, size) {
            backlog.push(cell, Change::Break(size));
        }
    }
}

/// Whether `region` holds a block that stops a giant of `size`: one that holds a body up and
/// that its size does not break (`crushed_from`), as the bedrock, a chest, or stone for a small
/// one.
pub fn stops(chunks: &ChunkMap, region: &Region, size: f32) -> bool {
    region.cells().any(|cell| {
        chunks.get_block(cell).is_some_and(|block| {
            !matches!(block.id.get_hitbox(), BlockHitbox::None)
                && crushed_from(block.id).is_none_or(|from| from > size)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bigger_giant_crushes_what_a_smaller_one_does_and_never_what_holds_or_cannot_break() {
        let soft = [
            BlockId::OakLeaves,
            BlockId::TallGrass,
            BlockId::Glass,
            BlockId::Torch,
        ];
        for block in soft {
            assert_eq!(
                crushed_from(block),
                Some(0.0),
                "{block:?} is crushed by any giant"
            );
        }
        let dirt = crushed_from(BlockId::Dirt).unwrap();
        let stone = crushed_from(BlockId::Stone).unwrap();
        assert!(0.0 < dirt && dirt < stone, "the soil before the stone");
        for never in [
            BlockId::Bedrock,
            BlockId::Water,
            BlockId::Obsidian,
            BlockId::Chest,
        ] {
            assert_eq!(crushed_from(never), None, "no giant breaks {never:?}");
        }
    }

    #[test]
    fn a_footprint_sinks_deeper_the_bigger_the_giant() {
        assert_eq!(sink(SOIL_SIZE), 0);
        assert!(sink(STONE_SIZE) >= 1);
        assert!(sink(*shared::world::giants::SIZE_RANGE.end()) > sink(STONE_SIZE));
    }
}
