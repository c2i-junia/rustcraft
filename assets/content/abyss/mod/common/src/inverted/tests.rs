use std::collections::HashMap;

use super::forest::Class;
use super::*;
use crate::{column, tested, Shape, DIVIDE_Y, SITES, SLAB_TOP, TEST_GROUND};
use Material::*;

/// Whether a cell is open: air, water, or what a body or the water goes through.
fn open(cell: Cell) -> bool {
    match cell {
        Cell::Air => true,
        Cell::Put(m) | Cell::Face(m) | Cell::Fill(m) => matches!(
            m,
            Water
                | Falls
                | Liana
                | HangingGrass
                | HangingFern
                | LanternFruit
                | TallGrass
                | Fern
                | Chain
                | Lantern
                | GravityCrystal(_)
                | UmbralLeaves
                | JungleLeaves
                | Leaves
        ),
        Cell::Keep | Cell::Dam | Cell::Pruned => false,
    }
}

/// The cells of columns from `DEEP_FLOOR_Y` to `SLAB_TOP`, each worked out once.
struct Cells<'a> {
    shape: &'a Shape,
    columns: HashMap<(i32, i32), Vec<Cell>>,
}

const LOW: i32 = crate::DEEP_FLOOR_Y;

impl<'a> Cells<'a> {
    fn new(shape: &'a Shape) -> Self {
        Self {
            shape,
            columns: HashMap::new(),
        }
    }

    fn column(&mut self, x: i32, z: i32) -> &[Cell] {
        let shape = self.shape;
        self.columns.entry((x, z)).or_insert_with(|| {
            let c = column(shape, x, z, TEST_GROUND);
            (LOW..=SLAB_TOP).map(|y| c.cell(y)).collect()
        })
    }

    fn cell(&mut self, x: i32, y: i32, z: i32) -> Cell {
        if !(LOW..=SLAB_TOP).contains(&y) {
            return Cell::Keep;
        }
        self.column(x, z)[(y - LOW) as usize]
    }
}

/// The columns the skin is checked in: rays from the centre column through the wall, rings
/// round la Fenêtre and the pillars, and a coarse grid over the cavern.
fn skin_columns(shape: &Shape) -> Vec<(i32, i32)> {
    let deep = deep(shape).expect("the deep");
    let site = shape.site;
    let mut columns = Vec::new();
    for k in 0..48 {
        let angle = k as f32 * std::f32::consts::TAU / 48.0;
        for r in 215..=300 {
            columns.push((
                site.x + (r as f32 * angle.cos()).round() as i32,
                site.z + (r as f32 * angle.sin()).round() as i32,
            ));
        }
    }
    for p in &deep.pillars {
        for k in 0..16 {
            let angle = k as f32 * std::f32::consts::TAU / 16.0;
            for r in 0..p.reach as i32 + 2 {
                columns.push((
                    (p.x + r as f32 * angle.cos()).round() as i32,
                    (p.z + r as f32 * angle.sin()).round() as i32,
                ));
            }
        }
    }
    let w = deep.cavern.w;
    for x in w.0 - 56..=w.0 + 56 {
        for z in (w.1 - 56..=w.1 + 56).step_by(4) {
            columns.push((x, z));
        }
    }
    for x in (site.x - 300..=site.x + 300).step_by(11) {
        for z in (site.z - 300..=site.z + 300).step_by(11) {
            columns.push((x, z));
        }
    }
    columns.sort_unstable();
    columns.dedup();
    columns
}

