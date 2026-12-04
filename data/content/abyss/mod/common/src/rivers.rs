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
//! engine's top 3 rows, and dammed like the wall. At the lip, the shaft's air of the river's
//! band joined to the curtain, 4 rows from `L` down, is cascade; where the band meets the shaft
//! elsewhere, its water is closed off by limestone, so that no water touches the air. The
//! curtain, 2 thick, hangs straight at `rs` (the least `Rw` on the ray, across the curtain's
//! width, from `L` down to the lake, minus 1.5) down to over the lake. It never replaces the
//! rock of the woods or of a needle: it goes on under it.

use crate::galleries::segment_distance;
use crate::site::draw;
use crate::wall::{bays, in_shaft_air, least_wall_radius, uniform, WALL_MOST};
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
/// The rows of water under `L`, the bed under them, and the rows of cascade at the lip.
pub(crate) const DEPTH: i32 = 3;
const LIP_ROWS: i32 = 4;
/// How far beyond the water the banks of put limestone reach, and the cascade at the lip: a
/// block beside the water is never more than 1 farther from the centre line.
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
/// (from the centre of the shaft), the columns of its cascade at the lip in each of the rows
/// `L - 3` to `L` and the cells of its water closed off from the shaft's air (`lip_zone`), both
/// in order, and the box that holds its band and dam.
pub(crate) struct RiverPlan {
    pub(crate) river: River,
    pub(crate) half: f32,
    pub(crate) line: Vec<(f32, f32)>,
    lip: [Vec<(i32, i32)>; LIP_ROWS as usize],
    closed: Vec<(i32, i32, i32)>,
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
    /// each of the three deepest bays, the deepest first. Without `lips`, their cascades and
    /// closed water (`lip_zone`, the ground of every column of their bands at the lip) are left
    /// empty: only a column's cells look at them.
    pub(crate) fn new(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32, lips: bool) -> Self {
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
                RiverPlan::new(shape, ground, angle, width, drawn, lips)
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
        lips: bool,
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
        let (lip, closed) = if lips {
            lip_zone(shape, ground, &line, half, curtain, level)
        } else {
            Default::default()
        };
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
            closed,
            stop: WATER_TOP,
            min,
            max,
        }
    }
}

/// The lip's cascade, row by row, and the water closed off: see `lip_zone`.
type LipZone = ([Vec<(i32, i32)>; LIP_ROWS as usize], Vec<(i32, i32, i32)>);

/// A column of a river's band: where it is, how far out, and its air in each lip row.
type BandColumn = ((i32, i32), f32, f32, [bool; LIP_ROWS as usize]);

