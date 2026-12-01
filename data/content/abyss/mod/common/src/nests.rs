//! The wyverns' nests on the needles' tops: la Vieille's on le Doigt, then one on each other
//! needle whose top is 20 or more over the Veil's top, the highest first, up to 5 of them.
//!
//! A nest is a ring of woven nest 2 high, the cells from 1.5 to 3 of the centre of its floor,
//! each column's over its own grass, within a block of the floor's; its floor, the 9 cells
//! within 1.5, on grass all at one height, with 1 to 3 eggs on it and air over the rest; never
//! on the giant's trunk.
//!
//! On a needle with no pool, it stands where it fits nearest the top's axis; a needle where
//! none fits has no nest. A pool fills most of its needle's top and leaves too thin a rim of
//! grass for a nest, so on a pool's needle (le Doigt's must always have one) the nest's place is
//! chosen first, on the top as it would be with no pool, and the pool keeps clear of it, within
//! `POOL_CLEAR` of its centre, as it keeps clear of the giant's trunk: a bay of grass in the
//! pool. That top, lumpy and domed, seldom holds a flat floor and a ring within a block of it,
//! so the nest's seat, its cells within `SEAT` of its centre, is cut down to the lowest of
//! them, 2 blocks at most: the place is the one, of those whose seat is that even, out of the
//! trunk, whose clearing keeps the pool's centre and the cells where it spills into the
//! cascade, farthest from the giant's trunk, or back from the notch where there is none. No
//! small tree grows within 7 of a nest (`clears`).
//!
//! Every cell is planned in `Shape::new` (`plan`), before anything looks at the needles' tops:
//! a column finds the runs of its cells a nest holds (`hits`).

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::leaning::{span_at, Planted, Span};
use crate::needles::{cap, dry_surface, spills, NeedlePlan, CAP_DEPTH, NOTCH_HALF};
use crate::site::{draw, mix};
use crate::{Cell, Column, Material, Shape, DOIGT_TOP, VEIL_TOP};

/// The ring's outer and inner radius, and its height.
const OUTER: f32 = 3.0;
/// How far from its centre a nest's seat reaches on a pool's needle, and how deep it may be cut.
pub(crate) const SEAT: i32 = OUTER as i32;
const SEAT_CUT: i32 = 2;
const INNER: f32 = 1.5;
const HIGH: i32 = 2;
/// How much higher or lower than the floor's grass a ring cell's may be.
const STEP: i32 = 1;
/// How far from a nest's centre a pool keeps clear: a block past its ring, as it keeps a block
/// clear of the giant's trunk.
pub(crate) const POOL_CLEAR: i32 = OUTER as i32 + 1;
/// How many eggs on a floor.
const EGGS: (u64, u64) = (1, 3);
/// The needles with a nest: 20 or more over the Veil's top, up to 5 besides le Doigt.
const OVER_VEIL: i32 = 20;
const MORE: usize = 5;
/// How near a nest's centre no small tree grows.
const CLEAR: i32 = 7;
/// The number drawn for the eggs, clear of the trees' (60 000 to 80 000).
const DRAWS: u64 = 90_000;

/// A nest: the centre cell of its floor, where its eggs sit (over the grass), and whether it is
/// la Vieille's, on le Doigt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nest {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub matriarch: bool,
}

/// The nests of a shape, and the cells of each.
#[derive(Default)]
pub(crate) struct Nests {
    list: Vec<Nest>,
    planted: Vec<Planted>,
}

/// A cell of a nest at the column: its cap's surface, and whether it is its floor's.
type NestCell = ((i32, i32), i32, bool);

/// Plans the nests of `shape`, whose needles are planned: le Doigt's first, then the highest;
/// the pools keeping clear of those on their needles.
pub(crate) fn plan(shape: &mut Shape) {
    let plans = &shape.needles.plans;
    let doigt = (0..plans.len()).filter(|&i| plans[i].top() == DOIGT_TOP);
    let mut others: Vec<usize> = (0..plans.len())
        .filter(|&i| plans[i].top() >= VEIL_TOP + OVER_VEIL && plans[i].top() != DOIGT_TOP)
        .collect();
    others.sort_by_key(|&i| Reverse(plans[i].top()));
    let order: Vec<usize> = doigt.chain(others).collect();
    let mut nests = Nests::default();
    for i in order {
        let matriarch = shape.needles.plans[i].top() == DOIGT_TOP;
        if !matriarch && nests.list.iter().filter(|n| !n.matriarch).count() == MORE {
            break;
        }
        let p = &shape.needles.plans[i];
        let centre = if p.needle.pool {
            let Some((x, z, level)) = pool_site(shape, p) else {
                continue;
            };
            shape.needles.plans[i].nest = Some((x, z, level));
            Some((x, z))
        } else {
            None
        };
        let p = &shape.needles.plans[i];
        if let Some((nest, planted)) = nest(shape, p, centre, matriarch) {
            nests.list.push(nest);
            nests.planted.push(planted);
        }
    }
    shape.nests = nests;
}

