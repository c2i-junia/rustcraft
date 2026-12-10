//! The sky wells: where the worldgen mods lowered the surface of the world, sampled every
//! `SKY_WELL_STEP` blocks. The server asks each pack at load (`WorldgenMods::sky_wells`) and
//! sends them in the answer to a join; the client's light prior reads them before the noises,
//! so that the sky lights a shaft whose upper chunks are not loaded, and the server keeps its
//! animals out of them. A well may carry a veil, which the client draws as a sea of clouds.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};

use crate::world::HIGHEST_SURFACE;
use crate::CHUNK_SIZE;

/// The side of a cell of a well, in blocks.
pub const SKY_WELL_STEP: i32 = 8;

/// The surfaces a pack gave over a box of columns, one per cell of `SKY_WELL_STEP` by
/// `SKY_WELL_STEP` columns.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SkyWell {
    /// The lowest column of its first cell, in blocks.
    pub min: IVec2,
    /// How many cells it has along x and along z.
    pub size: IVec2,
    /// The height of the surface block of each cell, by `cx * size.y + cz`; `KEEP` where the
    /// surface is the engine's.
    pub surfaces: Vec<i16>,
    /// The veil the pack lays over the cells whose surface is under its bottom, if any.
    pub veil: Option<Veil>,
    /// The zones the pack declares (`zones`), in its order.
    pub zones: Vec<crate::world::Zone>,
}

/// A band of clouds a worldgen lays in its well (its `veil`): the client draws a sea of clouds
/// from `bottom` up to about `top` over the cells whose surface is under `bottom`, and a white
/// fog inside it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Veil {
    /// The height of the top of the clouds, in blocks.
    pub top: i16,
    /// The height of their underside, in blocks, under `top`.
    pub bottom: i16,
    /// How many birds fly over it, at most `MOST_BIRDS`.
    pub flock: u16,
}

impl Veil {
    /// The most birds a veil has: a flock flies in a time of the square of its birds, every
    /// frame, so the server cuts a mod's `flock` to it, and the client too.
    pub const MOST_BIRDS: u16 = 256;
    /// The least depth of a veil, `top - bottom`, in blocks: its sea's tops step up to 6 blocks
    /// under `top`, and stay a block over `bottom`.
    pub const LEAST_DEPTH: i16 = 7;
}

impl SkyWell {
    /// A cell whose surface the pack left to the engine.
    pub const KEEP: i16 = i16::MAX;

    /// The well of a pack that lowered no column but declares `zones`: no cell, no veil, so
    /// that its zones reach the clients with the wells all the same.
    pub fn of_zones(zones: Vec<crate::world::Zone>) -> Self {
        Self {
            min: IVec2::ZERO,
            size: IVec2::ZERO,
            surfaces: Vec::new(),
            veil: None,
            zones,
        }
    }

    /// The surface of the column `(x, z)`: none outside the well, or where it keeps the
    /// engine's.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        let cell = (IVec2::new(x, z) - self.min).div_euclid(IVec2::splat(SKY_WELL_STEP));
        if cell.cmplt(IVec2::ZERO).any() || cell.cmpge(self.size).any() {
            return None;
        }
        let height = *self
            .surfaces
            .get((cell.x * self.size.y + cell.y) as usize)?;
        (height != Self::KEEP).then_some(i32::from(height))
    }
}

/// The surface of the column `(x, z)` the wells give: the lowest, or none where none of them
/// changed it.
pub fn well_surface(wells: &[SkyWell], x: i32, z: i32) -> Option<i32> {
    wells.iter().filter_map(|well| well.surface(x, z)).min()
}

/// The zones of all the wells, in their order (`Zones`).
pub fn zones_of(wells: &[SkyWell]) -> crate::world::Zones {
    crate::world::Zones::new(
        wells
            .iter()
            .flat_map(|well| well.zones.iter().copied())
            .collect(),
    )
}

