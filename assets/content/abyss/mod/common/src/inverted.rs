//! The Forêt renversée, under la Dalle (y <= `SLAB_TOP`): la Dalle's underside, the forest
//! hanging from it under a gravity that pulls up, its rock pillars and the cavern's walls, down
//! past la Ligne de partage (`DIVIDE_Y`) to the great lake (`LAKE_TOP`).
//!
//! The cavern (`cavern`) is a bell under la Dalle, 274 to 292 blocks from the centre column at its
//! walls, plus a skin of 4: la Dalle is slate from its top down to its underside, which rolls in
//! inverted hills and dells from `SLAB_BOTTOM` round la Fenêtre down to about -460, then curves
//! down into the walls; the walls lean out toward the lake, fluted, with spires hanging from
//! their tops toward the lake, mossy near la Dalle. The great lake fills the cavern's floor, 5 to
//! 9 deep over a bed of lake light, with a few islands. Three great pillars (`pillars`) stand
//! from la Dalle down to the lake, with terraces: inverted gardens over la Ligne de partage,
//! upright ones under it. The forest (`forest`) hangs from the underside: trunks 18 to 92 long
//! with dome crowns at their low end, the giants 2 by 2 or 3 by 3 with limbs and buttress roots;
//! lianas from the ground to the canopy, lantern fruits under the crowns, crystals on the ground.
//!
//! Every cell is planned or worked out from the plan: a column finds once (`InvertedColumn`)
//! its underside, whether a wall, a pillar or an island may hold it, its lake's bed and what is
//! planted in it, then each y is a few comparisons.

mod cavern;
mod forest;
mod pillars;

use crate::leaning::{span_at, Planted, Span};
use crate::site::mix;
use crate::threshold::hall;
use crate::{Cell, Column, Material, Shape, Stone, LAKE_TOP, SLAB_BOTTOM, WINDOW_RADIUS};

pub(crate) use cavern::Cavern;
pub(crate) use pillars::Pillar;

/// How thick the cavern's skin of rock is at its walls.
const SKIN: f32 = 4.0;
/// The rows of rock under the lake's bed.
const BED_SKIN: i32 = 3;

/// The plan of the module, drawn once for the shape (`Shape::inverted`).
#[derive(Default)]
pub(crate) struct InvertedPlan {
    deep: Option<Deep>,
}

/// The cavern under la Dalle, its pillars, and the cells planted in it.
pub(crate) struct Deep {
    pub(crate) cavern: Cavern,
    pub(crate) pillars: Vec<Pillar>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) trees: Vec<forest::Tree>,
    planted: Option<Planted>,
}

/// A hash of the cell `(x, y, z)` from `key`.
pub(crate) fn hash(key: u64, salt: u64, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    mix(key ^ mix(salt ^ mix(column ^ mix(u64::from(y as u32)))))
}

/// A number in `[0, 1)` from the bits of `h` from `shift`.
pub(crate) fn unit(h: u64, shift: u32) -> f32 {
    ((h >> shift) & 0xFF_FFFF) as f32 / (1u64 << 24) as f32
}

/// `t` eased from 0 at 0 to 1 at 1, clamped.
pub(crate) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Draws the plan from the shape planned so far (`Shape::planned`).
pub(crate) fn plan(shape: &Shape) -> InvertedPlan {
    let Some(hall) = hall(shape) else {
        return InvertedPlan::default();
    };
    let mut cavern = Cavern::new(&shape.site, hall.w);
    let pillars = pillars::plan(&cavern, hall.w);
    cavern.plan_islands(&pillars, hall.fall);
    let (trees, planted) = forest::plant(&cavern, &pillars, hall.w);
    InvertedPlan {
        deep: Some(Deep {
            cavern,
            pillars,
            trees,
            planted,
        }),
    }
}

/// The deep of a shape, if planned.
pub(crate) fn deep(shape: &Shape) -> Option<&Deep> {
    shape.inverted.deep.as_ref()
}

