//! The traces of those who came before: les Bornes, nine menhirs of basalt around the lip; la
//! Vire, a path cut in the wall from the lip down to under the Veil; and l'Arche rompue, a broken
//! arch from the wall to le Doigt, with chains hanging from its broken ends.
//!
//! Each is planned once in `Shape::new` (`Traces::new`), the arch first, then the Vire clear of
//! it, then the Bornes clear of the Vire; a column finds those whose plan holds it (`hits`) and
//! its cells look only at them.
//!
//! - A Borne stands 9 blocks outside the outline at `2πi/9 + φ` (farther out where the lip under
//!   it is thin), nudged off the rivers' bands and the Vire's notch: 2 by 2 of basalt, 7, 9 or
//!   11 high over the least ground of its columns and down to each column's own ground, a glyph 2
//!   under its top in its column nearest the centre.
//! - The Vire leaves the lip at `θv` and turns clockwise seen from above (the world angle grows),
//!   a block down for 5 of arc at radius 200 (an arc block), down to under the Veil. An arc block
//!   reaches across from 2 inside the wall's most protruding row of its headroom (the jut) to 3
//!   into that row and 2 into the rows that hold its floor, over the arc blocks within 2 of it,
//!   so that two neighbours' floors overlap; the spurs are left out of that wall, so that the
//!   path tunnels through them. Over its floor of hewn stone, 4 rows of air; a post of polished
//!   basalt 2 high on its edge toward the void every 9 arc blocks, a lantern on every third. The
//!   rock beside its air, under the lip's top rows, is a face of the bed's stone, and no engine
//!   liquid is left within `LIQUID_MARGIN` of it. Where a curtain hangs across its reach, the
//!   reach starts at the curtain's back face, and a river's cells win over it, so that it runs
//!   behind the curtains; `θv` is drawn clear of the bays, spurs and rivers, so that the path
//!   passes 3 or more under a river's bed and clear of the arch's wall end. It turns less than
//!   once.
//! - The arch runs from 12 into the wall at `θd ± [0.15, 0.3]` (`θd` le Doigt's angle, the
//!   wall's most recessed row of the arch's at that angle) to le Doigt's axis at its deck, y 50:
//!   13 wide, hewn stone with edges of polished basalt and parapets every 6 blocks; its underside
//!   `50 - 4 - 26 (1 - sin(πt))^1.5`; broken for `t` in [0.42, 0.62], its broken faces jagged
//!   (they only widen the gap). It fills the wall's rock and the shaft's air, never a needle's
//!   rock, a river's or the Vire's. From each broken end hang 4 chains, 30 to 80 long, straight
//!   down while in the air, and over the Veil. Its wall end is drawn clear of the other needles
//!   and of the rivers; where no draw is, the one out of the rivers that cuts least into the
//!   needles' clearance.

use std::cell::OnceCell;
use std::f32::consts::{PI, TAU};

use crate::noise::plane;
use crate::rivers::{distance, reach_out, River, DEPTH, SPILL};
use crate::site::draw;
use crate::wall::{apart, bays, column_stone, spurs, uniform, WallAngle, LIP_ROWS};
use crate::woods::bare_cell;
use crate::{
    outline, wall_radius, Cell, Column, Material, Shape, LIQUID_MARGIN, VEIL_BOTTOM, VEIL_TOP,
    WATER_TOP,
};

/// A Borne: the least corner of its 2 by 2 columns, and its height over the least ground of
/// them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Borne {
    pub x: i32,
    pub z: i32,
    pub height: i32,
}

/// The Vire: the world angle it leaves the lip at, and the height of its first floor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vire {
    pub start: f32,
    pub top: i32,
}

/// The broken arch: its wall end and le Doigt's end (world x and z), the height of its deck, and
/// the span of its gap along it, from the wall end (0) to le Doigt's (1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arch {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub deck: i32,
    pub gap: (f32, f32),
}

const BORNES: usize = 9;
/// How far out of the outline a Borne stands, how much farther it may go for the lip to hold it,
/// and how far from the wall the lip must be under it, from 8 under the ground to the lip's rows.
const BORNE_OUT: f32 = 9.0;
const BORNE_FARTHEST: f32 = 16.0;
const BORNE_FROM_WALL: f32 = 2.0;
const BORNE_HOLD: i32 = 8;
const BORNE_HEIGHTS: [i32; 3] = [7, 9, 11];
const GLYPH_UNDER: i32 = 2;
/// How far beyond a river's band a Borne keeps; it is nudged around by `BORNE_NUDGE` at a time.
const BORNE_OFF_RIVER: f32 = 3.0;
const BORNE_NUDGE: f32 = 0.01;
const BORNE_NUDGES: u32 = 80;

/// The radius the Vire's arc is measured at, how many blocks of it for one down, how far its
/// floor juts into the void, runs into the rock of its headroom's rows and into the rows under
/// it; its headroom; its posts' spacing, height and lanterns.
const VIRE_RADIUS: f32 = 200.0;
const VIRE_RUN: i32 = 5;
const JUT: f32 = 2.0;
const INTO: f32 = 3.0;
const HOLD: f32 = 2.0;
pub(crate) const HEADROOM: i32 = 4;
const POST_EVERY: i64 = 9;
const POST_HIGH: i32 = 2;
/// How far in from the edge of the floor a post stands, at most.
const POST_EDGE: f32 = 2.0;
const LANTERN_EVERY: i64 = 3;
/// How far its start keeps from the bays, the spurs and the rivers, and its headroom under a
/// river's bed.
const VIRE_CLEAR: f32 = 0.2;
pub(crate) const UNDER_BED: i32 = 3;
/// The arc blocks on either side whose walls an arc block's reach is taken over; the wall's
/// samples in each arc block.
const SMOOTH: usize = 2;
const SAMPLES: usize = 3;
/// The arc blocks on either side a column looks at for the skin and the dam, and how far out
/// of an arc block's reach they go: a block, and `LIQUID_MARGIN`, along x or z (an arc block is
/// a block or more at the wall), with a block for the rounding.
const SKIN_WINDOW: i64 = 2;
const SKIN_OUT: f32 = 1.5;
const DAM_WINDOW: i64 = 6;
const DAM_OUT: f32 = LIQUID_MARGIN as f32 + 1.0;
/// How near a river's angle an arc block may be under its band: its line meanders out from the
/// lip, and the Vire's reach spans from `RIVER_IN` inside the outline to `RIVER_OUT` out of it.
const RIVER_NEAR: f32 = 0.45;
const RIVER_IN: f32 = 14.0;
const RIVER_OUT: f32 = 34.0;

/// The arch: its deck, half its width, where its edges start, its parapets, its underside, its
/// gap and how much its broken faces widen it, how far from le Doigt's angle its wall end is and
/// how far into the rock.
const DECK: i32 = 50;
pub(crate) const DECK_HALF: f32 = 6.5;
const EDGE: f32 = 5.5;
const PARAPET_EVERY: i32 = 6;
const PARAPET_HIGH: i32 = 2;
const CROWN: f32 = 4.0;
const DROP: f32 = 26.0;
const ARCH_LOW: i32 = DECK - 30;
const GAP: (f32, f32) = (0.42, 0.62);
const JAG: f32 = 4.0;
const JAG_SPACING: f32 = 2.5;
const ARCH_OFF: (f32, f32) = (0.15, 0.3);
const INTO_ROCK: f32 = 12.0;
/// The chains of each broken end: how many, how far apart across, how far from the gap, and how
/// long.
const CHAINS: usize = 4;
const CHAIN_APART: f32 = 3.0;
const CHAIN_IN: f32 = 1.5;
const CHAIN_LONG: (i32, i32) = (30, 80);

/// The numbers drawn for the traces, clear of the wall's (10 000 to 16 000), the rivers' (from
/// 20 000), the ledges' and galleries' (under 1 000) and the needles' (from 100 000); and the
/// noise of the arch's broken faces, clear of the wall's 1 to 8 and the needles' 20 to 22.
const VIRE_DRAWS: u64 = 30_000;
const VIRE_ATTEMPTS: u64 = 2_000;
const ARCH_DRAWS: u64 = 34_000;
const ARCH_ATTEMPTS: u64 = 64;
const BORNE_DRAWS: u64 = 36_000;
const JAG_SALT: u64 = 30;

