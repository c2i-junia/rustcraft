//! The sky wells: where the worldgen mods lowered the surface of the world, sampled every
//! `SKY_WELL_STEP` blocks. The server asks each pack at load (`WorldgenMods::sky_wells`) and
//! sends them in the answer to a join; the client's light prior reads them before the noises,
//! so that the sky lights a shaft whose upper chunks are not loaded, and the server keeps its
//! animals out of them.

use bevy::math::IVec2;
use serde::{Deserialize, Serialize};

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
}

impl SkyWell {
    /// A cell whose surface the pack left to the engine.
    pub const KEEP: i16 = i16::MAX;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_well_gives_the_surface_of_its_cells_and_none_outside_or_where_it_keeps() {
        let well = SkyWell {
            min: IVec2::new(-16, 8),
            size: IVec2::new(2, 3),
            surfaces: vec![-256, SkyWell::KEEP, 65, -40, -41, -42],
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
