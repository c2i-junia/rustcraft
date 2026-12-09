//! The rivers: three, out of the three deepest bays of the mouth, meandering away from the lip
//! across the ground for 60 to 90 blocks, and falling at the lip as a curtain into its basins
//! (`basins`).
//!
//! A river leaves the lip on the ray of its bay's angle `A`. Its centre line `θc(r) = a + 0.10
//! sin(r / 37 + 3a) + 0.05 sin(r / 13)` is sampled every block of `r` from `R0 - 2` to `R0 - 2 +
//! length` (`R0` at `A`), `a` such that `θc(R0 - 2) = A`; inside the lip it goes on straight
//! along that ray, where the curtain hangs. Its water, from `L - 2` to `L`, `L` the lowest
//! ground of the centre line's samples minus 1, lies on a bed of limestone between banks of
//! limestone; the gorge over it is carved to the sky, its sides faced in limestone under the
//! engine's top 3 rows, and dammed like the wall. The curtain hangs at `rs`, the least `Rw` on
//! the ray across the curtain's width, from `L` down to the lake, minus 1.5, so that it hangs
//! clear of the rock: in the shaft's air of the band, from `rs` out, the river goes on as a spout
//! of limestone over the shaft, its bed and banks around its water, and falls from its end. The
//! fall is real water (`Material::Falls`): the cells of the shaft's air inside `rs` beside the
//! spout's water, a block thick, from `L` (where it spills, at level 1) down to the water of the
//! lake, which it plunges into. Only the fall's top touches the air beside the water.

use crate::galleries::segment_distance;
use crate::site::draw;
use crate::wall::{bays, least_wall_radius, uniform};
use crate::{outline, Cell, Column, Material, Shape, LIQUID_MARGIN, REACH, SKIN, WATER_TOP};

/// A river: the world angle of the ray it leaves the lip on, its width, its length from the lip
/// out, the height `L` of its water, and the radius `rs` its curtain hangs at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct River {
    pub angle: f32,
    pub width: f32,
    pub length: f32,
    pub level: i32,
    pub curtain: f32,
}

const COUNT: usize = 3;
const WIDTH: (f32, f32) = (8.0, 14.0);
const LENGTH: (i32, i32) = (60, 90);
/// The meanders of the centre line, each `(amplitude, spacing, turns of a)`: `amplitude sin(r /
/// spacing + turns a)`.
const MEANDERS: [(f32, f32, f32); 2] = [(0.10, 37.0, 3.0), (0.05, 13.0, 0.0)];
/// How far inside the outline the centre line starts, and how much farther in its straight part
/// along the ray reaches: past the curtain, which hangs within 10 of the start on every site
/// tried (`three_rivers_at_the_deepest_bays` keeps it 20 out of the straight part's end).
const FROM_OUTLINE: f32 = 2.0;
const INSIDE: f32 = 40.0;
/// How far inside the least wall the curtain hangs, and how thick it is.
const CURTAIN_GAP: f32 = 1.5;
const CURTAIN_THICK: f32 = 2.0;
/// The rows of water under `L`, the bed under them.
pub(crate) const DEPTH: i32 = 3;
/// How far beyond the water the banks of put limestone reach, and the fall that spills from the
/// spout (what keeps clear of it): a block beside the water is never more than 1 farther from
/// the centre line.
pub(crate) const BANK: f32 = 2.0;
pub(crate) const SPILL: f32 = 1.5;
/// The engine's top rows of the ground, which the gorge's sides keep (as the lip does).
const TOP_ROWS: i32 = 3;
/// How far inside the centre line's start the wall's least is looked for across the curtain's
/// width (`rs`): the wall is never that far inside the outline at a bay.
const NEAR: f32 = 30.0;
/// The first number drawn for the rivers, clear of those of the wall (10 000 to 16 000), the
/// ledges and galleries (under 1 000) and the needles (from 100 000).
const DRAWS: u64 = 20_000;

/// The rivers of a shape, and what their cells need.
#[derive(Default)]
pub(crate) struct Rivers {
    list: Vec<River>,
    pub(crate) plans: Vec<RiverPlan>,
}

