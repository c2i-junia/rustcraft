//! The hanging forest of the Hanging Woods: foliage under the ledges and the root bridges,
//! lianas and hanging roots from it, amber in the undersides of the ledges and in the domes of
//! the chambers. It only fills the shaft's air (and, for the amber, a ledge's lowest rootstone),
//! so it never meets the rock.

use crate::site::{draw, mix};
use crate::woods::bare_cell;
use crate::{Cell, Column, Material, Site};

/// How thick the foliage under an underside is, at least and at most.
const FOLIAGE_LEAST: i32 = 2;
const FOLIAGE_MOST: i32 = 6;
/// The foliage hangs in mounds: its thickness is a value noise over cells of `MOUND` blocks,
/// whose middle half is stretched over 2 to 6, so that a mound has a core of 6 thinning to 2
/// at its edges.
const MOUND: i32 = 6;
/// A liana in one column of a mound's core in `LIANA_ONE_IN`, hanging roots in one in
/// `ROOTS_ONE_IN` of the others.
const LIANA_ONE_IN: u64 = 3;
const ROOTS_ONE_IN: u64 = 5;
const LIANA_SHORTEST: i32 = 20;
const LIANA_LONGEST: i32 = 40;
const ROOTS_LONGEST: i32 = 3;
/// The air a hanger leaves over what is under it, so that one still stands there.
const HEADROOM: i32 = 2;
/// Amber in the lowest cell of a ledge, in one column of its underside in `AMBER_ONE_IN`.
const AMBER_ONE_IN: u64 = 200;
/// The deepest the forest reaches under an underside's first cell below.
const DEEPEST: i32 = FOLIAGE_MOST + LIANA_LONGEST;

/// A run of cells of one material, from `top` down to `bottom`, both included.
pub(crate) struct Run {
    top: i32,
    bottom: i32,
    material: Material,
}

/// A number drawn from the site's phases and the cell `(x, y, z)`.
fn hash(site: &Site, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(column) ^ u64::from(y as u32))
}

/// The noise of the mounds under the underside of level `level`, at the column `(x, z)`, in
/// [0, 1]: the hashes of the corners of its cell of `MOUND` blocks, eased in between.
fn mound(site: &Site, level: i32, x: i32, z: i32) -> f32 {
    let (cx, cz) = (x.div_euclid(MOUND), z.div_euclid(MOUND));
    let ease = |t: i32| {
        let t = t as f32 / MOUND as f32;
        t * t * (3.0 - 2.0 * t)
    };
    let (fx, fz) = (ease(x.rem_euclid(MOUND)), ease(z.rem_euclid(MOUND)));
    let corner = |i, j| {
        let h = hash(site, cx + i, level ^ 0x4000_0000, cz + j);
        (h >> 40) as f32 / (1u64 << 24) as f32
    };
    let near = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * fx;
    let far = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * fx;
    near + (far - near) * fz
}

/// The forest's cell at `y` of the column, over its bare cell `bare`, if it has one there.
pub(crate) fn flora_cell(column: &Column, y: i32, bare: Cell) -> Option<Cell> {
    if !matches!(bare, Cell::Air | Cell::Put(Material::Rootstone)) {
        return None;
    }
    let near = |(under, _, _): (i32, bool, i32)| (under - DEEPEST + 1..=under + 1).contains(&y);
    if !column.ledges.undersides().any(near) {
        return None;
    }
    column
        .flora
        .get_or_init(|| runs(column))
        .iter()
        .find(|run| (run.bottom..=run.top).contains(&y))
        .map(|run| Cell::Put(run.material))
}