/// The traces of a shape and what their cells need.
#[derive(Default)]
pub(crate) struct Traces {
    bornes: Vec<Borne>,
    borne_plans: Vec<BornePlan>,
    pub(crate) vire: VirePlan,
    pub(crate) arch: Option<ArchPlan>,
}

/// A Borne, the height of its top, and the column of its glyph.
struct BornePlan {
    borne: Borne,
    top: i32,
    glyph: (i32, i32),
}

/// The Vire, its arc blocks from the lip, the columns of its posts (the `m`th by the arc block
/// `9 m`), and the least and most of its reach across.
#[derive(Default)]
pub(crate) struct VirePlan {
    vire: Vire,
    pub(crate) blocks: Vec<VireBlock>,
    posts: Vec<(i32, i32)>,
    least: f32,
    most: f32,
}

/// An arc block of the Vire: its floor, and its reach across, from the centre.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VireBlock {
    pub(crate) floor: i32,
    pub(crate) inner: f32,
    pub(crate) outer: f32,
}

/// The arch, and what its cells need, from the centre: its wall end, the unit vectors along it
/// and across it, its length, the box of its plan, its chains, and the angles its wall end spans
/// (their middle and half their spread).
pub(crate) struct ArchPlan {
    arch: Arch,
    from: (f32, f32),
    along: (f32, f32),
    across: (f32, f32),
    pub(crate) len: f32,
    min: (f32, f32),
    max: (f32, f32),
    chains: Vec<ChainPlan>,
    wall_end: (f32, f32),
}

/// A chain: its world column, its top, and how long it hangs at most.
struct ChainPlan {
    x: i32,
    z: i32,
    top: i32,
    long: i32,
}

impl Traces {
    /// The traces of `shape`, whose wall, woods, needles and rivers are planned, over the
    /// engine's ground `ground`.
    pub(crate) fn new(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32) -> Self {
        let arch = ArchPlan::new(shape);
        let vire = VirePlan::new(shape, ground, arch.as_ref());
        let borne_plans = borne_plans(shape, ground, &vire);
        Self {
            bornes: borne_plans.iter().map(|b| b.borne).collect(),
            borne_plans,
            vire,
            arch,
        }
    }

    /// The arch of `shape` alone, as `new` plans it: no Vire, no Borne.
    pub(crate) fn arch(shape: &Shape) -> Self {
        Self {
            arch: ArchPlan::new(shape),
            ..Self::default()
        }
    }
}

/// The Bornes of the shape.
pub fn bornes(shape: &Shape) -> &[Borne] {
    &shape.traces.bornes
}

/// The Vire of the shape.
pub fn vire(shape: &Shape) -> &Vire {
    &shape.traces.vire.vire
}

/// The broken arch of the shape: none where it has no needle to reach.
pub fn arch(shape: &Shape) -> Option<&Arch> {
    shape.traces.arch.as_ref().map(|a| &a.arch)
}

/// The height of the Vire's floor at the world angle `angle`, where the path is.
pub fn vire_floor(shape: &Shape, angle: f32) -> Option<i32> {
    let plan = &shape.traces.vire;
    let s = (angle - plan.vire.start).rem_euclid(TAU) * VIRE_RADIUS;
    plan.blocks.get(s.floor() as usize).map(|b| b.floor)
}

/// The floor of the Vire's arc block `k` from its first, `top`.
fn floor_of(top: i32, k: usize) -> i32 {
    top - k as i32 / VIRE_RUN
}

/// How many arc blocks a Vire from `top` has: 5 of each floor down to the first under the Veil,
/// but less than a turn, by the dam's window on either side, so that its ends never meet (from
/// a ground over 157, it stops over the Veil).
fn block_count(top: i32) -> usize {
    let turn = (TAU * VIRE_RADIUS) as usize - 2 * DAM_WINDOW as usize - 1;
    (((top - VEIL_BOTTOM + 2).max(0) * VIRE_RUN) as usize).min(turn)
}

/// The world angle of the middle of the Vire's arc block `k`.
fn block_angle(start: f32, k: usize) -> f32 {
    start + (k as f32 + 0.5) / VIRE_RADIUS
}

/// The point `r` out at `angle`, from the centre.
fn at(angle: f32, r: f32) -> (f32, f32) {
    (r * angle.cos(), r * angle.sin())
}

impl VirePlan {
    /// The Vire, its start drawn by rejection: clear of the bays, the spurs and the rivers; its
    /// headroom 3 or more under the bed of every river it passes under; and clear of the arch's
    /// wall end. When no start is all three, the first of those under the rivers that misses
    /// fewest of the other two; none where no start passes under the rivers, which the water's
    /// rules need.
    fn new(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32, arch: Option<&ArchPlan>) -> Self {
        let site = &shape.site;
        let angles: Vec<f32> = bays(shape)
            .iter()
            .map(|b| b.0)
            .chain(spurs(shape))
            .chain(shape.rivers.plans.iter().map(|p| p.river.angle))
            .collect();
        let top_at = |start: f32| {
            let (x, z) = at(start, outline(shape, start) + 4.0);
            ground(site.x + x.round() as i32, site.z + z.round() as i32) - 1
        };
        // the fewest missed, and the start and top that miss them
        let mut best: Option<(u32, f32, i32)> = None;
        for i in 0..VIRE_ATTEMPTS {
            let start = uniform(site, VIRE_DRAWS + i, (0.0, TAU));
            let near = u32::from(angles.iter().any(|&a| apart(start, a) < VIRE_CLEAR));
            if best.is_some_and(|b| b.0 <= near) {
                continue;
            }
            let top = top_at(start);
            if !under_the_rivers(shape, start, top) {
                continue;
            }
            let missed = near + u32::from(!clear_of_the_arch(arch, start, top));
            if missed == 0 {
                return Self::build(shape, start, top);
            }
            if best.is_none_or(|b| missed < b.0) {
                best = Some((missed, start, top));
            }
        }
        best.map_or_else(Self::default, |(_, start, top)| {
            Self::build(shape, start, top)
        })
    }

    /// The Vire from `start`, its first floor `top`: its arc blocks' reach, and its posts.
    fn build(shape: &Shape, start: f32, top: i32) -> Self {
        let n = block_count(top);
        // over each arc block's samples, the wall with its spurs left out: the least of its
        // headroom's rows, and the most of the rows that hold its floor
        let walls: Vec<(f32, f32)> = (0..n)
            .map(|k| {
                let floor = floor_of(top, k);
                let (mut least, mut most) = (f32::INFINITY, f32::NEG_INFINITY);
                for j in 0..SAMPLES {
                    let s = k as f32 + (j as f32 + 0.5) / SAMPLES as f32;
                    let wall = WallAngle::new(shape, start + s / VIRE_RADIUS);
                    for y in floor..=floor + HEADROOM {
                        least = least.min(wall.unspurred(shape, y));
                    }
                    for y in floor - 1..=floor {
                        most = most.max(wall.unspurred(shape, y));
                    }
                }
                (least, most)
            })
            .collect();
        let blocks: Vec<VireBlock> = (0..n)
            .map(|k| {
                let near = &walls[k.saturating_sub(SMOOTH)..(k + SMOOTH + 1).min(n)];
                let floor = floor_of(top, k);
                let inner = near.iter().map(|w| w.0).fold(f32::INFINITY, f32::min) - JUT;
                VireBlock {
                    floor,
                    inner: behind_the_curtains(shape, start, k, floor, inner),
                    outer: near
                        .iter()
                        .map(|w| (w.0 + INTO).max(w.1 + HOLD))
                        .fold(f32::NEG_INFINITY, f32::max),
                }
            })
            .collect();
        // a post on the edge toward the void, in the middle of every ninth arc block: the
        // column nearest that point of those within a block of the edge of their own arc block
        let site = &shape.site;
        let edge = |(x, z): (i32, i32)| {
            let (x, z) = (x as f32, z as f32);
            let s = (z.atan2(x) - start).rem_euclid(TAU) * VIRE_RADIUS;
            let r = x.hypot(z);
            blocks
                .get(s.floor() as usize)
                .is_some_and(|b| r >= b.inner && r < (b.inner + POST_EDGE).min(b.outer))
        };
        let posts = (0..n)
            .step_by(POST_EVERY as usize)
            .map(|k| {
                let (px, pz) = at(block_angle(start, k), blocks[k].inner + POST_EDGE / 2.0);
                let (x0, z0) = (px.round() as i32, pz.round() as i32);
                let mut near: Vec<(i32, i32)> = (-1..=1)
                    .flat_map(|i| (-1..=1).map(move |j| (x0 + i, z0 + j)))
                    .filter(|&c| edge(c))
                    .collect();
                let off = |&(x, z): &(i32, i32)| (x as f32 - px).hypot(z as f32 - pz);
                near.sort_by(|a, b| off(a).total_cmp(&off(b)));
                near.first()
                    .map_or((i32::MIN, i32::MIN), |&(x, z)| (site.x + x, site.z + z))
            })
            .collect();
        Self {
            vire: Vire { start, top },
            least: blocks.iter().map(|b| b.inner).fold(f32::INFINITY, f32::min),
            most: blocks
                .iter()
                .map(|b| b.outer)
                .fold(f32::NEG_INFINITY, f32::max),
            blocks,
            posts,
        }
    }
}