/// A river and what its cells need: half its width, its centre line from inside the lip out
/// (from the centre of the shaft), and the box that holds its band and dam.
pub(crate) struct RiverPlan {
    pub(crate) river: River,
    pub(crate) half: f32,
    pub(crate) line: Vec<(f32, f32)>,
    /// The curtain falls down to over this row: the water's top of the first basin under it
    /// (`basins`), or the Lagoon's.
    pub(crate) stop: i32,
    pub(crate) min: (f32, f32),
    pub(crate) max: (f32, f32),
}

/// `θc(r) - a`: how far the centre line has turned from `a` at `r`.
fn meander(a: f32, r: f32) -> f32 {
    MEANDERS
        .iter()
        .map(|&(amplitude, spacing, turns)| amplitude * (r / spacing + turns * a).sin())
        .sum()
}

/// How far the point `(dx, dz)` from the centre, `r` out, is from the centre line, when it is
/// within `reach` of it (more than `reach` else). The line's samples out from its start are a
/// block of `r` apart, and `r` changes no faster than the distance: only the segments within
/// `reach` of `r` are looked at, and the straight part in.
pub(crate) fn distance(line: &[(f32, f32)], dx: f32, dz: f32, r: f32, reach: f32) -> f32 {
    let out = r - line[1].0.hypot(line[1].1);
    let first = (out - reach).floor().max(1.0) as usize;
    let last = ((out + reach).ceil() + 3.0).max(0.0) as usize;
    let segments = if first + 1 < last.min(line.len()) {
        &line[first..last.min(line.len())]
    } else {
        &[]
    };
    segments
        .windows(2)
        .map(|w| segment_distance((dx, dz), w[0], w[1]))
        .fold(segment_distance((dx, dz), line[0], line[1]), f32::min)
}

/// How far out of a river's water its plan reaches: the skin of its gorge, the dam, a block.
pub(crate) fn reach_out(half: f32) -> f32 {
    half + (SKIN + LIQUID_MARGIN + 1) as f32
}

impl Rivers {
    /// The rivers of `shape`, whose wall is planned, over the engine's ground `ground`: one at
    /// each of the three deepest bays, the deepest first.
    pub(crate) fn new(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32) -> Self {
        let site = &shape.site;
        let mut deepest = bays(shape);
        deepest.sort_by(|a, b| b.1.total_cmp(&a.1));
        let plans: Vec<RiverPlan> = deepest
            .iter()
            .take(COUNT)
            .enumerate()
            .map(|(i, &(angle, _))| {
                let i = i as u64;
                let width = uniform(site, DRAWS + i, WIDTH);
                let span = (LENGTH.1 - LENGTH.0 + 1) as u64;
                let drawn = LENGTH.0 + (draw(site, DRAWS + 100 + i) % span) as i32;
                RiverPlan::new(shape, ground, angle, width, drawn)
            })
            .collect();
        Self {
            list: plans.iter().map(|p| p.river).collect(),
            plans,
        }
    }
}

