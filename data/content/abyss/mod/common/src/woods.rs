//! The Hanging Woods, `FLOOR_Y` <= y < 0: a wavering wall under 4 blocks of rootstone, down
//! to a lake on a rootstone floor.

use crate::rim::{rim_air, rim_radius};
use crate::{Cell, Column, Material, Site, FLOOR_Y, LAKE_TOP, LIQUID_MARGIN, WAVER};

/// How thick the rootstone over the wall is.
const SKIN: f32 = 4.0;
/// How far the wall moves within `LIQUID_MARGIN` blocks of a cell, at most: 0.75 a block up or
/// down (0.08 of its narrowing, 0.5 of its waver growing under the lip, 0.17 of its phases),
/// 0.43 a block around (the waver's 3 and 7 turns at radius 130), so 3 + 1.7. The engine's
/// liquids are dammed that far beyond the skin.
const WALL_DRIFT: f32 = 5.0;

/// The radius of the wall at `y` (y < 0) and the world angle `angle`: 152 at y 0, 150 at y -128,
/// 140 at y -256, linear between, and a waver that grows over the 24 blocks under the lip.
pub fn wall_radius(site: &Site, y: i32, angle: f32) -> f32 {
    let y = y as f32;
    let base = if y >= -128.0 {
        152.0 + y * 2.0 / 128.0
    } else {
        150.0 + (y + 128.0) * 10.0 / 128.0
    };
    let [p0, p1] = site.phases;
    let waver =
        0.6 * (3.0 * angle + p0 + y / 97.0).sin() + 0.4 * (7.0 * angle + p1 - y / 53.0).sin();
    base + WAVER * (-y / 24.0).min(1.0) * waver
}

/// A cell of the Hanging Woods (`FLOOR_Y` <= y < 0).
pub(crate) fn woods_cell(column: &Column, y: i32) -> Cell {
    let wall = wall_radius(column.site, y, column.angle);
    if column.r < wall {
        if y == FLOOR_Y {
            Cell::Put(Material::Rootstone)
        } else if y <= LAKE_TOP {
            Cell::Put(Material::Water)
        } else {
            Cell::Air
        }
    } else if y == -1 && rim_air(column, 0) {
        // the lip's tread, asked before the wall's skin
        Cell::Face(Material::Turf)
    } else if column.r < wall + SKIN {
        Cell::Face(Material::Rootstone)
    } else if y >= -LIQUID_MARGIN && column.within(rim_radius(0) + LIQUID_MARGIN) {
        // the engine's liquids within `LIQUID_MARGIN` under the lip's air
        Cell::Dam
    } else if column.r < wall + SKIN + WALL_DRIFT {
        // and within `LIQUID_MARGIN` of the air of the wall nearby, which the skin of this
        // cell's wall alone does not keep
        Cell::Dam
    } else {
        Cell::Keep
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn the_wall_of_the_woods_narrows_and_wavers_under_four_blocks_of_rootstone() {
        use {Cell::*, Material::*};
        assert!((wall_radius(&TEST, -128, 0.0) - 146.21).abs() < 0.05);
        assert!((wall_radius(&TEST, -256, 0.0) - 131.77).abs() < 0.05);
        assert!((wall_radius(&TEST, -1, 0.0) - 152.0).abs() < 0.6); // the waver grows from the lip
        assert_eq!(
            [
                at(0, -128),
                at(146, -128),
                at(147, -128),
                at(149, -128),
                at(152, -128),
                at(156, -128)
            ],
            [Air, Air, Face(Rootstone), Face(Rootstone), Dam, Keep]
        );
    }

    #[test]
    fn the_bottom_is_a_lake_four_deep_on_rootstone() {
        use {Cell::*, Material::*};
        assert_eq!(
            [
                at(0, -251),
                at(0, -252),
                at(0, -255),
                at(0, -256),
                at(0, -257)
            ],
            [Air, Put(Water), Put(Water), Put(Rootstone), Keep]
        );
        assert_eq!(
            [at(131, -254), at(133, -254)],
            [Put(Water), Face(Rootstone)]
        );
    }
}
