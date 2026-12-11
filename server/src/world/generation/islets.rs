//! The sky islets as the generator builds them (`shared::world::bodies`): a rounded cube of
//! stone with a native gravity crystal in a hollow at its heart and veins of meteoric iron ore;
//! grass on its top face, over dirt, with tall grass, flowers and a few small oaks; moss
//! spilling from the top down the upper part of its four sides; bare stone below, patched with
//! moss, and vines hanging from its underside.
//!
//! The blocks cannot turn their grass toward another face than the top, so the turf of the
//! sides is moss, walked on as any block (the body's gravity holds a player on every face).
//! The rock showing under the turf is what makes it read as a floating rock rather than a green
//! cube. Every block is a pure function of the islet and the cell, so that an islet is cut at
//! the chunk borders the same way whichever chunk is made first.

use bevy::math::IVec3;
use shared::gravity::Gravity;
use shared::world::bodies::{Islet, ISLET_ABOVE, ISLET_BELOW};
use shared::world::crystals::Crystal;
use shared::world::{splitmix64, BlockData, BlockDirection, BlockId, Body, Chunk};
use shared::CHUNK_SIZE;

/// How deep the dirt goes under the turf, in the body's norm.
const DIRT_DEPTH: f32 = 3.0;
/// The chance of tall grass, a flower, on a cell of the top's grass; and of a vine under a cell
/// of the underside, in percent.
const GRASS_CHANCE: u64 = 30;
const FLOWER_CHANCE: u64 = 6;
const VINE_CHANCE: u64 = 12;
/// The longest vine, in blocks.
const VINE_LENGTH: u64 = 3;
/// How far down the sides the moss of the top reaches, as a share of the half size above the
/// centre (a wavy line, `MOSS_WAVE` blocks up or down); the chance of a patch of moss on the
/// rock below it, in percent, per `PATCH` blocks wide.
const MOSS_LINE: f32 = 0.25;
const MOSS_WAVE: u64 = 3;
const MOSS_PATCH_CHANCE: u64 = 22;
const PATCH: i32 = 3;
/// The trunk of a small oak, in blocks, from the shortest; its crown reaches 2 above it.
const TRUNK: i32 = 4;
const CROWN: i32 = 2;

const SALT_TREE: u64 = 1;
const SALT_VEIN: u64 = 2;
const SALT_PLANT: u64 = 3;
const SALT_VINE: u64 = 4;
const SALT_MOSS: u64 = 5;

/// A small oak on the top face: the cell its trunk stands on, and its trunk's height.
struct Tree {
    ground: IVec3,
    trunk: i32,
}

/// A vein of meteoric iron ore: a ball of cells around `centre`, `radius²` squared.
struct Vein {
    centre: IVec3,
    radius2: i32,
}

/// What the generator lays out of an islet before placing its cells.
struct Plan {
    body: Body,
    key: u64,
    trees: Vec<Tree>,
    veins: Vec<Vein>,
    ore: BlockId,
    moss: BlockId,
    vine: BlockId,
}

/// A number below `count` from `key` and `salt`, `index`.
fn roll(key: u64, salt: u64, index: u64, count: u64) -> u64 {
    splitmix64(splitmix64(key ^ salt.wrapping_mul(0x9E37_79B9)) ^ index) % count
}

/// The key of the cell `cell`.
fn cell_key(cell: IVec3) -> u64 {
    (cell.x as u32 as u64) ^ ((cell.z as u32 as u64) << 32) ^ ((cell.y as u32 as u64) << 16)
}

/// The block of the content named `name`, else `fallback`.
fn named(name: &str, fallback: BlockId) -> BlockId {
    BlockId::from_name(name).unwrap_or(fallback)
}

fn block(id: BlockId) -> BlockData {
    BlockData::new(id, BlockDirection::Front)
}

impl Plan {
    fn of(islet: &Islet) -> Self {
        let body = islet.body;
        let key = islet.key;
        let half = body.half as i32;
        // a few oaks well inside the top face, at least 4 apart
        let mut trees: Vec<Tree> = Vec::new();
        let wanted = 1 + half / 6;
        let span = (half / 2).max(1);
        for index in 0..(wanted as u64 * 4) {
            if trees.len() as i32 >= wanted {
                break;
            }
            let dx = roll(key, SALT_TREE, index * 4, (2 * span + 1) as u64) as i32 - span;
            let dz = roll(key, SALT_TREE, index * 4 + 1, (2 * span + 1) as u64) as i32 - span;
            let column = body.centre + IVec3::new(dx, 0, dz);
            let Some(lowest) = body.lowest_cell(column.x, column.z) else {
                continue;
            };
            // the body is symmetric about its centre: its top cell mirrors its lowest
            let ground = column.with_y(2 * body.centre.y - lowest);
            if trees
                .iter()
                .any(|tree| (tree.ground - ground).abs().max_element() < 4)
            {
                continue;
            }
            let trunk = TRUNK + roll(key, SALT_TREE, index * 4 + 2, 2) as i32;
            trees.push(Tree { ground, trunk });
        }
        // veins of ore in the stone, some near the heart
        let mut veins = Vec::new();
        let core = (half - 5).max(2);
        for index in 0..(2 + half / 4) as u64 {
            let draw =
                |k: u64| roll(key, SALT_VEIN, index * 4 + k, (2 * core + 1) as u64) as i32 - core;
            let centre = body.centre + IVec3::new(draw(0), draw(1), draw(2));
            if body.norm(centre.as_vec3() + 0.5) >= body.half - DIRT_DEPTH - 1.5 {
                continue;
            }
            let radius2 = 2 + roll(key, SALT_VEIN, index * 4 + 3, 3) as i32;
            veins.push(Vein { centre, radius2 });
        }
        Self {
            body,
            key,
            trees,
            veins,
            ore: named("meteoric_iron_ore", BlockId::IronOre),
            moss: named("moss", BlockId::Grass),
            vine: named("cave_vine", BlockId::TallGrass),
        }
    }