/// Where the reach of the Vire's arc block `k`, its floor `floor`, starts from the centre: at
/// `inner`, or at the back face of a curtain hanging across it in front of that, so that the
/// curtain stays whole and the path runs behind it. Its columns are looked for at a third of an
/// arc block and half a block apart, a block nearer the curtain than its own reach for the
/// rounding.
fn behind_the_curtains(shape: &Shape, start: f32, k: usize, floor: i32, inner: f32) -> f32 {
    shape.rivers.plans.iter().fold(inner, |inner, p| {
        let River { level, curtain, .. } = p.river;
        if floor > level || floor + HEADROOM <= WATER_TOP || inner >= curtain {
            return inner;
        }
        let near = p.half + SPILL + 1.0;
        let hangs = (0..=SAMPLES).any(|j| {
            let angle = start + (k as f32 + j as f32 / SAMPLES as f32) / VIRE_RADIUS;
            let mut r = inner - 1.0;
            while r < curtain {
                let (dx, dz) = at(angle, r);
                if distance(&p.line, dx, dz, r, near) <= near {
                    return true;
                }
                r += 0.5;
            }
            false
        });
        if hangs {
            curtain
        } else {
            inner
        }
    })
}

/// Whether the Vire from `start` and `top` passes 3 or more under the bed of every river whose
/// plan (its water, banks, cascade, gorge and dam) meets its reach across.
pub(crate) fn under_the_rivers(shape: &Shape, start: f32, top: i32) -> bool {
    shape.rivers.plans.iter().all(|p| {
        let reach = reach_out(p.half);
        let low = p.river.level - DEPTH - UNDER_BED - HEADROOM;
        (0..block_count(top)).all(|k| {
            let angle = block_angle(start, k);
            if floor_of(top, k) <= low || apart(angle, p.river.angle) > RIVER_NEAR {
                return true;
            }
            let r0 = outline(shape, angle);
            let mut r = r0 - RIVER_IN;
            while r <= r0 + RIVER_OUT {
                let (dx, dz) = at(angle, r);
                if distance(&p.line, dx, dz, r, reach) <= reach {
                    return false;
                }
                r += 2.0;
            }
            true
        })
    })
}

/// Whether the Vire from `start` and `top` keeps, with its skin, out of the rows of the arch's
/// wall end where it passes the angles of it.
pub(crate) fn clear_of_the_arch(arch: Option<&ArchPlan>, start: f32, top: i32) -> bool {
    let Some(arch) = arch else {
        return true;
    };
    let (middle, half) = arch.wall_end;
    (0..block_count(top)).all(|k| {
        let floor = floor_of(top, k);
        apart(block_angle(start, k), middle) > half
            || floor + HEADROOM + 1 < ARCH_LOW
            || floor > DECK + PARAPET_HIGH + 1
    })
}

impl ArchPlan {
    /// The arch from the wall to le Doigt (the first needle), its wall end drawn by rejection:
    /// clear of the other needles and of the rivers; else, of those out of the rivers, the one
    /// the needles cut least into; none where every one meets a river.
    fn new(shape: &Shape) -> Option<Self> {
        let site = &shape.site;
        let doigt = shape.needles.plans.first()?;
        let (bx, bz) = doigt.axis(DECK);
        let to = (bx - site.x as f32, bz - site.z as f32);
        let doigt_angle = to.1.atan2(to.0);
        let mut best: Option<(f32, Self)> = None;
        for i in 0..ARCH_ATTEMPTS {
            let n = ARCH_DRAWS + 4 * i;
            let side = if draw(site, n) & 1 == 0 { 1.0 } else { -1.0 };
            let angle = doigt_angle + side * uniform(site, n + 1, ARCH_OFF);
            let rock = (ARCH_LOW..=DECK + PARAPET_HIGH)
                .map(|y| wall_radius(shape, y, angle))
                .fold(f32::NEG_INFINITY, f32::max);
            let plan = Self::build(shape, at(angle, rock + INTO_ROCK), to, n);
            match plan.clash(shape) {
                Some(cut) if cut <= 0.0 => return Some(plan),
                Some(cut) if best.as_ref().is_none_or(|b| cut < b.0) => best = Some((cut, plan)),
                _ => {}
            }
        }
        best.map(|b| b.1)
    }

    /// The arch from `from` to `to` (from the centre), its chains drawn from `n`.
    fn build(shape: &Shape, from: (f32, f32), to: (f32, f32), n: u64) -> Self {
        let site = &shape.site;
        let (dx, dz) = (to.0 - from.0, to.1 - from.1);
        let len = dx.hypot(dz);
        let along = (dx / len, dz / len);
        let across = (-along.1, along.0);
        let point = |s: f32, lat: f32| {
            (
                from.0 + s * along.0 + lat * across.0,
                from.1 + s * along.1 + lat * across.1,
            )
        };
        let corners = [(0.0, -1.0), (0.0, 1.0), (len, -1.0), (len, 1.0)]
            .map(|(s, side)| point(s, side * (DECK_HALF + 1.0)));
        let fold = |f: fn(f32, f32) -> f32, of: fn(&(f32, f32)) -> f32, init: f32| {
            corners.iter().map(of).fold(init, f)
        };
        // the angles of its wall end: of its edges where they are within 20 of the outline
        let from_angle = from.1.atan2(from.0);
        let (mut lo, mut hi) = (0f32, 0f32);
        for s in 0..=len as i32 {
            for side in [-1.0, 1.0] {
                let (x, z) = point(s as f32, side * DECK_HALF);
                let angle = z.atan2(x);
                if x.hypot(z) >= outline(shape, angle) - 20.0 {
                    let off = (angle - from_angle + PI).rem_euclid(TAU) - PI;
                    (lo, hi) = (lo.min(off), hi.max(off));
                }
            }
        }
        let margin = 3.0 / VIRE_RADIUS;
        let mut plan = Self {
            arch: Arch {
                from: [site.x as f32 + from.0, site.z as f32 + from.1],
                to: [site.x as f32 + to.0, site.z as f32 + to.1],
                deck: DECK,
                gap: GAP,
            },
            from,
            along,
            across,
            len,
            min: (
                fold(f32::min, |p| p.0, f32::INFINITY),
                fold(f32::min, |p| p.1, f32::INFINITY),
            ),
            max: (
                fold(f32::max, |p| p.0, f32::NEG_INFINITY),
                fold(f32::max, |p| p.1, f32::NEG_INFINITY),
            ),
            chains: Vec::new(),
            wall_end: (from_angle + (lo + hi) / 2.0, (hi - lo) / 2.0 + margin),
        };
        // the chains: 4 under each broken end, just in from its jagged face
        let ends = [GAP.0 * len - JAG - CHAIN_IN, GAP.1 * len + JAG + CHAIN_IN];
        for (e, &s) in ends.iter().enumerate() {
            for c in 0..CHAINS {
                let h = draw(site, n + 2 + (e * CHAINS + c) as u64);
                let jitter = ((h & 0xFF) as f32 / 255.0 - 0.5) * 0.8;
                let lat = (c as f32 - (CHAINS - 1) as f32 / 2.0) * CHAIN_APART + jitter;
                let (x, z) = point(s, lat);
                let (x, z) = (x.round() as i32, z.round() as i32);
                let hit = plan.hit(x as f32, z as f32).expect("under the arch");
                let span = (CHAIN_LONG.1 - CHAIN_LONG.0 + 1) as u64;
                plan.chains.push(ChainPlan {
                    x: site.x + x,
                    z: site.z + z,
                    top: plan.under(hit.along).ceil() as i32 - 1,
                    long: CHAIN_LONG.0 + ((h >> 8) % span) as i32,
                });
            }
        }
        plan
    }