/// The cascade at the lip of a river and its water closed off from the shaft's air.
///
/// Over the columns of the river's band the wall can reach, in each of the rows `L - 3` to
/// `L`: the cascade is the shaft's air of the band joined to the curtain (from its columns,
/// across sides, out of its inside), so that it never hangs alone over the air where the band
/// meets the shaft farther on; and a cell of water with the shaft's air out of that cascade
/// beside it or under it is a bank of limestone instead, so that no water touches the air.
/// The cells' air is worked out as their columns do (`in_shaft_air`): a cell beside water is
/// within a block and a half of the water's band, in the band.
fn lip_zone(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    line: &[(f32, f32)],
    half: f32,
    curtain: f32,
    level: i32,
) -> LipZone {
    const ROWS: usize = LIP_ROWS as usize;
    let site = &shape.site;
    let (wide, reach) = (half + SPILL, reach_out(half));
    let near: Vec<&(f32, f32)> = line
        .iter()
        .filter(|(x, z)| x.hypot(*z) < WALL_MOST + wide + 1.0)
        .collect();
    let lo = |f: fn(&(f32, f32)) -> f32| near.iter().map(|p| f(p)).fold(f32::INFINITY, f32::min);
    let hi = |f: fn(&(f32, f32)) -> f32| -> f32 {
        near.iter().map(|p| f(p)).fold(f32::NEG_INFINITY, f32::max)
    };
    let (x0, x1) = (lo(|p| p.0) - wide - 1.0, hi(|p| p.0) + wide + 1.0);
    let (z0, z1) = (lo(|p| p.1) - wide - 1.0, hi(|p| p.1) + wide + 1.0);
    // the band's columns, in order: where they are, how far out, and their air in each row
    let mut band: Vec<BandColumn> = Vec::new();
    for dx in x0.floor() as i32..=x1.ceil() as i32 {
        for dz in z0.floor() as i32..=z1.ceil() as i32 {
            let (wx, wz) = (dx as f32, dz as f32);
            let r = ((i64::from(dx).pow(2) + i64::from(dz).pow(2)) as f64).sqrt() as f32;
            let d = distance(line, wx, wz, wx.hypot(wz), reach);
            if r >= WALL_MOST + 1.0 || d > wide {
                continue;
            }
            let g = ground(site.x + dx, site.z + dz);
            let air = std::array::from_fn(|k| {
                in_shaft_air(shape, dx.into(), dz.into(), level - DEPTH + k as i32, g)
            });
            band.push(((dx, dz), d, r, air));
        }
    }
    let find = |c: (i32, i32)| band.binary_search_by_key(&c, |b| b.0).ok();
    let sides = |(x, z): (i32, i32)| [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)];
    // row by row, the air joined to the curtain
    let zone: [Vec<(i32, i32)>; ROWS] = std::array::from_fn(|k| {
        let mut joined = vec![false; band.len()];
        let mut queue: Vec<usize> = (0..band.len())
            .filter(|&i| band[i].3[k] && (curtain - CURTAIN_THICK..curtain).contains(&band[i].2))
            .collect();
        for &i in &queue {
            joined[i] = true;
        }
        while let Some(i) = queue.pop() {
            for c in sides(band[i].0) {
                if let Some(j) = find(c) {
                    if !joined[j] && band[j].3[k] && band[j].2 >= curtain - CURTAIN_THICK {
                        joined[j] = true;
                        queue.push(j);
                    }
                }
            }
        }
        (0..band.len())
            .filter(|&i| joined[i])
            .map(|i| band[i].0)
            .collect()
    });
    // the water with the air out of that cascade beside it or under it
    let open = |c: (i32, i32), k: usize| {
        find(c).is_some_and(|i| band[i].3[k]) && zone[k].binary_search(&c).is_err()
    };
    let mut closed = Vec::new();
    for &(c, d, _, air) in &band {
        if d > half {
            continue;
        }
        for (k, &air) in air.iter().enumerate().skip(1) {
            if !air && (open(c, k - 1) || sides(c).iter().any(|&s| open(s, k))) {
                closed.push((c.0, c.1, level - DEPTH + k as i32));
            }
        }
    }
    (zone, closed)
}

