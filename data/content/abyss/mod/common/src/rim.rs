//! The Rim, y >= 0: tiers stepping back 4 blocks every 6, from the lip up to the mouth and on
//! up the hills. It only carves and faces what the engine made.

use crate::{
    Cell, Column, Material, LIP_RADIUS, LIQUID_MARGIN, MOUTH_MAX, REGION_TOP, TIER_HEIGHT,
    TIER_WIDTH,
};

/// The radius of the Rim's air at `y` (y >= 0).
pub fn rim_radius(y: i32) -> i32 {
    (LIP_RADIUS + TIER_WIDTH * (y.div_euclid(TIER_HEIGHT) + 1)).min(MOUTH_MAX)
}

/// Whether the Rim carves the cell at `y` of the column to air.
pub(crate) fn rim_air(column: &Column, y: i32) -> bool {
    (0..=REGION_TOP).contains(&y) && column.within(rim_radius(y))
}

/// A cell of the Rim (0 <= y <= `REGION_TOP`): a tread's top block is turf, a riser's block
/// limestone, and the engine's liquids within `LIQUID_MARGIN` of the air become limestone. The
/// air of the rows above is wider (the radius grows with `y`), so the margin is taken from the
/// widest air of the `LIQUID_MARGIN` rows above.
pub(crate) fn rim_cell(column: &Column, y: i32) -> Cell {
    let radius = rim_radius(y);
    if column.within(radius) {
        Cell::Air
    } else if rim_air(column, y + 1) {
        Cell::Face(Material::Turf)
    } else if column.within(radius + 1) {
        Cell::Face(Material::Limestone)
    } else if column.within(rim_radius((y + LIQUID_MARGIN).min(REGION_TOP)) + LIQUID_MARGIN) {
        Cell::Dam
    } else {
        Cell::Keep
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn the_rim_steps_back_four_blocks_every_six() {
        use {Cell::*, Material::*};
        assert_eq!(
            (
                rim_radius(0),
                rim_radius(5),
                rim_radius(6),
                rim_radius(66),
                rim_radius(71)
            ),
            (156, 156, 160, 200, 200)
        );
        assert_eq!(
            (rim_radius(72), rim_radius(114), rim_radius(250)),
            (204, 232, 232)
        );
        assert_eq!(
            [at(199, 70), at(200, 70), at(200, 71), at(200, 72)],
            [Air, Face(Limestone), Face(Turf), Air]
        );
        // dammed 4 blocks out from the widest air of the 4 rows above: that of y 74 for y 70
        assert_eq!([at(201, 70), at(207, 70), at(208, 70)], [Dam, Dam, Keep]);
        assert_eq!([at(163, 5), at(164, 5)], [Dam, Keep]);
        assert_eq!(
            [at(155, 0), at(156, 0), at(155, -1), at(0, -1)],
            [Air, Face(Limestone), Face(Turf), Air]
        );
        // the Rim's rule wins over the wall's skin at y -1; the lip's air is dammed 4 blocks down too
        assert_eq!(
            [at(157, -2), at(159, -4), at(160, -5), at(161, -2)],
            [Dam, Dam, Dam, Keep]
        );
        assert_eq!(
            [at(231, 200), at(236, 200), at(0, 255), at(0, 256)],
            [Air, Keep, Air, Keep]
        );
    }
}