impl RiverPlan {
    fn new(
        shape: &Shape,
        ground: &dyn Fn(i32, i32) -> i32,
        angle: f32,
        width: f32,
        drawn: i32,
    ) -> Self {
        let site = &shape.site;
        let half = width / 2.0;
        let start = outline(shape, angle) - FROM_OUTLINE;
        // `a` such that the line leaves the lip on the ray: `a + meander(a)` grows at least
        // 0.7 as fast as `a`, so this converges
        let mut a = angle;
        for _ in 0..40 {
            a = angle - meander(a, start);
        }
        let at = |r: f32| {
            let theta = a + meander(a, r);
            (r * theta.cos(), r * theta.sin())
        };
        // as long as drawn, short of leaving the region with its dam (60 always fits: the
        // outline is under 252)
        let out = reach_out(half);
        let fits = |(x, z): (f32, f32)| x.abs().max(z.abs()) + out <= REACH as f32;
        let length = (LENGTH.0..=drawn)
            .take_while(|&k| fits(at(start + k as f32)))
            .last()
            .unwrap_or(LENGTH.0);
        let samples: Vec<(f32, f32)> = (0..=length).map(|k| at(start + k as f32)).collect();
        let level = samples
            .iter()
            .map(|&(x, z)| ground(site.x + x.round() as i32, site.z + z.round() as i32))
            .min()
            .expect("samples")
            - 1;
        let inside = start - INSIDE;
        let line: Vec<(f32, f32)> = [(inside * angle.cos(), inside * angle.sin())]
            .into_iter()
            .chain(samples.iter().copied())
            .collect();
        // the curtain: inside the least wall across its width and a block, from `L` down to the
        // lake, so that it hangs clear of the rock, and the water on the ray is out of it
        let wide = (half + SPILL + 1.0) / (start - NEAR);
        let steps = (2.0 * wide * start / 0.3).ceil() as usize;
        let least = (0..=steps)
            .map(|k| {
                let off = wide * (2.0 * k as f32 / steps as f32 - 1.0);
                least_wall_radius(shape, angle + off, WATER_TOP, level)
            })
            .fold(f32::INFINITY, f32::min);
        let curtain = least - CURTAIN_GAP;
        let (min, max) = line.iter().fold(
            (
                (f32::INFINITY, f32::INFINITY),
                (f32::NEG_INFINITY, f32::NEG_INFINITY),
            ),
            |(min, max), &(x, z)| {
                (
                    (min.0.min(x - out), min.1.min(z - out)),
                    (max.0.max(x + out), max.1.max(z + out)),
                )
            },
        );
        Self {
            river: River {
                angle,
                width,
                length: length as f32,
                level,
                curtain,
            },
            half,
            line,
            stop: WATER_TOP,
            min,
            max,
        }
    }
}

impl RiverPlan {
    /// The river's cell at `y` of the column, `d` from its centre line, where the wall's (and
    /// the shaft's air) is `wall`; `None` where the wall's stays. `falls` is whether the
    /// column is of the fall: inside the curtain's radius, beside a column of the spout's water.
    fn cell(&self, column: &Column, d: f32, falls: bool, y: i32, wall: Cell) -> Option<Cell> {
        use Material::{Falls, Limestone, Water};
        let River { level, curtain, .. } = self.river;
        let (half, r, ground) = (self.half, column.r, column.ground);
        if y <= WATER_TOP {
            return None;
        }
        let low = level - DEPTH;
        if wall == Cell::Air {
            // the shaft's air: the spout out of the curtain's radius, its fall inside it
            if r >= curtain && d <= half + BANK && (low..=level).contains(&y) {
                let water = y > low && d <= half;
                return Some(Cell::Put(if water { Water } else { Limestone }));
            }
            let falls = falls && y <= level && y > self.stop;
            return falls.then_some(Cell::Put(Falls));
        }
        if d <= half {
            if y > level {
                return Some(Cell::Air);
            }
            if y > level - DEPTH {
                return Some(Cell::Put(Water));
            }
            if y == level - DEPTH {
                return Some(Cell::Put(Limestone));
            }
        }
        if d <= half + BANK && (low..=level).contains(&y) {
            return Some(Cell::Put(Limestone));
        }
        if d <= half + SKIN as f32 && (low..=ground - TOP_ROWS).contains(&y) {
            return Some(Cell::Face(Limestone));
        }
        // the dam, where the wall leaves the engine's
        let dammed = d <= half + (SKIN + LIQUID_MARGIN) as f32 && y >= low - LIQUID_MARGIN;
        (dammed && wall == Cell::Keep).then_some(Cell::Dam)
    }
}

/// The rivers of the shape.
pub fn rivers(shape: &Shape) -> &[River] {
    &shape.rivers.list
}

/// A river whose plan holds a column, how far the column is from its centre line, and whether
/// it is of its fall (`RiverPlan::cell`).
pub(crate) struct RiverHit {
    n: usize,
    d: f32,
    falls: bool,
}

