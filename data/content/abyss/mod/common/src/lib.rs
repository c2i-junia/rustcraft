//! The shape of the Abyss, a pure function of the seed.

mod chunk;
mod flora;
mod galleries;
mod ledges;
mod rim;
mod site;
mod woods;

pub use chunk::*;
pub use galleries::*;
pub use ledges::*;
pub use rim::*;
pub use site::*;
pub use woods::*;

/// The world above and below the lip: radii compared on whole blocks, `dx² + dz² < R²`.
pub const TIER_HEIGHT: i32 = 6;
pub const TIER_WIDTH: i32 = 4;
pub const LIP_RADIUS: i32 = 152;
pub const MOUTH_MAX: i32 = 232;
pub const VOID_RADIUS: i32 = 90;
pub const REACH: i32 = 320;
pub const FLOOR_Y: i32 = -256;
pub const LAKE_TOP: i32 = -252;
pub const GALLERY_TOP: i32 = -72;
pub const REGION_TOP: i32 = 255;
pub const WAVER: f32 = 12.0;
/// No engine liquid is left within this many blocks of the shaft's air: a generated chunk
/// schedules no flow, so a lake cut open would stand still until touched.
pub const LIQUID_MARGIN: i32 = 4;
pub const LEDGE_TOPS: [i32; 6] = [-24, -64, -104, -144, -184, -224];
pub const BRIDGE_RADIUS: i32 = 108;

/// What the shaft puts in a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Material {
    Limestone,
    Turf,
    Rootstone,
    Root,
    Leaves,
    Liana,
    HangingRoots,
    Amber,
    Water,
}

/// What becomes of a cell the engine generated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    /// Out of the shaft: what the engine made.
    Keep,
    /// What the engine made, but limestone where it made a liquid.
    Dam,
    Air,
    /// Over what the engine made, air excepted, which stays air (liquids are replaced).
    Face(Material),
    /// Whatever the engine made.
    Put(Material),
}

/// A column of the world seen from the site: what every cell of it needs, worked out once.
pub struct Column<'a> {
    pub(crate) site: &'a Site,
    /// The world column.
    pub(crate) x: i32,
    pub(crate) z: i32,
    /// The squared distance to the centre column, in whole blocks.
    pub(crate) r2: i64,
    /// The distance to the centre column.
    pub(crate) r: f32,
    /// The world angle `atan2(dz, dx)`.
    pub(crate) angle: f32,
    /// How far along the arc, at this radius, the column is from the ray of the nearest ramp,
    /// signed (positive turning with the angle).
    pub(crate) ramp_arc: f32,
    /// Whether the column is on the ray of a waterfall: the square of the column meets the ray.
    pub(crate) on_fall: bool,
    /// On a waterfall's ray near the wall, the narrowest the wall is from the lip down to each
    /// level (`woods::fall_walls`), worked out at the first cell under the lip that asks.
    pub(crate) fall_walls: std::cell::OnceCell<Option<[f32; woods::FALL_LEVELS]>>,
    /// On a waterfall's ray, the y its water stops over: its basin's, or the lake's top.
    pub(crate) fall_end: i32,
    /// How far the column is from the ray of the nearest fall.
    pub(crate) fall_side: f32,
    /// The ledges, bridges and basins whose plan holds the column.
    pub(crate) ledges: ledges::LedgeHits,
    /// The galleries whose plan holds the column.
    pub(crate) galleries: Vec<galleries::GalleryHit>,
    /// The runs of the hanging forest under the column's ledges and bridges (`flora::runs`),
    /// worked out at the first cell near them that asks.
    pub(crate) flora: std::cell::OnceCell<Vec<flora::Run>>,
}

pub fn column(site: &Site, x: i32, z: i32) -> Column<'_> {
    let (dx, dz) = (
        i64::from(x) - i64::from(site.x),
        i64::from(z) - i64::from(site.z),
    );
    let r2 = dx * dx + dz * dz;
    let r = (r2 as f64).sqrt() as f32;
    let angle = (dz as f32).atan2(dx as f32);
    let on_fall = rim::on_fall(site, r, angle);
    let plan = ledges::plan(site);
    let fall_ray = rim::nearest_fall(site, angle);
    let fall = ((fall_ray - rim::fall_angle(site, 0)) / (std::f32::consts::TAU / 4.0))
        .round()
        .rem_euclid(4.0) as usize;
    Column {
        fall_end: plan.fall_ends[fall],
        fall_side: (r * (angle - fall_ray).sin()).abs(),
        ledges: ledges::ledge_hits(&plan, dx as f32, dz as f32, r, angle),
        galleries: galleries::gallery_hits(&plan.galleries, x, z),
        site,
        x,
        z,
        r2,
        r,
        angle,
        ramp_arc: rim::ramp_arc(site, r, angle),
        on_fall,
        fall_walls: std::cell::OnceCell::new(),
        flora: std::cell::OnceCell::new(),
    }
}

