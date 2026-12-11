//! A planet's ball: the cells the engine's round body holds (`x² + y² + z² < r²` of the offsets
//! from its centre cell), raised and dug by the ground of the planet, which says what each of its
//! cells is made of.

use crate::hash::{dot, hash, unit};
use crate::{Box3, Material};

/// How far the ground of a planet may rise over its ball, in blocks: the engine's
/// `solar::RELIEF`.
pub const RELIEF: f32 = 32.0;
/// How deep under the ball no ground reaches: all rock and ore.
pub const CORE: f32 = 24.0;

/// The side of the cells the veins of ore are drawn in, at most one in each, and the salt.
const VEIN_CELL: i32 = 12;
const SALT_VEIN: u64 = 0x5645_494E;

/// Where a planet is in the map and how large.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ball {
    /// Its centre cell.
    pub centre: [i32; 3],
    pub radius: f32,
}

/// A cell near the ground of a ball: its offset from the centre, how far that is, and which way.
#[derive(Debug, Clone, Copy)]
pub struct Spot {
    pub off: [i32; 3],
    pub far: f32,
    pub way: [f32; 3],
}

impl Spot {
    pub fn at(off: [i32; 3]) -> Self {
        let v = off.map(|c| c as f32);
        let far = dot(v, v).sqrt();
        let way = if far > 0.0 {
            v.map(|c| c / far)
        } else {
            [0.0, 1.0, 0.0]
        };
        Self { off, far, way }
    }
}

impl Ball {
    /// Whether it holds the cell at `off` from its centre, as the engine's `Body::holds_cell`.
    pub fn holds_cell(&self, off: [i32; 3]) -> bool {
        let v = off.map(|c| c as f32);
        dot(v, v) < self.radius * self.radius
    }

    /// The box of cells its ground may fill.
    pub fn cell_box(&self) -> Box3 {
        let reach = (self.radius + RELIEF).ceil() as i32;
        (
            self.centre.map(|c| c - reach),
            self.centre.map(|c| c + reach),
        )
    }

    /// Whether its ground may fill cells of the chunk whose lowest cell is `low`.
    pub fn meets(&self, low: [i32; 3]) -> bool {
        let nearest = [0, 1, 2].map(|i| {
            let first = low[i] - self.centre[i];
            0.clamp(first, first + 15) as f32
        });
        dot(nearest, nearest).sqrt() <= self.radius + RELIEF
    }

    /// Calls `put` with each cell of the chunk whose lowest cell is `low` that `material` fills,
    /// and returns whether any was.
    pub fn fill_chunk(
        &self,
        low: [i32; 3],
        material: &dyn Fn(Spot) -> Option<Material>,
        put: &mut dyn FnMut(usize, Material),
    ) -> bool {
        let first = [0, 1, 2].map(|i| low[i] - self.centre[i]);
        let mut any = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let spot = Spot::at([first[0] + x, first[1] + y, first[2] + z]);
                    if spot.far > self.radius + RELIEF {
                        continue;
                    }
                    if let Some(material) = material(spot) {
                        put(
                            crate::cell_index(x as usize, y as usize, z as usize),
                            material,
                        );
                        any = true;
                    }
                }
            }
        }
        any
    }
}

/// The ore of the vein that holds the cell at `off` from the centre of the planet of `key`, if
/// one does: balls of a few blocks, at most one in each cell of `VEIN_CELL`. `ores` are the
/// chances in a hundred, summed, that a cell holds a vein of each.
pub fn vein(key: u64, ores: &[(u64, Material)], off: [i32; 3]) -> Option<Material> {
    let cell = off.map(|c| c.div_euclid(VEIN_CELL));
    let h = hash(key, SALT_VEIN, cell);
    let &(_, ore) = ores.iter().find(|(below, _)| h % 100 < *below)?;
    let draw = |k: u32| (unit(h.rotate_left(k)) * (VEIN_CELL - 4) as f32) as i32 + 2;
    let centre = [draw(13), draw(29), draw(47)];
    let local = [0, 1, 2].map(|i| off[i].rem_euclid(VEIN_CELL) - centre[i]);
    let squares: i32 = local.iter().map(|c| c * c).sum();
    (squares <= 2 + (h >> 60) as i32 % 4).then_some(ore)
}