/// The rivers whose plan holds the column `(dx, dz)` from the centre.
pub(crate) fn river_hits(shape: &Shape, dx: f32, dz: f32) -> Vec<RiverHit> {
    let plans = &shape.rivers.plans;
    (0..plans.len())
        .filter_map(|n| {
            let p = &plans[n];
            if dx < p.min.0 || dx > p.max.0 || dz < p.min.1 || dz > p.max.1 {
                return None;
            }
            let reach = reach_out(p.half);
            let d = distance(&p.line, dx, dz, dx.hypot(dz), reach);
            if d > reach {
                return None;
            }
            // inside the curtain's radius, beside the spout's water: a column a block out along
            // x or z, out of the radius, within the water's half-width
            let r = dx.hypot(dz);
            let curtain = p.river.curtain;
            let falls = r < curtain
                && r >= curtain - 1.5
                && [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
                    .iter()
                    .any(|&(ox, oz)| {
                        let (x, z) = (dx + ox, dz + oz);
                        let r = x.hypot(z);
                        r >= curtain && distance(&p.line, x, z, r, reach) <= p.half
                    });
            Some(RiverHit { n, d, falls })
        })
        .collect()
}

/// The rivers' cell at `y` of the column over the wall's `wall`, where they have one.
pub(crate) fn river_cell(column: &Column, y: i32, wall: Cell) -> Option<Cell> {
    let plans = &column.shape.rivers.plans;
    column
        .rivers
        .iter()
        .find_map(|hit| plans[hit.n].cell(column, hit.d, hit.falls, y, wall))
}

/// The rows of the column where a river's spout (`RiverPlan::cell`) may put limestone over the
/// shaft's air, which hides the sky.
pub(crate) fn hiding_rows<'a>(column: &'a Column) -> impl Iterator<Item = (i32, i32)> + 'a {
    let plans = &column.shape.rivers.plans;
    column.rivers.iter().filter_map(move |hit| {
        let p = &plans[hit.n];
        let spout = column.r >= p.river.curtain && hit.d <= p.half + BANK;
        spout.then_some((p.river.level - DEPTH, p.river.level))
    })
}

