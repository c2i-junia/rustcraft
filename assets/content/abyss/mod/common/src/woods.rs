//! The Hanging Woods, `FLOOR_Y` <= y < 0: the galleries of Act I behind the wall, down to the
//! Lagoon on the floor of the shaft.

use crate::basins::basin_cell;
use crate::galleries::{gallery_air, gallery_amber, gallery_skin};
use crate::lagoon::{cover, floor_cell};
use crate::needles::needle_cell;
use crate::rivers::river_cell;
use crate::traces::{in_headroom, trace_cell, vire_cell};
use crate::wall::wall_cell;
use crate::{Cell, Column, Material};

/// A cell of the shape without what hangs or grows in its air: `woods_cell`; the needles in the
/// shaft's air, in the Lagoon's water and in the rivers' curtains (which never replace their
/// rock), but in the Vire's headroom; the plants on the Lagoon's grass (`cover`); then the arch
/// and the Bornes (`trace_cell`).
pub(crate) fn bare_cell(column: &Column, y: i32) -> Cell {
    let cell = woods_cell(column, y);
    let cell = if column.needles.is_empty()
        || !matches!(
            cell,
            Cell::Air | Cell::Put(Material::Water | Material::Falls)
        )
        || in_headroom(column, y)
    {
        cell
    } else {
        needle_cell(column, y).unwrap_or(cell)
    };
    let cell = match cell {
        Cell::Air => cover(column, y).map_or(cell, Cell::Put),
        _ => cell,
    };
    trace_cell(column, y, cell)
}

/// The wall's cell with the rivers' over it, or else the Vire's (a river's dam excepted, which
/// the Vire may face or carve), and under y 0 the amber of the chambers and the galleries' air,
/// in the rock as in the shaft; the Lagoon's ground and water in the shaft's air and in the
/// rivers' curtains, which end on them; and the galleries' skin of rootstone in the rock.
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
    if gallery_amber(&column.galleries, y) {
        Cell::Put(Material::Amber)
    } else if gallery_air(&column.galleries, y) {
        Cell::Air
    } else {
        match wall {
            Cell::Air | Cell::Put(Material::Falls) => basin_cell(column, y)
                .or_else(|| floor_cell(column, y))
                .unwrap_or(wall),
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
    fn the_plunge_pool_is_four_deep_on_grass() {
        use {Cell::*, Material::*};
        // a column of the plunge pool open to the sky, off its eye, where no needle stands in
        // its water
        let shape = tested();
        let (x, z) = (-34..=34)
            .flat_map(|x| (-34..=34).map(move |z| (x, z)))
            .filter(|&(x, z)| x * x + z * z < 35 * 35)
            .filter(|&(x, z)| !drowned::near_eye(shape, (x as f32, z as f32), 0.0))
            .find(|&(x, z)| {
                let c = column(shape, x, z, TEST_GROUND);
                (-255..=-251).all(|y| matches!(c.cell(y), Cell::Air | Cell::Put(Material::Water)))
            })
            .expect("a column of the plunge pool where no needle stands");
        let c = column(shape, x, z, TEST_GROUND);
        assert_eq!(
            [-251, -252, -255, -256, -257].map(|y| c.cell(y)),
            [Air, Put(Water), Put(Water), Put(Grass), Keep],
            "({x}, {z})"
        );
        // the floor reaches the wall's skin: under the water's top, the shaft holds the
        // Lagoon's ground or water, never air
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
                    // (an eye's rim is of travertine)
                    assert!(
                        matches!(here, Put(Water | Grass | Moss | Dirt | Rootstone))
                            || here == Put(Travertine) && drowned::on_rim(shape, x, z),
                        "({x}, -254, {z}): {here:?}"
                    );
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