    /// Whether the arch keeps 2 blocks clear of the other needles from its underside's lowest to
    /// its parapets, and out of the plans of the rivers.
    #[cfg(test)]
    fn clear(&self, shape: &Shape) -> bool {
        self.clash(shape).is_some_and(|cut| cut <= 0.0)
    }

    /// How far into the 2 blocks around the other needles the arch cuts, from its underside's
    /// lowest to its parapets (0 where it keeps clear of them); `None` where it meets the plan
    /// of a river, which no arch may.
    fn clash(&self, shape: &Shape) -> Option<f32> {
        let site = &shape.site;
        let to = (
            self.arch.to[0] - site.x as f32,
            self.arch.to[1] - site.z as f32,
        );
        let cut = shape.needles.plans.iter().skip(1).fold(0f32, |cut, q| {
            (ARCH_LOW..=DECK + PARAPET_HIGH)
                .step_by(4)
                .filter(|&y| y <= q.top())
                .fold(cut, |cut, y| {
                    let (qx, qz) = q.axis(y);
                    let centre = (qx - site.x as f32, qz - site.z as f32);
                    let apart = crate::galleries::segment_distance(centre, self.from, to);
                    cut.max(q.most(y) + DECK_HALF + 2.0 - apart)
                })
        });
        let rivers = shape.rivers.plans.iter().all(|p| {
            let reach = reach_out(p.half);
            (0..=self.len as i32).step_by(2).all(|s| {
                [-DECK_HALF, 0.0, DECK_HALF].iter().all(|&lat| {
                    let x = self.from.0 + s as f32 * self.along.0 + lat * self.across.0;
                    let z = self.from.1 + s as f32 * self.along.1 + lat * self.across.1;
                    distance(&p.line, x, z, x.hypot(z), reach) > reach + 1.0
                })
            })
        });
        rivers.then_some(cut)
    }

    /// Where the column `(dx, dz)` from the centre is along the arch and across it, when it is
    /// in the arch's plan.
    fn hit(&self, dx: f32, dz: f32) -> Option<ArchHit> {
        if dx < self.min.0 || dx > self.max.0 || dz < self.min.1 || dz > self.max.1 {
            return None;
        }
        let (px, pz) = (dx - self.from.0, dz - self.from.1);
        let along = px * self.along.0 + pz * self.along.1;
        let lat = px * self.across.0 + pz * self.across.1;
        ((0.0..=self.len).contains(&along) && lat.abs() <= DECK_HALF)
            .then_some(ArchHit { along, lat })
    }

    /// The underside `along` from the wall end.
    fn under(&self, along: f32) -> f32 {
        let t = (along / self.len).clamp(0.0, 1.0);
        DECK as f32 - CROWN - DROP * (1.0 - (PI * t).sin()).max(0.0).powf(1.5)
    }

    /// The arch's material at `y` of a column where it is `hit`.
    fn cell(&self, shape: &Shape, hit: &ArchHit, y: i32) -> Option<Material> {
        if !(ARCH_LOW..=DECK + PARAPET_HIGH).contains(&y) {
            return None;
        }
        let jag = |end: f32| {
            let v = plane(
                &shape.site,
                JAG_SALT,
                JAG_SPACING,
                hit.lat + 100.0 * end,
                y as f32,
            );
            JAG * (0.5 + 0.5 * v)
        };
        if hit.along > GAP.0 * self.len - jag(0.0) && hit.along < GAP.1 * self.len + jag(1.0) {
            return None;
        }
        let edge = hit.lat.abs() > EDGE;
        if y <= DECK {
            (y as f32 >= self.under(hit.along)).then_some(if edge {
                Material::PolishedBasalt
            } else {
                Material::HewnStone
            })
        } else {
            let parapet = edge && (hit.along.floor() as i32).rem_euclid(PARAPET_EVERY) == 0;
            parapet.then_some(Material::PolishedBasalt)
        }
    }
}

/// The Bornes: at `2πi/9 + φ`, each nudged around until its place is clear.
fn borne_plans(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32, vire: &VirePlan) -> Vec<BornePlan> {
    let site = &shape.site;
    let phase = uniform(site, BORNE_DRAWS, (0.0, TAU));
    (0..BORNES)
        .filter_map(|i| {
            let pick = draw(site, BORNE_DRAWS + 1 + i as u64) % BORNE_HEIGHTS.len() as u64;
            let height = BORNE_HEIGHTS[pick as usize];
            let angle = phase + TAU * i as f32 / BORNES as f32;
            (0..=BORNE_NUDGES).find_map(|step| {
                let sign = if step % 2 == 0 { 1.0 } else { -1.0 };
                let nudge = BORNE_NUDGE * step.div_ceil(2) as f32 * sign;
                borne_at(shape, ground, vire, angle + nudge, height)
            })
        })
        .collect()
}

/// The Borne of `height` at `angle`, 9 out of the outline or farther out where the lip under it
/// is thin, if its columns are clear of the rivers' bands and of the Vire's notch.
fn borne_at(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    vire: &VirePlan,
    angle: f32,
    height: i32,
) -> Option<BornePlan> {
    let site = &shape.site;
    let ground = |(dx, dz): (i32, i32)| ground(site.x + dx, site.z + dz);
    let out = outline(shape, angle);
    let mut r = out + BORNE_OUT;
    let columns = loop {
        let (x, z) = at(angle, r);
        let (x0, z0) = ((x - 0.5).round() as i32, (z - 0.5).round() as i32);
        let columns = [(x0, z0), (x0 + 1, z0), (x0, z0 + 1), (x0 + 1, z0 + 1)];
        if columns.iter().all(|&c| lip_holds(shape, c, ground(c))) {
            break columns;
        }
        r += 1.0;
        if r > out + BORNE_FARTHEST {
            return None;
        }
    };
    let clear = columns.iter().all(|&(dx, dz)| {
        let (x, z) = (dx as f32, dz as f32);
        let r = x.hypot(z);
        let off_rivers = shape.rivers.plans.iter().all(|p| {
            let reach = reach_out(p.half);
            distance(&p.line, x, z, r, reach) > p.half + crate::rivers::BANK + BORNE_OFF_RIVER
        });
        off_rivers && off_the_vire(vire, x, z, ground((dx, dz)))
    });
    if !clear {
        return None;
    }
    let base = columns.iter().map(|&c| ground(c)).min().expect("columns");
    let glyph = *columns
        .iter()
        .min_by(|a, b| {
            let r = |c: &&(i32, i32)| (c.0 * c.0 + c.1 * c.1) as f32;
            r(a).total_cmp(&r(b))
        })
        .expect("columns");
    Some(BornePlan {
        borne: Borne {
            x: site.x + columns[0].0,
            z: site.z + columns[0].1,
            height,
        },
        top: base + height,
        glyph: (site.x + glyph.0, site.z + glyph.1),
    })
}

/// Whether the column `(dx, dz)` from the centre, its ground `g`, is 2 or more out of the wall
/// from 8 under its ground up to the lip's rows.
fn lip_holds(shape: &Shape, (dx, dz): (i32, i32), g: i32) -> bool {
    let (x, z) = (dx as f32, dz as f32);
    let wall = WallAngle::new(shape, z.atan2(x));
    let r = x.hypot(z);
    (g - BORNE_HOLD..=g - LIP_ROWS).all(|y| r >= wall.radius(shape, y) + BORNE_FROM_WALL)
}

