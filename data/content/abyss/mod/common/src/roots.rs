//! The Roots (`docs/design/abyss-depths.md`, 5): the roots of the trees above, come down through
//! the Veil, wrapping the needles, bridging them, and hanging straight to the Lagoon.
//!
//! Every root is a line of balls of `abyss_root` stamped along a path, a ball every `max(0.5,
//! 0.35 r)` blocks of it, each ball a run of cells in each column it covers, planted in
//! `Shape::new` (`Planter`, the runs of a column merged), a heartwood of jungle log 1.2 in from
//! the bark of the balls thicker than 1.8 (`stamp`: the bark's lattice shows wood, not the void
//! behind the root). A column finds its runs (`hits`); its cells are put in the shaft's air, over
//! the Lagoon's plants and through the trees' crowns, the top cell of a run under air is moss in
//! patches, the bark showing between them, and a glowcap stands on one top cell in 120
//! (`root_cell`). Amber nodules (balls of 0.8 to 1.3, sunk 0.9 into the skin: seams in the bark)
//! sit on the sides of every root, one per 45 blocks of path. Nothing is put at or over the
//! Veil's underside (`VEIL_BOTTOM`), where the roots come out of the cloud.
//!
//! - Wrapping roots: 2 or 3 on each needle whose top is over the Veil, from the Veil's underside
//!   down to the Lagoon, 3.5 thick tapering to 2.5 (the thickness wavering by 15 %), their
//!   centre 1.5 out of the needle's own skin toward each angle (its lumps and flutes followed,
//!   between the rows). Around the needle, 1.5 to 3 turns, where every angle of its skin is clear
//!   of the centre's void and of the pools' cascades; else, on its outer face (the widest arc of
//!   angles clear of them, 0.9 rad at least), sweeping across it 1.5 to 3 times, the roots of a
//!   needle out of phase so that they cross. Where a root would meet a terrace, it goes over its
//!   grass or under its wedge, whichever is nearer, the detour ramped in at a block a block;
//!   where a terrace stands across the whole of its way down, it dives into its soil instead and
//!   comes out under its wedge (no cell of the terrace taken).
//! - Root bridges: up to 5, between needles whose tops are over the Veil, of the pairs whose axes
//!   are 40 to 220 apart, the nearest first (no needle in more than 2, none crossing; two from a
//!   needle may fork from one root), but for one: the farthest pair whose bridge sags more than
//!   30, the hero. Their ends are on the needles' skins at heights drawn in [-115, -95], at
//!   angles swung up to 1.6 rad either way from facing each other: out of the centre's void, off
//!   the terraces, leaving the skins at 75 degrees of them at most and 20 to 220 apart, the
//!   nearest first. The path is a cubic Bézier through the two ends with both inner points under
//!   the middle: it sags 20 to 60 (deeper for longer, `SAG`), less where that would make its
//!   crest steeper than `CREST_SLOPE`; it wavers sideways by a few blocks and bows out from the
//!   centre as far as keeps it 90 from the centre's axis (by steps, 0.7 of the span at most). It
//!   keeps clear of all the roots must, and of every needle's rock and terraces but its own
//!   needles' rock at its ends (where, in their rock, it may reach into the void: no cell is put
//!   there). Its main strand is 7 thick at the ends (and 1.5 more gripping the needle), 5.5 in
//!   the middle; 3 strands 0.25 to 0.35 its radius braid round it, 2 to 5 turns, flattened over
//!   its crest so that its top stays walkable; two grips at each end clasp the needle's skin,
//!   one down, one up into the Veil. A bridge sagging more than 30 holds a cradle at its lowest
//!   point (`cradles::on_bridge`, 13 to 17 along by 11 to 15 across) with a tree; hanging roots
//!   (1 bottom cell in 12) and lianas (1 in 40) hang under it.
//! - Aerial roots: 2 from the Veil's underside straight to the Lagoon, 2 to 3 thick (flaring
//!   where they leave the Veil, swelling at the foot, wavering by a quarter in lumps a dozen
//!   blocks long), at `r` in [100, 170], 20 from any
//!   needle, island (their terraces and lianas included), basin, curtain and bridge, 40 apart,
//!   standing on 3 to 5 arching props.
//!
//! Every root keeps clear of the centre's void (r < 90), the wall, the basins and their sheets,
//! the cradles at the galleries' mouths, the rivers' curtains and the pools' cascades: a root
//! that would meet one is drawn again, or left out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::hash::{BuildHasherDefault, Hasher};

use crate::gardens::off_cradles;
use crate::leaning::{span_at, Planted, Planter, Span};
use crate::needles::{self, NeedlePlan};
use crate::noise::plane;
use crate::rivers::SPILL;
use crate::site::{draw, mix};
use crate::woods::bare_cell;
use crate::{
    centre_polar, column, floor_ground, wall_radius, Cell, Column, Material, Shape, Site, FLOOR_Y,
    VEIL_BOTTOM, VEIL_TOP, VOID_RADIUS, WATER_TOP,
};

/// A root of the shape: what it is, and the balls of its path, each `[x, y, z, radius]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub kind: RootKind,
    pub line: Vec<[f32; 4]>,
}

/// What a root is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RootKind {
    /// Down the skin of the needle `needle` (its index in `needles`): around it, or across its
    /// outer face.
    Wrapping { needle: usize, around: bool },
    /// The main strand of the bridge `bridge` (its index in `root_bridges`), or one of its
    /// braided strands.
    Bridge {
        bridge: usize,
        strand: Option<usize>,
    },
    /// A grip of the bridge `bridge` on the skin of the needle at its end `end` (0 or 1).
    Grip { bridge: usize, end: usize },
    /// An aerial root, or one of its props.
    Aerial { root: usize, prop: Option<usize> },
}

/// A root bridge: its needles (indexes in `needles`), its ends on their skins, how far apart
/// they are across, how deep it sags under the lower end, and the cradle it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RootBridge {
    pub needles: [usize; 2],
    pub ends: [[f32; 3]; 2],
    pub span: f32,
    pub sag: f32,
    pub cradle: Option<BridgeCradle>,
}

/// A cradle on a root bridge: the centre of its bowl, the y of its grass, the world angle of the
/// bridge, and how far it reaches along it and across it either side of the centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BridgeCradle {
    pub x: f32,
    pub z: f32,
    pub y: i32,
    pub angle: f32,
    pub along: f32,
    pub across: f32,
}

/// The roots of a shape, and their cells.
#[derive(Default)]
pub(crate) struct Roots {
    list: Vec<Root>,
    bridges: Vec<RootBridge>,
    /// The aerial roots' feet, and how far their props reach from them.
    feet: Vec<(f32, f32, f32)>,
    planted: Option<Planted>,
}

/// The balls along a path: one every `max(STEP_LEAST, STEP_SHARE r)` blocks.
const STEP_SHARE: f32 = 0.35;
const STEP_LEAST: f32 = 0.5;
/// How far a root's cells keep from the centre's void, the wall, a basin, a curtain and a
/// cascade, beyond its radius.
const OFF_VOID: f32 = 1.5;
const OFF_WALL: f32 = 6.0;
const OFF_BASIN: f32 = 3.0;
const OFF_CURTAIN: f32 = 4.0;
const OFF_CASCADE: f32 = 1.5;
/// The wrapping roots: how many on a needle, their turns, how far their centre is out of the
/// skin, their thickness at the top and at the foot and how much it wavers, the draws of each,
/// the narrowest outer face they sweep across, the margin they keep from its edges (on top of
/// their radius), the slope of their detours and how many times they are drawn again, the rows
/// and the angles their face is looked at.
const WRAPS: (u64, u64) = (2, 3);
const TURNS: (f32, f32) = (1.5, 3.0);
const WRAP_OUT: f32 = 1.5;
const WRAP_THICK: (f32, f32) = (3.5, 2.5);
const WAVER: f32 = 0.15;
const WRAP_TRIES: u64 = 10;
const FACE_LEAST: f32 = 0.9;
const FACE_MARGIN: f32 = 0.08;
const RAMP: f32 = 1.0;
const DETOURS: usize = 4;
const WRAP_POINTS: f32 = 2.5;
const FACE_ROWS: usize = 6;
const FACE_ANGLES: usize = 180;
/// The root bridges: how many, the nearest and the farthest apart their needles' axes are, the
/// nearest apart their ends are, the heights of their ends, their sag for the nearest and the
/// farthest, the steepest their crest may be, how deep into the rock their ends start, how far
/// out of the centre's void the ends are, the angles tried for each end and the most they swing
/// from facing the other needle, the least an end leaves its skin at (the cosine of the angle),
/// how many pairs of ends are tried, how far from other needles' rock and over the terraces'
/// grass a bridge keeps, the steps it bows out by and the most (a share of the span), how near
/// its ends a meeting makes bowing futile (a share of its length), their main strand's radius
/// at the ends and in the middle, its flare at the needles and over how many blocks, how much
/// it wavers, how far it wavers sideways (a share of the span, at most), the strands and their
/// turns, how far they sink into the main strand at its sides and more over its crest, the
/// needles a needle may bridge to, and the draws for the heights of a pair's ends.
const BRIDGES: usize = 5;
const APART: (f32, f32) = (40.0, 220.0);
const SPAN_LEAST: f32 = 20.0;
const END_HEIGHTS: (i32, i32) = (-115, -95);
const SAG: (f32, f32) = (20.0, 60.0);
const CREST_SLOPE: f32 = 0.85;
const INSET: f32 = 3.0;
const END_OUT: f32 = 4.0;
const END_ANGLES: usize = 9;
const END_SWING: f32 = 1.6;
const END_FACING: f32 = 0.25;
const END_PAIRS: usize = 10;
const OFF_NEEDLE: f32 = 2.0;
const OVER_GRASS: f32 = 3.0;
const BOW_STEP: f32 = 6.0;
const BOW_MOST: f32 = 0.7;
const BOW_FUTILE: f32 = 0.15;
const MAIN: (f32, f32) = (7.0, 5.5);
const FLARE: (f32, f32) = (1.5, 5.0);
const MAIN_WAVER: f32 = 0.08;
const SWAY: (f32, f32) = (0.035, 5.0);
const STRANDS: usize = 3;
const STRAND_SHARE: (f32, f32) = (0.25, 0.35);
const STRAND_TURNS: (f32, f32) = (2.0, 5.0);
const SINK: (f32, f32) = (0.35, 0.6);
const MOST_BRIDGES: usize = 2;
const END_TRIES: u64 = 8;
/// The grips at each end: how far around the skin and down (or up), their radius at the end
/// and at the tip.
const GRIP_AROUND: (f32, f32) = (0.35, 0.7);
const GRIP_DROP: (f32, f32) = (10.0, 22.0);
const GRIP_THICK: (f32, f32) = (3.0, 1.6);
/// A cradle on a bridge sagging more than `CRADLE_SAG`: its half-sizes along and across.
const CRADLE_SAG: f32 = 30.0;
/// The nearest the needles of a hero bridge are, for its crest to keep walkable sagging more than
/// `CRADLE_SAG`.
const HERO_APART: f32 = 150.0;
const CRADLE_ALONG: (f32, f32) = (6.5, 8.5);
const CRADLE_ACROSS: (f32, f32) = (5.5, 7.5);
/// Under a bridge: a hanging root under one bottom cell in `HANGING_ONE_IN`, 3 to 12 long; a
/// liana under one in `LIANA_ONE_IN` of the others, 6 to 28 long.
const HANGING_ONE_IN: u64 = 6;
const HANGING: (u64, u64) = (3, 12);
const LIANA_ONE_IN: u64 = 5;
const LIANA: (u64, u64) = (6, 28);
/// The aerial roots: how many, from how far out to how far, their radius, how far from the
/// needles, islands, basins, curtains and bridges, from each other, how far their foot drifts,
/// their flare under the Veil and swell at the foot, how much their thickness wavers and its
/// noise's spacing, their props (how many, how far out, how high on the root they start, their
/// radius at the root and at the ground), and the draws.
const AERIAL: usize = 2;
const AERIAL_R: (f32, f32) = (100.0, 170.0);
const AERIAL_THICK: (f32, f32) = (2.0, 3.0);
const AERIAL_CLEAR: f32 = 20.0;
const AERIAL_APART: f32 = 40.0;
const DRIFT: f32 = 9.0;
const AERIAL_FLARE: f32 = 0.8;
const AERIAL_SWELL: f32 = 0.6;
const AERIAL_WAVER: f32 = 0.25;
const AERIAL_LUMPS: f32 = 12.0;
const PROPS: (u64, u64) = (3, 5);
const PROP_OUT: (f32, f32) = (6.0, 11.0);
const PROP_HIGH: (f32, f32) = (10.0, 22.0);
const PROP_THICK: (f32, f32) = (1.8, 1.1);
const AERIAL_ATTEMPTS: u64 = 2_000;
/// The moss on the roots' top cells: in patches, where the noise of `ROOT_MOSS` (its salt and
/// spacing) is over its threshold.
const ROOT_MOSS: (u64, f32, f32) = (71, 7.0, 0.05);
/// The amber nodules: one per `AMBER_EVERY` blocks of path, of radius 0.8 to 1.3; and a glowcap
/// on one top cell in `GLOWCAP_ONE_IN`.
const AMBER_EVERY: f32 = 45.0;
const AMBER: (f32, f32) = (0.8, 1.3);
/// How deep a nodule's centre sits under the root's skin: a seam in its bark.
const AMBER_SUNK: f32 = 0.9;
const GLOWCAP_ONE_IN: u64 = 120;
/// The ranks of the roots' cells, where two meet (`Planter`), over those of the trees
/// (`lagoon::LOG` and under): a bridge's cradle's soil, then the amber, then the roots'
/// heartwood, then their bark.
const SOIL: u8 = 7;
const AMBER_RANK: u8 = 6;
const CORE: u8 = 5;
const WOOD: u8 = 4;
/// The heartwood of a root: how far in from its bark, in balls of a radius over `CORE_LEAST`
/// once that is taken off.
const CORE_IN: f32 = 1.2;
const CORE_LEAST: f32 = 0.6;
/// The first numbers drawn for the roots, far from all the others; the noises (`plane`), clear
/// of the gardens' 60 and 61; the key of the hashes of their cells.
const WRAP_DRAWS: u64 = 4 << 32;
const BRIDGE_DRAWS: u64 = 5 << 32;
const AERIAL_DRAWS: u64 = 6 << 32;
const THICK_SALT: u64 = 70;
const KEY: u64 = 0x524F_4F54_5321_2121;
const GLOWCAP_SALT: u64 = 1;
const HANG_SALT: u64 = 2;

