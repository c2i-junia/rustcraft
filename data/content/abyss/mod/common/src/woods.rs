//! The Hanging Woods, `FLOOR_Y` <= y < 0: a wavering wall under 4 blocks of rootstone, down
//! to a lake on a rootstone floor.

use crate::flora::flora_cell;
use crate::galleries::{gallery_air, gallery_amber, gallery_skin};
use crate::ledges::ledge_cell;
use crate::rim::{nearest_fall, rim_air, rim_radius};
use crate::{Cell, Column, Material, Site, FLOOR_Y, LAKE_TOP, LIQUID_MARGIN, WAVER};

/// How thick the rootstone over the wall is.
pub(crate) const SKIN: f32 = 4.0;
/// How far the engine's liquids are dammed beyond the skin, so that none is within
/// `LIQUID_MARGIN` of the air of the wall at a nearby cell. The wall's radius changes by at most
/// 0.75 a block in y (0.08 of its narrowing, 0.5 of its waver growing under the lip, 0.17 of its
/// phases) and 0.43 a block around it (the waver's 3 and 7 turns at radius 130). Over the 4
/// blocks of the margin, up and around at once, that is 3 + 1.72 = 4.72 blocks: 5 leaves 0.28
/// of slack. It covers the wall's own air only: whatever else is carved under the lip (ledges
/// add rock and need none of it) must dam its own surroundings.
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

/// How far in from the wall's face a waterfall's water reaches: a block, the most two
/// neighbouring columns of a ray differ in radius, and 0.3, the most the wall moves between
/// the ray and a column of it, so that every level of the fall has a cell against the face.
pub(crate) const FALL_DEPTH: f32 = 1.5;
/// The narrowest the wall gets: 140 at the floor, less the waver.
const WALL_LEAST: f32 = 140.0 - WAVER;

/// The levels of a fall's walls, indexed `-y`: from the lip's y -1 down to `LAKE_TOP`.
pub(crate) const FALL_LEVELS: usize = (1 - LAKE_TOP) as usize;

/// For a column of a waterfall's ray near enough the wall to hold its water, the narrowest the
/// wall is on the ray from y -1 down to each level (indexed `-y`); `None` for any other column.
/// Worked out once per column (`Column::fall_walls`), not once per cell.
pub(crate) fn fall_walls(site: &Site, r: f32, angle: f32) -> Option<[f32; FALL_LEVELS]> {
    if r + FALL_DEPTH < WALL_LEAST {
        return None;
    }
    let ray = nearest_fall(site, angle);
    let mut walls = [f32::INFINITY; FALL_LEVELS];
    for depth in 1..FALL_LEVELS {
        walls[depth] = walls[depth - 1].min(wall_radius(site, -(depth as i32), ray));
    }
    Some(walls)
}

/// Whether the cell at `y` (`LAKE_TOP` < y < 0), on the ray of a waterfall and in the shaft's
/// air, is its water under the lip. The fall follows the wall's face at the fall's own angle:
/// its water is the air within `FALL_DEPTH` of the face; where the wall steps out on the way
/// down, every cell out from the face above to the face here, which the water above rests on;
/// where it steps in, the cells over the face below, so that each level is joined to the next
/// by a face. So it is never in the rock, each source is on water or on a block, and it runs
/// to the lake. That is the air within `FALL_DEPTH` of the narrowest the wall is, on the ray,
/// from `y - 1` up to the lip; one wall for the whole ray, so that the water is the outer end
/// of the ray's air at each level, with no air between it and the rock.
pub(crate) fn under_lip_fall(column: &Column, y: i32) -> bool {
    column
        .fall_walls
        .get_or_init(|| fall_walls(column.site, column.r, column.angle))
        .is_some_and(|walls| walls[(1 - y) as usize] <= column.r + FALL_DEPTH)
}

/// How far from a fall's ray a gallery carves no air over the fall's end, so that the fall's
/// water and the cells beside it keep the wall's rock: 1 block beyond a column of the ray.
const FALL_CLEAR: f32 = FALL_DEPTH + 1.0;

/// Whether the cell at `y` is within `FALL_CLEAR` of a fall's ray, over its end, and no
/// farther out than a block into the wall at `wall`, its radius at `y`.
fn beside_fall(column: &Column, y: i32, wall: f32) -> bool {
    column.fall_side <= FALL_CLEAR && y > column.fall_end && column.r < wall + 1.0
}

/// A cell of the Hanging Woods (`FLOOR_Y` <= y < 0): its bare shape, then the hanging forest
/// in the air under the ledges and bridges, and the amber of their undersides.
pub(crate) fn woods_cell(column: &Column, y: i32) -> Cell {
    let bare = bare_cell(column, y);
    flora_cell(column, y, bare).unwrap_or(bare)
}

/// A cell of the Hanging Woods without its forest. The ledges, their bridges and the basins
/// of the falls are put first, over the shaft's air and into the wall's skin; then a fall's
/// water, down to its basin or the lake; then the amber of the chambers and the galleries'
/// air, in the rock as in the shaft.
pub(crate) fn bare_cell(column: &Column, y: i32) -> Cell {
    let wall = wall_radius(column.site, y, column.angle);
    if let Some(cell) = ledge_cell(column, y, wall) {
        return cell;
    }
    if column.r < wall && column.on_fall && y > column.fall_end && under_lip_fall(column, y) {
        Cell::Put(Material::Water)
    } else if gallery_amber(&column.galleries, y) {
        Cell::Put(Material::Amber)
    } else if gallery_air(&column.galleries, y) && !beside_fall(column, y, wall) {
        Cell::Air
    } else if column.r < wall {
        if y == FLOOR_Y {
            Cell::Put(Material::Rootstone)
        } else if y <= LAKE_TOP {
            Cell::Put(Material::Water)
        } else {
            Cell::Air
        }
    } else if y == -1 && rim_air(column, 0) {
        // the lip's tread, asked before the wall's skin, and the waterfall's groove across it
        if column.on_fall {
            Cell::Put(Material::Water)
        } else {
            Cell::Face(Material::Turf)
        }
    } else if column.r < wall + SKIN || gallery_skin(&column.galleries, y) {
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