/// The columns of the top of `p`, within its reach at `CAP_DEPTH` under its top.
fn top_columns(p: &NeedlePlan) -> Vec<(i32, i32)> {
    let top = p.top();
    let (ax, az) = p.axis(top);
    let reach = p.most(top - CAP_DEPTH);
    let wide = reach.ceil() as i32;
    let (x0, z0) = (ax.round() as i32, az.round() as i32);
    (x0 - wide..=x0 + wide)
        .flat_map(|x| (z0 - wide..=z0 + wide).map(move |z| (x, z)))
        .filter(|&(x, z)| (x as f32 - ax).hypot(z as f32 - az) <= reach)
        .collect()
}

/// The cells of a nest at `centre`, over the surfaces `surfaces` of the dry caps of the top: none
/// where a cell has no dry cap, is on the giant's trunk, or is too high or low.
fn fits(
    surfaces: &BTreeMap<(i32, i32), i32>,
    p: &NeedlePlan,
    (cx, cz): (i32, i32),
) -> Option<Vec<NestCell>> {
    let floor = *surfaces.get(&(cx, cz))?;
    let trunk = |x: i32, z: i32| {
        p.giant
            .as_ref()
            .is_some_and(|g| (x - g.x).abs() <= 1 && (z - g.z).abs() <= 1)
    };
    let reach = OUTER as i32;
    let mut cells = Vec::new();
    for x in cx - reach..=cx + reach {
        for z in cz - reach..=cz + reach {
            let d = (((x - cx).pow(2) + (z - cz).pow(2)) as f32).sqrt();
            if d > OUTER {
                continue;
            }
            let surface = *surfaces.get(&(x, z)).filter(|_| !trunk(x, z))?;
            let inner = d <= INNER;
            let fits = if inner {
                surface == floor
            } else {
                (surface - floor).abs() <= STEP
            };
            if !fits {
                return None;
            }
            cells.push(((x, z), surface, inner));
        }
    }
    Some(cells)
}

/// The nest's place on the top of the pool's needle `p`, as it would be with no pool, and the
/// height its seat is cut down to.
fn pool_site(shape: &Shape, p: &NeedlePlan) -> Option<(i32, i32, i32)> {
    let needles = &shape.needles;
    let top = p.top();
    let surfaces: BTreeMap<(i32, i32), i32> = top_columns(p)
        .into_iter()
        .filter_map(|(x, z)| Some(((x, z), dry_surface(needles, shape, p, x, z)?)))
        .collect();
    // the cells the clearing keeps: the pool's centre, and where it spills
    let (ax, az) = p.axis(top);
    // (only where the notch is: the cascade falls from there)
    let by_the_notch = |&(x, z): &(i32, i32)| {
        let (along, across) = p.notch_at(x, top, z);
        along >= 0.0 && across.abs() <= NOTCH_HALF + 1.0
    };
    let mut kept: Vec<(i32, i32)> = surfaces
        .keys()
        .copied()
        .filter(|at| by_the_notch(at) && spills(needles, shape, p, at.0, at.1))
        .collect();
    kept.push((ax.round() as i32, az.round() as i32));
    let trunk = |x: i32, z: i32| {
        p.giant
            .as_ref()
            .is_some_and(|g| (x - g.x).abs() <= 1 && (z - g.z).abs() <= 1)
    };
    // the height of the seat at a place, where it holds one
    let seat = |(cx, cz): (i32, i32)| {
        let clear = POOL_CLEAR * POOL_CLEAR;
        if kept
            .iter()
            .any(|&(x, z)| (x - cx).pow(2) + (z - cz).pow(2) <= clear)
        {
            return None;
        }
        let (mut low, mut high) = (i32::MAX, i32::MIN);
        for x in cx - SEAT..=cx + SEAT {
            for z in cz - SEAT..=cz + SEAT {
                if (x - cx).pow(2) + (z - cz).pow(2) > SEAT * SEAT {
                    continue;
                }
                let surface = *surfaces.get(&(x, z)).filter(|_| !trunk(x, z))?;
                (low, high) = (low.min(surface), high.max(surface));
            }
        }
        (high - low <= SEAT_CUT).then_some(low)
    };
    let score = |(x, z): (i32, i32)| match &p.giant {
        Some(g) => ((x - g.x) as f32).hypot((z - g.z) as f32),
        None => -p.notch_at(x, top, z).0,
    };
    let (at, level) = surfaces
        .keys()
        .filter_map(|&at| Some((at, seat(at)?)))
        .max_by(|a, b| score(a.0).total_cmp(&score(b.0)))?;
    Some((at.0, at.1, level))
}