type P3 = [f32; 3];

/// A number in `[0, 1)` drawn from the site and `n`.
fn unit(site: &Site, n: u64) -> f32 {
    (draw(site, n) >> 40) as f32 / (1u64 << 24) as f32
}

/// `lo + u (hi - lo)` for `u` drawn from the site and `n`.
fn between(site: &Site, n: u64, (lo, hi): (f32, f32)) -> f32 {
    lo + unit(site, n) * (hi - lo)
}

/// A number drawn from the site, a salt and the cell `(x, y, z)`.
fn hash(site: &Site, salt: u64, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(KEY ^ salt) ^ mix(column) ^ u64::from(y as u32))
}

fn lerp(a: P3, b: P3, t: f32) -> P3 {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn distance(a: P3, b: P3) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The cubic Bézier through `p[0]` and `p[3]` at `t`.
fn bezier(p: [P3; 4], t: f32) -> P3 {
    let s = 1.0 - t;
    let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    [0, 1, 2].map(|k| (0..4).map(|i| w[i] * p[i][k]).sum())
}

/// The balls along the polyline `points`, a ball every `max(STEP_LEAST, STEP_SHARE r)` blocks
/// of it, of the radius `radius(t, s)` at the share `t` of its length, `s` blocks along it; and
/// its length.
fn balls(points: &[P3], radius: &dyn Fn(f32, f32) -> f32) -> (Vec<[f32; 4]>, f32) {
    let mut lengths = Vec::with_capacity(points.len());
    let mut total = 0.0;
    lengths.push(0.0);
    for w in points.windows(2) {
        total += distance(w[0], w[1]);
        lengths.push(total);
    }
    let mut out = Vec::new();
    if points.len() < 2 {
        return (out, total);
    }
    let (mut s, mut i) = (0.0, 0);
    loop {
        while i + 2 < lengths.len() && lengths[i + 1] < s {
            i += 1;
        }
        let f = ((s - lengths[i]) / (lengths[i + 1] - lengths[i]).max(1e-6)).clamp(0.0, 1.0);
        let [x, y, z] = lerp(points[i], points[i + 1], f);
        let r = radius(if total > 0.0 { s / total } else { 0.0 }, s);
        out.push([x, y, z, r]);
        if s >= total {
            break;
        }
        s = (s + (STEP_SHARE * r).max(STEP_LEAST)).min(total);
    }
    (out, total)
}

/// Plants a ball of `material` of radius `r` at `c`, under the Veil's underside and out of the
/// centre's void (a bridge's end or a grip may reach it in its needle's rock, `clear_beside`).
fn ball(planter: &mut Planter, site: &Site, c: P3, r: f32, rank: u8, material: Material) {
    ball_runs(site, c, r, &mut |x, z, run| {
        planter.put_run(x, z, run, rank, material)
    });
}

/// The runs of cells of a ball of radius `r` at `c` (`ball`), each with its column.
fn ball_runs(site: &Site, [x, y, z]: P3, r: f32, run: &mut dyn FnMut(i32, i32, (i32, i32))) {
    let void = i64::from(VOID_RADIUS).pow(2);
    for cx in (x - r).floor() as i32..=(x + r).floor() as i32 {
        let dx = cx as f32 + 0.5 - x;
        for cz in (z - r).floor() as i32..=(z + r).floor() as i32 {
            let dz = cz as f32 + 0.5 - z;
            let (ox, oz) = (i64::from(cx - site.x), i64::from(cz - site.z));
            if ox * ox + oz * oz < void {
                continue;
            }
            let h2 = r * r - dx * dx - dz * dz;
            if h2 <= 0.0 {
                continue;
            }
            let h = h2.sqrt();
            let lo = (y - h - 0.5).floor() as i32 + 1;
            let hi = ((y + h - 0.5).ceil() as i32 - 1).min(VEIL_BOTTOM - 1);
            if lo <= hi {
                run(cx, cz, (lo, hi));
            }
        }
    }
}

/// Plants the balls of `line` as roots: their bark, and their heartwood `CORE_IN` in from it
/// where they are thick enough (the bark's lattice shows it, not the void behind the root).
fn stamp(planter: &mut Planter, site: &Site, line: &[[f32; 4]]) {
    stamp_as(planter, site, line, (WOOD, Material::Root));
    let core: Vec<[f32; 4]> = line
        .iter()
        .filter(|b| b[3] > CORE_IN + CORE_LEAST)
        .map(|&[x, y, z, r]| [x, y, z, r - CORE_IN])
        .collect();
    stamp_as(planter, site, &core, (CORE, Material::JungleLog));
}

/// Plants the balls of `line` as `material` of `rank`, the runs of the balls one after the other
/// in a column joined where they overlap.
fn stamp_as(
    planter: &mut Planter,
    site: &Site,
    line: &[[f32; 4]],
    (rank, material): (u8, Material),
) {
    // the run still open in each column of the line's box, by its place in the box
    let (mut x0, mut x1, mut z0, mut z1) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for &[x, _, z, r] in line {
        (x0, x1) = (
            x0.min((x - r).floor() as i32),
            x1.max((x + r).floor() as i32),
        );
        (z0, z1) = (
            z0.min((z - r).floor() as i32),
            z1.max((z + r).floor() as i32),
        );
    }
    if x0 > x1 || z0 > z1 {
        return;
    }
    let depth = (z1 - z0 + 1) as usize;
    let mut open: Vec<Option<(i32, i32)>> = vec![None; (x1 - x0 + 1) as usize * depth];
    for &[x, y, z, r] in line {
        ball_runs(site, [x, y, z], r, &mut |cx, cz, (lo, hi)| match &mut open
            [(cx - x0) as usize * depth + (cz - z0) as usize]
        {
            Some(o) if lo <= o.1 + 1 && hi >= o.0 - 1 => *o = (o.0.min(lo), o.1.max(hi)),
            Some(o) => {
                planter.put_run(cx, cz, *o, rank, material);
                *o = (lo, hi);
            }
            empty => *empty = Some((lo, hi)),
        });
    }
    // the open runs, column by column in order
    for (i, run) in open.into_iter().enumerate() {
        if let Some(run) = run {
            let (cx, cz) = (x0 + (i / depth) as i32, z0 + (i % depth) as i32);
            planter.put_run(cx, cz, run, rank, material);
        }
    }
}

/// A hasher for the columns of a bridge's bottoms (`build_bridge`): the multiply-rotate of FxHash.
#[derive(Default)]
struct Cheap(u64);

impl Hasher for Cheap {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u64(u64::from(b)));
    }

    fn write_i32(&mut self, i: i32) {
        self.write_u64(u64::from(i as u32));
    }

    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

/// Plants amber nodules on the skin of `line` (of `length` blocks), one per `AMBER_EVERY`
/// blocks, each on the side `side(k, ball)` (a unit vector) drawn for the nodule `k`.
fn nodules(
    shape: &Shape,
    planter: &mut Planter,
    line: &[[f32; 4]],
    length: f32,
    n: u64,
    side: &dyn Fn(u64, usize) -> P3,
) {
    let site = &shape.site;
    let count = (length / AMBER_EVERY).round() as u64;
    for k in 0..count {
        let at = (k as f32 + 0.5 + 0.6 * (unit(site, n + 2 * k) - 0.5)) * AMBER_EVERY;
        let last = line.len().saturating_sub(1);
        let i = (((at / length.max(1.0)) * last as f32).round() as usize).min(last);
        let Some(&[x, y, z, r]) = line.get(i) else {
            continue;
        };
        let d = side(n + 2 * k + 1, i);
        let radius = between(site, n + 2 * k + 1, AMBER);
        let c = [0, 1, 2].map(|j| [x, y, z][j] + d[j] * (r - AMBER_SUNK));
        ball(planter, site, c, radius, AMBER_RANK, Material::Amber);
    }
}

/// Whether the ball `[x, y, z, r]` keeps clear of the centre's void, the wall, the basins and
/// their sheets, the cradles at the galleries' mouths, the rivers' curtains and the pools'
/// cascades.
fn clear(shape: &Shape, b: [f32; 4]) -> bool {
    out_of_void(&shape.site, b) && clear_but_void(shape, b)
}

/// Whether the ball `[x, y, z, r]` keeps out of the centre's void.
fn out_of_void(site: &Site, [x, _, z, r]: [f32; 4]) -> bool {
    (x - site.x as f32).hypot(z - site.z as f32) - r - OFF_VOID >= VOID_RADIUS as f32
}