impl RiverPlan {
    /// The river's cell at `y` of the column, `d` from its centre line, where the wall's (and
    /// the shaft's air) is `wall`; `None` where the wall's stays.
    fn cell(&self, column: &Column, d: f32, y: i32, wall: Cell) -> Option<Cell> {
        use Material::{Cascade, Limestone, Water};
        let River { level, curtain, .. } = self.river;
        let (half, r, ground) = (self.half, column.r, column.ground);
        if y <= WATER_TOP {
            return None;
        }
        let site = &column.shape.site;
        let at = (column.x - site.x, column.z - site.z);
        if wall == Cell::Air {
            // the shaft's air: the cascade at the lip joined to the curtain, and the curtain
            let row = usize::try_from(y - (level - DEPTH)).ok();
            let lip = row
                .and_then(|k| self.lip.get(k))
                .is_some_and(|lip| lip.binary_search(&at).is_ok());
            let hangs = (curtain - CURTAIN_THICK..curtain).contains(&r);
            let falls = lip || d <= half + SPILL && y <= level && y > self.stop && hangs;
            return falls.then_some(Cell::Put(Cascade));
        }
        if d <= half {
            if y > level {
                return Some(Cell::Air);
            }
            if y > level - DEPTH {
                let closed =
                    !self.closed.is_empty() && self.closed.binary_search(&(at.0, at.1, y)).is_ok();
                return Some(Cell::Put(if closed { Limestone } else { Water }));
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

/// The rivers' cell at `y` of the column over the wall's `wall`, where they have one.
pub(crate) fn river_cell(column: &Column, y: i32, wall: Cell) -> Option<Cell> {
    let plans = &column.shape.rivers.plans;
    column
        .rivers
        .iter()
        .find_map(|hit| plans[hit.n].cell(column, hit.d, y, wall))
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
    use crate::ledges::tests::hashed_shape;
    use crate::needles::needle_cell;
    use crate::*;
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
        // on its ray, 1 inside the curtain's radius, cascade from the river's water down to
        // over the first basin's water (or the Lagoon's ground or water, for a river without
        // basins), but where a cradle or the rock of a needle is in the way, and that water (or
        // the Lagoon's ground or water) under it; and at y 0 the curtain is as wide as the river
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            assert_eq!(rivers(&shape).len(), 3, "{site:?}");
            for (k, river) in rivers(&shape).iter().enumerate() {
                let what = format!("{site:?}, {river:?}");
                let (x, z) = on_ray(&shape, river.angle, river.curtain - 1.0);
                let c = column(&shape, x, z, TEST_GROUND);
                let stop = shape.rivers.plans[k].stop;
                let floor = if stop > WATER_TOP {
                    stop
                } else {
                    floor_ground(&shape, x, z).max(WATER_TOP)
                };
                for y in floor + 1..=river.level {
                    if !of_the_woods(&c, y) {
                        assert_eq!(c.cell(y), Put(Cascade), "{what}: ({x}, {y}, {z})");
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
    fn the_cascade_at_the_lip_hangs_from_the_curtain() {
        // on many sites, over flat, sloped and bumpy ground: in the row under a river's water,
        // every cell of cascade is joined across sides to the curtain, or has something under
        // it; and on some of them, no water has air, a liana or leaves beside it or under it
        let bumpy = |x: i32, z: i32| {
            (74.0 + 4.0 * (x as f32 / 9.0).sin() + 3.0 * (z as f32 / 11.0).cos()).round() as i32
        };
        type Ground<'a> = &'a dyn Fn(i32, i32) -> i32;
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
        let (mut sheets, mut closed) = (0, 0);
        for s in 0..24 {
            let site = hashed_shape(s).site;
            for &(name, ground) in &grounds {
                let shape = Shape::new(site, ground);
                for (n, river) in rivers(&shape).iter().enumerate() {
                    let what = format!("site {s}, {name}, river {n}");
                    let y = river.level - 3;
                    let mut cascade: Vec<((i32, i32), bool)> = Vec::new();
                    let water = footprint(&shape, n, 0.0, 0.0);
                    for (x, z) in footprint(&shape, n, 2.0, 0.0) {
                        let c = column(&shape, x, z, ground(x, z));
                        if c.cell(y) == Put(Cascade) {
                            cascade.push(((x, z), c.cell(y - 1) == Put(Cascade)));
                        }
                        if s >= 4 {
                            continue;
                        }
                        for y in river.level - 2..=river.level {
                            match c.cell(y) {
                                Put(Water) => {}
                                Put(Limestone) => {
                                    closed += usize::from(water.binary_search(&(x, z)).is_ok());
                                    continue;
                                }
                                _ => continue,
                            }
                            for (dx, dy, dz) in
                                [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)]
                            {
                                let (nx, nz) = (x + dx, z + dz);
                                let cell = column(&shape, nx, nz, ground(nx, nz)).cell(y + dy);
                                assert!(
                                    !open(cell),
                                    "{what}: the water at ({x}, {y}, {z}) meets {cell:?}"
                                );
                            }
                        }
                    }
                    cascade.sort();
                    // from the curtain's columns across the sides of the row's cascade
                    let mut joined: Vec<bool> = cascade.iter().map(|&(_, hangs)| hangs).collect();
                    let mut queue: Vec<usize> = (0..cascade.len()).filter(|&i| joined[i]).collect();
                    assert!(!queue.is_empty(), "{what}: no curtain under the lip");
                    while let Some(i) = queue.pop() {
                        let (x, z) = cascade[i].0;
                        for c in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                            if let Ok(j) = cascade.binary_search_by_key(&c, |&(c, _)| c) {
                                if !joined[j] {
                                    joined[j] = true;
                                    queue.push(j);
                                }
                            }
                        }
                    }
                    for (i, &((x, z), _)) in cascade.iter().enumerate() {
                        let under = column(&shape, x, z, ground(x, z)).cell(y - 1);
                        assert!(
                            joined[i] || under != Air,
                            "{what}: the cascade at ({x}, {y}, {z}) hangs alone over the air"
                        );
                    }
                    sheets += cascade.len();
                }
            }
        }
        assert!(
            sheets >= 10_000 && closed > 0,
            "{sheets} cells of cascade, {closed} closed"
        );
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