/// Whether the block `at` is under the veil of one of `wells`: in a well that has one, under the
/// top of its clouds. A column of the well whose surface rises over them is not, at its
/// surface. No weather comes through a veil: the lightning strikes nothing under it.
pub fn under_a_veil(wells: &[SkyWell], at: IVec3) -> bool {
    wells.iter().any(|well| {
        well.veil
            .is_some_and(|veil| at.y < i32::from(veil.top) && well.surface(at.x, at.z).is_some())
    })
}

/// How many chunk columns around those of a well count as its own (`WellColumns`): its walls,
/// and the sides of what stands in it, which are seen from the shaft.
pub const WELL_WALL_COLUMNS: i32 = 1;

/// The chunk columns of the sky wells, where a player's reach goes farther up and down than
/// `MAX_VERTICAL_RENDER_DISTANCE` (`ChunkReach::wells`): a shaft is seen from top to bottom.
/// Each column holds the lowest chunk to reach: that of the lowest surface of the wells in it
/// or within `WELL_WALL_COLUMNS` of it. Up, the reach goes to the chunk of `HIGHEST_SURFACE`:
/// above it, only air. Empty without wells; two are equal when they are the same columns.
#[derive(Clone, Default)]
pub struct WellColumns(Option<Arc<WellColumnsInner>>);

struct WellColumnsInner {
    lowest: HashMap<IVec2, i32>,
    /// The box of the columns, along x and z, in chunks.
    min: IVec2,
    max: IVec2,
    /// The columns as a reach from inside the zones that reach (`Zone::reach`) sees them, those
    /// of the zones down to their bottoms, and the highest chunk of those zones: the reach of a
    /// player at or under it (`at_height`).
    deep: Option<(i32, WellColumns)>,
}

impl WellColumns {
    /// The highest chunk a well column reaches.
    pub const TOP: i32 = HIGHEST_SURFACE.div_euclid(CHUNK_SIZE);

    pub fn of(wells: &[SkyWell]) -> Self {
        let lowest = Self::lowest_of(wells);
        let reaching: Vec<&crate::world::Zone> = wells
            .iter()
            .flat_map(|well| &well.zones)
            .filter(|zone| zone.reach)
            .collect();
        let deep = (!reaching.is_empty()).then(|| {
            let mut deeper = lowest.clone();
            for zone in &reaching {
                let floor = zone.bottom.div_euclid(CHUNK_SIZE);
                for column in zone.chunk_columns() {
                    let low = deeper.entry(column).or_insert(floor);
                    *low = (*low).min(floor);
                }
            }
            let top = reaching
                .iter()
                .map(|zone| zone.top.div_euclid(CHUNK_SIZE))
                .max()
                .expect("a zone at least");
            (top, Self::from_lowest(deeper, None))
        });
        Self::from_lowest(lowest, deep)
    }

    /// The columns `wells` lowered, each with its lowest chunk.
    fn lowest_of(wells: &[SkyWell]) -> HashMap<IVec2, i32> {
        let mut lowest: HashMap<IVec2, i32> = HashMap::new();
        for well in wells {
            for cx in 0..well.size.x {
                for cz in 0..well.size.y {
                    let surface = well.surfaces[(cx * well.size.y + cz) as usize];
                    if surface == SkyWell::KEEP {
                        continue;
                    }
                    let floor = i32::from(surface).div_euclid(CHUNK_SIZE);
                    let cell = well.min + IVec2::new(cx, cz) * SKY_WELL_STEP;
                    let column = cell.div_euclid(IVec2::splat(CHUNK_SIZE));
                    for dx in -WELL_WALL_COLUMNS..=WELL_WALL_COLUMNS {
                        for dz in -WELL_WALL_COLUMNS..=WELL_WALL_COLUMNS {
                            let low = lowest.entry(column + IVec2::new(dx, dz)).or_insert(floor);
                            *low = (*low).min(floor);
                        }
                    }
                }
            }
        }
        lowest
    }

