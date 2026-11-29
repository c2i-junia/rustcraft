//! The Rim, y >= 0: tiers stepping back 4 blocks every 6, from the lip up to the mouth and on
//! up the hills. It only carves and faces what the engine made.

use std::f32::consts::TAU;

use crate::{
    Cell, Column, Material, Site, LIP_RADIUS, LIQUID_MARGIN, MOUTH_MAX, REGION_TOP, TIER_HEIGHT,
    TIER_WIDTH,
};

/// The azimuth of ramp `k` (0..8), 45 degrees apart.
pub fn ramp_angle(site: &Site, k: usize) -> f32 {
    site.turn + k as f32 * TAU / 8.0
}

/// The azimuth of waterfall `k` (0..4), between the ramps.
pub fn fall_angle(site: &Site, k: usize) -> f32 {
    site.turn + TAU / 16.0 + k as f32 * TAU / 4.0
}

/// The radius of the Rim's air at `y` (y >= 0).
pub fn rim_radius(y: i32) -> i32 {
    (LIP_RADIUS + TIER_WIDTH * (y.div_euclid(TIER_HEIGHT) + 1)).min(MOUTH_MAX)
}

/// The angle from the nearest of `count` rays evenly spaced from `first` to `angle`, within
/// half their spacing.
fn from_nearest(angle: f32, first: f32, count: usize) -> f32 {
    let step = TAU / count as f32;
    let off = (angle - first).rem_euclid(step);
    if off > step / 2.0 {
        off - step
    } else {
        off
    }
}

/// The arc, at radius `r`, from the ray of the nearest ramp to the world angle `angle`.
pub(crate) fn ramp_arc(site: &Site, r: f32, angle: f32) -> f32 {
    r * from_nearest(angle, ramp_angle(site, 0), 8)
}

/// Whether the column at radius `r` and world angle `angle` is on the ray of a waterfall: its
/// square meets the ray, so the columns of a ray are joined by their faces.
pub(crate) fn on_fall(site: &Site, r: f32, angle: f32) -> bool {
    let off = from_nearest(angle, fall_angle(site, 0), 4);
    let ray = angle - off;
    (r * off.sin()).abs() <= 0.5 * (ray.cos().abs() + ray.sin().abs())
}

/// The azimuth of the waterfall nearest the world angle `angle`.
pub(crate) fn nearest_fall(site: &Site, angle: f32) -> f32 {
    angle - from_nearest(angle, fall_angle(site, 0), 4)
}