/// What the forest puts in a column, worked out once (`Column::inverted`).
#[derive(Debug, Default)]
pub(crate) struct InvertedColumn {
    /// Within the cavern and its skin: else nothing of this module is in the column.
    inside: bool,
    /// La Dalle's lowest cell, and the block there.
    under: i32,
    turf: Option<Material>,
    /// What hangs under it.
    hanging: Option<Material>,
    /// The wall, where it may reach the column.
    wall: Option<cavern::WallColumn>,
    /// The pillar whose reach holds the column.
    pillar: Option<usize>,
    /// The lake's bed (its lake light), and an island's ground over it.
    bed: i32,
    island: Option<i32>,
    /// What is planted in the column.
    spans: Vec<Span>,
}

impl InvertedColumn {
    fn new(deep: &Deep, column: &Column) -> Self {
        let cavern = &deep.cavern;
        let (x, z, r, angle) = (column.x, column.z, column.r, column.angle);
        let base = cavern.base(angle);
        if r >= base + SKIN {
            return Self::default();
        }
        let (dx, dz) = (x - cavern.w.0, z - cavern.w.1);
        let window = dx * dx + dz * dz < WINDOW_RADIUS * WINDOW_RADIUS;
        let (under, curve) = cavern.underside(x, z, r, base);
        let (turf, hanging) = if window {
            (None, None)
        } else {
            cavern.ground(x, z, under, curve)
        };
        let pillar = deep.pillars.iter().position(|p| p.holds(x, z));
        let spans = deep
            .planted
            .as_ref()
            .and_then(|p| p.hits(x, z))
            .map(<[Span]>::to_vec)
            .unwrap_or_default();
        Self {
            inside: true,
            under: if window { SLAB_BOTTOM } else { under },
            turf,
            hanging,
            wall: cavern.wall_column(r, angle, base),
            pillar,
            bed: cavern.bed(x, z),
            island: cavern.island(x, z),
            spans,
        }
    }
}

/// The cell of the forest's cavern at `y` (`DEEP_FLOOR_Y` <= y <= `SLAB_TOP`), if it puts one.
pub(crate) fn inverted_cell(column: &Column, y: i32) -> Option<Cell> {
    let deep = deep(column.shape)?;
    let c = column
        .inverted
        .get_or_init(|| InvertedColumn::new(deep, column));
    if !c.inside {
        return None;
    }
    let cavern = &deep.cavern;
    // la Dalle, from its underside up
    if y > c.under {
        let dirt = c.turf == Some(Material::Underturf) && y <= c.under + 2;
        return Some(Cell::Face(if dirt {
            Material::Dirt
        } else {
            Material::Stone(Stone::Slate)
        }));
    }
    if y == c.under {
        if let Some(turf) = c.turf {
            return Some(Cell::Face(turf));
        }
        return Some(Cell::Face(Material::Stone(Stone::Slate)));
    }
    if let Some(wall) = &c.wall {
        if let Some(material) = cavern.wall_cell(wall, column, y) {
            return Some(Cell::Face(material));
        }
    }
    if let Some(p) = c.pillar {
        if let Some(cell) = deep.pillars[p].cell(cavern, column.x, y, column.z) {
            return Some(cell);
        }
    }
    if y <= LAKE_TOP + cavern::ISLAND_HIGHEST {
        if let Some(cell) = cavern.lake_cell(c.bed, c.island, column, y) {
            return Some(cell);
        }
        if y <= LAKE_TOP {
            return None;
        }
    }
    if let Some(material) = span_at(&c.spans, y).and_then(|s| s.what) {
        return Some(Cell::Put(material));
    }
    if y == c.under - 1 {
        if let Some(material) = c.hanging {
            return Some(Cell::Put(material));
        }
    }
    Some(Cell::Air)
}

#[cfg(test)]
mod tests;