/// The forest of the column: under each ledge and bridge whose underside is over the shaft's
/// air, foliage 2 to 6 thick down that air, in mounds, and from a foliage whole, a liana at
/// some of the mounds' cores where a run of 20 to 40 fits with two cells of air left under it, or hanging roots 1 to 3 long with as
/// much air under them; or, in a few columns of a ledge, amber in its lowest cell and nothing
/// under it.
fn runs(column: &Column) -> Vec<Run> {
    use Material::*;
    let bare = |y| bare_cell(column, y);
    let mut runs = Vec::new();
    for (under, ledge, level) in column.ledges.undersides() {
        let held = bare(under + 1);
        if !matches!(held, Cell::Put(Rootstone | Root)) || bare(under) != Cell::Air {
            continue;
        }
        let h = hash(&column.shape.site, column.x, under, column.z);
        // a hash of its own for each choice of the column
        let pick = |k: u64| mix(h ^ k);
        if ledge && held == Cell::Put(Rootstone) && pick(1) % AMBER_ONE_IN == 0 {
            runs.push(Run {
                top: under + 1,
                bottom: under + 1,
                material: Amber,
            });
            continue;
        }
        let swell =
            ((mound(&column.shape.site, level, column.x, column.z) - 0.25) * 2.0).clamp(0.0, 1.0);
        let thick = FOLIAGE_LEAST + (swell * (FOLIAGE_MOST - FOLIAGE_LEAST) as f32).round() as i32;
        let leaves = (0..thick)
            .take_while(|&k| bare(under - k) == Cell::Air)
            .count() as i32;
        runs.push(Run {
            top: under,
            bottom: under - leaves + 1,
            material: Leaves,
        });
        if leaves < thick {
            continue;
        }
        let top = under - leaves;
        let air = |most: i32| {
            (0..most)
                .take_while(|&k| bare(top - k) == Cell::Air)
                .count() as i32
        };
        if thick == FOLIAGE_MOST && pick(2) % LIANA_ONE_IN == 0 {
            let fits = (air(LIANA_LONGEST + HEADROOM) - HEADROOM).min(LIANA_LONGEST);
            if fits >= LIANA_SHORTEST {
                let long = LIANA_SHORTEST + (pick(3) % (fits - LIANA_SHORTEST + 1) as u64) as i32;
                runs.push(Run {
                    top,
                    bottom: top - long + 1,
                    material: Liana,
                });
            }
        } else if pick(4) % ROOTS_ONE_IN == 0 {
            let long = 1 + (pick(5) % ROOTS_LONGEST as u64) as i32;
            if air(long + HEADROOM) == long + HEADROOM {
                runs.push(Run {
                    top,
                    bottom: top - long + 1,
                    material: HangingRoots,
                });
            }
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use crate::*;
    use {Cell::*, Material::*};

    /// The scanned box: `-276..=276` in x and z, out to the farthest a ledge reaches (the
    /// widest wall and its skin), `-251..=-1` in y.
    const SCAN: i32 = 276;
    const LOWEST: i32 = -251;

    /// The columns of the scan that hold any of the forest, with their cells from `FLOOR_Y`
    /// to -1, indexed `y - FLOOR_Y`; worked out once for the tests of this module. The forest
    /// hangs only from the ledges and bridges (`flora_cell`): the columns that hold none are
    /// passed over.
    fn forest() -> &'static [((i32, i32), Vec<Cell>)] {
        static FOREST: OnceLock<Vec<((i32, i32), Vec<Cell>)>> = OnceLock::new();
        FOREST.get_or_init(|| {
            let rows: Vec<i32> = (-SCAN..=SCAN).collect();
            std::thread::scope(|scope| {
                let workers: Vec<_> = rows
                    .chunks(rows.len().div_ceil(8))
                    .map(|xs| {
                        scope.spawn(move || {
                            let mut found = Vec::new();
                            for &x in xs {
                                for z in -SCAN..=SCAN {
                                    let c = column(tested(), x, z, TEST_GROUND);
                                    if c.ledges.is_empty() {
                                        continue;
                                    }
                                    let cells: Vec<Cell> =
                                        (FLOOR_Y..0).map(|y| c.cell(y)).collect();
                                    let any =
                                        cells[(LOWEST - FLOOR_Y) as usize..].iter().any(|c| {
                                            matches!(c, Put(Leaves | Liana | HangingRoots | Amber))
                                        });
                                    if any {
                                        found.push(((x, z), cells));
                                    }
                                }
                            }
                            found
                        })
                    })
                    .collect();
                workers
                    .into_iter()
                    .flat_map(|w| w.join().expect("a scan"))
                    .collect()
            })
        })
    }

    /// The cell at `y` of a scanned column, read from the column above -1.
    fn at(cells: &[Cell], x: i32, y: i32, z: i32) -> Cell {
        if y < 0 {
            cells[(y - FLOOR_Y) as usize]
        } else {
            cell(x, y, z)
        }
    }

    /// The runs of `material` in `LOWEST..=-1` of a scanned column, as (top, bottom).
    fn runs_of(cells: &[Cell], material: Material) -> Vec<(i32, i32)> {
        let mut runs = Vec::new();
        let mut top = None;
        for y in (LOWEST..=-1).rev() {
            let here = cells[(y - FLOOR_Y) as usize] == Put(material);
            match (here, top) {
                (true, None) => top = Some(y),
                (false, Some(t)) => {
                    runs.push((t, y + 1));
                    top = None;
                }
                _ => {}
            }
        }
        if let Some(t) = top {
            runs.push((t, LOWEST));
        }
        runs
    }

    #[test]
    fn a_forest_hangs_under_the_ledges_and_the_bridges() {
        let mut leaves = 0;
        for ((x, z), cells) in forest() {
            for y in LOWEST..=-1 {
                if at(cells, *x, y, *z) != Put(Leaves) {
                    continue;
                }
                leaves += 1;
                let held = (1..=6)
                    .map(|d| at(cells, *x, y + d, *z))
                    .find(|&c| c != Put(Leaves));
                assert!(
                    matches!(held, Some(Put(Rootstone | Root))),
                    "({x}, {y}, {z}): leaves held by {held:?}"
                );
            }
        }
        println!("{leaves} leaves");
        assert!(leaves >= 20_000, "{leaves} leaves");
        for (n, ledge) in ledges(tested()).iter().enumerate() {
            let top = ledge.top;
            let tip = crate::ledges::ledge_wall(tested(), top, ledge.angle, ledge.half_width)
                - ledge.reach as f32;
            let (c, s) = (ledge.angle.cos(), ledge.angle.sin());
            // the box of its footprint, from its tip out to the farthest wall
            let half = ledge.half_width as f32;
            let corners = [
                (tip, -half),
                (tip, half),
                (SCAN as f32, -half),
                (SCAN as f32, half),
            ]
            .map(|(along, side)| (along * c - side * s, along * s + side * c));
            let least = |of: fn(&(f32, f32)) -> f32| {
                corners.iter().map(of).fold(f32::INFINITY, f32::min).floor() as i32
            };
            let most = |of: fn(&(f32, f32)) -> f32| {
                corners
                    .iter()
                    .map(of)
                    .fold(f32::NEG_INFINITY, f32::max)
                    .ceil() as i32
            };
            let (mut columns, mut hung) = (0, 0);
            for x in least(|p| p.0)..=most(|p| p.0) {
                for z in least(|p| p.1)..=most(|p| p.1) {
                    let (dx, dz) = (x as f32, z as f32);
                    let (along, side) = (dx * c + dz * s, dz * c - dx * s);
                    if along <= 0.0 || side.abs() > ledge.half_width as f32 {
                        continue;
                    }
                    let col = column(tested(), x, z, TEST_GROUND);
                    if col.r <= tip
                        || col.r >= wall_radius(tested(), top, col.angle)
                        || col.cell(top) != Put(Rootstone)
                    {
                        continue;
                    }
                    let under = (top - 12..top)
                        .rev()
                        .find(|&y| !matches!(col.cell(y), Put(Rootstone | Amber)))
                        .expect("an underside");
                    columns += 1;
                    hung += i32::from(col.cell(under) == Put(Leaves));
                }
            }
            println!("ledge {n}: leaves under {hung} of its {columns} columns");
            assert!(
                columns > 0 && 2 * hung >= columns,
                "ledge {n}: leaves under {hung} of its {columns} columns"
            );
        }
    }

    #[test]
    fn the_foliage_hangs_in_mounds() {
        // the foliage under one underside thickens and thins over a few blocks: the runs of
        // leaves from the same height in neighbouring columns differ little on average, and
        // the cores reach the full 6
        use std::collections::HashMap;
        let mut thick = HashMap::new();
        for ((x, z), cells) in forest() {
            for (top, bottom) in runs_of(cells, Leaves) {
                thick.insert((*x, *z, top), top - bottom + 1);
            }
        }
        let (mut pairs, mut differ) = (0, 0);
        for (&(x, z, top), &t) in &thick {
            for next in [(x + 1, z, top), (x, z + 1, top)] {
                if let Some(&u) = thick.get(&next) {
                    pairs += 1;
                    differ += (t - u).abs();
                }
            }
        }
        let mean = differ as f32 / pairs as f32;
        let cores = thick.values().filter(|&&t| t == 6).count();
        println!(
            "{pairs} pairs of neighbours, differing by {mean:.2} on average; {cores} cores of 6"
        );
        assert!(
            mean <= 0.6 && cores * 20 >= thick.len(),
            "{mean:.2} apart, {cores} of {}",
            thick.len()
        );
    }

    #[test]
    fn lianas_hang_20_to_40_blocks_and_roots_1_to_3() {
        let (mut lianas, mut roots) = (0, 0);
        for ((x, z), cells) in forest() {
            let (x, z) = (*x, *z);
            for (material, long) in [(Liana, 20..=40), (HangingRoots, 1..=3)] {
                for (top, bottom) in runs_of(cells, material) {
                    let what = format!("{material:?} ({x}, {top}..={bottom}, {z})");
                    let above = at(cells, x, top + 1, z);
                    // the wall's own lianas, from its rock (`wall::lianas`), are not the forest's:
                    // those under its overhangs, and those from over the scan's top
                    if matches!(above, Face(Stone(_) | Moss) | Dam | Keep | Put(Liana)) {
                        continue;
                    }
                    assert!(long.contains(&(top - bottom + 1)), "{what}: its length");
                    assert!(
                        matches!(above, Put(Leaves | Rootstone | Root)),
                        "{what}: hangs from {above:?}"
                    );
                    for y in [bottom - 1, bottom - 2] {
                        assert_eq!(at(cells, x, y, z), Air, "{what}: at {y}");
                    }
                    if material == Liana {
                        lianas += 1;
                    } else {
                        roots += 1;
                    }
                }
            }
        }
        println!("{lianas} lianas, {roots} roots");
        assert!(
            lianas >= 150 && roots >= 300,
            "{lianas} lianas, {roots} roots"
        );
    }

    /// Whether the cell has a face on the air.
    fn on_air(x: i32, y: i32, z: i32) -> bool {
        [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ]
        .iter()
        .any(|&(dx, dy, dz)| cell(x + dx, y + dy, z + dz) == Air)
    }

    #[test]
    fn amber_glows_under_the_ledges_and_in_every_chamber() {
        for gallery in galleries(tested()) {
            let [ex, ey, ez] = gallery.end;
            let mut amber = 0;
            for x in ex - 10..=ex + 10 {
                for z in ez - 10..=ez + 10 {
                    let c = column(tested(), x, z, TEST_GROUND);
                    for y in ey - 10..=ey + 10 {
                        if c.cell(y) == Put(Amber) {
                            amber += 1;
                            assert!(on_air(x, y, z), "{gallery:?}: ({x}, {y}, {z})");
                        }
                    }
                }
            }
            assert!((2..=4).contains(&amber), "{gallery:?}: {amber} amber");
        }
        // the chambers, at r 284 to 300, are out of the ledges' reach and so of the scan: these
        // are the undersides' amber
        let mut amber = 0;
        for ((x, z), cells) in forest() {
            for y in LOWEST..=-1 {
                if at(cells, *x, y, *z) == Put(Amber) {
                    amber += 1;
                    assert!(on_air(*x, y, *z), "({x}, {y}, {z})");
                }
            }
        }
        println!("{amber} amber under the ledges");
        assert!((40..=400).contains(&amber), "{amber} amber");
    }

    #[test]
    #[ignore = "a timing, for a quiet machine: $NATIVE -- --ignored fill"]
    fn filling_a_thousand_chunks_takes_under_two_seconds() {
        use std::time::{Duration, Instant};
        let centre = [TEST_SITE.x.div_euclid(16), TEST_SITE.z.div_euclid(16)];
        let (mut worst, start) = (Duration::ZERO, Instant::now());
        // a quarter of the ring of the woods, r 68 to 294, from the floor up to the first ledge
        for cx in 3..13 {
            for cz in 3..13 {
                for cy in -16..-6 {
                    let mut cells = [42; 4096];
                    let one = Instant::now();
                    fill_chunk(
                        tested(),
                        [centre[0] + cx, cy, centre[1] + cz],
                        std::hint::black_box(&mut cells),
                        &PALETTE,
                        &|_, _| TEST_GROUND,
                    );
                    worst = worst.max(one.elapsed());
                }
            }
        }
        let chunks = start.elapsed();
        let start = Instant::now();
        for x in (-320..320).step_by(8) {
            for z in (-320..320).step_by(8) {
                std::hint::black_box(
                    column(tested(), TEST_SITE.x + x, TEST_SITE.z + z, TEST_GROUND).surface(76),
                );
            }
        }
        let surfaces = start.elapsed();
        println!(
            "1000 chunks in {chunks:?} ({:?} a chunk, the slowest {worst:?}); 6400 surfaces in {surfaces:?}",
            chunks / 1000
        );
        assert!(chunks < Duration::from_secs(2) && surfaces < Duration::from_millis(100));
    }
}
