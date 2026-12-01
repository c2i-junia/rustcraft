//! The Hanging Woods, `FLOOR_Y` <= y < 0: the ledges, bridges and galleries of Act I on the
//! wall, down to a lake on a rootstone floor.

use crate::galleries::{gallery_air, gallery_amber, gallery_skin};
use crate::ledges::ledge_cell;
use crate::needles::needle_cell;
use crate::rivers::river_cell;
use crate::traces::{in_headroom, trace_cell, vire_cell};
use crate::wall::wall_cell;
use crate::{Cell, Column, Material, FLOOR_Y, LAKE_TOP};

/// A cell of the shape without what hangs or grows in its air: `woods_cell`; the needles in the
/// shaft's air, in its lake and in the rivers' curtains (which never replace their rock), but
/// in the Vire's headroom; then the arch and the Bornes (`trace_cell`).
pub(crate) fn bare_cell(column: &Column, y: i32) -> Cell {
    let cell = woods_cell(column, y);
    let cell = if column.needles.is_empty()
        || !matches!(
            cell,
            Cell::Air | Cell::Put(Material::Water | Material::Cascade)
        )
        || in_headroom(column, y)
    {
        cell
    } else {
        needle_cell(column, y).unwrap_or(cell)
    };
    trace_cell(column, y, cell)
}

/// The wall's cell with the rivers' over it, or else the Vire's (a river's dam excepted, which
/// the Vire may face or carve), and under y 0 the ledges and their bridges, put
/// over the shaft's air (and the curtains) and into the wall's skin; then the amber of the
/// chambers and the galleries' air, in the rock as in the shaft; the floor and the lake in the
/// shaft's air; and the galleries' skin of rootstone in the rock.
fn woods_cell(column: &Column, y: i32) -> Cell {
    let wall = wall_cell(column, y);
    let wall = match river_cell(column, y, wall) {
        Some(Cell::Dam) => vire_cell(column, y, Cell::Dam),
        Some(river) => river,
        None => vire_cell(column, y, wall),
    };
    if y >= 0 {
        return wall;
    }
    if !column.ledges.is_empty() {
        if let Some(cell) = ledge_cell(column, y, column.radius(y)) {
            return cell;
        }
    }
    if gallery_amber(&column.galleries, y) {
        Cell::Put(Material::Amber)
    } else if gallery_air(&column.galleries, y) {
        Cell::Air
    } else {
        match wall {
            Cell::Air if y == FLOOR_Y => Cell::Put(Material::Rootstone),
            Cell::Air if y <= LAKE_TOP => Cell::Put(Material::Water),
            Cell::Dam | Cell::Keep if gallery_skin(&column.galleries, y) => {
                Cell::Face(Material::Rootstone)
            }
            _ => wall,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn the_bottom_is_a_lake_four_deep_on_rootstone() {
        use {Cell::*, Material::*};
        assert_eq!(
            [
                cell(0, -251, 0),
                cell(0, -252, 0),
                cell(0, -255, 0),
                cell(0, -256, 0),
                cell(0, -257, 0)
            ],
            [Air, Put(Water), Put(Water), Put(Rootstone), Keep]
        );
        // the lake reaches the wall's skin
        let shape = tested();
        for k in 0..12 {
            let angle = k as f32 * std::f32::consts::TAU / 12.0;
            let rw = wall_radius(shape, -254, angle);
            for t in (rw - 6.0) as i32..(rw + 6.0) as i32 {
                let (x, z) = (
                    (t as f32 * angle.cos()).round() as i32,
                    (t as f32 * angle.sin()).round() as i32,
                );
                let c = column(shape, x, z, TEST_GROUND);
                let own = wall_radius(shape, -254, c.angle);
                let here = c.cell(-254);
                if c.r < own {
                    assert_eq!(here, Put(Water), "({x}, -254, {z})");
                } else if c.r < own + SKIN as f32 {
                    assert!(
                        matches!(here, Face(Stone(_) | Moss)),
                        "({x}, -254, {z}): {here:?}"
                    );
                }
            }
        }
    }
}