impl Column<'_> {
    /// Whether the column is nearer the centre than `radius`, on whole blocks.
    pub(crate) fn within(&self, radius: i32) -> bool {
        self.r2 < i64::from(radius) * i64::from(radius)
    }

    pub fn cell(&self, y: i32) -> Cell {
        if !(FLOOR_Y..=REGION_TOP).contains(&y) {
            Cell::Keep
        } else if y >= 0 {
            rim::rim_cell(self, y)
        } else {
            woods::woods_cell(self, y)
        }
    }

    /// The highest cell at or under `engine_surface` that hides the sky (not `Air`, and no
    /// `Water`, `Leaves`, `Liana` or `HangingRoots`, faced or put), when it is lower than
    /// `engine_surface`.
    pub fn surface(&self, engine_surface: i32) -> Option<i32> {
        use Material::*;
        let hides = |cell: Cell| match cell {
            Cell::Air => false,
            Cell::Face(m) | Cell::Put(m) => !matches!(m, Water | Leaves | Liana | HangingRoots),
            Cell::Keep | Cell::Dam => true,
        };
        // under the floor every cell is `Keep`, so the search ends there at the latest
        let y = (FLOOR_Y - 1..=engine_surface)
            .rev()
            .find(|&y| hides(self.cell(y)))?;
        (y < engine_surface).then_some(y)
    }
}

pub fn cell(site: &Site, x: i32, y: i32, z: i32) -> Cell {
    column(site, x, z).cell(y)
}

#[cfg(test)]
/// Centred on the origin, its +x axis 62.5 degrees from ramp 0: clear of every ramp (45 k),
/// waterfall (22.5 + 90 k) and ledge (40 m) by 17.5 degrees or more.
pub const TEST: Site = Site {
    x: 0,
    z: 0,
    phases: [0.0, 0.0],
    turn: -1.0908,
};
#[cfg(test)]
pub const PALETTE: Palette = Palette {
    air: 0xFFFF,
    water: 1,
    lava: 2,
    limestone: 3,
    turf: 4,
    rootstone: 5,
    root: 6,
    leaves: 7,
    liana: 8,
    hanging_roots: 9,
    amber: 10,
    soft: BlockSet::EMPTY,
    submerged: BlockSet::EMPTY,
};
#[cfg(test)]
fn at(dx: i32, y: i32) -> Cell {
    cell(&TEST, dx, y, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_surface_of_a_column_is_where_the_sky_stops() {
        let s = |dx, engine| column(&TEST, dx, 0).surface(engine);
        assert_eq!(
            [s(0, 70), s(199, 76), s(204, 70), s(240, 70)],
            [Some(-256), Some(65), None, None]
        );
    }

    #[test]
    fn no_cell_left_to_the_engine_is_within_four_blocks_of_the_air() {
        // from 24 columns around, every cell `Keep` has no air within 4 along x, y or z, nor
        // along the diagonals of the planes through y: the engine's liquids there stay still
        // the galleries, under `GALLERY_TOP` where the engine's world is whole bedrock, are
        // carved in the rock with no margin: only the shaft's own air counts
        let air = |x: i32, y: i32, z: i32| {
            let c = column(&TEST, x, z);
            c.cell(y) == Cell::Air
                && (y > GALLERY_TOP || c.r < wall_radius(&TEST, y.min(-1), c.angle))
        };
        let steps: Vec<(i32, i32, i32)> = (1..=LIQUID_MARGIN)
            .flat_map(|d| {
                [
                    (d, 0, 0),
                    (0, d, 0),
                    (0, 0, d),
                    (d, d, 0),
                    (d, -d, 0),
                    (0, d, d),
                    (0, d, -d),
                ]
            })
            .flat_map(|(a, b, c)| [(a, b, c), (-a, -b, -c)])
            .collect();
        for k in 0..24 {
            let angle = k as f32 * std::f32::consts::TAU / 24.0;
            for r in 140..=240 {
                let (x, z) = (
                    (r as f32 * angle.cos()).round() as i32,
                    (r as f32 * angle.sin()).round() as i32,
                );
                let column = column(&TEST, x, z);
                for y in FLOOR_Y..=REGION_TOP {
                    if column.cell(y) != Cell::Keep {
                        continue;
                    }
                    for &(dx, dy, dz) in &steps {
                        assert!(
                            !air(x + dx, y + dy, z + dz),
                            "({x}, {y}, {z}) is kept, and ({}, {}, {}) is air",
                            x + dx,
                            y + dy,
                            z + dz
                        );
                    }
                }
            }
        }
    }
}