/// Whether the column `(x, z)` from the centre, its ground `g`, is clear of the Vire: out of its
/// reach and skin, or over them by 6 rows or more.
fn off_the_vire(vire: &VirePlan, x: f32, z: f32, g: i32) -> bool {
    let n = vire.blocks.len() as i64;
    let s = (z.atan2(x) - vire.vire.start).rem_euclid(TAU) * VIRE_RADIUS;
    let k = s.floor() as i64;
    let r = x.hypot(z);
    (k - SKIN_WINDOW..=k + SKIN_WINDOW)
        .filter(|j| (0..n).contains(j))
        .all(|j| {
            let b = vire.blocks[j as usize];
            r >= b.outer + SKIN_OUT + 1.0 || b.floor + HEADROOM + 1 < g - LIP_ROWS - 3
        })
}

/// The traces whose plan holds a column.
#[derive(Default)]
pub(crate) struct TraceHits {
    borne: Option<usize>,
    vire: Option<VireHit>,
    arch: Option<ArchHit>,
    /// The chain hanging in the column, and the lowest cell it reaches, worked out at the first
    /// cell that asks.
    chain: Option<(usize, OnceCell<i32>)>,
}

/// Where a column is along the arch from its wall end, and across it.
pub(crate) struct ArchHit {
    along: f32,
    lat: f32,
}

/// What a column of the Vire's plan needs: the floor of its arc block where the column is in its
/// reach, with the post on it, if any (by its number); the rows of its skin and its dam (empty
/// when the first is over the second).
pub(crate) struct VireHit {
    claim: Option<(i32, Option<i64>)>,
    skin: (i32, i32),
    dam: (i32, i32),
}

/// The traces whose plan holds the column `(x, z)`, `r` from the centre at the world angle
/// `angle`.
pub(crate) fn hits(shape: &Shape, x: i32, z: i32, r: f32, angle: f32) -> TraceHits {
    let traces = &shape.traces;
    let site = &shape.site;
    let (dx, dz) = ((x - site.x) as f32, (z - site.z) as f32);
    let borne = traces.borne_plans.iter().position(|b| {
        (b.borne.x..=b.borne.x + 1).contains(&x) && (b.borne.z..=b.borne.z + 1).contains(&z)
    });
    let arch = traces.arch.as_ref().and_then(|a| a.hit(dx, dz));
    let chain = arch.as_ref().and(traces.arch.as_ref()).and_then(|a| {
        let i = a.chains.iter().position(|c| (c.x, c.z) == (x, z))?;
        Some((i, OnceCell::new()))
    });
    TraceHits {
        borne,
        vire: vire_hit(&traces.vire, x, z, r, angle),
        arch,
        chain,
    }
}

/// What the column `(x, z)`, `r` from the centre at the world angle `angle`, needs of the Vire.
fn vire_hit(plan: &VirePlan, x: i32, z: i32, r: f32, angle: f32) -> Option<VireHit> {
    let n = plan.blocks.len() as i64;
    if n == 0 || r < plan.least - DAM_OUT || r >= plan.most + DAM_OUT {
        return None;
    }
    let s = (angle - plan.vire.start).rem_euclid(TAU) * VIRE_RADIUS;
    let mut k = s.floor() as i64;
    if k >= n + DAM_WINDOW {
        // just before the start, the angle turned
        k = (s - TAU * VIRE_RADIUS).floor() as i64;
    }
    if k < -DAM_WINDOW || k >= n + DAM_WINDOW {
        return None;
    }
    let block = |j: i64| (0..n).contains(&j).then(|| plan.blocks[j as usize]);
    let claim = block(k)
        .filter(|b| (b.inner..b.outer).contains(&r))
        .map(|b| {
            let m = (k as f32 / POST_EVERY as f32).round() as i64;
            let post = (m - 1..=m + 1).find(|&m| {
                m >= 0 && plan.posts.get(m as usize) == Some(&(x, z)) && r < b.inner + POST_EDGE
            });
            (b.floor, post)
        });
    let rows = |window: i64, out: f32, lo: i32, hi: i32| {
        (k - window..=k + window)
            .filter_map(block)
            .filter(|b| r >= b.inner - out && r < b.outer + out)
            .fold((i32::MAX, i32::MIN), |(l, h), b| {
                (l.min(b.floor + lo), h.max(b.floor + hi))
            })
    };
    let skin = rows(SKIN_WINDOW, SKIN_OUT, 1, HEADROOM + 1);
    let dam = rows(
        DAM_WINDOW,
        DAM_OUT,
        1 - LIQUID_MARGIN,
        HEADROOM + LIQUID_MARGIN,
    );
    (claim.is_some() || dam.0 <= dam.1).then_some(VireHit { claim, skin, dam })
}

/// The rows of the column where the traces may put a cell that hides the sky over the wall's air:
/// the Vire's floor and what stands on it (`vire_cell`), a Borne, and the arch's
/// (`trace_cell`). Their chains let the sky through.
pub(crate) fn hiding_rows(column: &Column) -> impl Iterator<Item = (i32, i32)> {
    let traces = &column.traces;
    let vire = traces
        .vire
        .as_ref()
        .and_then(|v| v.claim)
        .map(|(floor, _)| (floor, floor + HEADROOM));
    let borne = traces
        .borne
        .map(|i| (column.ground + 1, column.shape.traces.borne_plans[i].top));
    let arch = traces
        .arch
        .as_ref()
        .map(|_| (ARCH_LOW, DECK + PARAPET_HIGH));
    [vire, borne, arch].into_iter().flatten()
}

/// Whether the cell at `y` of the column is in the Vire's headroom: nothing hangs or grows there.
pub(crate) fn in_headroom(column: &Column, y: i32) -> bool {
    column
        .traces
        .vire
        .as_ref()
        .and_then(|v| v.claim)
        .is_some_and(|(floor, _)| y > floor && y <= floor + HEADROOM)
}

/// The Vire's cell at `y` of the column over the wall's `wall`: its floor, posts, lanterns and
/// headroom, the faces of the rock beside its air under the lip's top rows, and the dam.
pub(crate) fn vire_cell(column: &Column, y: i32, wall: Cell) -> Cell {
    let Some(vire) = &column.traces.vire else {
        return wall;
    };
    if let Some((floor, post)) = vire.claim {
        if y == floor {
            return Cell::Put(Material::HewnStone);
        }
        if y > floor && y <= floor + HEADROOM {
            return match post {
                Some(_) if y <= floor + POST_HIGH => Cell::Put(Material::PolishedBasalt),
                Some(m) if y == floor + POST_HIGH + 1 && m % LANTERN_EVERY == 0 => {
                    Cell::Put(Material::Lantern)
                }
                _ => Cell::Air,
            };
        }
    }
    if !matches!(wall, Cell::Keep | Cell::Dam) {
        return wall;
    }
    if y <= column.ground - LIP_ROWS && (vire.skin.0..=vire.skin.1).contains(&y) {
        Cell::Face(column_stone(column, y))
    } else if (vire.dam.0..=vire.dam.1).contains(&y) {
        Cell::Dam
    } else {
        wall
    }
}

/// The cell at `y` of the column with the arch and the Bornes over `cell`: a Borne over
/// anything, from its column's ground up; the arch over the rock and the air, but a needle's,
/// a river's or the Vire's.
pub(crate) fn trace_cell(column: &Column, y: i32, cell: Cell) -> Cell {
    let traces = &column.traces;
    if let Some(i) = traces.borne {
        let b = &column.shape.traces.borne_plans[i];
        if y > column.ground && y <= b.top {
            let glyph = (column.x, column.z) == b.glyph && y == b.top - GLYPH_UNDER;
            return Cell::Put(if glyph {
                Material::Glyph
            } else {
                Material::Basalt
            });
        }
    }
    if let (Some(hit), Some(arch)) = (&traces.arch, &column.shape.traces.arch) {
        if !matches!(cell, Cell::Put(_)) && !in_headroom(column, y) {
            if let Some(material) = arch.cell(column.shape, hit, y) {
                return Cell::Put(material);
            }
        }
    }
    cell
}