/// The nest on the top of `p` and its cells: at `centre` (on a pool's needle), or where it fits
/// nearest the top's axis; none where none fits.
fn nest(
    shape: &Shape,
    p: &NeedlePlan,
    centre: Option<(i32, i32)>,
    matriarch: bool,
) -> Option<(Nest, Planted)> {
    let needles = &shape.needles;
    let (ax, az) = p.axis(p.top());
    // the caps the nest may stand on: around its place, where it is given
    let columns = match centre {
        Some((cx, cz)) => (cx - SEAT..=cx + SEAT)
            .flat_map(|x| (cz - SEAT..=cz + SEAT).map(move |z| (x, z)))
            .collect(),
        None => top_columns(p),
    };
    let surfaces: BTreeMap<(i32, i32), i32> = columns
        .into_iter()
        .filter_map(|(x, z)| {
            let c = cap(needles, shape, p, x, z).filter(|c| !c.wet)?;
            Some(((x, z), c.surface))
        })
        .collect();
    let nearest = |&(x, z): &(i32, i32)| (x as f32 - ax).hypot(z as f32 - az);
    let (centre, cells) = match centre {
        Some(at) => (at, fits(&surfaces, p, at)?),
        None => surfaces
            .keys()
            .filter_map(|&at| Some((at, fits(&surfaces, p, at)?)))
            .min_by(|a, b| nearest(&a.0).total_cmp(&nearest(&b.0)))?,
    };
    let y = surfaces[&centre] + 1;
    // the eggs, on floor cells drawn by a hash of the nest
    let at = u64::from(centre.0 as u32) << 32 | u64::from(centre.1 as u32);
    let key = mix(draw(&shape.site, DRAWS) ^ at);
    let count = EGGS.0 + key % (EGGS.1 - EGGS.0 + 1);
    let mut floor: Vec<(i32, i32)> = cells.iter().filter(|c| c.2).map(|c| c.0).collect();
    floor.sort_by_key(|&(x, z)| mix(key ^ (u64::from(x as u32) << 32 | u64::from(z as u32))));
    let eggs = &floor[..count as usize];
    let mut columns: BTreeMap<(i32, i32), Vec<Span>> = BTreeMap::new();
    for ((x, z), surface, inner) in cells {
        let span = if inner {
            Span {
                lo: y,
                hi: y,
                what: eggs.contains(&(x, z)).then_some(Material::WyvernEgg),
            }
        } else {
            Span {
                lo: surface + 1,
                hi: surface + HIGH,
                what: Some(Material::Nest),
            }
        };
        columns.insert((x, z), vec![span]);
    }
    let nest = Nest {
        x: centre.0,
        y,
        z: centre.1,
        matriarch,
    };
    Some((nest, Planted::new(columns)?))
}

/// Whether a nest stands within `CLEAR` of the column `(x, z)`, where no small tree grows.
pub(crate) fn clears(shape: &Shape, x: i32, z: i32) -> bool {
    shape
        .nests
        .list
        .iter()
        .any(|n| (n.x - x).pow(2) + (n.z - z).pow(2) <= CLEAR * CLEAR)
}

/// The nests of the shape, le Doigt's first.
pub fn nests(shape: &Shape) -> &[Nest] {
    &shape.nests.list
}

/// What the nests put in the column `(x, z)`: its runs of cells.
pub(crate) fn hits(shape: &Shape, x: i32, z: i32) -> &[Span] {
    shape
        .nests
        .planted
        .iter()
        .find_map(|p| p.hits(x, z))
        .unwrap_or(&[])
}

/// The nests' cell at `y` of the column, in the shaft's air: a ring's, an egg, or the air of a
/// floor.
pub(crate) fn nest_cell(column: &Column, y: i32) -> Option<Cell> {
    span_at(column.nests, y).map(|s| s.what.map_or(Cell::Air, Cell::Put))
}

#[cfg(test)]
mod tests {
    use crate::*;
    use Cell::*;
    use Material::{Grass, JungleLog, OakLog, Water, WyvernEgg};

    fn shapes() -> Vec<Shape> {
        SITES
            .iter()
            .map(|&site| Shape::new(site, &|_, _| TEST_GROUND))
            .collect()
    }

    #[test]
    fn le_doigt_always_has_a_nest() {
        // on every site, flat or sloped
        let sloped = sloped_shape();
        for shape in shapes().iter().chain([&sloped]) {
            let first = nests(shape).first().copied();
            let doigt = needles(shape).iter().find(|n| n.top == DOIGT_TOP);
            let on = first.zip(doigt).is_some_and(|(nest, n)| {
                nest.matriarch && (n.x - nest.x as f32).hypot(n.z - nest.z as f32) < n.base
            });
            assert!(on, "{:?}: {first:?}", shape.site);
        }
    }

