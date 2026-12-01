//! The rivers: three, out of the three deepest bays of the mouth, meandering away from the lip
//! across the ground for 60 to 90 blocks, and falling at the lip as a curtain to the lake.
//!
//! A river leaves the lip on the ray of its bay's angle `A`. Its centre line `θc(r) = a + 0.10
//! sin(r / 37 + 3a) + 0.05 sin(r / 13)` is sampled every block of `r` from `R0 - 2` to `R0 - 2 +
//! length` (`R0` at `A`), `a` such that `θc(R0 - 2) = A`; inside the lip it goes on straight
//! along that ray, where the curtain hangs. Its water, from `L - 2` to `L`, `L` the lowest
//! ground of the centre line's samples minus 1, lies on a bed of limestone between banks of
//! limestone; the gorge over it is carved to the sky, its sides faced in limestone under the
//! engine's top 3 rows, and dammed like the wall. At the lip, every cell of the shaft's air in
//! the river's band, 4 rows from `L` down, is cascade out from the curtain, so that no water
//! touches the air; the curtain, 2 thick, hangs straight at `rs` (the least `Rw` on the ray,
//! across the curtain's width, from `L` down to the lake, minus 1.5) down to over the lake. It
//! never replaces the rock of the woods or of a needle: it goes on under it.

use crate::galleries::segment_distance;
use crate::site::draw;
use crate::wall::{bays, in_shaft_air, least_wall_radius, uniform};
use crate::{outline, Cell, Column, Material, Shape, LAKE_TOP, LIQUID_MARGIN, REACH, SKIN};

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
/// The rows of water under `L`, the bed under them, and the rows of cascade at the lip.
const DEPTH: i32 = 3;
const LIP_ROWS: i32 = 4;
/// How far beyond the water the banks of put limestone reach, and the cascade at the lip: a
/// block beside the water is never more than 1 farther from the centre line.
const BANK: f32 = 2.0;
const SPILL: f32 = 1.5;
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
/// (from the centre of the shaft), how far in its cascade at the lip reaches, and the box that
/// holds its band and dam.
pub(crate) struct RiverPlan {
    pub(crate) river: River,
    pub(crate) half: f32,
    pub(crate) line: Vec<(f32, f32)>,
    pub(crate) lip: f32,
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
fn reach_out(half: f32) -> f32 {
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
                least_wall_radius(shape, angle + off, LAKE_TOP, level)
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
        let lip = lip(shape, ground, &line, half, curtain, level);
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
            lip,
            min,
            max,
        }
    }
}

/// How far in the cascade at the lip of a river reaches: in from the curtain, and a block and a
/// half in from any of the river's water nearer (the line turns away from its ray at its
/// start, and its band may meet the wall off the ray, where it is nearer), so that every cell
/// of the shaft's air beside the water is cascade. Water is out of the shaft's air, and
/// `half` at most in from the line's start, which is the outline less 2: only the columns from
/// there out to the curtain are looked at, near the start (the samples `k` blocks out of it
/// within `half` of them are at most `1.7 k` aside, the line turning by `r θc'`, under 1.65).
fn lip(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    line: &[(f32, f32)],
    half: f32,
    curtain: f32,
    level: i32,
) -> f32 {
    let site = &shape.site;
    let (x0, z0) = line[1];
    let inner = x0.hypot(z0) - half - 1.0;
    let mut lip = curtain - CURTAIN_THICK;
    let span = 1.7 * (curtain - inner).max(0.0) + half + 2.0;
    let (lo_x, hi_x) = ((x0 - span).floor() as i64, (x0 + span).ceil() as i64);
    let (lo_z, hi_z) = ((z0 - span).floor() as i64, (z0 + span).ceil() as i64);
    for dx in lo_x..=hi_x {
        for dz in lo_z..=hi_z {
            let r = ((dx * dx + dz * dz) as f64).sqrt() as f32;
            if r < inner || r + SPILL >= lip || distance(line, dx as f32, dz as f32, r, half) > half
            {
                continue;
            }
            let g = ground(site.x + dx as i32, site.z + dz as i32);
            if (level - DEPTH + 1..=level).any(|y| !in_shaft_air(shape, dx, dz, y, g)) {
                lip = r - SPILL;
            }
        }
    }
    lip
}