/// The chain hanging at `y` of the column, in the air under the arch: from under its underside
/// down as long as it is drawn, while in the air, and over the Veil.
pub(crate) fn chain_cell(column: &Column, y: i32) -> Option<Material> {
    let (i, lowest) = column.traces.chain.as_ref()?;
    let arch = column.shape.traces.arch.as_ref()?;
    let chain = &arch.chains[*i];
    if y > chain.top {
        return None;
    }
    let lowest = *lowest.get_or_init(|| {
        let mut lowest = chain.top + 1;
        for y in (chain.top - chain.long + 1..=chain.top).rev() {
            if y <= VEIL_TOP || bare_cell(column, y) != Cell::Air {
                break;
            }
            lowest = y;
        }
        lowest
    });
    (y >= lowest).then_some(Material::Chain)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::ledges::tests::hashed_shape;
    use crate::needles::needle_cell;
    use crate::rivers::BANK;
    use crate::*;
    use {Cell::*, Material::*};

    type Ground = fn(i32, i32) -> i32;

    /// The flat test shape and the sloped one, with their grounds, made once for the tests.
    fn shapes() -> &'static [(Shape, Ground); 2] {
        static SHAPES: std::sync::OnceLock<[(Shape, Ground); 2]> = std::sync::OnceLock::new();
        SHAPES.get_or_init(|| {
            [
                (test_shape(), |_, _| TEST_GROUND),
                (sloped_shape(), sloped_ground),
            ]
        })
    }

    /// The column `t` out on the ray of `angle`, of the shape centred on the origin.
    fn on_ray(angle: f32, t: f32) -> (i32, i32) {
        (
            (t * angle.cos()).round() as i32,
            (t * angle.sin()).round() as i32,
        )
    }

    /// The floor of the Vire's arc block whose reach holds the column, if one does.
    pub(crate) fn on_the_vire(c: &Column) -> Option<i32> {
        c.traces.vire.as_ref()?.claim.map(|(floor, _)| floor)
    }

    /// Whether the column is in the plan of a Borne, of the arch, or in the Vire's reach: where
    /// they put their stone.
    pub(crate) fn in_a_trace(c: &Column) -> bool {
        c.traces.borne.is_some() || c.traces.arch.is_some() || on_the_vire(c).is_some()
    }

    #[test]
    fn nine_bornes_on_the_ground_off_the_rivers() {
        for (s, (shape, ground)) in shapes().iter().enumerate() {
            let all = bornes(shape);
            assert_eq!(all.len(), 9, "shape {s}: {all:?}");
            let mut angles = Vec::new();
            for (i, b) in all.iter().enumerate() {
                let what = format!("shape {s}, Borne {i}: {b:?}");
                assert!([7, 9, 11].contains(&b.height), "{what}");
                let columns = [
                    (b.x, b.z),
                    (b.x + 1, b.z),
                    (b.x, b.z + 1),
                    (b.x + 1, b.z + 1),
                ];
                let base = columns.iter().map(|&(x, z)| ground(x, z)).min();
                let top = base.expect("columns") + b.height;
                // 9 out of the outline, or farther, its columns' rounding aside
                let (cx, cz) = (b.x as f32 + 0.5, b.z as f32 + 0.5);
                let out = cx.hypot(cz) - outline(shape, cz.atan2(cx));
                assert!((8.5..=9.5 + 16.0).contains(&out), "{what}: {out} out");
                let mut glyphs = 0;
                for (x, z) in columns {
                    let g = ground(x, z);
                    let c = column(shape, x, z, g);
                    let what = format!("{what}, ({x}, {z})");
                    // on the engine's ground, kept, over rock
                    for y in g - 2..=g {
                        assert!(matches!(c.cell(y), Keep | Dam), "{what}: {y}");
                    }
                    // the lip's band puts its skin
                    for y in g - 8..g - 2 {
                        assert!(
                            matches!(c.cell(y), Keep | Dam | Face(_) | Fill(Stone(_) | Moss)),
                            "{what}: {y} {:?}",
                            c.cell(y)
                        );
                    }
                    // basalt from its own ground up, a glyph 2 under the top
                    for y in g + 1..=top {
                        match c.cell(y) {
                            Put(Basalt) => {}
                            Put(Glyph) => {
                                assert_eq!(y, top - 2, "{what}");
                                glyphs += 1;
                            }
                            cell => panic!("{what}: {cell:?} at {y}"),
                        }
                    }
                    assert!(!matches!(c.cell(top + 1), Put(_)), "{what}");
                    // off the rivers' bands by 3
                    for p in &shape.rivers.plans {
                        let (dx, dz) = (x as f32, z as f32);
                        let d = distance(&p.line, dx, dz, c.r, 40.0);
                        assert!(d > p.half + BANK + 3.0, "{what}: {d} from a river");
                    }
                    angles.push(c.angle);
                }
                assert_eq!(glyphs, 1, "{what}");
            }
            // around the lip, about 2π/9 apart
            let mut firsts: Vec<f32> = angles.iter().step_by(4).copied().collect();
            firsts.sort_by(f32::total_cmp);
            for (i, a) in firsts.iter().enumerate() {
                let next = firsts[(i + 1) % firsts.len()];
                let gap = (next - a).rem_euclid(TAU);
                assert!((0.4..1.0).contains(&gap), "shape {s}: {firsts:?}");
            }
        }
    }

    #[test]
    fn the_vire_goes_down_one_in_five_with_headroom() {
        for (s, (shape, ground)) in shapes().iter().enumerate() {
            let v = vire(shape);
            let plan = &shape.traces.vire;
            let n = plan.blocks.len();
            let mid = |k: usize| v.start + (k as f32 + 0.5) / 200.0;
            // a block down for 5 of arc at radius 200, from a block under the lip's ground
            let floors: Vec<i32> = (0..n)
                .map(|k| vire_floor(shape, mid(k)).expect("on the path"))
                .collect();
            let (x, z) = on_ray(v.start, outline(shape, v.start) + 4.0);
            assert_eq!(v.top, ground(x, z) - 1, "shape {s}");
            for (k, &floor) in floors.iter().enumerate() {
                assert_eq!(floor, v.top - k as i32 / 5, "shape {s}, arc block {k}");
            }
            assert!(floors.windows(2).all(|w| (0..=1).contains(&(w[0] - w[1]))));
            assert!(floors[n - 1] < VEIL_BOTTOM, "shape {s}: {}", floors[n - 1]);
            assert_eq!(vire_floor(shape, v.start - 0.5 / 200.0), None);
            assert_eq!(vire_floor(shape, mid(n)), None);
            // every arc block: a floor of hewn stone, 4 of air over it; where a curtain hangs,
            // the curtain, and a post on its edge
            for k in 0..n {
                let b = plan.blocks[k];
                let mut whole = 0;
                let mut t = b.inner;
                while t < b.outer {
                    let (x, z) = on_ray(mid(k), t);
                    t += 0.5;
                    let c = column(shape, x, z, ground(x, z));
                    let Some(floor) = on_the_vire(&c) else {
                        continue;
                    };
                    assert_eq!(vire_floor(shape, c.angle), Some(floor));
                    let cells: Vec<Cell> = (floor..=floor + 4).map(|y| c.cell(y)).collect();
                    let what = format!("shape {s}, arc block {k}, ({x}, {z}): {cells:?}");
                    assert!(matches!(cells[0], Put(HewnStone | Falls)), "{what}");
                    for (i, &cell) in cells[1..].iter().enumerate() {
                        let fits = match cell {
                            Air | Put(Falls) => true,
                            Put(PolishedBasalt) => i < 2,
                            Put(Lantern) => i == 2,
                            _ => false,
                        };
                        assert!(fits, "{what}");
                    }
                    whole += usize::from(cells == [Put(HewnStone), Air, Air, Air, Air]);
                }
                assert!(
                    whole > 0,
                    "shape {s}: arc block {k} has no floor under 4 of air"
                );
            }
            // a post 2 high on the void's edge every 9 arc blocks, a lantern on every third
            for m in 0..=(n - 1) / 9 {
                let k = 9 * m;
                let b = plan.blocks[k];
                let mut post = None;
                for along in -3..=3 {
                    let angle = mid(k) + along as f32 * 0.5 / 200.0;
                    for i in -2..=6 {
                        let (x, z) = on_ray(angle, b.inner + i as f32 * 0.5);
                        let c = column(shape, x, z, ground(x, z));
                        let Some(floor) = on_the_vire(&c) else {
                            continue;
                        };
                        if c.cell(floor + 1) == Put(PolishedBasalt) {
                            post = Some((c.cell(floor + 2), c.cell(floor + 3), c.cell(floor)));
                        }
                    }
                }
                let what = format!("shape {s}, post {m}: {post:?}");
                let (second, over, under) = post.expect(&what);
                assert_eq!(
                    (second, under),
                    (Put(PolishedBasalt), Put(HewnStone)),
                    "{what}"
                );
                let lantern = if m % 3 == 0 { Put(Lantern) } else { Air };
                assert_eq!(over, lantern, "{what}");
            }
        }
    }

    #[test]
    fn the_vires_air_is_faced_and_clear() {
        // every cell of its headroom is air, but a post, a lantern or a curtain: no liana, shrub
        // or needle in it; every cell beside it, over it or under it, under the lip's top rows,
        // is not the engine's: a face of the wall, the floor, a put cell or air
        for (s, (shape, ground)) in shapes().iter().enumerate() {
            let v = vire(shape);
            let plan = &shape.traces.vire;
            let mut columns = HashSet::new();
            for (k, b) in plan.blocks.iter().enumerate() {
                let angle = v.start + (k as f32 + 0.5) / 200.0;
                let mut t = b.inner - 1.0;
                while t < b.outer + 1.0 {
                    columns.insert(on_ray(angle, t));
                    t += 0.5;
                }
            }
            let mut columns: Vec<(i32, i32)> = columns.into_iter().collect();
            columns.sort();
            let (mut air, mut faces) = (0, 0);
            for (x, z) in columns {
                let c = column(shape, x, z, ground(x, z));
                let Some(floor) = on_the_vire(&c) else {
                    continue;
                };
                for y in floor + 1..=floor + 4 {
                    let here = c.cell(y);
                    let what = format!("shape {s}: ({x}, {y}, {z}) is {here:?}");
                    assert!(
                        matches!(here, Air | Put(PolishedBasalt | Lantern | Falls)),
                        "{what}"
                    );
                    if here != Air {
                        continue;
                    }
                    air += 1;
                    let sides = [
                        (1, 0, 0),
                        (-1, 0, 0),
                        (0, 0, 1),
                        (0, 0, -1),
                        (0, 1, 0),
                        (0, -1, 0),
                    ];
                    for (dx, dy, dz) in sides {
                        let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                        let g = ground(nx, nz);
                        if ny > g - 3 {
                            continue;
                        }
                        let cell = column(shape, nx, nz, g).cell(ny);
                        assert!(
                            !matches!(cell, Keep | Dam),
                            "{what}, ({nx}, {ny}, {nz}) {cell:?}"
                        );
                        faces += usize::from(matches!(cell, Face(Stone(_))));
                    }
                }
            }
            assert!(
                air > 10_000 && faces > 1_000,
                "shape {s}: {air} of air, {faces} faces"
            );
        }
    }

    #[test]
    fn the_arch_reaches_the_doigt_and_is_broken() {
        for (s, (shape, ground)) in shapes().iter().enumerate() {
            let a = arch(shape).expect("an arch");
            let plan = shape.traces.arch.as_ref().expect("its plan");
            assert_eq!((a.deck, a.gap), (50, (0.42, 0.62)), "shape {s}");
            // to le Doigt's axis at the deck
            let doigt = &shape.needles.plans[0];
            assert_eq!(doigt.top(), DOIGT_TOP);
            let (bx, bz) = doigt.axis(50);
            assert!((a.to[0] - bx).abs() < 1e-3 && (a.to[1] - bz).abs() < 1e-3);
            // from 12 into the wall at θd ± [0.15, 0.3]
            let from = a.from[1].atan2(a.from[0]);
            let off = apart(from, a.to[1].atan2(a.to[0]));
            assert!(
                (0.15 - 1e-4..=0.3 + 1e-4).contains(&off),
                "shape {s}: {off}"
            );
            let rock = (20..=52)
                .map(|y| wall_radius(shape, y, from))
                .fold(f32::NEG_INFINITY, f32::max);
            let into = a.from[0].hypot(a.from[1]) - rock;
            assert!((into - 12.0).abs() < 0.01, "shape {s}: {into}");
            let len = plan.len;
            let point = |along: f32, lat: f32| {
                let (x, z) = (
                    plan.from.0 + along * plan.along.0 + lat * plan.across.0,
                    plan.from.1 + along * plan.along.1 + lat * plan.across.1,
                );
                (x.round() as i32, z.round() as i32)
            };
            let cell = |(x, z): (i32, i32), y: i32| column(shape, x, z, ground(x, z)).cell(y);
            let of_the_arch = |c: Cell| matches!(c, Put(HewnStone | PolishedBasalt));
            // the deck along the middle: from the wall end to the gap's jagged edge
            let near_wall = (1..(0.42 * len - JAG - 1.0) as i32).count();
            for along in 1..(0.42 * len - JAG - 1.0) as i32 {
                let at = point(along as f32, 0.0);
                assert_eq!(cell(at, 50), Put(HewnStone), "shape {s}: {at:?}");
            }
            // from the gap's other edge to le Doigt, the deck then le Doigt's rock
            let mut near_doigt = 0;
            for along in (0.62 * len + JAG + 1.0).ceil() as i32..len as i32 {
                let at = point(along as f32, 0.0);
                match cell(at, 50) {
                    Put(HewnStone) => near_doigt += 1,
                    c => assert!(crate::needles::tests::rock(c), "shape {s}: {at:?} is {c:?}"),
                }
            }
            assert!(
                near_wall >= 10 && near_doigt >= 3,
                "shape {s}: {near_wall} by the wall, {near_doigt} by le Doigt"
            );
            // nothing of it in the gap
            let mut gap = HashSet::new();
            for along in (0.84 * len).ceil() as i32..=(1.24 * len).floor() as i32 {
                for lat in -14..=14 {
                    gap.insert(point(along as f32 * 0.5, lat as f32 * 0.5));
                }
            }
            for &at in &gap {
                let c = column(shape, at.0, at.1, ground(at.0, at.1));
                for y in 15..=55 {
                    assert!(
                        !of_the_arch(c.cell(y)),
                        "shape {s}: ({at:?}, {y}) in the gap"
                    );
                }
            }
            // it leaves le Doigt whole
            for along in (0.75 * len) as i32..len as i32 {
                for lat in -7..=7 {
                    let (x, z) = point(along as f32, lat as f32);
                    let c = column(shape, x, z, ground(x, z));
                    for y in 18..=53 {
                        if let Some(Put(m)) = needle_cell(&c, y) {
                            if m != Falls {
                                assert_eq!(c.cell(y), Put(m), "shape {s}: ({x}, {y}, {z})");
                            }
                        }
                    }
                }
            }
            // the chains: 8 under the broken ends, 30 to 80 long, from the arch's underside,
            // straight down in the air and over the Veil
            let mut ends = HashSet::new();
            for along in [
                (0.42 * len - JAG - 6.0) as i32..=(0.42 * len) as i32,
                (0.62 * len) as i32..=(0.62 * len + JAG + 6.0) as i32,
            ]
            .into_iter()
            .flatten()
            {
                for half in 0..2 {
                    for lat in -16..=16 {
                        let along = along as f32 + half as f32 * 0.5;
                        ends.insert(point(along, lat as f32 * 0.5));
                    }
                }
            }
            let mut runs = Vec::new();
            for &(x, z) in &ends {
                let c = column(shape, x, z, ground(x, z));
                let Some(top) = (VEIL_TOP - 10..=52)
                    .rev()
                    .find(|&y| c.cell(y) == Put(Chain))
                else {
                    continue;
                };
                let long = (0..).take_while(|&d| c.cell(top - d) == Put(Chain)).count() as i32;
                let what = format!("shape {s}: the chain at ({x}, {top}, {z}), {long} long");
                assert!(
                    of_the_arch(c.cell(top + 1)),
                    "{what}: under {:?}",
                    c.cell(top + 1)
                );
                assert!(top - long + 1 > VEIL_TOP, "{what}");
                assert!(long <= 80, "{what}");
                let lower = (VEIL_TOP - 10..top - long + 1).filter(|&y| c.cell(y) == Put(Chain));
                assert_eq!(lower.count(), 0, "{what}: another under it");
                runs.push(long);
            }
            assert_eq!(runs.len(), 8, "shape {s}: {runs:?}");
            assert!(runs.iter().all(|&l| l >= 30), "shape {s}: {runs:?}");
        }
    }

    #[test]
    fn the_vire_runs_behind_the_curtains() {
        // on sites whose Vire passes under a curtain: along the ray of each arc block, nothing
        // of the path (floor, post, lantern) in front of a cell of cascade of its rows, and a
        // floor under 4 of air behind the curtain
        let mut crossings = 0;
        for s in [0, 6, 16, 26, 33] {
            let shape = hashed_shape(s);
            let v = vire(&shape);
            let plan = &shape.traces.vire;
            for (k, b) in plan.blocks.iter().enumerate() {
                for j in 0..3 {
                    let angle = v.start + (k as f32 + (j as f32 + 0.5) / 3.0) / 200.0;
                    let mut ray = Vec::new();
                    let mut t = b.inner - 4.0;
                    while t < b.outer + 1.0 {
                        let (x, z) = on_ray(angle, t);
                        t += 0.5;
                        let c = column(&shape, x, z, TEST_GROUND);
                        let cells: Vec<Cell> =
                            (b.floor..=b.floor + HEADROOM).map(|y| c.cell(y)).collect();
                        ray.push(((x, z), on_the_vire(&c), cells));
                    }
                    let Some(last) = ray
                        .iter()
                        .rposition(|(_, _, cells)| cells.contains(&Put(Falls)))
                    else {
                        continue;
                    };
                    crossings += 1;
                    let what = format!("site {s}, arc block {k}.{j}");
                    for (at, claim, cells) in &ray[..last] {
                        let shelf = claim.is_some()
                            && cells
                                .iter()
                                .any(|c| matches!(c, Put(HewnStone | PolishedBasalt | Lantern)));
                        assert!(
                            !shelf,
                            "{what}: the path at {at:?} juts in front of the curtain: {cells:?}"
                        );
                    }
                    let behind = ray[last + 1..].iter().any(|(_, claim, cells)| {
                        claim.is_some() && cells == &[Put(HewnStone), Air, Air, Air, Air]
                    });
                    assert!(behind, "{what}: no path behind the curtain");
                }
            }
        }
        assert!(crossings > 0, "the Vire passes under no curtain");
    }

    #[test]
    fn the_traces_keep_clear_of_each_other_on_every_site() {
        // on many sites: the Vire starts clear of the bays, spurs and rivers, passes under the
        // rivers and clear of the arch, which keeps clear of the needles and rivers, and finds a
        // column for each of its posts; nine Bornes
        for s in 0..24 {
            let shape = hashed_shape(s);
            let v = vire(&shape);
            let angles = crate::wall::bays(&shape)
                .iter()
                .map(|b| b.0)
                .chain(crate::wall::spurs(&shape))
                .chain(rivers(&shape).iter().map(|r| r.angle))
                .collect::<Vec<_>>();
            for a in angles {
                assert!(apart(v.start, a) >= 0.2, "site {s}: {v:?} by {a}");
            }
            let plan = shape.traces.arch.as_ref().expect("an arch");
            assert!(plan.clear(&shape), "site {s}: the arch");
            assert!(under_the_rivers(&shape, v.start, v.top), "site {s}: {v:?}");
            assert!(
                clear_of_the_arch(Some(plan), v.start, v.top),
                "site {s}: {v:?}"
            );
            assert_eq!(bornes(&shape).len(), 9, "site {s}");
            let posts = &shape.traces.vire.posts;
            assert!(
                posts.iter().all(|p| p.0 != i32::MIN),
                "site {s}: a post with no column"
            );
        }
    }

    #[test]
    fn the_water_rules_hold_on_two_hundred_sites() {
        // on 200 sites: a Vire, passing under the rivers, and an arch out of their plans, with
        // no cascade in its deck; the rest, where no draw is clear, ranked rather than dropped
        let check = |s: u64| {
            let shape = hashed_shape(s);
            let v = vire(&shape);
            assert!(!shape.traces.vire.blocks.is_empty(), "site {s}: no Vire");
            assert!(under_the_rivers(&shape, v.start, v.top), "site {s}: {v:?}");
            let plan = shape.traces.arch.as_ref().expect("an arch");
            assert!(
                plan.clash(&shape).is_some(),
                "site {s}: the arch meets a river"
            );
            let (lo, hi) = (plan.min, plan.max);
            for dx in lo.0.floor() as i32..=hi.0.ceil() as i32 {
                for dz in lo.1.floor() as i32..=hi.1.ceil() as i32 {
                    if plan.hit(dx as f32, dz as f32).is_none() {
                        continue;
                    }
                    let (x, z) = (dx as f32, dz as f32);
                    let near = shape.rivers.plans.iter().any(|p| {
                        let reach = reach_out(p.half);
                        distance(&p.line, x, z, x.hypot(z), reach) <= reach
                    });
                    if !near {
                        continue;
                    }
                    let c = column(&shape, dx, dz, TEST_GROUND);
                    for y in ARCH_LOW..=DECK + PARAPET_HIGH {
                        assert_ne!(c.cell(y), Put(Falls), "site {s}: ({dx}, {y}, {dz})");
                    }
                }
            }
        };
        std::thread::scope(|scope| {
            for t in 0..8 {
                scope.spawn(move || (t..200).step_by(8).for_each(check));
            }
        });
    }

    #[test]
    fn the_vire_turns_less_than_once() {
        // from however high a ground, its ends a dam's window apart either side
        for top in [64, 158, 400, 10_000] {
            let n = block_count(top);
            let turn = (TAU * VIRE_RADIUS) as usize;
            assert!(n + 2 * (DAM_WINDOW as usize) < turn, "{top}: {n}");
        }
        assert!(block_count(64) > 0 && floor_of(64, block_count(64) - 1) < VEIL_BOTTOM);
    }

    #[test]
    fn every_changed_cell_is_in_the_region() {
        // a lattice of 2000 cells around the region, out of it: all left to the engine
        for (s, (shape, ground)) in shapes().iter().enumerate() {
            let [(lo, hi)] = regions(&shape.site);
            let mut cells = Vec::new();
            for i in 0..20 {
                let along = |k: usize| lo[k] - 4 + (hi[k] - lo[k] + 8) * i / 19;
                for out in [1, 3, 7] {
                    for j in 0..8 {
                        let y = lo[1] - 4 + (hi[1] - lo[1] + 8) * j / 7;
                        cells.push([lo[0] - out, y, along(2)]);
                        cells.push([hi[0] + out, y, along(2)]);
                        cells.push([along(0), y, lo[2] - out]);
                        cells.push([along(0), y, hi[2] + out]);
                    }
                }
            }
            for i in 0..5 {
                for j in 0..8 {
                    let x = lo[0] + (hi[0] - lo[0]) * i / 4;
                    let z = lo[2] + (hi[2] - lo[2]) * j / 7;
                    cells.push([x, lo[1] - 1, z]);
                    cells.push([x, hi[1] + 1, z]);
                }
            }
            assert_eq!(cells.len(), 2000);
            // and the bracket staircases' shelves, the leaning trees and the nests are in it
            let deep = |at: [i32; 3]| (0..3).all(|k| (lo[k] + 8..=hi[k] - 8).contains(&at[k]));
            for shelf in staircases(shape).iter().flat_map(|s| &s.shelves) {
                let at = [shelf.x.round() as i32, shelf.y, shelf.z.round() as i32];
                assert!(deep(at), "shape {s}: {shelf:?}");
            }
            for t in leaning_trees(shape) {
                let tip = t.tip.map(|v| v.floor() as i32);
                assert!(deep(t.root) && deep(tip), "shape {s}: {t:?}");
            }
            for n in nests(shape) {
                assert!(deep([n.x, n.y, n.z]), "shape {s}: {n:?}");
            }
            for [x, y, z] in cells {
                let inside = (0..3).all(|k| (lo[k]..=hi[k]).contains(&[x, y, z][k]));
                assert!(!inside, "({x}, {y}, {z})");
                let cell = column(shape, x, z, ground(x, z)).cell(y);
                assert_eq!(cell, Keep, "shape {s}: ({x}, {y}, {z})");
            }
        }
    }
}