    /// The face of the body the cell `cell` belongs to, by the dominant axis of its offset from
    /// the centre, y first among those as large: where its gravity pulls from there.
    fn face(&self, cell: IVec3) -> Gravity {
        let from = cell - self.body.centre;
        let along = from.abs();
        let toward = |step: IVec3, d: i32| {
            Gravity::from_pull(if d > 0 { -step } else { step }).unwrap_or_default()
        };
        if along.y >= along.x && along.y >= along.z {
            toward(IVec3::Y, from.y)
        } else if along.x >= along.z {
            toward(IVec3::X, from.x)
        } else {
            toward(IVec3::Z, from.z)
        }
    }

    /// Whether the cell `cell` of the body has a neighbour out of it.
    fn exposed(&self, cell: IVec3) -> bool {
        shared::world::SIX_OFFSETS
            .iter()
            .any(|offset| !self.body.holds_cell(cell + *offset))
    }

    /// Whether a cell of the skin that is not the top's grass is moss: above a wavy line down
    /// the sides, or in a patch of `PATCH` blocks on the rock below it.
    fn mossy(&self, cell: IVec3) -> bool {
        let patch = cell.div_euclid(IVec3::splat(PATCH));
        let hash = splitmix64(self.key ^ SALT_MOSS ^ splitmix64(cell_key(patch)));
        let wave = (hash >> 32) % (2 * MOSS_WAVE + 1);
        let line = (self.body.half * MOSS_LINE) as i32 + wave as i32 - MOSS_WAVE as i32;
        cell.y - self.body.centre.y > line || hash % 100 < MOSS_PATCH_CHANCE
    }

    /// The block of a cell of the body.
    fn inside(&self, cell: IVec3) -> Option<BlockData> {
        let body = &self.body;
        let from = cell - body.centre;
        // the hollow at the heart, and its crystal on the floor
        if from.abs().max_element() <= 1 && from.y >= 0 {
            return (from == IVec3::ZERO).then(|| Crystal::block(Gravity::Down, true));
        }
        if self.exposed(cell) {
            let top = self.face(cell) == Gravity::Down;
            let open_above = !body.holds_cell(cell + IVec3::Y);
            return Some(block(if top && open_above {
                BlockId::Grass
            } else if self.mossy(cell) {
                self.moss
            } else {
                BlockId::Stone
            }));
        }
        if from.y >= 0 && body.norm(cell.as_vec3() + 0.5) > body.half - DIRT_DEPTH {
            return Some(block(BlockId::Dirt));
        }
        let ore = self
            .veins
            .iter()
            .any(|vein| (cell - vein.centre).length_squared() <= vein.radius2);
        Some(block(if ore { self.ore } else { BlockId::Stone }))
    }

    /// The block of a cell out of the body: a tree, a plant on the top's grass, a vine under
    /// the underside.
    fn outside(&self, cell: IVec3) -> Option<BlockData> {
        for tree in &self.trees {
            let from = cell - tree.ground;
            if from.x == 0 && from.z == 0 && (1..=tree.trunk).contains(&from.y) {
                return Some(block(BlockId::OakLog));
            }
            // a crown round the trunk's top, from a block under it to `CROWN` over it, its
            // corners rounded off
            let crown = from - IVec3::Y * tree.trunk;
            let wide = if crown.y >= CROWN - 1 { 1 } else { 2 };
            if (-1..=CROWN).contains(&crown.y)
                && crown.x.abs() <= wide
                && crown.z.abs() <= wide
                && (crown.x.abs() + crown.z.abs() < 2 * wide || crown.y == 0)
                && !(crown.x == 0 && crown.z == 0 && crown.y <= 0)
            {
                return Some(block(BlockId::OakLeaves));
            }
        }
        let below = cell - IVec3::Y;
        if self.body.holds_cell(below) && self.face(below) == Gravity::Down {
            let hash = splitmix64(self.key ^ SALT_PLANT ^ splitmix64(cell_key(cell))) % 100;
            return match hash {
                h if h < FLOWER_CHANCE / 2 => Some(block(BlockId::Dandelion)),
                h if h < FLOWER_CHANCE => Some(block(BlockId::Poppy)),
                h if h < FLOWER_CHANCE + GRASS_CHANCE => Some(block(BlockId::TallGrass)),
                _ => None,
            };
        }
        // a vine hangs from a cell of the underside
        let lowest = self.body.lowest_cell(cell.x, cell.z)?;
        let depth = lowest - cell.y;
        if depth >= 1 && self.face(cell.with_y(lowest)) == Gravity::Up {
            let column = cell.with_y(lowest);
            let hash = splitmix64(self.key ^ SALT_VINE ^ splitmix64(cell_key(column)));
            if hash % 100 < VINE_CHANCE && (depth as u64) <= 1 + (hash >> 32) % VINE_LENGTH {
                return Some(block(self.vine));
            }
        }
        None
    }
}