/// Whether the cell at `y` of the column is over a river's water, in its gorge or in the shaft
/// over its cascade: nothing hangs or grows there.
pub(crate) fn in_gorge(column: &Column, y: i32) -> bool {
    let plans = &column.shape.rivers.plans;
    column.rivers.iter().any(|hit| {
        let p = &plans[hit.n];
        hit.d <= p.half + SPILL && y > p.river.level && column.r >= p.river.curtain - CURTAIN_THICK
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::TAU;

    use super::distance;
    use crate::galleries::{gallery_air, gallery_amber};
    use crate::leaning::span_at;
    use crate::ledges::tests::{hashed_shape, hashed_site};
    use crate::needles::needle_cell;
    use crate::*;
    use std::collections::HashMap;
    use {Cell::*, Material::*};

    /// The columns of river `n` of `shape` within `out` of its water, `from` or more from the
    /// centre.
    pub(crate) fn footprint(shape: &Shape, n: usize, out: f32, from: f32) -> Vec<(i32, i32)> {
        let p = &shape.rivers.plans[n];
        let mut columns = Vec::new();
        for x in p.min.0.floor() as i32..=p.max.0.ceil() as i32 {
            for z in p.min.1.floor() as i32..=p.max.1.ceil() as i32 {
                let (dx, dz) = (x as f32, z as f32);
                let r = dx.hypot(dz);
                if r >= from && distance(&p.line, dx, dz, r, p.half + out) <= p.half + out {
                    columns.push((shape.site.x + x, shape.site.z + z));
                }
            }
        }
        columns
    }

    /// Whether the column is in a river's band: its water and the limestone and cascade that
    /// hold it.
    pub(crate) fn in_band(c: &Column) -> bool {
        let plans = &c.shape.rivers.plans;
        c.rivers
            .iter()
            .any(|hit| hit.d <= plans[hit.n].half + super::BANK)
    }

    /// How far apart two angles are, in [0, PI].
    fn apart(a: f32, b: f32) -> f32 {
        let d = (a - b).rem_euclid(TAU);
        d.min(TAU - d)
    }

    /// The column `t` out on the ray of `angle`.
    fn on_ray(shape: &Shape, angle: f32, t: f32) -> (i32, i32) {
        (
            shape.site.x + (t * angle.cos()).round() as i32,
            shape.site.z + (t * angle.sin()).round() as i32,
        )
    }

    /// Whether the cell at `y` of the column is of a cradle or of a needle, or in a gallery:
    /// what a curtain goes on under.
    fn of_the_woods(c: &Column, y: i32) -> bool {
        span_at(c.garden, y).is_some()
            || y < 0 && (gallery_air(&c.galleries, y) || gallery_amber(&c.galleries, y))
            || needle_cell(c, y).is_some_and(|cell| cell != Put(Falls))
    }

    #[test]
    fn three_rivers_at_the_deepest_bays() {
        let shapes = SITES
            .iter()
            .map(|site| Shape::new(*site, &|_, _| TEST_GROUND))
            .chain((0..16).map(hashed_shape));
        for (s, shape) in shapes.enumerate() {
            let all = rivers(&shape);
            assert_eq!(all.len(), 3, "shape {s}");
            let mut bays = crate::wall::bays(&shape);
            bays.sort_by(|a, b| b.1.total_cmp(&a.1));
            for &(bay, _) in &bays[..3] {
                let river = all.iter().find(|r| apart(r.angle, bay) <= 0.05);
                let what = format!("shape {s}, the bay at {bay}: {all:?}");
                let river = river.unwrap_or_else(|| panic!("{what}: no river"));
                assert!((8.0..=14.0).contains(&river.width), "{what}");
                assert!((60.0..=90.0).contains(&river.length), "{what}");
                // the curtain hangs on the straight part of the line, inside the lip
                let p = shape.rivers.plans.iter().find(|p| p.river == *river);
                let line = &p.expect("its plan").line;
                let (inner, start) = (line[0].0.hypot(line[0].1), line[1].0.hypot(line[1].1));
                assert!(river.curtain - 20.0 > inner, "{what}: from {inner}");
                assert!(river.curtain < start + 10.0, "{what}: from {start}");
                assert!((start - outline(&shape, river.angle) + 2.0).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn a_river_lies_under_the_ground() {
        // on a slope, every cell of a river's water is under its column's ground, and the gorge
        // over it is as deep as the ground is high over the lowest of its centre line
        let shape = sloped_shape();
        let mut deepest = 0;
        for (n, river) in rivers(&shape).iter().enumerate() {
            let mut water = 0;
            for (x, z) in footprint(&shape, n, 1.0, 0.0) {
                let g = sloped_ground(x, z);
                let c = column(&shape, x, z, g);
                for y in river.level - 4..=river.level + 1 {
                    if c.cell(y) == Put(Water) {
                        water += 1;
                        deepest = deepest.max(g - river.level);
                        assert!(y < g, "river {n}: the water at ({x}, {y}, {z}) is over {g}");
                    }
                }
            }
            assert!(water >= 1000, "river {n}: {water} cells of water");
        }
        assert!(deepest >= 3, "the deepest gorge: {deepest}");
    }

    #[test]
    fn a_river_falls_as_a_curtain_to_its_basins() {
        // the fall's columns, inside the curtain's radius beside the spout's water, span the
        // river's width (a staircase on a slant); each falls from the river's water down to over the first
        // basin's water (or the Lagoon's ground or water, for a river without basins), but
        // where a cradle or the rock of a needle is in the way, and that water (or the
        // Lagoon's ground or water) is under it
        for shape in site_shapes() {
            let site = shape.site;
            assert_eq!(rivers(shape).len(), 3, "{site:?}");
            for (k, river) in rivers(shape).iter().enumerate() {
                let what = format!("{site:?}, {river:?}");
                let stop = shape.rivers.plans[k].stop;
                let mut columns: Vec<(i32, i32)> = Vec::new();
                for (x, z) in footprint(shape, k, 1.0, river.curtain - 2.0) {
                    let c = column(shape, x, z, TEST_GROUND);
                    if c.cell(river.level) != Put(Falls) {
                        continue;
                    }
                    columns.push((x, z));
                    let floor = if stop > WATER_TOP {
                        stop
                    } else {
                        floor_ground(shape, x, z).max(WATER_TOP)
                    };
                    for y in floor + 1..=river.level {
                        if !of_the_woods(&c, y) {
                            assert_eq!(c.cell(y), Put(Falls), "{what}: ({x}, {y}, {z})");
                        }
                    }
                    if stop > WATER_TOP {
                        assert_eq!(c.cell(stop), Put(Water), "{what}: ({x}, {stop}, {z})");
                    } else {
                        for y in FLOOR_Y..=floor {
                            let cell = c.cell(y);
                            assert!(
                                matches!(cell, Put(Water | Grass | Moss | Dirt | Rootstone)),
                                "{what}: ({x}, {y}, {z}) is {cell:?}"
                            );
                        }
                    }
                }
                let span = columns
                    .iter()
                    .flat_map(|a| columns.iter().map(move |b| (a, b)))
                    .map(|(a, b)| ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32))
                    .fold(0.0, f32::max);
                assert!(span >= river.width - 3.0, "{what}: the fall spans {span}");
            }
        }
    }

    #[test]
    fn the_spout_holds_its_water_over_the_fall() {
        // on many sites, over flat, sloped and bumpy ground: each river falls, every cell of
        // its fall has a fall, water or ground under it, never the air; and on some of them, no
        // water of the river has air, a liana or leaves beside it or under it
        let bumpy = |x: i32, z: i32| {
            (74.0 + 4.0 * (x as f32 / 9.0).sin() + 3.0 * (z as f32 / 11.0).cos()).round() as i32
        };
        type Ground<'a> = &'a (dyn Fn(i32, i32) -> i32 + Sync);
        let grounds: [(&str, Ground); 3] = [
            ("flat", &|_, _| TEST_GROUND),
            ("sloped", &sloped_ground),
            ("bumpy", &bumpy),
        ];
        let open = |cell: Cell| {
            matches!(
                cell,
                Air | Put(Liana | OakLeaves | JungleLeaves | Leaves | HangingRoots)
            )
        };
        // Work through the 72 (site, ground) pairs on a bounded worker pool to avoid spawning 72
        // OS threads at once alongside the rest of the test suite.
        let pairs: Vec<_> = (0..24)
            .flat_map(|s| grounds.iter().map(move |&g| (s, g)))
            .collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = std::thread::available_parallelism()
            .map_or(4, usize::from)
            .min(8)
            .min(pairs.len());
        let falls: usize = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut falls = 0;
                        loop {
                            let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(&(s, (name, ground))) = pairs.get(idx) else {
                                break;
                            };
                            let shape = Shape::new(hashed_site(s), ground);
                            for (n, river) in rivers(&shape).iter().enumerate() {
                                let what = format!("site {s}, {name}, river {n}");
                                let mut neighbours = HashMap::new();
                                let mut fall = 0;
                                for (x, z) in footprint(&shape, n, 2.0, 0.0) {
                                    let c = column(&shape, x, z, ground(x, z));
                                    let stop = shape.rivers.plans[n].stop;
                                    let mut under = c.cell(stop - 1);
                                    for y in stop..=river.level {
                                        let cell = c.cell(y);
                                        if cell == Put(Falls) {
                                            fall += 1;
                                            assert!(
                                                under != Air,
                                                "{what}: the fall at ({x}, {y}, {z}) is over the air"
                                            );
                                        }
                                        under = cell;
                                    }
                                    if s >= 4 {
                                        continue;
                                    }
                                    for y in river.level - 2..=river.level {
                                        if c.cell(y) != Put(Water) {
                                            continue;
                                        }
                                        for (dx, dy, dz) in [
                                            (1, 0, 0),
                                            (-1, 0, 0),
                                            (0, 0, 1),
                                            (0, 0, -1),
                                            (0, -1, 0),
                                        ] {
                                            let (nx, nz) = (x + dx, z + dz);
                                            let neighbour = if dx == 0 && dz == 0 {
                                                &c
                                            } else {
                                                neighbours.entry((nx, nz)).or_insert_with(|| {
                                                    column(&shape, nx, nz, ground(nx, nz))
                                                })
                                            };
                                            let cell = neighbour.cell(y + dy);
                                            assert!(
                                                !open(cell),
                                                "{what}: the water at ({x}, {y}, {z}) meets {cell:?}"
                                            );
                                        }
                                    }
                                }
                                assert!(fall > 0, "{what}: no fall");
                                falls += fall;
                            }
                        }
                        falls
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .sum()
        });
        assert!(falls >= 10_000, "{falls} cells of falls");
    }

    #[test]
    fn a_gorge_is_carved_and_faced() {
        // over the water, the gorge is air up over the ground, with nothing hanging or growing
        // in it; under the engine's top 3 rows, its sides are faced: a ground steeper than the
        // test's slope digs it 10 deep
        let steep = |x: i32, _z: i32| 60 + (x + 340) / 8;
        let shape = Shape::new(TEST_SITE, &steep);
        let mut faced = 0;
        for (n, river) in rivers(&shape).iter().enumerate() {
            // out of the shaft's inside, where a needle may stand in the band
            for (x, z) in footprint(&shape, n, 0.0, river.curtain - 2.0) {
                let g = steep(x, z);
                let c = column(&shape, x, z, g);
                for y in river.level + 1..=g.max(river.level) + 4 {
                    let here = c.cell(y);
                    assert_eq!(here, Air, "river {n}: ({x}, {y}, {z})");
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (sx, sz) = (x + dx, z + dz);
                        if y > steep(sx, sz) - 3 {
                            continue;
                        }
                        let side = column(&shape, sx, sz, steep(sx, sz)).cell(y);
                        assert!(
                            !matches!(side, Dam | Keep),
                            "river {n}: ({sx}, {y}, {sz}) beside the gorge is {side:?}"
                        );
                        faced += usize::from(side == Face(Limestone));
                    }
                }
            }
        }
        assert!(faced >= 100, "{faced} faces");
    }

    #[test]
    #[ignore = "a timing, for a quiet machine: $NATIVE -- --ignored fill"]
    fn filling_the_rivers_chunks_takes_under_a_second() {
        // the chunks of each river's water and gorge, along its centre line, and of its curtain
        // from the lip down to the lake
        use std::time::{Duration, Instant};
        let shape = tested();
        let mut chunks: Vec<[i32; 3]> = Vec::new();
        let mut add = |x: i32, y: i32, z: i32| {
            let chunk = [x, y, z].map(|v| v.div_euclid(16));
            if !chunks.contains(&chunk) {
                chunks.push(chunk);
            }
        };
        for (n, river) in rivers(shape).iter().enumerate() {
            for &(x, z) in shape.rivers.plans[n].line.iter().skip(1) {
                let (x, z) = (x.round() as i32, z.round() as i32);
                add(x, river.level, z);
                add(x, river.level - 8, z);
            }
            for y in (WATER_TOP..=river.level).step_by(16) {
                for side in [-1.0, 0.0, 1.0] {
                    let angle = river.angle + side * river.width / 2.0 / river.curtain;
                    let (x, z) = on_ray(shape, angle, river.curtain - 1.0);
                    add(x, y, z);
                }
            }
        }
        let (mut worst, start) = (Duration::ZERO, Instant::now());
        for &chunk in &chunks {
            let mut cells = [42; 4096];
            let one = Instant::now();
            fill_chunk(
                shape,
                chunk,
                std::hint::black_box(&mut cells),
                &PALETTE,
                &|_, _| TEST_GROUND,
            );
            worst = worst.max(one.elapsed());
        }
        let took = start.elapsed();
        println!(
            "{} river chunks in {took:?} ({:?} a chunk, the slowest {worst:?})",
            chunks.len(),
            took / chunks.len() as u32
        );
        assert!(took < Duration::from_secs(1) && worst < Duration::from_millis(100));
    }
}