/// Whether the ball `b`, at a bridge's end or a grip on the needle `p`, keeps clear of all
/// `clear` looks at: its cells in the centre's void (or within `OFF_VOID` of it) in the needle's
/// rock, where they are not planted (`ball`).
fn clear_beside(shape: &Shape, p: &NeedlePlan, b: [f32; 4]) -> bool {
    let site = &shape.site;
    if !clear_but_void(shape, b) {
        return false;
    }
    if out_of_void(site, b) {
        return true;
    }
    let [x, y, z, r] = b;
    let needles = &shape.needles;
    let near = VOID_RADIUS as f32 + OFF_VOID;
    ((x - r).floor() as i32..=(x + r).floor() as i32).all(|cx| {
        ((z - r).floor() as i32..=(z + r).floor() as i32).all(|cz| {
            let h2 = r * r - (cx as f32 + 0.5 - x).powi(2) - (cz as f32 + 0.5 - z).powi(2);
            if h2 <= 0.0 || centre_polar(site, cx, cz).0 >= near {
                return true;
            }
            let h = h2.sqrt();
            ((y - h - 0.5).floor() as i32 + 1..=(y + h - 0.5).ceil() as i32 - 1)
                .all(|cy| needles::solid(needles, shape, p, cx, cy, cz))
        })
    })
}

/// `clear` but the centre's void.
fn clear_but_void(shape: &Shape, [x, y, z, r]: [f32; 4]) -> bool {
    let site = &shape.site;
    let (dx, dz) = (x - site.x as f32, z - site.z as f32);
    let from = dx.hypot(dz);
    let yi = y.round() as i32;
    // (well in from the least the wall can be, it is not looked at)
    if from + r + OFF_WALL > shape.needles.safe
        && from + r + OFF_WALL > wall_radius(shape, yi, dz.atan2(dx))
    {
        return false;
    }
    let rows = ((y - r).floor() as i32, (y + r).ceil() as i32);
    if crate::basins::near(shape, (x, z), rows, r + OFF_BASIN)
        || [rows.0, yi, rows.1]
            .iter()
            .any(|&y| !off_cradles(shape, (x, z), y, r))
    {
        return false;
    }
    let curtains = shape.rivers.plans.iter().all(|p| {
        let (a, c) = (p.river.angle, p.river.curtain);
        rows.1 < p.stop - 1
            || (dx - c * a.cos()).hypot(dz - c * a.sin()) >= r + p.half + SPILL + OFF_CURTAIN
    });
    curtains
        && shape
            .needles
            .plans
            .iter()
            .all(|q| q.off_cascade(x, z, yi) >= r + OFF_CASCADE)
}

/// The roots of the shape.
pub fn roots(shape: &Shape) -> &[Root] {
    &shape.roots.list
}

/// The root bridges of the shape.
pub fn root_bridges(shape: &Shape) -> &[RootBridge] {
    &shape.roots.bridges
}

/// What the roots put in the column `(x, z)`: its runs of cells.
pub(crate) fn hits(shape: &Shape, x: i32, z: i32) -> &[Span] {
    shape
        .roots
        .planted
        .as_ref()
        .and_then(|p| p.hits(x, z))
        .unwrap_or(&[])
}

/// Whether a disc of `margin` around the world point `(x, z)` comes near an aerial root's foot
/// or its props.
pub(crate) fn near_aerial(shape: &Shape, (x, z): (f32, f32), margin: f32) -> bool {
    shape
        .roots
        .feet
        .iter()
        .any(|&(fx, fz, reach)| (x - fx).hypot(z - fz) < reach + margin)
}

/// Whether the roots put a cell at `(x, y, z)`.
pub(crate) fn holds(shape: &Shape, x: i32, y: i32, z: i32) -> bool {
    span_at(hits(shape, x, z), y).is_some()
}

/// The roots' cell at `y` of the column, whose bare cell is `bare`: put in the shaft's air and
/// over the Lagoon's plants; moss on the top cell of a root under the air, in patches, and a
/// glowcap over one in `GLOWCAP_ONE_IN`; none elsewhere.
pub(crate) fn root_cell(column: &Column, y: i32, bare: Cell) -> Option<Cell> {
    use Material::*;
    if !matches!(
        bare,
        Cell::Air | Cell::Put(TallGrass | Fern | Glowcap | Reed)
    ) {
        return None;
    }
    let spans = column.roots;
    let Some(span) = span_at(spans, y) else {
        let under = span_at(spans, y - 1)?;
        let site = &column.shape.site;
        let glows = bare == Cell::Air
            && y < VEIL_BOTTOM
            && under.what == Some(Root)
            && under.hi == y - 1
            && hash(site, GLOWCAP_SALT, column.x, y, column.z).is_multiple_of(GLOWCAP_ONE_IN);
        return glows.then_some(Cell::Put(Glowcap));
    };
    let material = span.what?;
    let (dx, dz) = (
        (column.x - column.shape.site.x) as f32,
        (column.z - column.shape.site.z) as f32,
    );
    let (salt, spacing, over) = ROOT_MOSS;
    if material == Root
        && y == span.hi
        && plane(&column.shape.site, salt, spacing, dx + 0.6 * y as f32, dz) > over
        && span_at(spans, y + 1).is_none()
        && matches!(
            column.cell(y + 1),
            Cell::Air | Cell::Put(TallGrass | Fern | Glowcap | Reed)
        )
    {
        return Some(Cell::Put(Moss));
    }
    Some(Cell::Put(material))
}

/// The roots of `shape`, whose needles, islands, terraces, rivers, galleries and basins are
/// planned, over the engine's ground `ground`: the bridges first, then the wrapping roots, then
/// the aerial roots clear of them.
pub(crate) fn plan(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32) -> Roots {
    let mut planter = Planter::default();
    let mut roots = Roots::default();
    plan_bridges(shape, ground, &mut roots, &mut planter);
    plan_wrapping(shape, &mut roots, &mut planter);
    plan_aerial(shape, &mut roots, &mut planter);
    roots.planted = planter.planted();
    roots
}

/// The point `out` out of the skin of `p` toward the world angle `angle` around its axis, at
/// the height `y` (the skin taken between the rows over and under it).
fn on_skin(shape: &Shape, p: &NeedlePlan, angle: f32, y: f32, out: f32) -> P3 {
    let (c, s) = (angle.cos(), angle.sin());
    let row = |yi: i32| {
        let yi = yi.clamp(FLOOR_Y + 1, p.top());
        let (ax, az) = p.axis(yi);
        let near = p.least(yi);
        let (px, pz) = (
            (ax + near * c).round() as i32,
            (az + near * s).round() as i32,
        );
        let radius = needles::radius(shape, p, px, yi, pz, c, s).0;
        (ax, az, radius)
    };
    let lo = y.floor() as i32;
    let f = y - lo as f32;
    // (on a row, the row over it counts for nothing)
    let a = row(lo);
    let b = if f == 0.0 { a } else { row(lo + 1) };
    let (ax, az, radius) = (
        a.0 + (b.0 - a.0) * f,
        a.1 + (b.1 - a.1) * f,
        a.2 + (b.2 - a.2) * f,
    );
    [ax + (radius + out) * c, y, az + (radius + out) * s]
}

/// The widest arc of angles around `p` whose skin, from the Veil's underside down to the
/// Lagoon, is clear of the centre's void and of the pools' cascades for a wrapping root: its
/// middle and half its width (`PI` all around); none narrower than `FACE_LEAST`.
fn outer_face(shape: &Shape, p: &NeedlePlan) -> Option<(f32, f32)> {
    let site = &shape.site;
    let r = WRAP_THICK.0 * (1.0 + WAVER);
    let mut ok = [true; FACE_ANGLES];
    let (top, foot) = (VEIL_BOTTOM - 1, WATER_TOP + 6);
    let rows = (0..=FACE_ROWS).map(|k| top + (foot - top) * k as i32 / FACE_ROWS as i32);
    for y in rows {
        for (i, ok) in ok.iter_mut().enumerate() {
            if !*ok {
                continue;
            }
            let a = i as f32 * TAU / FACE_ANGLES as f32;
            let [x, _, z] = on_skin(shape, p, a, y as f32, WRAP_OUT);
            let from = (x - site.x as f32).hypot(z - site.z as f32);
            *ok = from - r - OFF_VOID >= VOID_RADIUS as f32
                && shape
                    .needles
                    .plans
                    .iter()
                    .all(|q| q.off_cascade(x, z, y) >= r + OFF_CASCADE);
        }
    }
    let Some(gap) = ok.iter().position(|&o| !o) else {
        return Some((0.0, PI));
    };
    // the longest run of clear angles, going round from a closed one
    let (mut best, mut run, mut start) = ((0, 0), 0, 0);
    for k in 1..=FACE_ANGLES {
        let i = (gap + k) % FACE_ANGLES;
        if ok[i] {
            if run == 0 {
                start = gap + k;
            }
            run += 1;
            if run > best.1 {
                best = (start, run);
            }
        } else {
            run = 0;
        }
    }
    let step = TAU / FACE_ANGLES as f32;
    let width = best.1 as f32 * step;
    (width >= 2.0 * FACE_LEAST).then(|| {
        let mid = (best.0 as f32 + (best.1 as f32 - 1.0) / 2.0) * step;
        (mid, width / 2.0)
    })
}

/// Plans the wrapping roots on the needles whose tops are over the Veil.
fn plan_wrapping(shape: &Shape, roots: &mut Roots, planter: &mut Planter) {
    let site = &shape.site;
    for (k, p) in shape.needles.plans.iter().enumerate() {
        if p.island || p.top() <= VEIL_TOP {
            continue;
        }
        let Some((mid, half)) = outer_face(shape, p) else {
            continue;
        };
        let around = half >= PI;
        let n = WRAP_DRAWS + k as u64 * 4096;
        let count = WRAPS.0 + draw(site, n) % (WRAPS.1 - WRAPS.0 + 1);
        let turning = if draw(site, n + 1).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let phase = unit(site, n + 2) * TAU;
        for j in 0..count {
            for attempt in 0..WRAP_TRIES {
                let m = n + 8 + (j * WRAP_TRIES + attempt) * 8;
                let turns = between(site, m, TURNS);
                let start =
                    phase + (j as f32 + 0.5 * (unit(site, m + 1) - 0.5)) * TAU / count as f32;
                // a meander's swing: the face but the root's own width, less at each attempt
                let swing = (half - FACE_MARGIN - (WRAP_THICK.0 + 1.0) / p.least(-170))
                    * 0.85f32.powi(attempt as i32);
                let angle = |s: f32| {
                    if around {
                        start + turning * TAU * turns * s
                    } else {
                        mid + swing.max(0.0) * (start + turning * TAU * turns * s).sin()
                    }
                };
                if let Some((line, length)) = wrap_line(shape, p, &angle, m) {
                    stamp(planter, site, &line);
                    let side = |d: u64, i: usize| {
                        // out of the skin, turned up to 60 degrees down or 15 up about the root:
                        // on its sides, never on its moss
                        let [x, _, z, _] = line[i];
                        let (ax, az) = p.axis(line[i][1].round() as i32);
                        let (ox, oz) = (x - ax, z - az);
                        let len = ox.hypot(oz).max(1e-3);
                        let tilt = -PI / 3.0 + unit(site, d) * (PI / 3.0 + PI / 12.0);
                        [ox / len * tilt.cos(), tilt.sin(), oz / len * tilt.cos()]
                    };
                    nodules(shape, planter, &line, length, m + 1_000, &side);
                    roots.list.push(Root {
                        kind: RootKind::Wrapping { needle: k, around },
                        line,
                    });
                    break;
                }
            }
        }
    }
}