/// Whether the cell at `y`, in the air of its tier, is a step of the tier's flight. The flight
/// of tier `i` climbs from the tread at y `6i - 1` to the one at `6i + 5`, against the riser in
/// the band `[R_i - 2, R_i)`: step `j` (0..6) fills y `6i..=6i + j`, `j + 1` blocks along the arc
/// from the ray, on the side that alternates with the tier so that the ramp keeps its azimuth.
/// The tiers stop rising at `MOUTH_MAX`, and so do the flights.
fn flight(column: &Column, y: i32) -> bool {
    let radius = rim_radius(y);
    if radius >= MOUTH_MAX || column.within(radius - 2) {
        return false;
    }
    let tier = y.div_euclid(TIER_HEIGHT);
    let side = if tier % 2 == 0 { 1 } else { -1 };
    let step = side * column.ramp_arc.round() as i32 - 1;
    (0..TIER_HEIGHT).contains(&step) && y - tier * TIER_HEIGHT <= step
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
        if flight(column, y) {
            Cell::Face(Material::Limestone)
        } else if column.on_fall && !column.within(radius - 1) {
            // the waterfall's column of sources against the riser
            Cell::Face(Material::Water)
        } else {
            Cell::Air
        }
    } else if rim_air(column, y + 1) {
        // the tread, and the waterfall's groove across it
        Cell::Face(if column.on_fall {
            Material::Water
        } else {
            Material::Turf
        })
    } else if column.within(radius + 1) {
        Cell::Face(Material::Limestone)
    } else if column.within(rim_radius((y + LIQUID_MARGIN).min(REGION_TOP)) + LIQUID_MARGIN) {
        Cell::Dam
    } else {
        Cell::Keep
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::{HashMap, HashSet, VecDeque};

    use crate::*;

    /// The flat land of the tests: what the engine made is ground at y 76 and under.
    const LAND: i32 = 76;

    fn solid(cell: Cell, y: i32) -> bool {
        match cell {
            Cell::Keep | Cell::Dam | Cell::Face(_) => {
                y <= LAND && cell != Cell::Face(Material::Water)
            }
            Cell::Put(m) => m != Material::Water,
            Cell::Air => false,
        }
    }

    fn water(cell: Cell, y: i32) -> bool {
        match cell {
            Cell::Put(Material::Water) => true,
            Cell::Face(Material::Water) => y <= LAND,
            _ => false,
        }
    }

    /// The distance from the column to the ray of `angle` out of the centre.
    fn from_ray(x: i32, z: i32, angle: f32) -> f32 {
        let (x, z) = (x as f32, z as f32);
        let along = x * angle.cos() + z * angle.sin();
        if along < 0.0 {
            (x * x + z * z).sqrt()
        } else {
            (z * angle.cos() - x * angle.sin()).abs()
        }
    }

    /// The columns within `width` of the ray, `near <= r <= far`.
    fn around_ray(angle: f32, width: f32, near: f32, far: f32) -> Vec<(i32, i32)> {
        let reach = far.ceil() as i32 + 1;
        let mut columns = Vec::new();
        for x in -reach..=reach {
            for z in -reach..=reach {
                let r = ((x * x + z * z) as f32).sqrt();
                if (near..=far).contains(&r) && from_ray(x, z, angle) <= width {
                    columns.push((x, z));
                }
            }
        }
        columns
    }

    /// From `start`, a standable cell, the first standable cell found on `goal` by stepping to
    /// one of the 4 neighbours, up 1 at most.
    fn walk(
        standable: &HashMap<(i32, i32), Vec<i32>>,
        start: (i32, i32, i32),
        goal: i32,
    ) -> Option<(i32, i32, i32)> {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((x, z, y)) = queue.pop_front() {
            if y == goal {
                return Some((x, z, y));
            }
            for (nx, nz) in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                for &ny in standable.get(&(nx, nz)).into_iter().flatten() {
                    if ny <= y + 1 && seen.insert((nx, nz, ny)) {
                        queue.push_back((nx, nz, ny));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn each_ramp_is_walked_down_and_up_between_the_land_and_the_lip() {
        for k in 0..8 {
            let angle = ramp_angle(&TEST, k);
            let mut standable = HashMap::new();
            for (x, z) in around_ray(angle, 14.0, 150.0, 212.0) {
                let column = column(&TEST, x, z);
                let ys: Vec<i32> = (-3..=LAND)
                    .filter(|&y| {
                        let free = |y| !solid(column.cell(y), y) && !water(column.cell(y), y);
                        solid(column.cell(y), y) && free(y + 1) && free(y + 2)
                    })
                    .collect();
                standable.insert((x, z), ys);
            }
            let mouth = standable
                .iter()
                .flat_map(|(&(x, z), ys)| ys.iter().map(move |&y| (x, z, y)))
                .filter(|&(_, _, y)| y == 71)
                .min()
                .expect("a tread on y 71");
            let lip = walk(&standable, mouth, -1)
                .unwrap_or_else(|| panic!("ramp {k}: no way down from {mouth:?}"));
            assert!(
                walk(&standable, lip, 71).is_some(),
                "ramp {k}: no way up from {lip:?}"
            );
        }
    }

    #[test]
    fn a_flight_is_six_steps_two_wide_along_its_riser() {
        let angle = ramp_angle(&TEST, 0);
        let mut count = 0;
        for (x, z) in around_ray(angle, 8.0, 150.0, 160.0) {
            let column = column(&TEST, x, z);
            if !column.within(156) || column.within(154) {
                continue;
            }
            count += (0..=5)
                .filter(|&y| column.cell(y) == Cell::Face(Material::Limestone))
                .count();
        }
        assert!((36..=48).contains(&count), "{count} cells of flight");
    }

    /// The cells of a basin among `cells`, the water of a fall: all of them at a ledge's top
    /// where some are over `Put(Rootstone)` and none is under. A fall that passes a ledge goes on
    /// under its top, so its water there is no basin, even where it is over the ledge in the rock.
    fn basin_of(site: &Site, cells: &HashSet<(i32, i32, i32)>) -> Vec<(i32, i32, i32)> {
        let rootstone = Cell::Put(Material::Rootstone);
        let Some(&top) = LEDGE_TOPS.iter().find(|&&top| {
            cells
                .iter()
                .any(|&(x, y, z)| y == top && cell(site, x, y - 1, z) == rootstone)
                && !cells.iter().any(|c| c.1 == top - 1)
        }) else {
            return Vec::new();
        };
        cells.iter().copied().filter(|c| c.1 == top).collect()
    }

    /// A basin is one deep: each of its cells is on `Put(Rootstone)` and ringed by its water or
    /// by `Put(Rootstone)`, all at one ledge's top; its height.
    fn check_basin(site: &Site, basin: &[(i32, i32, i32)], what: &str) -> i32 {
        use {Cell::*, Material::*};
        let top = basin[0].1;
        for &(x, y, z) in basin {
            assert_eq!(y, top, "{what}: a basin on two heights");
            assert_eq!(
                cell(site, x, y - 1, z),
                Put(Rootstone),
                "{what}: ({x}, {y}, {z})"
            );
            for (nx, nz) in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                let ring = cell(site, nx, y, nz);
                assert!(
                    ring == Put(Water) || ring == Put(Rootstone),
                    "{what}: ({nx}, {y}, {nz}) beside the basin is {ring:?}"
                );
            }
        }
        top
    }

    #[test]
    fn four_waterfalls_fall_from_the_mouth_to_the_lake_or_a_basin_each_cell_on_water_or_on_a_block()
    {
        let rays: Vec<f32> = (0..4).map(|k| fall_angle(&TEST, k)).collect();
        for (k, &angle) in rays.iter().enumerate() {
            let mut cells = HashSet::new();
            for (x, z) in around_ray(angle, 6.0, 0.0, 240.0) {
                let column = column(&TEST, x, z);
                for y in -251..=LAND + 2 {
                    let cell = column.cell(y);
                    if !water(cell, y) {
                        continue;
                    }
                    cells.insert((x, y, z));
                    let under = column.cell(y - 1);
                    assert!(
                        water(under, y - 1) || solid(under, y - 1),
                        "fall {k}: ({x}, {y}, {z}) is water over air"
                    );
                    assert!(
                        !column.within(VOID_RADIUS),
                        "fall {k}: ({x}, {y}, {z}) in the void"
                    );
                    // under the lip's groove, never in the rock
                    assert!(
                        y >= -1 || column.r < wall_radius(&TEST, y, column.angle),
                        "fall {k}: ({x}, {y}, {z}) is water in the rock"
                    );
                    let expected = if y >= 0 {
                        Cell::Face(Material::Water)
                    } else {
                        Cell::Put(Material::Water)
                    };
                    assert_eq!(cell, expected, "fall {k}: ({x}, {y}, {z})");
                }
            }
            // a fall ends in the lake, or in a basin on the first ledge under it: for TEST, falls
            // 1 and 2, 7.5 and 2.5 degrees from a ledge
            let basin = basin_of(&TEST, &cells);
            assert_eq!(!basin.is_empty(), k == 1 || k == 2, "fall {k}: its basin");
            let end = if basin.is_empty() {
                -251
            } else {
                check_basin(&TEST, &basin, &format!("fall {k}"))
            };
            assert!(
                cells.iter().all(|c| c.1 >= end),
                "fall {k}: water under its basin at y {end}"
            );
            for y in end..=70 {
                assert!(
                    cells.iter().any(|c| c.1 == y),
                    "fall {k}: no water at y {y}"
                );
            }
            let mut queue: VecDeque<_> = cells.iter().copied().filter(|c| c.1 >= 66).collect();
            let mut seen: HashSet<_> = queue.iter().copied().collect();
            let mut bottom = false;
            while let Some((x, y, z)) = queue.pop_front() {
                bottom |= y == end;
                for next in [
                    (x + 1, y, z),
                    (x - 1, y, z),
                    (x, y + 1, z),
                    (x, y - 1, z),
                    (x, y, z + 1),
                    (x, y, z - 1),
                ] {
                    if cells.contains(&next) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
            assert!(
                bottom,
                "fall {k}: the water of the mouth does not reach y {end}"
            );
        }
        for x in -240..=240 {
            for z in -240..=240 {
                if x * x + z * z > 240 * 240 || rays.iter().any(|&a| from_ray(x, z, a) <= 6.0) {
                    continue;
                }
                let column = column(&TEST, x, z);
                for y in -251..=LAND {
                    assert!(
                        !water(column.cell(y), y),
                        "({x}, {y}, {z}) is water off the falls"
                    );
                }
            }
        }
    }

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

    /// Sites of assorted phases and turns, centred on the origin.
    pub(crate) const SITES: [Site; 6] = [
        TEST,
        Site {
            x: 0,
            z: 0,
            phases: [1.0, 2.0],
            turn: 0.3,
        },
        Site {
            x: 0,
            z: 0,
            phases: [0.84, 5.33],
            turn: 0.85,
        },
        Site {
            x: 0,
            z: 0,
            phases: [4.4, 1.2],
            turn: 2.6,
        },
        Site {
            x: 0,
            z: 0,
            phases: [2.9, 3.7],
            turn: 4.1,
        },
        Site {
            x: 0,
            z: 0,
            phases: [6.0, 0.4],
            turn: 5.5,
        },
    ];

    #[test]
    fn under_the_lip_each_fall_runs_down_the_face_of_the_wall_to_the_lake_or_a_basin() {
        use {Cell::*, Material::*};
        for (n, site) in SITES.iter().enumerate() {
            for k in 0..4 {
                let angle = fall_angle(site, k);
                let columns: Vec<_> = around_ray(angle, 3.0, 110.0, 170.0)
                    .into_iter()
                    .map(|(x, z)| ((x, z), column(site, x, z)))
                    .collect();
                let rock = |c: &Column, y: i32| c.r >= wall_radius(site, y, c.angle);
                let fall = |x: i32, y: i32, z: i32| cell(site, x, y, z) == Put(Water);
                let mut above: Vec<(i32, i32)> = Vec::new();
                let mut basin = None;
                for y in (LAKE_TOP + 1..=-1).rev() {
                    let level: Vec<(i32, i32)> = columns
                        .iter()
                        .filter(|(_, c)| c.cell(y) == Put(Water))
                        .map(|&(xz, _)| xz)
                        .collect();
                    if let Some(top) = basin {
                        assert!(
                            level.is_empty(),
                            "site {n}, fall {k}: water at y {y} under its basin at {top}"
                        );
                        continue;
                    }
                    assert!(!level.is_empty(), "site {n}, fall {k}: dry at y {y}");
                    let cells: HashSet<_> = level.iter().map(|&(x, z)| (x, y, z)).collect();
                    let under: HashSet<_> = columns
                        .iter()
                        .filter(|(_, c)| c.cell(y - 1) == Put(Water))
                        .map(|&((x, z), _)| (x, y - 1, z))
                        .chain(cells.iter().copied())
                        .collect();
                    let found = basin_of(site, &under);
                    if found.first().is_some_and(|c| c.1 == y) {
                        assert_eq!(
                            found.len(),
                            cells.len(),
                            "site {n}, fall {k}: a basin at y {y} beside a fall"
                        );
                        assert!(
                            level.iter().any(|xz| above.contains(xz)),
                            "site {n}, fall {k}: its basin is not under y {}",
                            y + 1
                        );
                        basin = Some(check_basin(site, &found, &format!("site {n}, fall {k}")));
                        continue;
                    }
                    assert!(
                        y == -1 || level.iter().any(|xz| above.contains(xz)),
                        "site {n}, fall {k}: y {y} is not under y {}",
                        y + 1
                    );
                    for &(x, z) in &level {
                        let c = column(site, x, z);
                        if y < -1 {
                            assert!(!rock(&c, y), "site {n}, fall {k}: ({x}, {y}, {z}) in rock");
                        }
                        let outward = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dz)| {
                            let o = column(site, x + dx, z + dz);
                            // the rock of the wall, not a gallery's air in it
                            o.r > c.r
                                && (rock(&o, y) && o.cell(y) != Air || fall(x + dx, y, z + dz))
                        });
                        assert!(
                            outward,
                            "site {n}, fall {k}: ({x}, {y}, {z}) has neither rock nor water outward"
                        );
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let o = column(site, x + dx, z + dz);
                            assert!(
                                !(rock(&o, y) && o.cell(y) == Air),
                                "site {n}, fall {k}: ({x}, {y}, {z}) is beside a gallery's air"
                            );
                        }
                        // on water or on the wall's rock, never on a ledge it passes by
                        let under = cell(site, x, y - 1, z);
                        assert!(
                            under == Put(Water) || rock(&c, y - 1) && under != Air,
                            "site {n}, fall {k}: ({x}, {y}, {z}) is water over air"
                        );
                    }
                    if y == LAKE_TOP + 1 {
                        assert!(
                            level.iter().any(|&(x, z)| {
                                let c = column(site, x, z);
                                !rock(&c, LAKE_TOP) && cell(site, x, LAKE_TOP, z) == Put(Water)
                            }),
                            "site {n}, fall {k}: does not meet the lake"
                        );
                    }
                    above = level;
                }
                // from `turn`, the falls at 112.5 and 202.5 degrees are 7.5 and 2.5 from a ledge
                if k == 1 || k == 2 {
                    assert!(basin.is_some(), "site {n}, fall {k}: ends on no ledge");
                }
            }
        }
    }
}