/// Places the cells of `islet` that lie in the chunk at `chunk_pos`, over what is there.
pub(super) fn place(islet: &Islet, chunk: &mut Chunk, chunk_pos: IVec3) {
    let (low, high) = islet.body.cell_bounds();
    let (low, high) = (low - IVec3::Y * ISLET_BELOW, high + IVec3::Y * ISLET_ABOVE);
    let origin = chunk_pos * CHUNK_SIZE;
    let (first, last) = (low.max(origin), high.min(origin + CHUNK_SIZE - 1));
    if first.cmpgt(last).any() {
        return;
    }
    shared::perf_scope!("server.worldgen.islet");
    let plan = Plan::of(islet);
    for x in first.x..=last.x {
        for z in first.z..=last.z {
            for y in first.y..=last.y {
                let cell = IVec3::new(x, y, z);
                let placed = if plan.body.holds_cell(cell) {
                    plan.inside(cell)
                } else {
                    plan.outside(cell)
                };
                match placed {
                    Some(block) => chunk.set(cell - origin, block),
                    None if plan.body.holds_cell(cell) => {
                        chunk.remove(cell - origin);
                    }
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn islet() -> Islet {
        Islet {
            body: Body {
                centre: IVec3::new(500, 220, -700),
                half: 14.0,
                strength: 0.5,
                round: false,
            },
            key: 99,
        }
    }

    #[test]
    fn the_decorations_of_an_islet_stay_in_its_box_and_its_trees_on_its_top() {
        let islet = islet();
        let plan = Plan::of(&islet);
        assert!(!plan.trees.is_empty());
        for tree in &plan.trees {
            assert!(plan.body.holds_cell(tree.ground));
            assert!(!plan.body.holds_cell(tree.ground + IVec3::Y));
            assert_eq!(plan.face(tree.ground), Gravity::Down);
            assert!(tree.trunk + CROWN <= ISLET_ABOVE);
        }
        let (low, high) = plan.body.cell_bounds();
        // around the box, nothing beyond what it gives room for
        for x in low.x - 3..=high.x + 3 {
            for z in low.z - 3..=high.z + 3 {
                for y in low.y - ISLET_BELOW - 3..=high.y + ISLET_ABOVE + 3 {
                    let cell = IVec3::new(x, y, z);
                    if plan.body.holds_cell(cell) {
                        continue;
                    }
                    if plan.outside(cell).is_some() {
                        assert!(
                            (low.y - ISLET_BELOW..=high.y + ISLET_ABOVE).contains(&y)
                                && (low.x..=high.x).contains(&x)
                                && (low.z..=high.z).contains(&z),
                            "{cell}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_heart_holds_a_lit_crystal_and_the_skin_is_turf_over_rock() {
        let islet = islet();
        let plan = Plan::of(&islet);
        let heart = plan.inside(islet.body.centre).unwrap();
        assert_eq!(heart, Crystal::block(Gravity::Down, true));
        assert!(
            plan.inside(islet.body.centre - IVec3::Y).is_some(),
            "its floor"
        );
        let h = islet.body.half as i32;
        let top = islet.body.centre + IVec3::Y * (h - 1);
        assert_eq!(plan.inside(top).map(|b| b.id), Some(BlockId::Grass));
        // the top of a side is the top's turf spilling over; the rest of the skin is rock,
        // patched with moss
        let skin = |cell: IVec3| plan.inside(cell).map(|b| b.id);
        let rim = (0..h)
            .rev()
            .flat_map(|y| {
                (0..=h)
                    .rev()
                    .map(move |x| islet.body.centre + IVec3::new(x, y, 0))
            })
            .find(|&cell| islet.body.holds_cell(cell) && plan.face(cell) == Gravity::West)
            .expect("the highest cell of a side");
        assert_eq!(skin(rim), Some(plan.moss));
        let underside: Vec<_> = (-h / 2..=h / 2)
            .flat_map(|x| (-h / 2..=h / 2).map(move |z| IVec3::new(x, 0, z)))
            .map(|d| skin(islet.body.centre + d - IVec3::Y * (h - 1)))
            .collect();
        assert!(
            underside.contains(&Some(BlockId::Stone)),
            "bare rock under it"
        );
        assert!(
            underside.contains(&Some(plan.moss)),
            "patches of moss under it"
        );
    }
}