/// Whether the point `c` (`r` the root's radius) is over the arc of the terrace `t`, its own
/// width taken in.
fn over_arc(t: &crate::gardens::TerracePlan, c: P3, r: f32) -> bool {
    let tr = &t.terrace;
    let (dx, dz) = (c[0] - tr.x, c[2] - tr.z);
    let w = (r + 1.0) / dx.hypot(dz).max(1.0);
    let phi = (dz.atan2(dx) - tr.from).rem_euclid(TAU);
    phi <= tr.span + w || phi >= TAU - w
}

/// The heights the centre of a root of radius `r` at `c`, over the arc of the terrace `t`, keeps
/// over or under: over its grass, under its wedge.
fn around_terrace(shape: &Shape, t: &crate::gardens::TerracePlan, c: P3, r: f32) -> (f32, f32) {
    let (lo, hi) = t
        .rows(shape, c[0].floor() as i32, c[2].floor() as i32)
        .unwrap_or((t.lo, t.hi));
    (hi as f32 + 0.6 + r, lo as f32 - 0.6 - r)
}

/// The balls of a wrapping root down the skin of `p` at the angles `angle(s)` (`s` from 0 at the
/// Veil's underside to 1 at the Lagoon), its thickness's noise drawn from `n`, and its length;
/// none where it does not keep clear of all it must.
fn wrap_line(
    shape: &Shape,
    p: &NeedlePlan,
    angle: &dyn Fn(f32) -> f32,
    n: u64,
) -> Option<(Vec<[f32; 4]>, f32)> {
    let site = &shape.site;
    let top = (VEIL_BOTTOM - 1) as f32;
    let [fx, _, fz] = on_skin(shape, p, angle(1.0), (WATER_TOP + 4) as f32, WRAP_OUT);
    let foot = floor_ground(shape, fx.floor() as i32, fz.floor() as i32).max(WATER_TOP - 1) as f32;
    let foot = foot + 1.0;
    // the path's length, roughly, for its samples
    let rough: Vec<P3> = (0..=64)
        .map(|i| {
            let s = i as f32 / 64.0;
            on_skin(shape, p, angle(s), top + (foot - top) * s, WRAP_OUT)
        })
        .collect();
    let rough = rough.windows(2).map(|w| distance(w[0], w[1])).sum::<f32>();
    let count = (rough / WRAP_POINTS).ceil() as usize + 2;
    let s_of = |i: usize| i as f32 / count as f32;
    let mut ys: Vec<f32> = (0..=count).map(|i| top + (foot - top) * s_of(i)).collect();
    let at = |i: usize, y: f32| on_skin(shape, p, angle(s_of(i)), y, WRAP_OUT);
    let mut points: Vec<P3> = (0..=count).map(|i| at(i, ys[i])).collect();
    // (the points straight down, kept)
    let first = points.clone();
    let r = WRAP_THICK.0 * (1.0 + WAVER);
    // the heights the terrace `j` keeps the point `k` over or under (`around_terrace`), worked
    // out once for each place of the point
    let around = RefCell::new(vec![vec![None; count + 1]; p.terraces.len()]);
    let target = |points: &[P3], j: usize, k: usize| -> (f32, f32) {
        *around.borrow_mut()[j][k]
            .get_or_insert_with(|| around_terrace(shape, &p.terraces[j], points[k], r))
    };
    // over or under each terrace whose height it meets over its arc, the detours ramped in and
    // out, until none is met (the terraces' rows under the root's new places looked at again)
    let meets = |points: &[P3], ys: &[f32], k: usize, j: usize| {
        over_arc(&p.terraces[j], points[k], r) && {
            let (o, u) = target(points, j, k);
            ys[k] < o - 0.01 && ys[k] > u + 0.01
        }
    };
    let terraces = 0..p.terraces.len();
    for _ in 0..DETOURS {
        if !terraces
            .clone()
            .any(|j| (0..=count).any(|k| meets(&points, &ys, k, j)))
        {
            break;
        }
        let (mut up, mut down) = (vec![0.0f32; count + 1], vec![0.0f32; count + 1]);
        for (j, t) in p.terraces.iter().enumerate() {
            let mut i = 0;
            while i <= count {
                if !over_arc(t, points[i], r) {
                    i += 1;
                    continue;
                }
                let a = i;
                while i <= count && over_arc(t, points[i], r) {
                    i += 1;
                }
                if !(a..i).any(|k| meets(&points, &ys, k, j)) {
                    continue;
                }
                let targets: Vec<(f32, f32)> = (a..i).map(|k| target(&points, j, k)).collect();
                let over: f32 = (a..i)
                    .zip(&targets)
                    .map(|(k, t)| (t.0 - ys[k]).max(0.0))
                    .sum();
                let under: f32 = (a..i)
                    .zip(&targets)
                    .map(|(k, t)| (ys[k] - t.1).max(0.0))
                    .sum();
                for (k, &(o, u)) in (a..i).zip(&targets) {
                    if over <= under {
                        up[k] = up[k].max(o - ys[k] + 0.5);
                    } else {
                        down[k] = down[k].min(u - ys[k] - 0.5);
                    }
                }
            }
        }
        let step: Vec<f32> = (0..=count)
            .map(|i| {
                let j = i.saturating_sub(1);
                (points[i][0] - points[j][0]).hypot(points[i][2] - points[j][2])
            })
            .collect();
        for i in 1..=count {
            up[i] = up[i].max(up[i - 1] - RAMP * step[i]);
            down[i] = down[i].min(down[i - 1] + RAMP * step[i]);
        }
        for i in (0..count).rev() {
            up[i] = up[i].max(up[i + 1] - RAMP * step[i + 1]);
            down[i] = down[i].min(down[i + 1] + RAMP * step[i + 1]);
        }
        // the points whose height changed placed again, the others where they were
        for (i, y) in ys.iter_mut().enumerate() {
            let moved = (*y + up[i] + down[i]).clamp(foot, top);
            if moved.to_bits() != y.to_bits() {
                *y = moved;
                points[i] = at(i, moved);
                around.borrow_mut().iter_mut().for_each(|t| t[i] = None);
            }
        }
    }
    // where a terrace stands across the whole of its way down (going round it would take it off
    // the Veil or short of the Lagoon), straight down: it dives into the terrace's soil and comes
    // out under its wedge, no cell of the terrace taken (`root_cell`)
    if ys[0] < top - 0.5
        || ys[count] > foot + 0.5
        || terraces
            .clone()
            .any(|j| (0..=count).any(|k| meets(&points, &ys, k, j)))
    {
        points = first;
    }
    let offset = (n % 4096) as f32 * 7.0;
    let thick = |t: f32, s: f32| {
        let waver = plane(site, THICK_SALT, 9.0, s, offset);
        (WRAP_THICK.0 + (WRAP_THICK.1 - WRAP_THICK.0) * t) * (1.0 + WAVER * waver)
    };
    let (line, length) = balls(&points, &thick);
    line.iter()
        .all(|&b| clear(shape, b))
        .then_some((line, length))
}

/// A bridge's candidate: its needles, its ends on their skins, how far apart they are, its sag,
/// its path from in the first needle's rock to in the other's, and the number its other draws
/// are drawn from.
struct Candidate {
    needles: [usize; 2],
    ends: [P3; 2],
    span: f32,
    sag: f32,
    path: Vec<P3>,
    n: u64,
}

/// Whether the end `e` of a bridge, on the skin of `p`, comes near one of its terraces.
fn near_terraces(shape: &Shape, p: &NeedlePlan, e: P3) -> bool {
    !off_terraces(shape, p, [e[0], e[1], e[2], MAIN.0 + FLARE.0])
}

/// The radius of a bridge's main strand at the share `t` of its path, `s` blocks along it of
/// `length`, its noise at `offset`.
fn main_radius(site: &Site, t: f32, s: f32, length: f32, offset: f32) -> f32 {
    let middle = MAIN.1 + (MAIN.0 - MAIN.1) * (2.0 * t - 1.0).powi(2);
    let flare = FLARE.0 * ((-s / FLARE.1).exp() + (-(length - s) / FLARE.1).exp());
    (middle + flare) * (1.0 + MAIN_WAVER * plane(site, THICK_SALT, 13.0, s, offset))
}

/// The path of a bridge from `p0` to `p3`, its ends in the rock, sagging `sag`, swaying `sway`
/// sideways and bowing `bow` toward `out`: its points, about a block apart.
fn bridge_path(p0: P3, p3: P3, sag: f32, (sway, bow, out): (f32, f32, (f32, f32))) -> Vec<P3> {
    let mid = lerp(p0, p3, 0.5);
    let low = [mid[0], mid[1] - sag / 0.75, mid[2]];
    let (dx, dz) = (p3[0] - p0[0], p3[2] - p0[2]);
    let len = dx.hypot(dz).max(1e-3);
    let (nx, nz) = (-dz / len, dx / len);
    let count = len.ceil() as usize + 2;
    (0..=count)
        .map(|i| {
            let t = i as f32 / count as f32;
            let [x, y, z] = bezier([p0, low, low, p3], t);
            let (w, b) = (sway * (TAU * t).sin(), bow * (PI * t).sin());
            [x + w * nx + b * out.0, y, z + w * nz + b * out.1]
        })
        .collect()
}

/// The steepest the crest of the path `points` is, out of `ends` blocks of either end, its main
/// strand's radius taken in.
fn steepest(site: &Site, points: &[P3], ends: f32) -> f32 {
    let length: f32 = points.windows(2).map(|w| distance(w[0], w[1])).sum();
    let mut s = 0.0;
    let mut worst: f32 = 0.0;
    let crest = |p: P3, s: f32| p[1] + main_radius(site, s / length, s, length, 0.0);
    // (the crest at the end of a segment, kept for the start of the next)
    let mut last: Option<(usize, f32)> = None;
    for (i, w) in points.windows(2).enumerate() {
        let d = distance(w[0], w[1]);
        let across = (w[1][0] - w[0][0]).hypot(w[1][2] - w[0][2]);
        if s > ends && s + d < length - ends && across > 1e-4 {
            let start = match last {
                Some((j, c)) if j == i => c,
                _ => crest(w[0], s),
            };
            let end = crest(w[1], s + d);
            last = Some((i + 1, end));
            worst = worst.max((end - start).abs() / across);
        }
        s += d;
    }
    worst
}