    fn from_lowest(lowest: HashMap<IVec2, i32>, deep: Option<(i32, WellColumns)>) -> Self {
        let min = lowest.keys().copied().reduce(IVec2::min);
        let max = lowest.keys().copied().reduce(IVec2::max);
        match (min, max) {
            (Some(min), Some(max)) => Self(Some(Arc::new(WellColumnsInner {
                lowest,
                min,
                max,
                deep,
            }))),
            _ => Self(None),
        }
    }

    /// The columns as a reach centred at the height `chunk_y` (in chunks) sees them: those of
    /// the zones that reach too, down to their bottoms, at or under the top of those zones
    /// (`Zone::reach`); else the wells' alone.
    pub fn at_height(&self, chunk_y: i32) -> WellColumns {
        match self.0.as_ref().and_then(|inner| inner.deep.as_ref()) {
            Some((top, deep)) if chunk_y <= *top => deep.clone(),
            _ => self.clone(),
        }
    }

    /// Whether some column lies within `horizontal` chunks of the chunk `center`, along x and z.
    pub fn near(&self, center: IVec3, horizontal: i32) -> bool {
        self.0.as_ref().is_some_and(|inner| {
            let center = center.xz();
            (center + horizontal).cmpge(inner.min).all()
                && (center - horizontal).cmple(inner.max).all()
        })
    }

    /// Whether the chunk `chunk` is in a well column, between its lowest chunk and `TOP`.
    pub fn holds(&self, chunk: IVec3) -> bool {
        self.0.as_ref().is_some_and(|inner| {
            chunk.y <= Self::TOP
                && inner
                    .lowest
                    .get(&chunk.xz())
                    .is_some_and(|&lowest| chunk.y >= lowest)
        })
    }

    /// The columns, each with its lowest chunk, in no order.
    pub fn columns(&self) -> impl Iterator<Item = (IVec2, i32)> + '_ {
        self.0.iter().flat_map(|inner| {
            inner
                .lowest
                .iter()
                .map(|(column, lowest)| (*column, *lowest))
        })
    }
}

impl PartialEq for WellColumns {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Eq for WellColumns {}

impl std::fmt::Debug for WellColumns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(inner) => write!(f, "WellColumns({} columns)", inner.lowest.len()),
            None => write!(f, "WellColumns(none)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_well_columns_reach_the_lowest_surface_around_them_and_no_higher_than_the_top() {
        // One cell lowered to -256 in the chunk column (1, 0); its neighbours keep the engine's
        let mut surfaces = vec![SkyWell::KEEP; 16];
        surfaces[2 * 4 + 1] = -256;
        let well = SkyWell {
            zones: Vec::new(),
            min: IVec2::ZERO,
            size: IVec2::new(4, 4),
            surfaces,
            veil: None,
        };
        let columns = WellColumns::of(&[well]);
        assert!(columns.holds(IVec3::new(1, -16, 0)));
        assert!(!columns.holds(IVec3::new(1, -17, 0)));
        // Its walls, a column around, too
        assert!(columns.holds(IVec3::new(2, -16, 1)));
        assert!(columns.holds(IVec3::new(0, -16, -1)));
        assert!(!columns.holds(IVec3::new(3, -16, 0)));
        assert!(columns.holds(IVec3::new(1, WellColumns::TOP, 0)));
        assert!(!columns.holds(IVec3::new(1, WellColumns::TOP + 1, 0)));
        assert_eq!(columns.columns().count(), 9);
        assert!(columns.near(IVec3::new(5, 0, 0), 3));
        assert!(!columns.near(IVec3::new(6, 0, 0), 3));
        assert!(!WellColumns::of(&[]).holds(IVec3::new(1, -16, 0)));
        assert_eq!(columns, columns.clone());
        assert_ne!(columns, WellColumns::default());
    }