    /// The needle whose top holds the nest.
    fn needle_of<'a>(shape: &'a Shape, nest: &Nest) -> &'a Needle {
        needles(shape)
            .iter()
            .filter(|n| (n.top - CAP_DEPTH..=n.top + 1).contains(&nest.y))
            .min_by(|a, b| {
                let d = |n: &Needle| (n.x - nest.x as f32).hypot(n.z - nest.z as f32);
                d(a).total_cmp(&d(b))
            })
            .expect("a needle under the nest")
    }

    const CAP_DEPTH: i32 = 8;

    #[test]
    fn nests_on_the_highest_needles() {
        for shape in shapes() {
            let site = shape.site;
            let list = nests(&shape);
            assert!((2..=6).contains(&list.len()), "{site:?}: {list:?}");
            assert!(list[0].matriarch, "{site:?}: {list:?}");
            assert_eq!(needle_of(&shape, &list[0]).top, DOIGT_TOP, "{site:?}");
            let mut last = DOIGT_TOP;
            for (i, nest) in list.iter().enumerate() {
                let n = needle_of(&shape, nest);
                let what = format!("{site:?}: {nest:?}");
                if i > 0 {
                    assert!(!nest.matriarch, "{what}");
                    assert!(n.top >= VEIL_TOP + 20 && n.top < DOIGT_TOP, "{what}");
                    assert!(n.top <= last, "{what}: not the highest first");
                    last = n.top;
                    assert!(
                        list[..i].iter().all(|m| needle_of(&shape, m) != n),
                        "{what}: two on a needle"
                    );
                }
                let (mut eggs, mut ring) = (0, 0);
                for dx in -4..=4_i32 {
                    for dz in -4..=4_i32 {
                        let (x, z) = (nest.x + dx, nest.z + dz);
                        let c = column(&shape, x, z, TEST_GROUND);
                        let d = ((dx * dx + dz * dz) as f32).sqrt();
                        let at = |y: i32| c.cell(y);
                        let cells: Vec<i32> = (nest.y - 3..=nest.y + 4)
                            .filter(|&y| at(y) == Put(Material::Nest))
                            .collect();
                        let here = format!("{what}: ({x}, {z})");
                        // no tree's log over the nest, in its ring or its floor
                        let logs =
                            (nest.y..=nest.y + 4).any(|y| matches!(at(y), Put(OakLog | JungleLog)));
                        if d <= 3.0 {
                            assert!(!logs, "{here}: a log");
                        }
                        if d <= 1.5 {
                            // the floor: grass, and an egg or air on it
                            assert!(cells.is_empty(), "{here}: {cells:?}");
                            assert_eq!(at(nest.y - 1), Put(Grass), "{here}");
                            match at(nest.y) {
                                Put(WyvernEgg) => eggs += 1,
                                Air => {}
                                other => panic!("{here}: {other:?} on the floor"),
                            }
                            // an egg does not hide the sky
                            let surface = c.surface(nest.y + 20);
                            assert_eq!(surface, Some(nest.y - 1), "{here}");
                        } else if d <= 3.0 {
                            // the ring: 2 high, on the grass
                            assert_eq!(cells.len(), 2, "{here}: {cells:?}");
                            assert_eq!(cells[1], cells[0] + 1, "{here}: {cells:?}");
                            assert_eq!(at(cells[0] - 1), Put(Grass), "{here}");
                            assert!((cells[0] - nest.y).abs() <= 1, "{here}: {cells:?}");
                            ring += 1;
                        } else {
                            assert!(cells.is_empty(), "{here}: {cells:?}");
                        }
                    }
                }
                assert!((1..=3).contains(&eggs), "{what}: {eggs} eggs");
                // the cells within 3 of its centre but its floor's 9
                assert_eq!(ring, 20, "{what}");
            }
            // le Doigt's pool keeps clear of the nest, and still holds water
            let doigt = needle_of(&shape, &list[0]);
            let (cx, cz) = (doigt.x.round() as i32, doigt.z.round() as i32);
            let water = (cx - 20..=cx + 20)
                .flat_map(|x| (cz - 20..=cz + 20).map(move |z| (x, z)))
                .filter(|&(x, z)| {
                    column(&shape, x, z, TEST_GROUND).cell(doigt.top - 1) == Put(Water)
                })
                .count();
            assert!(water >= 20, "{site:?}: {water} cells of le Doigt's pool");
            // up to 5 more than le Doigt's, on each needle 20 over the Veil but where none fits
            let high = needles(&shape)
                .iter()
                .filter(|n| n.top >= VEIL_TOP + 20 && n.top < DOIGT_TOP)
                .count();
            assert!(list.len() - 1 <= high.min(5), "{site:?}");
        }
    }
}