/// The bridge between the needles `i` and `j`, if one keeps clear of all it must: its ends on
/// their skins at angles swung up to `END_SWING` from facing each other, out of the centre's
/// void and 40 to 220 apart, the nearest of them first (`END_PAIRS` of them spread over the
/// rest).
fn candidate(shape: &Shape, i: usize, j: usize, chosen: &[Candidate]) -> Option<Candidate> {
    let site = &shape.site;
    let plans = &shape.needles.plans;
    let (p, q) = (&plans[i], &plans[j]);
    let n = BRIDGE_DRAWS + (i as u64 * 64 + j as u64) * 256;
    let from_centre = |e: P3| (e[0] - site.x as f32).hypot(e[2] - site.z as f32);
    let swing = |k: usize| END_SWING * (2.0 * k as f32 / (END_ANGLES - 1) as f32 - 1.0);
    for attempt in 0..END_TRIES {
        let m = n + attempt * 32;
        let height = |k: u64| {
            let (lo, hi) = END_HEIGHTS;
            lo + (unit(site, m + k) * (hi - lo + 1) as f32) as i32
        };
        let (yi, yj) = (height(0), height(1));
        let (ai, aj) = (p.axis(yi), q.axis(yj));
        if !(APART.0..=APART.1).contains(&(aj.0 - ai.0).hypot(aj.1 - ai.1)) {
            return None;
        }
        let toward = (aj.1 - ai.1).atan2(aj.0 - ai.0);
        let mut ends: Vec<(f32, P3, P3)> = Vec::new();
        // the ends on the other needle, and whether each is near its terraces, worked out once
        let others: Vec<(P3, bool)> = (0..END_ANGLES)
            .map(|b| {
                let ej = on_skin(shape, q, toward + PI - swing(b), yj as f32, 0.0);
                (ej, near_terraces(shape, q, ej))
            })
            .collect();
        for a in 0..END_ANGLES {
            let ei = on_skin(shape, p, toward + swing(a), yi as f32, 0.0);
            if from_centre(ei) < VOID_RADIUS as f32 + END_OUT || near_terraces(shape, p, ei) {
                continue;
            }
            for &(ej, near) in &others {
                let span = (ej[0] - ei[0]).hypot(ej[2] - ei[2]);
                // leaving either skin at 75 degrees of it at the most, not along it
                let facing = |e: P3, (ax, az): (f32, f32), to: P3| {
                    let (nx, nz) = (e[0] - ax, e[2] - az);
                    let (tx, tz) = (to[0] - e[0], to[2] - e[2]);
                    (nx * tx + nz * tz) / (nx.hypot(nz) * tx.hypot(tz)).max(1e-3) >= END_FACING
                };
                if from_centre(ej) >= VOID_RADIUS as f32 + END_OUT
                    && (SPAN_LEAST..=APART.1).contains(&span)
                    && facing(ei, ai, ej)
                    && facing(ej, aj, ei)
                    && !near
                {
                    ends.push((span, ei, ej));
                }
            }
        }
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let tries = ends.len().min(END_PAIRS);
        for k in 0..tries {
            let (_, ei, ej) = ends[k * ends.len() / tries];
            // bowed out from the centre
            let (dx, dz) = (ej[0] - ei[0], ej[2] - ei[2]);
            let (mx, mz) = (
                (ei[0] + ej[0]) / 2.0 - site.x as f32,
                (ei[2] + ej[2]) / 2.0 - site.z as f32,
            );
            let mut side = (-dz, dx);
            if side.0 * mx + side.1 * mz < 0.0 {
                side = (dz, -dx);
            }
            let len = side.0.hypot(side.1).max(1e-3);
            let side = (side.0 / len, side.1 / len);
            if let Some(c) = bridge_at(shape, (i, j), (ei, ej), side, m)
                .filter(|c| chosen.iter().all(|d| bridges_apart(c, d)))
            {
                return Some(c);
            }
        }
    }
    None
}

/// Whether the ball `[x, y, z, r]` keeps 1 from the terraces of `o` and their lianas and, if
/// `rock`, `OFF_NEEDLE` from its rock (its lumps and flutes followed, over and under the ball's
/// middle).
fn off_needle(shape: &Shape, o: &NeedlePlan, [x, y, z, r]: [f32; 4], rock: bool) -> bool {
    if y - r > (o.top() + 1) as f32 {
        return true;
    }
    let yi = (y.round() as i32).min(o.top());
    let (ax, az) = o.axis(yi);
    if (x - ax).hypot(z - az) >= o.outer(yi).max(o.most(yi)) + r + OFF_NEEDLE {
        return true;
    }
    let rock = !rock
        || [y - r, y, y + r].iter().all(|&h| {
            let h = (h.round() as i32).clamp(FLOOR_Y + 1, o.top());
            let (ax, az) = o.axis(h);
            let (dx, dz) = (x - ax, z - az);
            let d = dx.hypot(dz).max(1e-3);
            let near = o.least(h);
            let (px, pz) = (
                (ax + near * dx / d).round() as i32,
                (az + near * dz / d).round() as i32,
            );
            d >= needles::radius(shape, o, px, h, pz, dx / d, dz / d).0 + r + OFF_NEEDLE
        });
    rock && off_terraces(shape, o, [x, y, z, r])
}

/// Whether the ball `[x, y, z, r]` keeps 1 from the terraces of `o`, `OVER_GRASS` over their
/// grass (looked at in its middle's column and at 16 around it).
fn off_terraces(shape: &Shape, o: &NeedlePlan, [x, y, z, r]: [f32; 4]) -> bool {
    o.terraces.iter().all(|t| {
        let tr = &t.terrace;
        if y - r > (t.hi + 1) as f32 + OVER_GRASS
            || y + r < (t.lo - 1) as f32
            || !over_arc(t, [x, y, z], r)
            || (x - tr.x).hypot(z - tr.z) >= t.out + r + 1.0
        {
            return true;
        }
        let around = (0..16).map(|k| {
            let (a, d) = (
                k as f32 * TAU / 8.0,
                if k < 8 { r + 1.0 } else { (r + 1.0) / 2.0 },
            );
            (x + d * a.cos(), z + d * a.sin(), d)
        });
        std::iter::once((x, z, 0.0))
            .chain(around)
            .all(|(cx, cz, d)| {
                let h = ((r + 1.0) * (r + 1.0) - d * d).max(0.0).sqrt();
                match t.rows(shape, cx.floor() as i32, cz.floor() as i32) {
                    Some((lo, hi)) => y - h > hi as f32 + 1.0 + OVER_GRASS || y + h < lo as f32,
                    None => true,
                }
            })
    })
}