    #[test]
    fn from_inside_a_zone_that_reaches_its_columns_reach_its_bottom() {
        // the cell lowered to -256 in the chunk column (1, 0), and a zone that reaches from
        // -816 to -392 round (16, 8), 12 wide: the chunk columns (0, 0) and (1, 0)
        let mut surfaces = vec![SkyWell::KEEP; 16];
        surfaces[2 * 4 + 1] = -256;
        let zone = crate::world::Zone {
            centre: IVec2::new(16, 8),
            radius: 6,
            bottom: -816,
            top: -392,
            gravity: None,
            reach: true,
            look: None,
        };
        let well = SkyWell {
            zones: vec![zone],
            min: IVec2::ZERO,
            size: IVec2::new(4, 4),
            surfaces,
            veil: None,
        };
        let columns = WellColumns::of(&[well]);
        // over the zone's top chunk (-25), the well's alone
        for over in [
            columns.clone(),
            columns.at_height(-24),
            columns.at_height(10),
        ] {
            assert!(over.holds(IVec3::new(1, -16, 0)));
            assert!(!over.holds(IVec3::new(1, -17, 0)));
            assert_eq!(over, columns);
        }
        // at or under it, down to the zone's bottom chunk (-51) in its columns
        let deep = columns.at_height(-25);
        assert_ne!(deep, columns);
        assert!(deep.holds(IVec3::new(1, -51, 0)));
        assert!(!deep.holds(IVec3::new(1, -52, 0)));
        assert!(deep.holds(IVec3::new(0, -51, 0)));
        assert!(!deep.holds(IVec3::new(2, -51, 0)));
        // the well's walls still reach the well's own lowest
        assert!(deep.holds(IVec3::new(2, -16, 1)));
        assert!(!deep.holds(IVec3::new(2, -17, 1)));
        assert_eq!(columns.at_height(-40), deep);
    }

    #[test]
    fn what_lies_under_the_top_of_a_veil_in_its_well_is_under_it() {
        // a well of 2 by 1 cells: the first lowered to -200, the second keeping the engine's
        let well = |veil| SkyWell {
            zones: Vec::new(),
            min: IVec2::ZERO,
            size: IVec2::new(2, 1),
            surfaces: vec![-200, SkyWell::KEEP],
            veil,
        };
        let veil = Veil {
            top: -30,
            bottom: -90,
            flock: 0,
        };
        let wells = [well(Some(veil))];
        assert!(under_a_veil(&wells, IVec3::new(3, -200, 3)));
        assert!(under_a_veil(&wells, IVec3::new(3, -31, 3)));
        assert!(!under_a_veil(&wells, IVec3::new(3, -30, 3)));
        // beside the well, or over a cell it keeps, the sky is open
        assert!(!under_a_veil(&wells, IVec3::new(-5, -200, 3)));
        assert!(!under_a_veil(&wells, IVec3::new(12, -200, 3)));
        // a well without a veil has none
        assert!(!under_a_veil(&[well(None)], IVec3::new(3, -200, 3)));
    }

    #[test]
    fn a_well_gives_the_surface_of_its_cells_and_none_outside_or_where_it_keeps() {
        let well = SkyWell {
            zones: Vec::new(),
            min: IVec2::new(-16, 8),
            size: IVec2::new(2, 3),
            surfaces: vec![-256, SkyWell::KEEP, 65, -40, -41, -42],
            veil: None,
        };
        assert_eq!(well.surface(-16, 8), Some(-256));
        assert_eq!(well.surface(-9, 15), Some(-256));
        assert_eq!(well.surface(-16, 16), None);
        assert_eq!(well.surface(-16, 24), Some(65));
        assert_eq!(well.surface(-1, 31), Some(-42));
        assert_eq!(
            [
                well.surface(-17, 8),
                well.surface(0, 8),
                well.surface(-16, 32)
            ],
            [None; 3]
        );
        let lower = SkyWell {
            surfaces: vec![-300; 6],
            ..well.clone()
        };
        assert_eq!(well_surface(&[well, lower], -8, 8), Some(-300));
    }
}