impl RiverPlan {
    /// The river's cell at `y` of a column `d` from its centre line, `r` from the centre, over
    /// the engine's ground `ground`, where the wall's (and the shaft's air) is `wall`; `None`
    /// where the wall's stays.
    fn cell(&self, d: f32, r: f32, ground: i32, y: i32, wall: Cell) -> Option<Cell> {
        use Material::{Cascade, Limestone, Water};
        let River { level, curtain, .. } = self.river;
        let half = self.half;
        if y <= LAKE_TOP {
            return None;
        }
        if wall == Cell::Air {
            // the shaft's air: the cascade at the lip, in front of the water, and the curtain
            let lip = y > level - LIP_ROWS && r >= self.lip;
            let hangs = (curtain - CURTAIN_THICK..curtain).contains(&r);
            let falls = d <= half + SPILL && y <= level && (lip || hangs);
            return falls.then_some(Cell::Put(Cascade));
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
        let low = level - DEPTH;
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

/// A river whose plan holds a column, and how far the column is from its centre line.
pub(crate) struct RiverHit {
    n: usize,
    d: f32,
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
            let d = distance(&p.line, dx, dz, dx.hypot(dz), reach_out(p.half));
            (d <= reach_out(p.half)).then_some(RiverHit { n, d })
        })
        .collect()
}

/// The cell at `y` of the column, the rivers' over the wall's `wall`.
pub(crate) fn river_cell(column: &Column, y: i32, wall: Cell) -> Cell {
    let plans = &column.shape.rivers.plans;
    column
        .rivers
        .iter()
        .find_map(|hit| plans[hit.n].cell(hit.d, column.r, column.ground, y, wall))
        .unwrap_or(wall)
}

/// Whether the cell at `y` of the column is over a river's water, in its gorge or in the shaft
/// over its cascade: nothing hangs or grows there.
pub(crate) fn in_gorge(column: &Column, y: i32) -> bool {
    let plans = &column.shape.rivers.plans;
    column.rivers.iter().any(|hit| {
        let p = &plans[hit.n];
        hit.d <= p.half + SPILL && y > p.river.level && column.r >= p.lip
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::TAU;

    use super::distance;
    use crate::galleries::{gallery_air, gallery_amber};
    use crate::ledges::ledge_cell;
    use crate::ledges::tests::hashed_shape;
    use crate::needles::needle_cell;
    use crate::*;
    use {Cell::*, Material::*};

    /// The columns of river `n` of `shape` within `out` of its water, out from its cascade at the
    /// lip.
    pub(crate) fn footprint(shape: &Shape, n: usize, out: f32) -> Vec<(i32, i32)> {
        let p = &shape.rivers.plans[n];
        let mut columns = Vec::new();
        for x in p.min.0.floor() as i32..=p.max.0.ceil() as i32 {
            for z in p.min.1.floor() as i32..=p.max.1.ceil() as i32 {
                let (dx, dz) = (x as f32, z as f32);
                let r = dx.hypot(dz);
                if r >= p.lip && distance(&p.line, dx, dz, r, p.half + out) <= p.half + out {
                    columns.push((shape.site.x + x, shape.site.z + z));
                }
            }
        }
        columns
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

    /// Whether the cell at `y` of the column is of the rock of the woods or of a needle, or in
    /// a gallery: what a curtain goes on under.
    fn of_the_woods(c: &Column, y: i32) -> bool {
        y < 0 && ledge_cell(c, y, c.radius(y)).is_some()
            || y < 0 && (gallery_air(&c.galleries, y) || gallery_amber(&c.galleries, y))
            || needle_cell(c, y).is_some_and(|cell| cell != Put(Cascade))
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
            for (x, z) in footprint(&shape, n, 1.0) {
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
    fn a_river_falls_as_a_curtain_to_the_lake() {
        // on its ray, 1 inside the curtain's radius, cascade from the river's water down to
        // over the lake, but where the rock of the woods or of a needle is in the way; and at y
        // 0 the curtain is as wide as the river
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            assert_eq!(rivers(&shape).len(), 3, "{site:?}");
            for river in rivers(&shape) {
                let what = format!("{site:?}, {river:?}");
                let (x, z) = on_ray(&shape, river.angle, river.curtain - 1.0);
                let c = column(&shape, x, z, TEST_GROUND);
                for y in LAKE_TOP + 1..=river.level {
                    if !of_the_woods(&c, y) {
                        assert_eq!(c.cell(y), Put(Cascade), "{what}: ({x}, {y}, {z})");
                    }
                }
                let half = (river.width / 2.0).floor() as i32;
                for side in -half..=half {
                    let angle = river.angle + side as f32 / (river.curtain - 1.0);
                    let (x, z) = on_ray(&shape, angle, river.curtain - 1.0);
                    let c = column(&shape, x, z, TEST_GROUND);
                    if !of_the_woods(&c, 0) {
                        assert_eq!(c.cell(0), Put(Cascade), "{what}: ({x}, 0, {z})");
                    }
                }
            }
        }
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
            for (x, z) in footprint(&shape, n, 0.0) {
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
            for y in (LAKE_TOP..=river.level).step_by(16) {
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