/// The bridge between the needles `i` and `j` from `ei` to `ej` on their skins, its other
/// numbers drawn from `m`, if it keeps clear of all it must.
fn bridge_at(
    shape: &Shape,
    (i, j): (usize, usize),
    (ei, ej): (P3, P3),
    out: (f32, f32),
    m: u64,
) -> Option<Candidate> {
    let site = &shape.site;
    let plans = &shape.needles.plans;
    let span = (ej[0] - ei[0]).hypot(ej[2] - ei[2]);
    if !(SPAN_LEAST..=APART.1).contains(&span) {
        return None;
    }
    let (cx, cz) = ((ej[0] - ei[0]) / span, (ej[2] - ei[2]) / span);
    let p0 = [ei[0] - cx * INSET, ei[1], ei[2] - cz * INSET];
    let p3 = [ej[0] + cx * INSET, ej[1], ej[2] + cz * INSET];
    let shares = ((span - APART.0) / (APART.1 - APART.0)).clamp(0.0, 1.0);
    let sway = (SWAY.0 * span).min(SWAY.1) * if unit(site, m + 3) < 0.5 { -1.0 } else { 1.0 };
    // bowed out from the centre as far as keeps its middle out of the void: from the nearest the
    // chord comes to the centre, by steps
    let (ox, oz) = (site.x as f32 - p0[0], site.z as f32 - p0[2]);
    let along = ((ox * cx + oz * cz) / (span + 2.0 * INSET)).clamp(0.0, 1.0);
    let t = along * (span + 2.0 * INSET);
    let nearest = (ox - t * cx).hypot(oz - t * cz);
    let middle = MAIN.0 * (1.0 + MAIN_WAVER) * 1.25 + sway.abs() + OFF_VOID;
    let bow = (VOID_RADIUS as f32 + middle - nearest).max(0.0) / (PI * along).sin().max(0.5);
    let ends = INSET + FLARE.1;
    // the sag, less where the crest would be steeper than `CREST_SLOPE` (the steepest goes
    // about as the sag)
    let mut sag = (SAG.0 + (SAG.1 - SAG.0) * shares) * (0.9 + 0.2 * unit(site, m + 2));
    for _ in 0..8 {
        let steep = steepest(site, &bridge_path(p0, p3, sag, (sway, bow, out)), ends);
        if steep <= CREST_SLOPE || sag <= 2.0 {
            break;
        }
        sag = (sag * CREST_SLOPE / steep * 0.97).max(2.0);
    }
    let mut bow = bow;
    while bow <= BOW_MOST * span {
        let path = bridge_path(p0, p3, sag, (sway, bow, out));
        // clear of all it must, of every needle and island (but the rock of its own: from its
        // ends in their rock, it may reach into the void), with a margin of a quarter of its
        // radius; a ball in 4 looked at first
        let length: f32 = path.windows(2).map(|w| distance(w[0], w[1])).sum();
        let zone = INSET + 2.0 * FLARE.1 + MAIN.0;
        let (line, _) = balls(&path, &|t, s| main_radius(site, t, s, length, 0.0));
        let mut at = vec![0.0; line.len()];
        for k in 1..line.len() {
            let (a, b) = (line[k - 1], line[k]);
            at[k] = at[k - 1] + distance([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
        }
        let failed = (0..4)
            .flat_map(|first| (first..line.len()).step_by(4))
            .find(|&k| {
                let b = line[k];
                let wide = [b[0], b[1], b[2], b[3] * 1.25];
                let end = if at[k] < zone {
                    Some(i)
                } else if at[k] > length - zone {
                    Some(j)
                } else {
                    None
                };
                let ok = plans.iter().enumerate().all(|(o, plan)| {
                    off_needle(shape, plan, wide, Some(o) != end && o != i && o != j)
                }) && match end {
                    Some(e) => clear_but_void(shape, wide) && clear_beside(shape, &plans[e], b),
                    None => clear(shape, wide),
                };
                !ok
            });
        match failed {
            None => {
                return Some(Candidate {
                    needles: [i, j],
                    ends: [ei, ej],
                    span,
                    sag,
                    path,
                    n: m + 4,
                })
            }
            // bowing moves its ends little: what they meet, they meet at every bow
            Some(k) if at[k].min(length - at[k]) < BOW_FUTILE * length => return None,
            Some(_) => bow += BOW_STEP,
        }
    }
    None
}

/// The least distance between the segments `a` and `b` of the plane.
fn segments_apart(a: [(f32, f32); 2], b: [(f32, f32); 2]) -> f32 {
    let to_segment = |p: (f32, f32), [s, e]: [(f32, f32); 2]| {
        let (dx, dz) = (e.0 - s.0, e.1 - s.1);
        let l2 = (dx * dx + dz * dz).max(1e-6);
        let t = (((p.0 - s.0) * dx + (p.1 - s.1) * dz) / l2).clamp(0.0, 1.0);
        (p.0 - s.0 - t * dx).hypot(p.1 - s.1 - t * dz)
    };
    let cross = |o: (f32, f32), p: (f32, f32), q: (f32, f32)| {
        (p.0 - o.0) * (q.1 - o.1) - (p.1 - o.1) * (q.0 - o.0)
    };
    let (d1, d2) = (cross(a[0], a[1], b[0]), cross(a[0], a[1], b[1]));
    let (d3, d4) = (cross(b[0], b[1], a[0]), cross(b[0], b[1], a[1]));
    if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
        return 0.0;
    }
    to_segment(a[0], b)
        .min(to_segment(a[1], b))
        .min(to_segment(b[0], a))
        .min(to_segment(b[1], a))
}

/// Whether two bridges keep clear of each other: apart across or, from the same needle (where
/// they may fork from one root), their far ends apart.
fn bridges_apart(a: &Candidate, b: &Candidate) -> bool {
    let flat = |c: &Candidate| c.ends.map(|e| (e[0], e[2]));
    if a.needles.iter().any(|n| b.needles.contains(n)) {
        let far =
            |c: &Candidate, d: &Candidate| c.ends[usize::from(d.needles.contains(&c.needles[0]))];
        distance(far(a, b), far(b, a)) >= 4.0 * MAIN.0
    } else {
        segments_apart(flat(a), flat(b)) >= 4.0 * MAIN.0
    }
}

/// Plans the root bridges, their cradles and what hangs under them.
fn plan_bridges(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    roots: &mut Roots,
    planter: &mut Planter,
) {
    let plans = &shape.needles.plans;
    let tall: Vec<usize> = (0..plans.len())
        .filter(|&k| !plans[k].island && plans[k].top() > VEIL_TOP)
        .collect();
    // the nearest pairs first
    let apart = |(i, j): (usize, usize)| {
        let [a, b] = [i, j].map(|k| plans[k].axis(END_HEIGHTS.1));
        (b.0 - a.0).hypot(b.1 - a.1)
    };
    let mut pairs: Vec<(usize, usize)> = tall
        .iter()
        .enumerate()
        .flat_map(|(a, &i)| tall[a + 1..].iter().map(move |&j| (i, j)))
        .filter(|&pair| (APART.0..=APART.1).contains(&apart(pair)))
        .collect();
    pairs.sort_by(|&a, &b| apart(a).total_cmp(&apart(b)));
    let mut used = vec![0; plans.len()];
    let mut chosen: Vec<Candidate> = Vec::new();
    let mut tried = vec![false; pairs.len()];
    let mut choose = |k: usize, chosen: &mut Vec<Candidate>, hero: bool| {
        let (i, j) = pairs[k];
        if tried[k] || used[i] >= MOST_BRIDGES || used[j] >= MOST_BRIDGES {
            return;
        }
        let Some(c) = candidate(shape, i, j, chosen) else {
            tried[k] = true;
            return;
        };
        if hero && c.sag <= CRADLE_SAG {
            return;
        }
        tried[k] = true;
        used[i] += 1;
        used[j] += 1;
        chosen.push(c);
    };
    // the nearest, but for one: the farthest that sags enough to hold a cradle, the hero
    for k in 0..pairs.len() {
        if chosen.len() < BRIDGES - 1 {
            choose(k, &mut chosen, false);
        }
    }
    for k in (0..pairs.len()).rev() {
        if chosen.len() < BRIDGES && apart(pairs[k]) >= HERO_APART {
            let had = chosen.len();
            choose(k, &mut chosen, true);
            if chosen.len() > had {
                break;
            }
        }
    }
    for k in 0..pairs.len() {
        if chosen.len() < BRIDGES {
            choose(k, &mut chosen, false);
        }
    }
    for (b, c) in chosen.iter().enumerate() {
        let bridge = build_bridge(shape, ground, b, c, roots, planter);
        roots.bridges.push(bridge);
    }
}

/// The frame of a path at its point `i`: its tangent, the level unit across it, and the unit
/// across both, upward.
fn frame(points: &[P3], i: usize) -> (P3, P3, P3) {
    let (a, b) = (
        points[i.saturating_sub(1)],
        points[(i + 1).min(points.len() - 1)],
    );
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
    let t = d.map(|v| v / len);
    let flat = t[0].hypot(t[2]).max(1e-6);
    let n = [-t[2] / flat, 0.0, t[0] / flat];
    // n × t, upward
    let mut up = [
        n[1] * t[2] - n[2] * t[1],
        n[2] * t[0] - n[0] * t[2],
        n[0] * t[1] - n[1] * t[0],
    ];
    if up[1] < 0.0 {
        up = up.map(|v| -v);
    }
    (t, n, up)
}

/// Plants the bridge `b` of the candidate `c`: its main strand, its braided strands, its grips,
/// its amber, its cradle and what hangs under it.
fn build_bridge(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    b: usize,
    c: &Candidate,
    roots: &mut Roots,
    planter: &mut Planter,
) -> RootBridge {
    let site = &shape.site;
    let n = c.n;
    let path = &c.path;
    let mut along = Vec::with_capacity(path.len());
    let mut total = 0.0;
    along.push(0.0);
    for w in path.windows(2) {
        total += distance(w[0], w[1]);
        along.push(total);
    }
    let offset = (b as f32 + 1.0) * 977.0;
    let radius_at = |i: usize| main_radius(site, along[i] / total, along[i], total, offset);
    let (main, length) = balls(path, &|t, s| main_radius(site, t, s, total, offset));
    let mut bottoms: HashMap<(i32, i32), (i32, i32), BuildHasherDefault<Cheap>> =
        HashMap::default();
    let mut mark = |line: &[[f32; 4]]| {
        for &[x, y, z, r] in line {
            for cx in (x - r).floor() as i32..=(x + r).floor() as i32 {
                for cz in (z - r).floor() as i32..=(z + r).floor() as i32 {
                    let h2 = r * r - (cx as f32 + 0.5 - x).powi(2) - (cz as f32 + 0.5 - z).powi(2);
                    if h2 <= 0.0 {
                        continue;
                    }
                    let h = h2.sqrt();
                    let (lo, hi) = (
                        (y - h - 0.5).floor() as i32 + 1,
                        (y + h - 0.5).ceil() as i32 - 1,
                    );
                    let e = bottoms.entry((cx, cz)).or_insert((lo, hi));
                    *e = (e.0.min(lo), e.1.max(hi));
                }
            }
        }
    };
    stamp(planter, site, &main);
    mark(&main);
    // the braided strands, sinking into the main strand over its crest
    let turns = between(site, n, STRAND_TURNS);
    let phase = unit(site, n + 1) * TAU;
    for k in 0..STRANDS {
        let share = between(site, n + 2 + k as u64, STRAND_SHARE);
        let points: Vec<P3> = (0..path.len())
            .map(|i| {
                let (_, across, up) = frame(path, i);
                let psi = phase + TAU * turns * along[i] / total + k as f32 * TAU / STRANDS as f32;
                let r = radius_at(i);
                let top = psi.sin().max(0.0).powi(2);
                let rho = r - share * r * (SINK.0 + SINK.1 * top);
                let (cs, sn) = (psi.cos(), psi.sin());
                [0, 1, 2].map(|j| path[i][j] + rho * (across[j] * cs + up[j] * sn))
            })
            .collect();
        let strand_offset = offset + 311.0 * (k as f32 + 1.0);
        let (line, _) = balls(&points, &|t, s| {
            let i = ((t * (path.len() - 1) as f32).round() as usize).min(path.len() - 1);
            share * radius_at(i) * (1.0 + WAVER * plane(site, THICK_SALT, 7.0, s, strand_offset))
        });
        stamp(planter, site, &line);
        mark(&line);
        roots.list.push(Root {
            kind: RootKind::Bridge {
                bridge: b,
                strand: Some(k),
            },
            line,
        });
    }
    // amber on its sides and under it, never on its crest
    let side = |d: u64, i: usize| {
        let j = ((i as f32 / (main.len() - 1).max(1) as f32) * (path.len() - 1) as f32).round();
        let (_, across, up) = frame(path, j as usize);
        let psi = -PI / 2.0 + (unit(site, d) - 0.5) * (PI + 0.6);
        [0, 1, 2].map(|k| across[k] * psi.cos() + up[k] * psi.sin())
    };
    nodules(shape, planter, &main, length, n + 100, &side);
    // the grips on the needles' skins at either end, one down, one up into the Veil
    for (e, &k) in c.needles.iter().enumerate() {
        let p = &shape.needles.plans[k];
        let end = c.ends[e];
        let (ax, az) = p.axis(end[1].round() as i32);
        let at = (end[2] - az).atan2(end[0] - ax);
        for g in 0..2u64 {
            let m = n + 200 + (e as u64 * 2 + g) * 8;
            let way = if unit(site, m) < 0.5 { -1.0 } else { 1.0 };
            let around = way * between(site, m + 1, GRIP_AROUND);
            let drop = between(site, m + 2, GRIP_DROP) * if g == 0 { 1.0 } else { -1.0 };
            let points: Vec<P3> = (0..=48)
                .map(|i| {
                    let s = i as f32 / 48.0;
                    let ease = s * s * (3.0 - 2.0 * s);
                    let y = (end[1] - drop * ease).min(VEIL_BOTTOM as f32 + 4.0);
                    on_skin(shape, p, at + around * s, y, 0.8)
                })
                .collect();
            let (line, _) = balls(&points, &|t, _| {
                GRIP_THICK.0 + (GRIP_THICK.1 - GRIP_THICK.0) * t
            });
            if line.iter().all(|&b| clear_beside(shape, p, b)) {
                stamp(planter, site, &line);
                roots.list.push(Root {
                    kind: RootKind::Grip { bridge: b, end: e },
                    line,
                });
            }
        }
    }
    // the cradle at the lowest point of one sagging deep
    let mut cradle = None;
    if c.sag > CRADLE_SAG {
        let i = (0..path.len())
            .min_by(|&a, &b| path[a][1].total_cmp(&path[b][1]))
            .expect("a point");
        let [x, y, z] = path[i];
        let top = (y + radius_at(i) - 0.5).ceil() as i32 - 1;
        let (t, _, _) = frame(path, i);
        let angle = t[2].atan2(t[0]);
        let (a, w) = (
            between(site, n + 300, CRADLE_ALONG),
            between(site, n + 301, CRADLE_ACROSS),
        );
        let tops = bottoms.clone();
        let under = move |x: i32, z: i32, from: i32| {
            tops.get(&(x, z))
                .map(|&(_, hi)| hi)
                .filter(|&hi| hi < from)
                .unwrap_or(from - 13)
        };
        let bowl = crate::cradles::on_bridge(
            shape,
            planter,
            (x, z),
            top,
            angle,
            (a, w),
            (draw(site, n + 302), SOIL),
            &under,
        );
        for (x, z, lo) in bowl {
            let e = bottoms.entry((x, z)).or_insert((lo, lo));
            e.0 = e.0.min(lo);
        }
        cradle = Some(BridgeCradle {
            x,
            z,
            y: top,
            angle,
            along: a,
            across: w,
        });
    }
    // hanging roots and lianas under it, in the shaft's air
    for (&(x, z), &(lo, _)) in &bottoms {
        let h = hash(site, HANG_SALT, x, 0, z);
        let (material, (short, long)) = if h.is_multiple_of(HANGING_ONE_IN) {
            (Material::HangingRoots, HANGING)
        } else if (h >> 8).is_multiple_of(LIANA_ONE_IN) {
            (Material::Liana, LIANA)
        } else {
            continue;
        };
        let long = (short + (h >> 16) % (long - short + 1)) as i32;
        let col = column(shape, x, z, ground(x, z));
        let air = |y: i32| bare_cell(&col, y) == Cell::Air;
        if !air(lo) {
            continue;
        }
        for y in (lo - long..lo).rev() {
            if !air(y) || !air(y - 1) {
                break;
            }
            planter.put(x, y, z, crate::lagoon::HANGER, material);
        }
    }
    roots.list.push(Root {
        kind: RootKind::Bridge {
            bridge: b,
            strand: None,
        },
        line: main,
    });
    RootBridge {
        needles: c.needles,
        ends: c.ends,
        span: c.span,
        sag: c.sag,
        cradle,
    }
}

/// Plans the aerial roots, clear of the needles, the islands, the basins, the curtains and the
/// bridges.
fn plan_aerial(shape: &Shape, roots: &mut Roots, planter: &mut Planter) {
    let site = &shape.site;
    let (cx, cz) = (site.x as f32, site.z as f32);
    let mut placed: Vec<(f32, f32)> = Vec::new();
    let chords: Vec<[(f32, f32); 2]> = roots
        .bridges
        .iter()
        .map(|b| b.ends.map(|e| (e[0], e[2])))
        .collect();
    for i in 0..AERIAL as u64 {
        for attempt in 0..AERIAL_ATTEMPTS {
            let m = AERIAL_DRAWS + (i * AERIAL_ATTEMPTS + attempt) * 16;
            let angle = unit(site, m) * TAU;
            let r = between(site, m + 1, AERIAL_R);
            let thick = between(site, m + 2, AERIAL_THICK);
            let (x, z) = (cx + r * angle.cos(), cz + r * angle.sin());
            let reach = thick * (1.0 + AERIAL_SWELL) + PROP_OUT.1 + PROP_THICK.1;
            let clear_of = AERIAL_CLEAR + thick * (1.0 + AERIAL_SWELL);
            let far_enough = placed
                .iter()
                .all(|&(px, pz)| (x - px).hypot(z - pz) >= AERIAL_APART + 2.0 * reach);
            let off_needles = shape.needles.plans.iter().all(|p| {
                (FLOOR_Y + 1..=p.top().min(VEIL_BOTTOM))
                    .step_by(4)
                    .all(|y| {
                        let (ax, az) = p.axis(y);
                        (x - ax).hypot(z - az) >= p.outer(y) + clear_of
                    })
            });
            let off_curtains = shape.rivers.plans.iter().all(|p| {
                let (a, c) = (p.river.angle, p.river.curtain);
                (x - cx - c * a.cos()).hypot(z - cz - c * a.sin()) >= p.half + SPILL + clear_of
            });
            let off_bridges = chords
                .iter()
                .all(|&chord| segments_apart(chord, [(x, z), (x, z)]) >= clear_of + MAIN.0);
            if !far_enough
                || !off_needles
                || !off_curtains
                || !off_bridges
                || crate::basins::near(shape, (x, z), (FLOOR_Y, VEIL_BOTTOM), clear_of)
            {
                continue;
            }
            if let Some(lines) = aerial(shape, i as usize, (x, z), thick, m + 3) {
                for root in lines {
                    stamp(planter, site, &root.line);
                    roots.list.push(root);
                }
                let main = &roots.list[roots.list.len() - 1];
                let length: f32 = main
                    .line
                    .windows(2)
                    .map(|w| distance([w[0][0], w[0][1], w[0][2]], [w[1][0], w[1][1], w[1][2]]))
                    .sum();
                let side = |d: u64, _| {
                    let a = unit(site, d) * TAU;
                    [a.cos(), 0.0, a.sin()]
                };
                let line = main.line.clone();
                nodules(shape, planter, &line, length, m + 500, &side);
                placed.push((x, z));
                roots.feet.push((x, z, reach));
                break;
            }
        }
    }
}

/// The aerial root `k` from the Veil's underside over `(x, z)`, of radius `thick`, its props
/// and then its main root (last), drawn from `n`; none where one does not keep clear.
fn aerial(shape: &Shape, k: usize, (x, z): (f32, f32), thick: f32, n: u64) -> Option<Vec<Root>> {
    let site = &shape.site;
    let drift = |d: u64| (unit(site, n + d) - 0.5) * 2.0 * DRIFT;
    let (bx, bz) = (x + drift(0), z + drift(1));
    let foot = floor_ground(shape, bx.floor() as i32, bz.floor() as i32).max(WATER_TOP - 2) as f32;
    let top = VEIL_BOTTOM as f32 + 4.0;
    let height = top - foot;
    let p0 = [x, top, z];
    let p1 = [x + drift(2) * 0.8, top - height / 3.0, z + drift(3) * 0.8];
    let p2 = [
        bx + drift(4) * 0.6,
        foot + height / 3.0,
        bz + drift(5) * 0.6,
    ];
    let p3 = [bx, foot, bz];
    let points: Vec<P3> = (0..=400)
        .map(|i| bezier([p0, p1, p2, p3], i as f32 / 400.0))
        .collect();
    let offset = (k as f32 + 1.0) * 613.0;
    let radius = |t: f32, s: f32| {
        let flare = AERIAL_FLARE * (1.0 - t).powi(10);
        let swell = AERIAL_SWELL * t.powi(4);
        let lumps = AERIAL_WAVER * plane(site, THICK_SALT, AERIAL_LUMPS, s, offset);
        thick * (1.0 + flare + swell) * (1.0 + lumps)
    };
    let (main, _) = balls(&points, &radius);
    if !main.iter().all(|&b| clear(shape, b)) {
        return None;
    }
    let mut lines = Vec::new();
    let props = PROPS.0 + draw(site, n + 6) % (PROPS.1 - PROPS.0 + 1);
    let turn = unit(site, n + 7) * TAU;
    for j in 0..props {
        let m = n + 8 + j * 4;
        let a = turn + (j as f32 + 0.6 * (unit(site, m) - 0.5)) * TAU / props as f32;
        let high = foot + between(site, m + 1, PROP_HIGH);
        let out = between(site, m + 2, PROP_OUT);
        let from = *points
            .iter()
            .min_by(|a, b| (a[1] - high).abs().total_cmp(&(b[1] - high).abs()))
            .expect("a point");
        let (ex, ez) = (from[0] + out * a.cos(), from[2] + out * a.sin());
        let ground = floor_ground(shape, ex.floor() as i32, ez.floor() as i32).max(WATER_TOP - 2);
        let end = [ex, ground as f32, ez];
        let q1 = [
            from[0] + 0.45 * out * a.cos(),
            from[1] + 1.0,
            from[2] + 0.45 * out * a.sin(),
        ];
        let q2 = [
            ex - 0.1 * out * a.cos(),
            end[1] + 0.6 * (high - foot),
            ez - 0.1 * out * a.sin(),
        ];
        let points: Vec<P3> = (0..=120)
            .map(|i| bezier([from, q1, q2, end], i as f32 / 120.0))
            .collect();
        let (line, _) = balls(&points, &|t, _| {
            PROP_THICK.0 + (PROP_THICK.1 - PROP_THICK.0) * t
        });
        if line.iter().all(|&b| clear(shape, b)) {
            lines.push(Root {
                kind: RootKind::Aerial {
                    root: k,
                    prop: Some(j as usize),
                },
                line,
            });
        }
    }
    lines.push(Root {
        kind: RootKind::Aerial {
            root: k,
            prop: None,
        },
        line: main,
    });
    Some(lines)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::needles::solid;
    use crate::*;
    use Cell::*;
    use Material::{Amber, Dirt, Glowcap, Grass, HangingRoots, Moss, Stone};

    fn shapes() -> Vec<Shape> {
        SITES
            .iter()
            .map(|&site| Shape::new(site, &|_, _| TEST_GROUND))
            .collect()
    }

    /// Every planted run of the roots of `shape`: its column and span.
    fn runs(shape: &Shape) -> Vec<((i32, i32), Span)> {
        shape
            .roots
            .planted
            .as_ref()
            .map(|p| {
                p.columns()
                    .iter()
                    .flat_map(|(at, spans)| spans.iter().map(move |s| (*at, *s)))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_roots_spans_are_merged_and_the_same_each_time() {
        for site in &SITES[..3] {
            let (a, b) = (
                Shape::new(*site, &|_, _| TEST_GROUND),
                Shape::new(*site, &|_, _| TEST_GROUND),
            );
            assert_eq!(roots(&a), roots(&b), "{site:?}");
            assert_eq!(root_bridges(&a), root_bridges(&b), "{site:?}");
            let columns = a.roots.planted.as_ref().expect("roots").columns();
            assert_eq!(
                columns.iter().map(|c| c.0).collect::<Vec<_>>(),
                b.roots
                    .planted
                    .as_ref()
                    .expect("roots")
                    .columns()
                    .iter()
                    .map(|c| c.0)
                    .collect::<Vec<_>>()
            );
            let mut cells = 0;
            for (k, (at, spans)) in columns.iter().enumerate() {
                if k > 0 {
                    assert!(columns[k - 1].0 < *at, "{site:?}: columns out of order");
                }
                let other = b.roots.planted.as_ref().expect("roots").hits(at.0, at.1);
                assert_eq!(
                    format!("{spans:?}"),
                    format!("{:?}", other.expect("the same column")),
                    "{site:?}: {at:?}"
                );
                for w in spans.windows(2) {
                    assert!(w[0].hi < w[1].lo, "{site:?}: {at:?}: {spans:?}");
                    assert!(
                        w[0].what != w[1].what || w[0].hi + 1 < w[1].lo,
                        "{site:?}: {at:?}: unmerged {spans:?}"
                    );
                }
                cells += spans.iter().map(|s| s.hi - s.lo + 1).sum::<i32>();
            }
            println!(
                "{site:?}: {} roots, {} bridges, {} columns, {cells} cells planted",
                roots(&a).len(),
                root_bridges(&a).len(),
                columns.len()
            );
            assert!(Shape::for_life(*site, &|_, _| TEST_GROUND)
                .roots
                .planted
                .is_none());
        }
    }

    #[test]
    fn no_root_stands_in_the_void_or_the_veil() {
        for shape in shapes() {
            for ((x, z), s) in runs(&shape) {
                let (r, _) = centre_polar(&shape.site, x, z);
                assert!(
                    r >= VOID_RADIUS as f32,
                    "{:?}: ({x}, {z}) at {r}",
                    shape.site
                );
                assert!(s.hi < VEIL_BOTTOM, "{:?}: ({x}, {z}): {s:?}", shape.site);
            }
        }
    }

    #[test]
    fn roots_keep_clear_of_the_basins_cradles_mouths_and_curtains() {
        for shape in &shapes()[..3] {
            let site = shape.site;
            let mouths = galleries(shape);
            let near_basin = |x: i32, y: i32, z: i32| {
                [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|&(dx, dz)| {
                        let c = column(shape, x + dx, z + dz, TEST_GROUND);
                        [y - 1, y, y + 1]
                            .iter()
                            .any(|&y| crate::basins::basin_cell(&c, y).is_some())
                    })
            };
            let mut looked = 0;
            for ((x, z), s) in runs(shape) {
                for y in s.lo..=s.hi {
                    for g in &mouths {
                        let [mx, my, mz] = g.mouth;
                        let d = ((x - mx) as f32).hypot((z - mz) as f32);
                        assert!(
                            d >= 12.0 || (y - my).abs() > 12,
                            "{site:?}: ({x}, {y}, {z}) by a gallery's mouth {g:?}"
                        );
                    }
                    for c in cradles(shape) {
                        let d = ((x - c.x) as f32).hypot((z - c.z) as f32);
                        assert!(
                            d > c.along + c.out + 2.0 || y < c.lowest() - 2 || y > c.y + 4,
                            "{site:?}: ({x}, {y}, {z}) in a cradle {c:?}"
                        );
                    }
                    for p in &shape.rivers.plans {
                        if y < p.stop {
                            continue;
                        }
                        let (a, c) = (p.river.angle, p.river.curtain);
                        let (dx, dz) = ((x - site.x) as f32, (z - site.z) as f32);
                        let d = (dx - c * a.cos()).hypot(dz - c * a.sin());
                        assert!(
                            d >= p.half + SPILL,
                            "{site:?}: ({x}, {y}, {z}) in a curtain"
                        );
                    }
                }
                // a cell in 4 of each run, against the basins' cells
                for y in (s.lo..=s.hi).step_by(4) {
                    looked += 1;
                    assert!(!near_basin(x, y, z), "{site:?}: ({x}, {y}, {z}) by a basin");
                }
            }
            assert!(looked > 1000, "{site:?}: {looked}");
        }
    }

    #[test]
    fn wrapping_roots_grip_their_needles_and_go_round_the_terraces() {
        // the most balls in a row (a ball about every block) out of touch with the needle
        const LOOSE: usize = 10;
        let mut counts = Vec::new();
        for shape in shapes() {
            let site = shape.site;
            let needles = &shape.needles;
            let wrapping: Vec<&Root> = roots(&shape)
                .iter()
                .filter(|r| matches!(r.kind, RootKind::Wrapping { .. }))
                .collect();
            let around = wrapping
                .iter()
                .filter(|r| matches!(r.kind, RootKind::Wrapping { around: true, .. }))
                .count();
            let on: HashSet<usize> = wrapping
                .iter()
                .map(|r| match r.kind {
                    RootKind::Wrapping { needle, .. } => needle,
                    _ => unreachable!(),
                })
                .collect();
            counts.push((wrapping.len(), around, on.len()));
            assert!(on.len() >= 5, "{site:?}: roots on {} needles", on.len());
            for root in &wrapping {
                let RootKind::Wrapping { needle, .. } = root.kind else {
                    unreachable!()
                };
                let p = &needles.plans[needle];
                assert!(p.top() > VEIL_TOP && !p.island);
                let first = root.line[0];
                let last = root.line[root.line.len() - 1];
                assert!(first[1] >= (VEIL_BOTTOM - 2) as f32, "{site:?}: {first:?}");
                assert!(last[1] <= (WATER_TOP + 24) as f32, "{site:?}: {last:?}");
                let mut loose = 0;
                for &[x, y, z, r] in &root.line {
                    let what = format!("{site:?}: needle {needle}, ({x}, {y}, {z}) r {r}");
                    assert!((2.5 * 0.84..=3.5 * 1.16).contains(&r), "{what}");
                    // its needle's rock within its radius toward the axis, or a terrace under it
                    let yi = y.round() as i32;
                    let (ax, az) = p.axis(yi);
                    let (dx, dz) = (ax - x, az - z);
                    let len = dx.hypot(dz);
                    let toward = (1..=((r + 1.0) * 2.0) as i32).any(|k| {
                        let t = k as f32 * 0.5;
                        let (cx, cz) = (x + dx / len * t, z + dz / len * t);
                        solid(needles, &shape, p, cx.floor() as i32, yi, cz.floor() as i32)
                    });
                    let under = (1..=(r + 2.0) as i32).any(|k| {
                        solid(
                            needles,
                            &shape,
                            p,
                            x.floor() as i32,
                            yi - k,
                            z.floor() as i32,
                        )
                    });
                    // (across a notch of its skin, a few blocks)
                    loose = if toward || under { 0 } else { loose + 1 };
                    assert!(loose <= LOOSE, "{what}: loose");
                    // over or under a terrace, or into its soil: none of its cells taken
                    for t in &p.terraces {
                        let (cx, cz) = (x.floor() as i32, z.floor() as i32);
                        if let Some((lo, hi)) = t.rows(&shape, cx, cz) {
                            let c = column(&shape, cx, cz, TEST_GROUND);
                            for y in lo..=hi {
                                assert_ne!(c.cell(y), Put(Material::Root), "{what}: in a terrace");
                            }
                        }
                    }
                }
            }
        }
        println!("wrapping roots, those all around and their needles per site: {counts:?}");
    }

    #[test]
    fn root_bridges_join_needles_under_the_veil() {
        let mut counts = Vec::new();
        for shape in shapes() {
            let site = shape.site;
            let bridges = root_bridges(&shape);
            counts.push((
                bridges.len(),
                bridges.iter().filter(|b| b.cradle.is_some()).count(),
            ));
            // (the needles of one site, crowded at the void's edge, have room for 2 only)
            assert!(
                (2..=5).contains(&bridges.len()),
                "{site:?}: {}",
                bridges.len()
            );
            let mut per_needle = vec![0; shape.needles.plans.len()];
            for b in bridges {
                let what = format!("{site:?}: {b:?}");
                let [a, c] = b
                    .needles
                    .map(|k| shape.needles.plans[k].axis(END_HEIGHTS.1));
                assert!(
                    (40.0..=220.0).contains(&(a.0 - c.0).hypot(a.1 - c.1)),
                    "{what}"
                );
                assert!((SPAN_LEAST..=220.0).contains(&b.span), "{what}");
                assert!((2.0..=60.0 * 1.1).contains(&b.sag), "{what}");
                for (e, &k) in b.ends.iter().zip(&b.needles) {
                    per_needle[k] += 1;
                    let p = &shape.needles.plans[k];
                    assert!(p.top() > VEIL_TOP && !p.island, "{what}");
                    assert!((-115.0..=-95.0).contains(&e[1]), "{what}");
                }
                assert_eq!(b.cradle.is_some(), b.sag > 30.0, "{what}");
                if let Some(c) = b.cradle {
                    // grass on its soil, in the middle
                    let col = column(&shape, c.x.floor() as i32, c.z.floor() as i32, TEST_GROUND);
                    assert_eq!(col.cell(c.y), Put(Grass), "{what}");
                    assert!(matches!(col.cell(c.y - 1), Put(Dirt)), "{what}");
                }
            }
            assert!(
                per_needle.iter().all(|&n| n <= 2),
                "{site:?}: {per_needle:?}"
            );
        }
        println!("bridges and those with a cradle per site: {counts:?}");
        assert!(
            counts.iter().filter(|c| c.0 >= 3).count() >= 5,
            "{counts:?}"
        );
        assert!(counts.iter().any(|c| c.1 > 0), "{counts:?}");
    }

    #[test]
    fn a_root_bridge_s_crest_can_be_walked() {
        // along each bridge's main strand, from where it leaves a needle's skin to where it
        // meets the other's: the highest cell of the bridge in each column steps by a block at
        // most
        let solid = |c: Cell| {
            matches!(
                c,
                Put(Material::Root | Material::JungleLog | Moss | Amber | Grass | Dirt)
            )
        };
        for shape in shapes() {
            let site = shape.site;
            for (b, bridge) in root_bridges(&shape).iter().enumerate() {
                let main = roots(&shape)
                    .iter()
                    .find(|r| {
                        r.kind
                            == RootKind::Bridge {
                                bridge: b,
                                strand: None,
                            }
                    })
                    .expect("its main strand");
                let mut crest: Vec<((i32, i32), i32)> = Vec::new();
                for w in main.line.windows(2) {
                    for k in 0..4 {
                        let t = k as f32 / 4.0;
                        let (x, y, z) = (
                            w[0][0] + (w[1][0] - w[0][0]) * t,
                            w[0][1] + (w[1][1] - w[0][1]) * t,
                            w[0][2] + (w[1][2] - w[0][2]) * t,
                        );
                        let at = (x.floor() as i32, z.floor() as i32);
                        if crest.last().is_some_and(|c| c.0 == at) {
                            continue;
                        }
                        // out of the needles' skins and their flare
                        let near_end = bridge
                            .ends
                            .iter()
                            .any(|e| (e[0] - x).hypot(e[2] - z) < MAIN.0 + FLARE.0 + 2.0);
                        let c = column(&shape, at.0, at.1, TEST_GROUND);
                        if near_end || bare_cell(&c, y.round() as i32) != Air {
                            continue;
                        }
                        // (its own top: up from its middle, other roots over it left out)
                        let mid = y.round() as i32;
                        let top = solid(c.cell(mid))
                            .then(|| (mid..mid + 16).find(|&y| !solid(c.cell(y + 1))))
                            .flatten();
                        if let Some(top) = top {
                            crest.push((at, top));
                        }
                    }
                }
                let open = bridge.span - 2.0 * (MAIN.0 + FLARE.0 + 2.0);
                assert!(
                    crest.len() as f32 >= (open * 0.6).floor(),
                    "{site:?}: bridge {b}"
                );
                for w in crest.windows(2) {
                    let ((a, ya), (c, yc)) = (w[0], w[1]);
                    let next = (a.0 - c.0).abs() <= 1 && (a.1 - c.1).abs() <= 1;
                    assert!(
                        !next || (ya - yc).abs() <= 1,
                        "{site:?}: bridge {b}: a step from {a:?} at {ya} to {c:?} at {yc}"
                    );
                }
            }
        }
    }

    #[test]
    fn two_aerial_roots_hang_clear_of_all() {
        for shape in shapes() {
            let site = shape.site;
            let mains: Vec<&Root> = roots(&shape)
                .iter()
                .filter(|r| matches!(r.kind, RootKind::Aerial { prop: None, .. }))
                .collect();
            assert_eq!(mains.len(), 2, "{site:?}");
            let props = roots(&shape)
                .iter()
                .filter(|r| matches!(r.kind, RootKind::Aerial { prop: Some(_), .. }))
                .count();
            assert!(props >= 4, "{site:?}: {props} props");
            for root in mains {
                let [x, y, z, r] = root.line[0];
                let from = (x - site.x as f32).hypot(z - site.z as f32);
                assert!((100.0..=170.0).contains(&from), "{site:?}: {from}");
                assert!(y >= (VEIL_BOTTOM - 1) as f32, "{site:?}");
                assert!((2.0..=3.0 * 1.8 * 1.25).contains(&r), "{site:?}: {r}");
                let last = root.line[root.line.len() - 1];
                assert!(last[1] <= (WATER_TOP + 20) as f32, "{site:?}: {last:?}");
                for p in &shape.needles.plans {
                    for y in (FLOOR_Y + 1..=p.top().min(VEIL_BOTTOM)).step_by(8) {
                        let (ax, az) = p.axis(y);
                        let d = (x - ax).hypot(z - az) - p.outer(y);
                        assert!(d >= 20.0, "{site:?}: {d} from a needle at {y}");
                    }
                }
                assert!(!crate::basins::near(
                    &shape,
                    (x, z),
                    (FLOOR_Y, VEIL_BOTTOM),
                    20.0
                ));
            }
        }
    }

    #[test]
    fn roots_grow_moss_amber_and_glowcaps() {
        let shape = tested();
        let (mut root, mut moss, mut amber, mut glowcaps, mut hanging) = (0, 0, 0, 0, 0);
        let columns: Vec<(i32, i32)> = runs(shape).iter().map(|r| r.0).collect();
        for (x, z) in columns.iter().copied().collect::<HashSet<_>>() {
            let c = column(shape, x, z, TEST_GROUND);
            for y in -256..VEIL_BOTTOM {
                match c.cell(y) {
                    Put(Material::Root) if span_at(c.roots, y).is_some() => root += 1,
                    // (the moss of the roots, not that of the rock they lie on)
                    Put(Moss) if span_at(c.roots, y).is_some() && bare_cell(&c, y) == Air => {
                        moss += 1;
                        assert!(
                            !matches!(c.cell(y + 1), Put(Material::Root | Amber | Stone(_))),
                            "moss under {:?} at ({x}, {y}, {z}): {:?}",
                            c.cell(y + 1),
                            span_at(c.roots, y + 1)
                        );
                    }
                    Put(Amber) => amber += 1,
                    Put(Glowcap) if span_at(c.roots, y - 1).is_some() => glowcaps += 1,
                    Put(HangingRoots) => hanging += 1,
                    _ => {}
                }
            }
        }
        println!("{root} root, {moss} moss, {amber} amber, {glowcaps} glowcaps, {hanging} hanging");
        assert!(
            root > 20_000 && moss > 2_000 && amber > 200,
            "{root}, {moss}, {amber}"
        );
        assert!(glowcaps > 5 && hanging > 20, "{glowcaps}, {hanging}");
    }
}