#[test]
fn no_bedrock_shows_within_three_of_the_deep_s_air_and_water() {
    // every cell the engine keeps (its bedrock) has no open cell within 3 along x, y or z, nor
    // along the diagonals of the planes through y, under la Dalle's top and in the hall
    let steps: Vec<(i32, i32, i32)> = (1..=3)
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
    let steps = &steps;
    std::thread::scope(|scope| {
        for site in [SITES[0], SITES[3]] {
            scope.spawn(move || {
                let shape = Shape::new(site, &|_, _| TEST_GROUND);
                let mut cells = Cells::new(&shape);
                let mut kept = 0;
                for (x, z) in skin_columns(&shape) {
                    for y in LOW + 4..=SLAB_TOP {
                        if cells.cell(x, y, z) != Cell::Keep {
                            continue;
                        }
                        kept += 1;
                        for &(dx, dy, dz) in steps {
                            let near = cells.cell(x + dx, y + dy, z + dz);
                            assert!(
                                !open(near),
                                "{site:?}: ({x}, {y}, {z}) is kept, ({}, {}, {}) is {near:?}",
                                x + dx,
                                y + dy,
                                z + dz
                            );
                        }
                    }
                }
                assert!(kept > 100_000, "{site:?}: {kept}");
            });
        }
    });
}

#[test]
fn the_lake_s_water_touches_air_only_through_its_top() {
    let shape = tested();
    let site = shape.site;
    let mut cells = Cells::new(shape);
    let mut water = 0;
    for x in (site.x - 300..=site.x + 300).step_by(3) {
        for z in (site.z - 300..=site.z + 300).step_by(3) {
            for y in LAKE_TOP - 12..=LAKE_TOP + 1 {
                if cells.cell(x, y, z) != Cell::Put(Water) {
                    continue;
                }
                water += 1;
                assert!(y <= LAKE_TOP, "({x}, {y}, {z})");
                for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)] {
                    let near = cells.cell(x + dx, y + dy, z + dz);
                    assert!(
                        !matches!(near, Cell::Air | Cell::Keep),
                        "({x}, {y}, {z}) beside ({}, {}, {}): {near:?}",
                        x + dx,
                        y + dy,
                        z + dz
                    );
                }
            }
        }
    }
    // the lake fills most of the cavern's floor, shallow over its light
    assert!(water > 20_000 * 2, "{water}");
}

#[test]
fn the_lake_glows_over_most_of_the_cavern_s_floor() {
    let shape = tested();
    let deep = deep(shape).expect("the deep");
    let site = shape.site;
    let (mut lit, mut inside) = (0, 0);
    for x in (site.x - 300..=site.x + 300).step_by(4) {
        for z in (site.z - 300..=site.z + 300).step_by(4) {
            let c = column(shape, x, z, TEST_GROUND);
            if c.r > deep.cavern.base(c.angle) - 30.0 {
                continue;
            }
            inside += 1;
            let depth = (LAKE_TOP - 12..=LAKE_TOP)
                .filter(|&y| c.cell(y) == Cell::Put(Water))
                .count();
            if (LAKE_TOP - 12..LAKE_TOP).any(|y| c.cell(y) == Cell::Face(LakeLight)) {
                lit += 1;
                assert!((2..=4).contains(&depth), "({x}, {z}): {depth} deep");
            }
        }
    }
    assert!(lit * 10 > inside * 8, "{lit} of {inside}");
}

#[test]
fn la_dalle_s_underside_rolls_from_the_window_down_to_about_460() {
    let shape = tested();
    let deep = deep(shape).expect("the deep");
    let cavern = &deep.cavern;
    let w = cavern.w;
    let under = |x: i32, z: i32| {
        let c = column(shape, x, z, TEST_GROUND);
        cavern.underside(x, z, c.r, cavern.base(c.angle))
    };
    // flat round la Fenêtre, for the bays
    for x in w.0 - 42..=w.0 + 42 {
        for z in w.1 - 42..=w.1 + 42 {
            if (x - w.0).pow(2) + (z - w.1).pow(2) <= 42 * 42 {
                assert_eq!(under(x, z).0, SLAB_BOTTOM);
            }
        }
    }
    // away from it and from the wall, between -470 and -432, never flat over 20 (no square of
    // 21 by 21 at one height)
    let site = shape.site;
    let (mut lowest, mut highest) = (i32::MAX, i32::MIN);
    let side = 501;
    let mut heights: Vec<Option<i32>> = Vec::with_capacity(side * side);
    for z in site.z - 250..=site.z + 250 {
        for x in site.x - 250..=site.x + 250 {
            let c = column(shape, x, z, TEST_GROUND);
            let d = ((x - w.0) as f32).hypot((z - w.1) as f32);
            let (u, curve) = under(x, z);
            if d < 115.0 || curve > 0.0 || c.r > 250.0 {
                heights.push(None);
                continue;
            }
            lowest = lowest.min(u);
            highest = highest.max(u);
            heights.push(Some(u));
        }
    }
    for j in (0..side - 21).step_by(4) {
        for i in (0..side - 21).step_by(4) {
            let square: Vec<Option<i32>> = (0..21)
                .flat_map(|b| (0..21).map(move |a| (a, b)))
                .map(|(a, b)| heights[(j + b) * side + i + a])
                .collect();
            if square.iter().all(Option::is_some) {
                assert!(
                    square.iter().any(|&u| u != square[0]),
                    "flat at ({}, {})",
                    site.x - 250 + i as i32,
                    site.z - 250 + j as i32
                );
            }
        }
    }
    assert!(lowest >= -472 && highest <= -436, "{lowest} to {highest}");
    assert!(lowest <= -455 && highest >= -445, "{lowest} to {highest}");
}

#[test]
fn the_forest_hangs_from_the_underside_clear_of_la_fenetre() {
    for site in [SITES[0], SITES[2], SITES[5]] {
        let shape = Shape::new(site, &|_, _| TEST_GROUND);
        let deep = deep(&shape).expect("the deep");
        assert_eq!(deep.pillars.len(), 3, "{site:?}");
        let count = |class| deep.trees.iter().filter(|t| t.class == class).count();
        let (giants, large, medium, small) = (
            count(Class::Giant),
            count(Class::Large),
            count(Class::Medium),
            count(Class::Small),
        );
        assert!(
            giants >= 15 && large >= 150 && medium >= 400 && small >= 9,
            "{site:?}: {giants} giants, {large} large, {medium} medium, {small} small"
        );
        for t in deep.trees.iter().filter(|t| t.hanging) {
            let long = t.ground - t.end;
            let (least, most) = match t.class {
                Class::Small => (3, 7),
                _ => (18, 92),
            };
            assert!((least..=most).contains(&long), "{t:?}");
            assert!(
                t.class == Class::Small || t.end - (t.crown as i32) > DIVIDE_Y + 20,
                "{t:?}"
            );
        }
        // nothing in la Fenêtre's column under la Dalle but the fall and its core of light
        let w = deep.cavern.w;
        for x in w.0 - 30..=w.0 + 30 {
            for z in w.1 - 30..=w.1 + 30 {
                if (x - w.0).pow(2) + (z - w.1).pow(2) >= 30 * 30 {
                    continue;
                }
                let c = column(&shape, x, z, TEST_GROUND);
                for y in (LAKE_TOP + 1..SLAB_BOTTOM).step_by(2) {
                    assert!(
                        matches!(c.cell(y), Cell::Air | Cell::Put(Falls | LakeLight)),
                        "{site:?} ({x}, {y}, {z})"
                    );
                }
            }
        }
    }
}

#[test]
fn the_pillars_stand_from_la_dalle_to_the_lake_with_their_gardens() {
    let shape = tested();
    let deep = deep(shape).expect("the deep");
    assert_eq!(deep.pillars.len(), 3);
    for p in &deep.pillars {
        let (x, z) = (p.x.round() as i32, p.z.round() as i32);
        let c = column(shape, x, z, TEST_GROUND);
        for y in (LAKE_TOP - 2..SLAB_BOTTOM - 60).step_by(7) {
            assert!(!open(c.cell(y)), "({x}, {y}, {z}): {:?}", c.cell(y));
        }
        assert!((3..=5).contains(&p.terraces.len()));
        for t in &p.terraces {
            let ground = if t.upright { Grass } else { Underturf };
            let mut cells = 0;
            for x in x - 45..=x + 45 {
                for z in z - 45..=z + 45 {
                    cells += usize::from(
                        column(shape, x, z, TEST_GROUND).cell(t.ground()) == Cell::Face(ground),
                    );
                }
            }
            assert!(cells > 200, "terrace at {}: {cells}", t.y);
        }
    }
}
