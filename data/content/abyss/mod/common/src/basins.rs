//! The Basins (`docs/design/abyss-depths.md`, 4): under each river's curtain, a stair of
//! travertine basins from y -98 down to the Lagoon, the curtain ending in the first one's water.
//!
//! Tier `i` (0 to 7) has its water's top at `y_i`: `y_0 = -98` (lower, 2 at a time, where a
//! cradle's box holds that row), `y_7` 4 over the highest of the Lagoon's ground under its plan,
//! the steps between them `(y_0 - y_7) / 7` jittered ±15 % (and scaled back to that sum). Its
//! centre is at the curtain's angle shifted sideways by `0.55 a_{i-1}` of arc, to one side then
//! the other (the first side drawn), and its plan a half-ellipse out of the wall, `a = 15 *
//! 1.2^i` along it (60 at most) and `b = 11 * 1.2^i` out (46 at most). The curtain hangs some 16
//! in front of the wall at y -98: the first tier stands out from `Rw(θ_0, y_0) - 1` as far as
//! puts the curtain 0.45 of the way out across its water, and the next ones as far out (or
//! farther, where the wall bells back, so that each stands under the notch over it). A column's
//! `u` is its arc along the wall from the centre's angle, at the centre's radius; its `v` how far
//! it is in from the basin's wall line, `R_c(θ)`: the farthest out the wall is at that angle over
//! the basin's rows (within 2 blocks of arc either side, and coming out no faster than half a
//! block a block of arc, so that no step crosses the ring), set forward by as much as puts the
//! centre on its radius. Out to the line and 1 behind it (`back`), every row of the shell meets
//! the rock: the basin is carried by the wall, with no air between them. With `e = (u / a)² +
//! (max(v, 0) / b)²`:
//!
//! - the shell, of `abyss_travertine`, where `e <= 1`, from the bowl's bottom
//!   `y_i - depth (1 - e)^0.35 - 2` (drips in a few clusters of a value noise, none
//!   elsewhere: of `1 + 9 h²` under one column of a cluster in 2 where `e < 0.95`, `h` a hash
//!   of the column, shorter toward the cluster's edge, stopping over what is under them) up to
//!   the lip's row `y_i + 1`, moss on the lip in patches, and lianas under the mossy rim out
//!   of the clusters (one column in 3 where `e > 0.7`, 3 to 12 long);
//! - the water where `e_in <= 1` (radii `a - 2.5`, `b - 2.5`), from 3 rows over the bowl's
//!   bottom up to `y_i`: a pool `depth` deep in the middle, shallower toward its rim, 3 deep at
//!   the least (the bowl is held 5 under the top near the water), so that it breaks a fall from
//!   the tier above. `depth` is `0.55 b`, 7 at least (the plunge pool's 4 and more), and 6 less
//!   than the step down to the next tier at most, so that a bowl never reaches the pool under it;
//! - the lip is the shell's row `y_i + 1`, over the ring of `e_in > 1`: no air or anything else
//!   ever stands beside a pool's water or under it, which touches the air only through its top
//!   (where basins meet, a cell any of them holds dry is travertine, so that each keeps its
//!   ring);
//! - the notch, toward the next tier: a point `P` of the rim at `u = ±f a` (`f` the first of a
//!   few that lands its sheet in the next pool: the spec's 0.3 lands it on the next tier's rim,
//!   the tiers being on the wall), the cells of the lip within `2.5 + 0.5 i` of `P` along the
//!   rim are cut down to the water's top, which spills through them;
//! - the sheet: real falling water (`Material::Falls`), a block thick, in the columns out of the
//!   shell beside the notch's, from the water's top down to over the next pool's water, which it
//!   plunges into. The last tier's falls on the Lagoon: into its water, or onto its ground, where
//!   a rim of travertine holds the foot of the fall so that the water rests there. As the game's
//!   flow leaves it (`falls`). Its plan is kept as it was, `3` thick, widening 1.2 % a row, with
//!   a foam 1.5 wider: the room each basin keeps clear around it.
//!
//! From tier 2, a side basin on either side (3 in 4): 3 rows higher, 0.5 to 0.75 of the tier's
//! size, 1.3 to 1.7 `a` sideways (farther or smaller where that does not fit), with its own
//! notch and sheet down into a pool under it (its tier's, most often), or onto the Lagoon. It
//! may stand in its tier's pool (the travertine steps up out of it, 2 under its water); it keeps
//! clear of every other basin and sheet.
//!
//! Every basin keeps clear of the needles and the islands (their rock, terraces, lianas and the
//! pools' cascades), of the islands' trees, of the cradles at the galleries' mouths and of the
//! other stairs: a tier that would meet one is shifted along the wall or shrunk (the first of a
//! fixed list of both that fits, at its place, then as far from the tier over it as it would
//! be); a tier that never fits is left out, the tier over it falling to the next one. Moss
//! covers the lips in patches, tall grass on one cell of it in 5, and a flowering tree grows on
//! one tier in 3, on the lip away from the sheets, planted in `Shape::new` (`plant`). The rest is
//! worked out per column: a column finds the basins whose box holds it (`hits`).

use std::f32::consts::{PI, TAU};

use crate::gardens::clear_of_cradles;
use crate::lagoon::{self, FloorTree, TreeKind};
use crate::leaning::Planter;
use crate::noise::plane;
use crate::rivers::{RiverPlan, SPILL};
use crate::site::{draw, mix};
use crate::wall::{apart, WallAngle};
use crate::{
    centre_polar, floor_ground, wall_radius, Cell, Column, Material, Shape, Site, WATER_TOP,
};

/// A basin: the river whose stair it is in, its tier, the side it stands on of its tier (`-1` or
/// `1`) for a side basin (`0` for a tier), the world angle and radius of its centre on the wall,
/// the top of its water, its half-width along the wall (`a`) and how far out it reaches (`b`),
/// its depth in the middle, and whether a tree grows on its lip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basin {
    pub river: usize,
    pub tier: usize,
    pub side: i32,
    pub angle: f32,
    pub radius: f32,
    pub top: i32,
    pub along: f32,
    pub out: f32,
    pub depth: f32,
    pub tree: bool,
}

/// The tiers of a stair; the first's top; its size and how it grows, at most; how far each tier
/// is shifted from the curtain along the wall, as a share of the tier over it's `a`.
const TIERS: usize = 8;
const FIRST_TOP: i32 = -98;
const SIZE: (f32, f32) = (15.0, 11.0);
const GROWTH: f32 = 1.2;
const MOST: (f32, f32) = (60.0, 46.0);
const SHIFT: f32 = 0.55;
/// Where in its water's reach out of the wall the first tier catches the curtain.
const STANDOFF_SHARE: f32 = 0.45;
/// The last tier's water over the highest ground under it; the steps' jitter.
const OVER_GROUND: i32 = 4;
const JITTER: f32 = 0.15;
/// The ring around the water; the depth as a share of `b`, at least, and at most for the last
/// tier (the others: `UNDER_NEXT` short of the step down); the bowl's exponent and how far the
/// shell goes under it; the rows of travertine under the water, and of water at the least.
pub(crate) const RING: f32 = 2.5;
const DEPTH_SHARE: f32 = 0.55;
const DEPTH_LEAST: f32 = 7.0;
const LAST_DEPTH: f32 = 12.0;
const UNDER_NEXT: i32 = 6;
const BOWL: f32 = 0.35;
const UNDER_BOWL: f32 = 2.0;
const FLOOR_ROWS: i32 = 3;
const SHALLOWEST: i32 = 3;
/// How near the water (in from the ring's outer edge) the bowl is held under the shallowest.
const NEAR_WATER: f32 = 1.0;
/// The drips: in a few clusters, where the noise of `DRIP_CLUSTER` (its salt and spacing) is over
/// its threshold, and none elsewhere; under one column of a cluster in `DRIP_ONE_IN`, 1 to
/// `DRIP` long, the power of the hash (most short, a few long), the longest at the cluster's
/// heart (`DRIP_HEART` over the threshold); inside which `e`.
const DRIP_CLUSTER: (u64, f32, f32) = (73, 9.0, 0.3);
const DRIP_HEART: f32 = 0.35;
const DRIP_ONE_IN: u64 = 2;
const DRIP: f32 = 10.0;
const DRIP_POWER: i32 = 2;
const DRIP_INSIDE: f32 = 0.95;
/// The lianas under the lips: under one mossy column in `LIANA_ONE_IN` out of `LIANA_FROM` of the
/// shell (`e`), out of the drips' clusters, `LIANA.0` to `LIANA.1` long (a power of the hash), a
/// block over what is under them.
const LIANA_ONE_IN: u64 = 3;
const LIANA_FROM: f32 = 0.7;
const LIANA: (f32, f32) = (3.0, 12.0);
/// The blocks of arc either side the wall line is the farthest of, and how much it may come out
/// a block of arc.
const LINE_WINDOW: i32 = 2;
const LINE_SLOPE: f32 = 0.5;
/// The notch: the shares of `a` it may stand at, in the order tried; how far into the ring from
/// `P` its cells are. It is as wide as its sheet (`Sheet::half`).
const NOTCH_AT: [f32; 8] = [0.85, 0.75, 0.92, 0.65, 0.97, 0.55, 0.45, 0.3];
const NOTCH_IN: f32 = RING + 1.5;
/// The sheet: how thick its plan, how wide at the notch (and how much more a tier), how much
/// wider its plan a row and how much farther its foam's (the room kept clear about it), and the
/// most it may sink into the target's `e_in` where it lands.
const SHEET_THICK: f32 = 3.0;
const SHEET_HALF: (f32, f32) = (2.5, 0.5);
const SHEET_WIDEN: f32 = 0.012;
const FOAM: f32 = 1.5;
const LANDS_IN: f32 = 0.98;
/// The side basins: from which tier, one in so many missing, how much higher, their size as a
/// share of their tier's, how far sideways (in its `a`).
const SIDE_FROM: usize = 2;
const SIDE_MISSING_ONE_IN: u64 = 4;
const SIDE_RAISE: i32 = 3;
const SIDE_SCALE: (f32, f32) = (0.5, 0.75);
const SIDE_OFF: (f32, f32) = (1.3, 1.7);
/// What a side basin that does not fit where drawn tries, in order: its radii shrunk by so
/// much, and so much more of `a` sideways.
/// How far apart along the wall, past their `a`, a side basin and a basin under it may be for
/// its sheet to fall into it.
const NEAR_ENOUGH: f32 = 12.0;
const SIDE_MOVES: [(f32, f32); 5] = [(1.0, 0.0), (1.0, 0.3), (0.8, 0.3), (1.0, 0.6), (0.8, 0.6)];
/// The shrinks and the shifts (shares of `a`, toward the drawn side first) tried for a tier, in
/// order.
const CANDIDATES: [(f32, f32); 20] = [
    (1.0, 0.0),
    (1.0, 0.15),
    (1.0, -0.15),
    (0.85, 0.0),
    (0.85, 0.2),
    (0.85, -0.2),
    (0.7, 0.0),
    (0.7, 0.3),
    (0.7, -0.3),
    (0.6, 0.0),
    (0.6, 0.4),
    (0.6, -0.4),
    (0.6, 0.6),
    (0.6, -0.6),
    (0.5, 0.0),
    (0.5, 0.5),
    (0.5, -0.5),
    (0.5, 0.8),
    (0.5, -0.8),
    (0.4, 1.0),
];
/// How far the first tier goes down, a step at a time, where a cradle holds its row.
const FIRST_DROP: i32 = 2;
const FIRST_DROPS: i32 = 16;
/// What a basin keeps clear of: a needle's (or an island's) outer reach and its pool's cascade,
/// an island's trees over its top (how high, and how far out of its top's most), another
/// basin.
const OFF_NEEDLE: f32 = 5.0;
const ISLAND_TREES: i32 = 25;
const ISLAND_CROWNS: f32 = 8.0;
const OFF_BASIN: f32 = 2.0;
/// How far from the points it is given (2 apart at most) a basin's box keeps clear of a cradle.
const STEP_MARGIN: f32 = 1.5;
/// The lip's moss, in patches where the noise of `LIP_MOSS` (its salt and spacing) is over its
/// threshold; tall grass on one cell of it in `GRASS_ONE_IN`; a tree on one tier in so many, its
/// trunk and crown, the shares of `a` it may stand at on the lip.
const LIP_MOSS: (u64, f32, f32) = (72, 6.0, -0.35);
const GRASS_ONE_IN: u64 = 5;
const TREE_ONE_IN: u64 = 3;
const TREE_TRUNK: (u64, u64) = (8, 12);
const TREE_CROWN: (f32, f32) = (4.0, 6.0);
const TREE_AT: [f32; 3] = [0.35, 0.55, 0.2];
/// The first number drawn for the basins, far from all the others; the key of the hashes of
/// their cells.
const DRAWS: u64 = 3 << 32;
const KEY: u64 = 0x5641_5351_5545_5321;
const DRIP_SALT: u64 = 1;
const GRASS_SALT: u64 = 2;

/// The basins of a shape, the stairs they stand in, and the rows all of them cover.
#[derive(Default)]
pub(crate) struct Basins {
    list: Vec<Basin>,
    /// The flowering trees on their lips, planted with the floor's (`plant`).
    pub(crate) trees: Vec<FloorTree>,
    pub(crate) plans: Vec<BasinPlan>,
    stairs: Vec<Stair>,
    lowest: i32,
    highest: i32,
}

/// A stair: its basins, and the box of their cells (an angle and how far either side of it, a
/// radius from and to).
struct Stair {
    basins: Vec<usize>,
    angle: f32,
    half: f32,
    r: (f32, f32),
}

/// A basin and what its cells need: its wall line (`R_c`) at angles from `line_from` (from the
/// basin's angle) every `line_step`, how far behind it the shell reaches, its sheet, the rows its
/// shell (its drips left out) and its sheet cover, and the box of its cells in `u` and `v`, in
/// radius and as a disc in the world (its centre and radius).
pub(crate) struct BasinPlan {
    pub(crate) basin: Basin,
    line: Vec<f32>,
    line_from: f32,
    line_step: f32,
    back: f32,
    sheet: Option<Sheet>,
    shell_rows: (i32, i32),
    u_box: (f32, f32),
    v_box: (f32, f32),
    r_box: (f32, f32),
    disc: (f32, f32, f32),
}

/// The wall along a basin's line (`BasinPlan::walled`): what it is drawn for (the basin's
/// angle, the arc between two samples, how many samples either side, the highest row), the
/// lowest row it is drawn from, and at each sample the wall's terms and its most `Rw` over the
/// rows.
struct Line {
    key: (f32, f32, i32, i32),
    from: i32,
    angles: Vec<WallAngle>,
    most: Vec<f32>,
}

/// A sheet: the notch's point on the rim, the rim's outward normal and its tangent there (in
/// `u`, `v`), its half-width at the notch, and where it lands.
#[derive(Clone, Copy, Debug)]
struct Sheet {
    p: (f32, f32),
    n: (f32, f32),
    t: (f32, f32),
    half: f32,
    lands: Land,
    /// The lowest row it may reach (the target's water top and a row, or the Lagoon's lowest).
    stop: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Land {
    Basin(usize),
    Lagoon,
}

/// `a` in `(-PI, PI]`.
fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// A number in `[0, 1)` drawn from the site and `n`.
fn unit(site: &Site, n: u64) -> f32 {
    (draw(site, n) >> 40) as f32 / (1u64 << 24) as f32
}

/// A number drawn from the site, a salt and the column `(x, z)`.
fn hash(site: &Site, salt: u64, x: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(KEY ^ salt) ^ mix(column))
}

impl Sheet {
    /// Where `(u, v)` is from the notch's point: along the rim, and out of it.
    fn at(&self, (u, v): (f32, f32)) -> (f32, f32) {
        let (du, dv) = (u - self.p.0, v - self.p.1);
        (du * self.t.0 + dv * self.t.1, du * self.n.0 + dv * self.n.1)
    }

    /// `(u, v)` at `along` the rim and `out` of it from the notch's point.
    fn point(&self, along: f32, out: f32) -> (f32, f32) {
        (
            self.p.0 + along * self.t.0 + out * self.n.0,
            self.p.1 + along * self.t.1 + out * self.n.1,
        )
    }

    /// Its half-width at `y`, falling from the row `from`.
    fn half_at(&self, from: i32, y: i32) -> f32 {
        self.half * (1.0 + SHEET_WIDEN * (from - y).max(0) as f32)
    }
}

impl BasinPlan {
    /// A basin, its wall line drawn over its rows along its arc and 16 blocks of it either side.
    fn new(shape: &Shape, basin: Basin) -> Self {
        Self::walled(shape, basin, None).0
    }

    /// `new`, and the wall along its line, from the wall `known` along the same line over rows
    /// from as high (that of a shallower basin at its place) where there is one.
    fn walled(shape: &Shape, basin: Basin, known: Option<Line>) -> (Self, Line) {
        let Basin {
            angle,
            radius,
            top,
            along,
            depth,
            ..
        } = basin;
        let rows = ((top as f32 - depth - UNDER_BOWL).floor() as i32, top + 1);
        // the wall's farthest over the rows, at a block of arc apart, then over the window
        let reach = along + 16.0;
        let step = 1.0 / radius;
        let n = reach.ceil() as i32 + LINE_WINDOW;
        let key = (angle, step, n, rows.1);
        let wall = match known {
            Some(mut line) if line.key == key && line.from >= rows.0 => {
                // the rows under the known ones only: the most of all is the most of both
                if rows.0 < line.from {
                    for (at, most) in line.angles.iter().zip(&mut line.most) {
                        *most = most.max(at.most(shape, (rows.0, line.from - 1)));
                    }
                    line.from = rows.0;
                }
                line
            }
            _ => {
                let angles: Vec<WallAngle> = (-n..=n)
                    .map(|k| WallAngle::new(shape, angle + k as f32 * step))
                    .collect();
                let most = angles.iter().map(|at| at.most(shape, rows)).collect();
                Line {
                    key,
                    from: rows.0,
                    angles,
                    most,
                }
            }
        };
        let raw = &wall.most;
        let w = LINE_WINDOW as usize;
        let mut farthest: Vec<f32> = (w..raw.len() - w)
            .map(|i| {
                raw[i - w..=i + w]
                    .iter()
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max)
            })
            .collect();
        // and no steeper than `LINE_SLOPE` a block, so that the ring is never crossed in a step
        for i in 1..farthest.len() {
            farthest[i] = farthest[i].max(farthest[i - 1] - LINE_SLOPE);
        }
        for i in (0..farthest.len() - 1).rev() {
            farthest[i] = farthest[i].max(farthest[i + 1] - LINE_SLOPE);
        }
        let middle = farthest[farthest.len() / 2];
        let backset = middle - radius;
        let line: Vec<f32> = farthest.iter().map(|r| r - backset).collect();
        let mut plan = Self {
            basin,
            line,
            line_from: -((n - LINE_WINDOW) as f32) * step,
            line_step: step,
            back: backset + 1.0,
            sheet: None,
            shell_rows: rows,
            u_box: (0.0, 0.0),
            v_box: (0.0, 0.0),
            r_box: (0.0, 0.0),
            disc: (0.0, 0.0, 0.0),
        };
        plan.boxes(&shape.site);
        (plan, wall)
    }

    /// Works out the boxes of its cells, its sheet's included.
    fn boxes(&mut self, site: &Site) {
        let (a, b) = (self.basin.along, self.basin.out);
        let (mut u0, mut u1, mut v0, mut v1) = (-a, a, -self.back, b);
        if let Some(s) = &self.sheet {
            let half = s.half_at(self.basin.top + 1, s.stop) + FOAM + 1.0;
            for (along, out) in [
                (-half, -NOTCH_IN - 1.0),
                (half, -NOTCH_IN - 1.0),
                (-half, SHEET_THICK + FOAM + 1.0),
                (half, SHEET_THICK + FOAM + 1.0),
            ] {
                let (u, v) = s.point(along, out);
                (u0, u1, v0, v1) = (u0.min(u), u1.max(u), v0.min(v), v1.max(v));
            }
        }
        self.u_box = (u0 - 1.0, u1 + 1.0);
        self.v_box = (v0 - 1.0, v1 + 1.0);
        let (lo, hi) = self
            .line
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |m, &r| {
                (m.0.min(r), m.1.max(r))
            });
        self.r_box = (lo - self.v_box.1 - 1.0, hi - self.v_box.0 + 1.0);
        // the box's edges every 4 blocks, in the world, and a disc around them
        let ((u0, u1), (v0, v1)) = (self.u_box, self.v_box);
        let (nu, nv) = (((u1 - u0) / 4.0).ceil(), ((v1 - v0) / 4.0).ceil());
        let mut edge = Vec::new();
        for k in 0..=nu as i32 {
            let u = u0 + (u1 - u0) * k as f32 / nu;
            edge.extend([self.world(site, (u, v0)), self.world(site, (u, v1))]);
        }
        for k in 0..=nv as i32 {
            let v = v0 + (v1 - v0) * k as f32 / nv;
            edge.extend([self.world(site, (u0, v)), self.world(site, (u1, v))]);
        }
        let (mut x0, mut x1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, z) in &edge {
            (x0, x1, z0, z1) = (x0.min(x), x1.max(x), z0.min(z), z1.max(z));
        }
        let (cx, cz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
        let far = edge
            .iter()
            .map(|&(x, z)| (x - cx).hypot(z - cz))
            .fold(0.0, f32::max);
        self.disc = (cx, cz, far + 2.0);
    }

    /// `R_c` at `d` from the basin's angle, between its samples.
    fn line_at(&self, d: f32) -> f32 {
        let k = ((d - self.line_from) / self.line_step).max(0.0);
        let last = self.line.len() - 1;
        let i = (k as usize).min(last);
        let j = (i + 1).min(last);
        let f = (k - i as f32).clamp(0.0, 1.0);
        self.line[i] + (self.line[j] - self.line[i]) * f
    }

    /// `(u, v)` of the point `r` from the centre at the world angle `angle`.
    fn local(&self, r: f32, angle: f32) -> (f32, f32) {
        let d = wrap(angle - self.basin.angle);
        (d * self.basin.radius, self.line_at(d) - r)
    }

    /// `(u, v)` of the world point `(x, z)`.
    fn local_of(&self, site: &Site, (x, z): (f32, f32)) -> (f32, f32) {
        let (dx, dz) = (x - site.x as f32, z - site.z as f32);
        self.local(dx.hypot(dz), dz.atan2(dx))
    }

    /// The world point of `(u, v)`.
    fn world(&self, site: &Site, (u, v): (f32, f32)) -> (f32, f32) {
        let d = u / self.basin.radius;
        let r = self.line_at(d) - v;
        let angle = self.basin.angle + d;
        (
            site.x as f32 + r * angle.cos(),
            site.z as f32 + r * angle.sin(),
        )
    }

    /// `e` at `(u, v)`, the radii less `shrink`.
    fn e(&self, (u, v): (f32, f32), shrink: f32) -> f32 {
        let (a, b) = (self.basin.along - shrink, self.basin.out - shrink);
        (u / a).powi(2) + (v.max(0.0) / b).powi(2)
    }

    /// Whether `(u, v)` is in the plan of its shell.
    fn in_shell(&self, (u, v): (f32, f32)) -> bool {
        v >= -self.back && self.e((u, v), 0.0) <= 1.0
    }

    /// Whether `(u, v)` is over its water.
    fn over_water(&self, (u, v): (f32, f32)) -> bool {
        v >= -self.back && self.e((u, v), RING) <= 1.0
    }

    /// The world points of its shell's plan (from `back` behind its line), `step` apart, and of
    /// its rim.
    fn points(&self, site: &Site, step: f32) -> Vec<(f32, f32)> {
        let (a, b) = (self.basin.along, self.basin.out);
        let mut points = Vec::new();
        let mut u = -a;
        while u <= a {
            let mut v = -self.back;
            while v <= b {
                if self.e((u, v), 0.0) <= 1.0 {
                    points.push(self.world(site, (u, v)));
                }
                v += step;
            }
            u += step;
        }
        let rim = ((a + b) * 2.0 / step).ceil() as usize;
        for k in 0..=rim {
            let phi = PI * k as f32 / rim as f32;
            points.push(self.world(site, (-a * phi.cos(), b * phi.sin())));
        }
        points
    }

    /// The world points of its sheet's plan, its notch and its foam, `step` apart.
    fn sheet_points(&self, site: &Site, step: f32) -> Vec<(f32, f32)> {
        let Some(s) = &self.sheet else {
            return Vec::new();
        };
        let half = s.half_at(self.basin.top + 1, s.stop) + FOAM;
        let mut points = Vec::new();
        let mut along = -half;
        while along <= half + 1e-3 {
            let mut out = -NOTCH_IN;
            while out <= SHEET_THICK + FOAM + 1e-3 {
                points.push(self.world(site, s.point(along, out)));
                out += step;
            }
            along += step;
        }
        points
    }

    /// The rows of its sheet, from where it lands to its notch.
    fn sheet_rows(&self) -> Option<(i32, i32)> {
        self.sheet.map(|s| (s.stop, self.basin.top + 1))
    }

    /// Whether `covers` may hold for a point of the box `(x0, x1, z0, z1)` in the rows `lo` to
    /// `hi`: false where its rows or its disc keep clear of them all.
    fn may_cover(&self, (x0, x1, z0, z1): Bounds, (lo, hi): (i32, i32), margin: f32) -> bool {
        if !self.in_rows((lo, hi)) {
            return false;
        }
        let (cx, cz, far) = self.disc;
        let dx = (x0 - cx).max(cx - x1).max(0.0);
        let dz = (z0 - cz).max(cz - z1).max(0.0);
        dx.powi(2) + dz.powi(2) <= (far + margin).powi(2)
    }

    /// Whether its shell or its sheet meets the rows `lo` to `hi`.
    fn in_rows(&self, (lo, hi): (i32, i32)) -> bool {
        let top = self.basin.top + 2;
        let shell = lo <= top && hi >= self.shell_rows.0;
        let sheet = self
            .sheet_rows()
            .is_some_and(|(s0, s1)| lo <= s1 && hi >= s0);
        shell || sheet
    }

    /// Whether its cells (its shell's from `shell_rows.0` to its lip's grass; its sheet's) come
    /// within `margin` of the world point `(x, z)` in the rows `lo` to `hi`.
    fn covers(&self, site: &Site, (x, z): (f32, f32), (lo, hi): (i32, i32), margin: f32) -> bool {
        let top = self.basin.top + 2;
        let shell = lo <= top && hi >= self.shell_rows.0;
        if !self.in_rows((lo, hi)) {
            return false;
        }
        let (cx, cz, far) = self.disc;
        if (x - cx).powi(2) + (z - cz).powi(2) > (far + margin).powi(2) {
            return false;
        }
        let (r0, r1) = self.r_box;
        let (dx, dz) = (x - site.x as f32, z - site.z as f32);
        let r = dx.hypot(dz);
        if r < r0 - margin || r > r1 + margin {
            return false;
        }
        let (u, v) = self.local(r, dz.atan2(dx));
        if shell {
            let (a, b) = (self.basin.along + margin, self.basin.out + margin);
            if v >= -self.back - margin && (u / a).powi(2) + (v.max(0.0) / b).powi(2) <= 1.0 {
                return true;
            }
        }
        match (self.sheet, self.sheet_rows()) {
            (Some(s), Some((s0, s1))) if lo <= s1 && hi >= s0 => {
                let (along, out) = s.at((u, v));
                along.abs() <= s.half_at(s1, s0) + FOAM + margin
                    && (-NOTCH_IN - margin..=SHEET_THICK + FOAM + margin).contains(&out)
            }
            _ => false,
        }
    }
}

/// A box of world points: its least and most x, its least and most z.
type Bounds = (f32, f32, f32, f32);

/// The box of `points`.
fn bounds(points: &[(f32, f32)]) -> Bounds {
    let (mut x0, mut x1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &(x, z) in points {
        (x0, x1, z0, z1) = (x0.min(x), x1.max(x), z0.min(z), z1.max(z));
    }
    (x0, x1, z0, z1)
}

/// Whether the world points `points`, in the rows `lo` to `hi`, keep clear of the needles and
/// the islands (their rock, terraces and lianas, their pools' cascades, the islands' trees), of
/// the cradles at the galleries' mouths, and of the basins `basins` but `skip`.
fn clear(
    shape: &Shape,
    basins: &[BasinPlan],
    skip: &[usize],
    points: &[(f32, f32)],
    (lo, hi): (i32, i32),
) -> bool {
    if points.is_empty() {
        return true;
    }
    let site = &shape.site;
    let bounds = bounds(points);
    let (x0, x1, z0, z1) = bounds;
    let (cx, cz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
    let spread = (x1 - x0).hypot(z1 - z0) / 2.0;
    let rows: Vec<i32> = (lo..=hi).step_by(2).chain([hi]).collect();
    for p in &shape.needles.plans {
        let trees = if p.island { ISLAND_TREES } else { 0 };
        let (from, to) = (lo.max(crate::FLOOR_Y + 1), hi.min(p.top() + trees));
        if from > to {
            continue;
        }
        let near = [from, to].iter().any(|&y| {
            let (ax, az) = p.axis(y.min(p.top()));
            (ax - cx).hypot(az - cz) < spread + p.reach + ISLAND_CROWNS + OFF_NEEDLE
        });
        if !near {
            continue;
        }
        for &y in rows.iter().filter(|&&y| (from..=to).contains(&y)) {
            let at = y.min(p.top());
            let (ax, az) = p.axis(at);
            let most = if y > p.top() {
                p.most(at) + ISLAND_CROWNS
            } else {
                p.outer(y) + 3.0
            } + OFF_NEEDLE;
            if points.iter().any(|&(x, z)| (x - ax).hypot(z - az) < most) {
                return false;
            }
        }
    }
    if !clear_of_cradles(shape, points, (lo, hi), STEP_MARGIN) {
        return false;
    }
    let rows = (lo - 1, hi + 1);
    basins.iter().enumerate().all(|(n, b)| {
        skip.contains(&n)
            || !b.may_cover(bounds, rows, OFF_BASIN)
            || points.iter().all(|&p| !b.covers(site, p, rows, OFF_BASIN))
    })
}

/// Whether the plan `cand`, with its sheet, keeps clear of all it must but the basins `skip`.
fn plan_clear(shape: &Shape, basins: &[BasinPlan], skip: &[usize], cand: &BasinPlan) -> bool {
    let site = &shape.site;
    let top = cand.basin.top + 2;
    clear(
        shape,
        basins,
        skip,
        &cand.points(site, 2.0),
        (cand.shell_rows.0, top),
    )
}

/// The sheet from `source`'s notch on the `side` of it (`-1` or `1` along `u`) into `target`
/// (its plan and index), or into the Lagoon for none: the first notch along the rim whose sheet
/// lands in the target's water (well in from its ring, clear of every other basin) or in the
/// Lagoon's water (clear of every basin), and keeps clear of all else on its way.
fn notch(
    shape: &Shape,
    basins: &[BasinPlan],
    (source, at): (&BasinPlan, Option<usize>),
    side: f32,
    target: Option<(&BasinPlan, usize)>,
) -> Option<Sheet> {
    let site = &shape.site;
    let Basin {
        along: a,
        out: b,
        top,
        tier,
        ..
    } = source.basin;
    let (lands, stop) = match target {
        Some((t, n)) => (Land::Basin(n), t.basin.top + 1),
        None => (Land::Lagoon, WATER_TOP + 1),
    };
    let skip: Vec<usize> = at.into_iter().chain(target.map(|t| t.1)).collect();
    NOTCH_AT.iter().find_map(|&f| {
        let p = (side * f * a, b * (1.0 - f * f).sqrt());
        let (nu, nv) = (p.0 / (a * a), p.1 / (b * b));
        let norm = nu.hypot(nv);
        let n = (nu / norm, nv / norm);
        let mut sheet = Sheet {
            p,
            n,
            t: (n.1, -n.0),
            half: SHEET_HALF.0 + SHEET_HALF.1 * tier as f32,
            lands,
            stop,
        };
        let ground = |(x, z): (f32, f32)| {
            floor_ground(shape, x.round() as i32, z.round() as i32).max(WATER_TOP)
        };
        // where it lands, every point of it over the target's water and out of every other
        // basin's cells there
        // (each point looked at as it is found: the first out of the target's water ends it)
        let half = sheet.half_at(top + 1, sheet.stop);
        let mut landing = Vec::new();
        let mut along = -half;
        while along <= half + 1e-3 {
            let mut out = -1.0;
            while out <= SHEET_THICK + 1e-3 {
                let q = source.world(site, sheet.point(along, out));
                if let Some((t, _)) = target {
                    let uv = t.local_of(site, q);
                    if !(uv.1 >= -t.back && t.e(uv, RING) <= LANDS_IN) {
                        return None;
                    }
                }
                landing.push(q);
                out += 0.5;
            }
            along += 0.5;
        }
        if target.is_none() {
            // onto the Lagoon: as low as its lowest ground or water under the landing (where it
            // lands on the ground, a rim holds its foot, `SheetHit::rim`)
            sheet.stop = landing.iter().map(|&q| ground(q)).min().expect("a point") + 1;
        }
        let rows = (sheet.stop - 1, sheet.stop + 1);
        let landing_bounds = bounds(&landing);
        let others_clear = basins.iter().enumerate().all(|(n, o)| {
            Some(n) == at
                || target.is_some_and(|t| t.1 == n)
                || !o.may_cover(landing_bounds, rows, 0.5)
                || landing.iter().all(|&q| !o.covers(site, q, rows, 0.5))
        });
        if !others_clear {
            return None;
        }
        // on its way down, clear of the needles, the cradles and the other basins
        let mut with = BasinPlan {
            sheet: Some(sheet),
            line: source.line.clone(),
            ..*source
        };
        with.boxes(site);
        clear(
            shape,
            basins,
            &skip,
            &with.sheet_points(site, 1.5),
            (sheet.stop, top + 1),
        )
        .then_some(sheet)
    })
}

/// Whether the curtain of `river` falls into the water of `first`, well in from its ring.
fn curtain_lands(site: &Site, river: &RiverPlan, first: &BasinPlan) -> bool {
    let (c, angle) = (river.river.curtain, river.river.angle);
    let half = river.half + SPILL + 0.5;
    let (cos, sin) = (angle.cos(), angle.sin());
    let mut t = -half;
    while t <= half + 1e-3 {
        for r in [c - 2.0, c - 1.0, c - 0.05] {
            let q = (
                site.x as f32 + r * cos - t * sin,
                site.z as f32 + r * sin + t * cos,
            );
            let uv = first.local_of(site, q);
            if uv.1 < -first.back || first.e(uv, RING) > LANDS_IN {
                return false;
            }
        }
        t += 0.5;
    }
    true
}

impl Basins {
    /// The basins of `shape`, whose rivers, needles, islands and terraces are planned: a stair
    /// under each river's curtain, then the side basins; each river's curtain ends at its
    /// stair's first water.
    pub(crate) fn plan(shape: &mut Shape) {
        let mut plans: Vec<BasinPlan> = Vec::new();
        let mut stairs: Vec<Vec<usize>> = Vec::new();
        for k in 0..shape.rivers.plans.len() {
            let tiers = stair(shape, k, &mut plans);
            stairs.push(tiers);
        }
        for (k, tiers) in stairs.iter_mut().enumerate() {
            let main = tiers.clone();
            for &n in &main {
                let i = plans[n].basin.tier;
                if i < SIDE_FROM {
                    continue;
                }
                for side in [1, -1] {
                    if let Some(m) = side_basin(shape, &mut plans, (k, i, n), side) {
                        tiers.push(m);
                    }
                }
            }
        }
        for (k, tiers) in stairs.iter().enumerate() {
            if let Some(&first) = tiers.first() {
                shape.rivers.plans[k].stop = plans[first].basin.top;
            }
        }
        let stairs: Vec<Stair> = stairs
            .into_iter()
            .filter(|t| !t.is_empty())
            .map(|basins| {
                let angle = plans[basins[0]].basin.angle;
                let (mut half, mut r) = (0.0f32, (f32::INFINITY, f32::NEG_INFINITY));
                for &n in &basins {
                    let p = &plans[n];
                    let off = apart(p.basin.angle, angle);
                    let wide = p.u_box.0.abs().max(p.u_box.1.abs()) / p.basin.radius;
                    half = half.max(off + wide + 0.01);
                    r = (r.0.min(p.r_box.0), r.1.max(p.r_box.1));
                }
                Stair {
                    basins,
                    angle,
                    half,
                    r,
                }
            })
            .collect();
        let lowest = plans
            .iter()
            .map(|p| {
                let sheet = p.sheet_rows().map_or(i32::MAX, |s| s.0);
                (p.shell_rows.0 - DRIP.max(LIANA.1) as i32).min(sheet)
            })
            .min()
            .unwrap_or(0);
        let highest = plans.iter().map(|p| p.basin.top + 2).max().unwrap_or(-1);
        shape.basins = Basins {
            list: plans.iter().map(|p| p.basin).collect(),
            trees: Vec::new(),
            plans,
            stairs,
            lowest,
            highest,
        };
    }
}

/// The tiers of the stair under river `k`'s curtain, added to `plans`: their indices in it.
fn stair(shape: &Shape, k: usize, plans: &mut Vec<BasinPlan>) -> Vec<usize> {
    let site = &shape.site;
    let river = &shape.rivers.plans[k];
    let theta = river.river.angle;
    let n = DRAWS + k as u64 * 4096;
    let reference = wall_radius(shape, FIRST_TOP, theta) - 1.0;
    let sizes: [(f32, f32); TIERS] = std::array::from_fn(|i| {
        let g = GROWTH.powi(i as i32);
        ((SIZE.0 * g).min(MOST.0), (SIZE.1 * g).min(MOST.1))
    });
    let first = if draw(site, n).is_multiple_of(2) {
        1.0
    } else {
        -1.0
    };
    // the side of the curtain tier i stands on, and its arc from it
    let side = |i: usize| if i % 2 == 1 { first } else { -first };
    let offsets: [f32; TIERS] = std::array::from_fn(|i| {
        if i == 0 {
            0.0
        } else {
            side(i) * SHIFT * sizes[i - 1].0
        }
    });
    // the last tier 4 over the highest ground under it (and under its shifts)
    let (a7, b7) = sizes[TIERS - 1];
    let mut highest = crate::FLOOR_Y;
    let mut u = offsets[TIERS - 1] - 1.4 * a7;
    while u <= offsets[TIERS - 1] + 1.4 * a7 {
        let angle = theta + u / reference;
        let wall = wall_radius(shape, crate::lagoon::TALUS_Y, angle) - 1.0;
        let mut v = 0.0;
        while v <= b7 {
            let r = wall - v;
            let (x, z) = (
                site.x + (r * angle.cos()).round() as i32,
                site.z + (r * angle.sin()).round() as i32,
            );
            highest = highest.max(floor_ground(shape, x, z));
            v += 3.0;
        }
        u += 3.0;
    }
    let last = highest + OVER_GROUND;
    let steps: Vec<f32> = (0..TIERS as u64 - 1)
        .map(|i| 1.0 + JITTER * (2.0 * unit(site, n + 1 + i) - 1.0))
        .collect();
    let sum: f32 = steps.iter().sum();
    // the tops from the first's down to the last's
    let tops = |from: i32| -> [i32; TIERS] {
        let mut tops = [from; TIERS];
        let mut fallen = 0.0;
        for i in 1..TIERS {
            fallen += steps[i - 1] / sum * (from - last) as f32;
            tops[i] = from - fallen.round() as i32;
        }
        tops
    };
    // where the curtain hangs, in from the wall's line at the first tier's top: the first tier
    // stands that far out (less 0.45 of its water's reach), the next ones as far out, or farther
    // where the wall bells back, so that each notch is over the next pool
    let curtain = river.river.curtain - 1.0;
    let candidate = |i: usize,
                     tops: &[i32; TIERS],
                     (at, toward): (f32, f32),
                     (scale, shift): (f32, f32),
                     out: f32| {
        let room = if i + 1 < TIERS {
            (tops[i] - tops[i + 1] - UNDER_NEXT) as f32
        } else {
            LAST_DEPTH
        };
        let (a, b) = (sizes[i].0 * scale, sizes[i].1 * scale);
        let angle = theta + (at + shift * sizes[i].0 * toward) / reference;
        let wall = wall_radius(shape, tops[i], angle) - 1.0;
        let out = if i == 0 {
            (wall - curtain - STANDOFF_SHARE * (b - RING)).max(0.0)
        } else {
            out
        };
        BasinPlan::new(
            shape,
            Basin {
                river: k,
                tier: i,
                side: 0,
                angle,
                radius: wall - out,
                top: tops[i],
                along: a,
                out: b,
                depth: (DEPTH_SHARE * b)
                    .max(DEPTH_LEAST)
                    .min(room.max(DEPTH_LEAST)),
                tree: mix(draw(site, n + 64 + i as u64)).is_multiple_of(TREE_ONE_IN),
            },
        )
    };
    // the first tier, at y -98 under the curtain, or lower where a cradle holds that row
    let Some((tops, first_plan)) = (0..=FIRST_DROPS).find_map(|d| {
        let tops = tops(FIRST_TOP - d * FIRST_DROP);
        let cand = candidate(0, &tops, (0.0, 1.0), (1.0, 0.0), 0.0);
        (plan_clear(shape, plans, &[], &cand) && curtain_lands(site, river, &cand))
            .then_some((tops, cand))
    }) else {
        return Vec::new();
    };
    let standoff = wall_radius(shape, first_plan.basin.top, first_plan.basin.angle)
        - 1.0
        - first_plan.basin.radius;
    let mut tiers = vec![plans.len()];
    plans.push(first_plan);
    // each next tier where its notch falls into it: at its place (0.55 of the tier over it's
    // `a` along the wall from it, on the other side of the curtain), else that far from the
    // tier over it as it stands; moved or shrunk off what it would cut, or left out (the next
    // one then falls from the tier over it)
    for i in 1..TIERS {
        let prev = *tiers.last().expect("the first tier");
        let p = &plans[prev];
        let toward = side(tiers.len());
        let chained = wrap(p.basin.angle - theta) * reference + toward * SHIFT * p.basin.along;
        let places = [(offsets[i], side(i)), (chained, toward)];
        let found = places
            .iter()
            .flat_map(|&place| CANDIDATES.iter().map(move |&c| (place, c)))
            .find_map(|(place, c)| {
                let angle = theta + (place.0 + c.1 * sizes[i].0 * place.1) / reference;
                let back = wall_radius(shape, tops[i], angle) - 1.0 - p.basin.radius;
                let cand = candidate(i, &tops, place, c, standoff.max(back));
                if !plan_clear(shape, plans, &[], &cand) {
                    return None;
                }
                let way = wrap(cand.basin.angle - p.basin.angle).signum();
                let n = plans.len();
                notch(shape, plans, (p, Some(prev)), way, Some((&cand, n))).map(|s| (cand, s))
            });
        let Some((cand, sheet)) = found else {
            continue;
        };
        plans[prev].sheet = Some(sheet);
        plans[prev].boxes(site);
        tiers.push(plans.len());
        plans.push(cand);
    }
    // the last spills onto the Lagoon, on the side the next tier would stand
    let last = *tiers.last().expect("the first tier");
    let next = side(tiers.len());
    let p = &plans[last];
    let sheet = [next, -next]
        .iter()
        .find_map(|&s| notch(shape, plans, (p, Some(last)), s, None));
    plans[last].sheet = sheet;
    plans[last].boxes(site);
    tiers
}

/// The side basin on `side` of tier `i` (`n` in `plans`) of the stair `k`, if it is drawn and
/// fits where drawn, or farther out or smaller (`SIDE_MOVES`): added to `plans`, its index.
fn side_basin(
    shape: &Shape,
    plans: &mut Vec<BasinPlan>,
    (k, i, n): (usize, usize, usize),
    side: i32,
) -> Option<usize> {
    let site = &shape.site;
    let d = DRAWS + 1024 + (k as u64 * 4096 + i as u64 * 8 + (side + 1) as u64) * 8;
    if draw(site, d).is_multiple_of(SIDE_MISSING_ONE_IN) {
        return None;
    }
    let scale = SIDE_SCALE.0 + unit(site, d + 1) * (SIDE_SCALE.1 - SIDE_SCALE.0);
    let off = SIDE_OFF.0 + unit(site, d + 2) * (SIDE_OFF.1 - SIDE_OFF.0);
    SIDE_MOVES.iter().find_map(|&(shrink, farther)| {
        side_attempt(
            shape,
            plans,
            (k, i, n),
            side,
            (scale * shrink, off + farther),
        )
    })
}

/// The side basin on `side` of tier `i` (`n` in `plans`) of the stair `k`, its radii `scale` of
/// the tier's and `off` of the tier's `a` sideways, if it fits: added to `plans`, its index.
fn side_attempt(
    shape: &Shape,
    plans: &mut Vec<BasinPlan>,
    (k, i, n): (usize, usize, usize),
    side: i32,
    (scale, off): (f32, f32),
) -> Option<usize> {
    let site = &shape.site;
    let tier = plans[n].basin;
    let (a, b) = (tier.along * scale, tier.out * scale);
    let angle = tier.angle + side as f32 * off * tier.along / tier.radius;
    let top = tier.top + SIDE_RAISE;
    let standoff = wall_radius(shape, tier.top, tier.angle) - 1.0 - tier.radius;
    let radius = wall_radius(shape, top, angle) - 1.0 - standoff;
    // its bowl stops 6 over the top of any basin under it but its tier
    let (probe, wall) = BasinPlan::walled(
        shape,
        Basin {
            river: k,
            tier: i,
            side,
            angle,
            radius,
            top,
            along: a,
            out: b,
            depth: DEPTH_LEAST,
            tree: false,
        },
        None,
    );
    let points = probe.points(site, 2.0);
    let probe_bounds = bounds(&points);
    let all_rows = (i32::MIN / 2, i32::MAX / 2);
    let under = plans
        .iter()
        .enumerate()
        .filter(|&(m, p)| m != n && p.basin.top < top)
        .filter(|(_, p)| {
            p.may_cover(probe_bounds, all_rows, OFF_BASIN)
                && points
                    .iter()
                    .any(|&q| p.covers(site, q, all_rows, OFF_BASIN))
        })
        .map(|(_, p)| p.basin.top)
        .max();
    let room = under.map_or(LAST_DEPTH, |u| (top - u - UNDER_NEXT) as f32);
    if room < DEPTH_LEAST {
        return None;
    }
    let basin = Basin {
        depth: (DEPTH_SHARE * b).clamp(DEPTH_LEAST, room),
        ..probe.basin
    };
    let (cand, _) = BasinPlan::walled(shape, basin, Some(wall));
    // clear of all but its tier, and of every sheet (its tier's too)
    if !plan_clear(shape, plans, &[n], &cand) {
        return None;
    }
    if let Some(rows) = plans[n].sheet_rows() {
        let points = plans[n].sheet_points(site, 1.5);
        if cand.may_cover(bounds(&points), rows, OFF_BASIN)
            && points
                .iter()
                .any(|&q| cand.covers(site, q, rows, OFF_BASIN))
        {
            return None;
        }
    }
    // its sheet into the highest pool under its notch, else onto the Lagoon
    let mut below: Vec<usize> = (0..plans.len())
        .filter(|&m| {
            let o = &plans[m].basin;
            o.top < top - 2 && apart(o.angle, angle) * radius < a + o.along + NEAR_ENOUGH
        })
        .collect();
    below.sort_by_key(|&m| std::cmp::Reverse(plans[m].basin.top));
    let at = plans.len();
    let sheet = [-side as f32, side as f32].iter().find_map(|&s| {
        below
            .iter()
            .find_map(|&m| notch(shape, plans, (&cand, Some(at)), s, Some((&plans[m], m))))
            .or_else(|| notch(shape, plans, (&cand, Some(at)), s, None))
    })?;
    let mut cand = cand;
    cand.sheet = Some(sheet);
    cand.boxes(site);
    plans.push(cand);
    Some(at)
}

/// The basins of the shape: each stair's tiers from the first, then the side basins.
pub fn basins(shape: &Shape) -> &[Basin] {
    &shape.basins.list
}

/// A basin whose box holds a column, and what the column worked out for it.
pub(crate) struct BasinHit {
    top: i32,
    /// In the plan of its shell: its lowest row, drips included.
    shell: Option<i32>,
    /// Over its ring (dry under the lip), and in its notch.
    ring: bool,
    notch: bool,
    /// Over its water: the lowest row of it.
    water: Option<i32>,
    sheet: Option<SheetHit>,
    /// The rows of a liana under its shell, if one hangs there.
    liana: Option<(i32, i32)>,
}

/// A column near a sheet: whether it falls there (out of the shell, beside a column of the
/// notch), the lowest row of the fall, and the rows of travertine that hold the foot of a fall
/// beside it on the Lagoon's ground (from over the column's ground up to the highest such foot),
/// so that the falling water rests there instead of spreading.
struct SheetHit {
    falls: bool,
    stop: i32,
    rim: Option<(i32, i32)>,
}

impl Column<'_> {
    /// The basins whose box holds the column, worked out at the first cell that asks.
    fn basin_hits(&self) -> &[BasinHit] {
        self.basins.get_or_init(|| hits(self))
    }
}

/// The basins whose box holds the column.
fn hits(column: &Column) -> Vec<BasinHit> {
    let shape = column.shape;
    let site = &shape.site;
    let all = &shape.basins;
    let mut hits = Vec::new();
    let mut drips = Vec::new();
    let mut lianas = Vec::new();
    // how far into a cluster of drips the column is, and whether its lips are moss
    let mut heart_of = None;
    let mut cluster = || {
        *heart_of.get_or_insert_with(|| {
            let (salt, spacing, over) = DRIP_CLUSTER;
            let (dx, dz) = ((column.x - site.x) as f32, (column.z - site.z) as f32);
            (plane(site, salt, spacing, dx, dz) - over) / DRIP_HEART
        })
    };
    for stair in &all.stairs {
        if column.r < stair.r.0
            || column.r > stair.r.1
            || apart(column.angle, stair.angle) > stair.half
        {
            continue;
        }
        for &n in &stair.basins {
            let p = &all.plans[n];
            if column.r < p.r_box.0 || column.r > p.r_box.1 {
                continue;
            }
            let uv = p.local(column.r, column.angle);
            if uv.0 < p.u_box.0 || uv.0 > p.u_box.1 || uv.1 < p.v_box.0 || uv.1 > p.v_box.1 {
                continue;
            }
            let top = p.basin.top;
            let e = p.e(uv, 0.0);
            let inside = p.in_shell(uv);
            let water = p.over_water(uv);
            let (mut shell, mut lowest_water, mut drip, mut liana) = (None, None, 0, 0);
            if inside {
                let bowl = top as f32 - p.basin.depth * (1.0 - e).max(0.0).powf(BOWL) - UNDER_BOWL;
                let mut bottom = bowl.floor() as i32;
                if p.e(uv, RING - NEAR_WATER) <= 1.0 || water {
                    bottom = bottom.min(top - SHALLOWEST + 1 - FLOOR_ROWS);
                }
                shell = Some(bottom);
                if water {
                    lowest_water = Some(bottom + FLOOR_ROWS);
                }
                let k = hash(site, DRIP_SALT ^ n as u64, column.x, column.z);
                let h = (k >> 40) as f32 / (1u64 << 24) as f32;
                let heart = cluster();
                if heart > 0.0 {
                    if e < DRIP_INSIDE && k.is_multiple_of(DRIP_ONE_IN) {
                        let long = (DRIP - 1.0) * h.powi(DRIP_POWER) * heart.min(1.0);
                        drip = 1 + long as i32;
                    }
                } else if e > LIANA_FROM && (k >> 8).is_multiple_of(LIANA_ONE_IN) && mossy(column) {
                    liana = (LIANA.0 + (LIANA.1 - LIANA.0) * h.powi(DRIP_POWER)) as i32;
                }
            }
            let ring = inside && !water;
            let in_notch = |uv: (f32, f32), s: &Sheet| {
                let (along, out) = s.at(uv);
                p.in_shell(uv) && !p.over_water(uv) && along.abs() <= s.half && out >= -NOTCH_IN
            };
            let sheet = p.sheet.map(|s| {
                const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                let local = |x: i32, z: i32| {
                    let (r, angle) = centre_polar(site, x, z);
                    p.local(r, angle)
                };
                // out of the shell, beside a column of the notch along x or z
                let falls_at = |x: i32, z: i32, uv: (f32, f32)| {
                    let (along, out) = s.at(uv);
                    let near = along.abs() <= s.half + 1.5 && (-1.5..2.0).contains(&out);
                    !p.in_shell(uv)
                        && near
                        && SIDES
                            .iter()
                            .any(|&(dx, dz)| in_notch(local(x + dx, z + dz), &s))
                };
                let falls = falls_at(column.x, column.z, uv);
                let (stop, mut rim) = match s.lands {
                    Land::Basin(_) => (s.stop, None),
                    Land::Lagoon => (column.floor().ground.max(WATER_TOP) + 1, None),
                };
                if s.lands == Land::Lagoon && !falls {
                    let ground = column.floor().ground;
                    let feet = SIDES.iter().filter_map(|&(dx, dz)| {
                        let (x, z) = (column.x + dx, column.z + dz);
                        let foot = floor_ground(shape, x, z);
                        (foot >= WATER_TOP && foot + 1 > ground && falls_at(x, z, local(x, z)))
                            .then_some(foot + 1)
                    });
                    rim = feet.max().map(|hi| (ground + 1, hi));
                }
                SheetHit { falls, stop, rim }
            });
            let notch = ring && p.sheet.is_some_and(|s| in_notch(uv, &s));
            drips.push(drip);
            lianas.push(liana);
            hits.push(BasinHit {
                top,
                shell,
                ring,
                notch,
                water: lowest_water,
                sheet,
                liana: None,
            });
        }
    }
    // the drips and the lianas stop 2 over what is under them: another basin, or the Lagoon's
    // ground or water
    if drips.iter().chain(&lianas).any(|&d| d > 0) {
        let ground = column.floor().ground.max(WATER_TOP);
        let tops: Vec<i32> = hits.iter().map(|h| h.top).collect();
        for ((h, drip), liana) in hits.iter_mut().zip(drips).zip(lianas) {
            let Some(bottom) = h.shell.as_mut() else {
                continue;
            };
            if drip == 0 && liana == 0 {
                continue;
            }
            let floor = tops
                .iter()
                .filter(|&&t| t < h.top)
                .map(|&t| t + 3)
                .fold(ground + 1, i32::max);
            if drip > 0 {
                *bottom = (*bottom - drip).max(floor + 1).min(*bottom);
            } else if *bottom - 1 > floor + 1 {
                h.liana = Some(((*bottom - liana).max(floor + 2), *bottom - 1));
            }
        }
    }
    hits
}

/// The rows of the column where the basins may put a cell that hides the sky (`basin_cell`):
/// those of the shells that hold it and the rims at the feet of the falls, whose travertine
/// does. Their water, falls and grass let the sky through.
pub(crate) fn hiding_rows<'a>(column: &'a Column) -> impl Iterator<Item = (i32, i32)> + 'a {
    let hits = column.basin_hits();
    let shells = hits.iter().filter_map(|h| Some((h.shell?, h.top + 1)));
    shells.chain(hits.iter().filter_map(|h| h.sheet.as_ref()?.rim))
}

/// The basins' cell at `y` of the column, in the shaft's air: a shell's travertine (where any
/// basin holds it dry), else a pool's water (a notch's included); else a sheet's fall, or the
/// rim at its foot; else tall grass on a lip's moss; none elsewhere.
pub(crate) fn basin_cell(column: &Column, y: i32) -> Option<Cell> {
    let all = &column.shape.basins;
    if y < all.lowest || y > all.highest {
        return None;
    }
    let hits = column.basin_hits();
    if hits.is_empty() {
        return None;
    }
    let mut water = false;
    for h in hits {
        let Some(bottom) = h.shell else {
            continue;
        };
        if y < bottom || y > h.top + 1 {
            continue;
        }
        if y == h.top + 1 {
            if h.ring && !h.notch {
                let lip = if mossy(column) {
                    Material::Moss
                } else {
                    Material::Travertine
                };
                return Some(Cell::Put(lip));
            }
            continue;
        }
        match h.water {
            Some(low) if y >= low => water = true,
            // the notch cut down to the water's top, which spills through it
            _ if h.notch && y == h.top => water = true,
            _ => return Some(Cell::Put(Material::Travertine)),
        }
    }
    if water {
        return Some(Cell::Put(Material::Water));
    }
    for h in hits {
        let Some(s) = &h.sheet else {
            continue;
        };
        if s.falls && (s.stop..=h.top).contains(&y) {
            return Some(Cell::Put(Material::Falls));
        }
        if s.rim.is_some_and(|(lo, hi)| (lo..=hi).contains(&y)) {
            return Some(Cell::Put(Material::Travertine));
        }
    }
    for h in hits {
        if h.liana.is_some_and(|(lo, hi)| (lo..=hi).contains(&y)) {
            return Some(Cell::Put(Material::Liana));
        }
        if y == h.top + 2 && h.ring && !h.notch && mossy(column) {
            let site = &column.shape.site;
            let grass = hash(site, GRASS_SALT, column.x, column.z).is_multiple_of(GRASS_ONE_IN);
            return grass.then_some(Cell::Put(Material::TallGrass));
        }
    }
    None
}

/// Whether the lips are moss in the column (`LIP_MOSS`).
fn mossy(column: &Column) -> bool {
    let site = &column.shape.site;
    let (salt, spacing, over) = LIP_MOSS;
    let (dx, dz) = ((column.x - site.x) as f32, (column.z - site.z) as f32);
    plane(site, salt, spacing, dx, dz) > over
}

/// Whether a disc of `margin` around the world point `(x, z)`, from `lo` to `hi`, comes near a
/// basin or its sheet.
pub(crate) fn near(shape: &Shape, (x, z): (f32, f32), (lo, hi): (i32, i32), margin: f32) -> bool {
    shape
        .basins
        .plans
        .iter()
        .any(|p| p.covers(&shape.site, (x, z), (lo, hi), margin))
}

/// The highest cell a basin holds in the column `(x, z)` under `from`, or the Lagoon's ground or
/// water: what a liana stops over.
fn under(shape: &Shape, x: i32, z: i32, from: i32) -> i32 {
    let site = &shape.site;
    let lagoon = floor_ground(shape, x, z).max(WATER_TOP);
    shape
        .basins
        .plans
        .iter()
        .filter(|p| p.basin.top + 1 < from)
        .filter(|p| p.in_shell(p.local_of(site, (x as f32, z as f32))))
        .map(|p| p.basin.top + 1)
        .fold(lagoon, i32::max)
}

/// Plants a flowering tree on the lip of the basins drawn for one, on the side away from the
/// sheets (where the tier's own and the one falling into it are not), where it keeps clear of
/// everything else: the trees.
pub(crate) fn plant(shape: &Shape, planter: &mut Planter) -> Vec<FloorTree> {
    let site = &shape.site;
    let plans = &shape.basins.plans;
    let mut trees = Vec::new();
    for (n, p) in plans.iter().enumerate() {
        if !p.basin.tree {
            continue;
        }
        let Basin {
            along: a,
            out: b,
            top,
            ..
        } = p.basin;
        let away = p.sheet.map_or(1.0, |s| -s.p.0.signum());
        let h = hash(site, 0x5452 ^ n as u64, 0, 0);
        let trunk = (TREE_TRUNK.0 + h % (TREE_TRUNK.1 - TREE_TRUNK.0 + 1)) as i32;
        let crown =
            TREE_CROWN.0 + (h >> 16 & 0xFFFF) as f32 / 65536.0 * (TREE_CROWN.1 - TREE_CROWN.0);
        let found = TREE_AT.iter().find_map(|&c| {
            let (ra, rb) = (a - RING / 2.0, b - RING / 2.0);
            let (x, z) = p.world(site, (away * c * ra, (1.0 - c * c).sqrt() * rb));
            let (x, z) = (x.round() as i32, z.round() as i32);
            let uv = p.local_of(site, (x as f32, z as f32));
            if !p.in_shell(uv) || p.over_water(uv) {
                return None;
            }
            let disc: Vec<(f32, f32)> = (-8..=8)
                .flat_map(|i| (-8..=8).map(move |j| (i as f32 * 0.5, j as f32 * 0.5)))
                .map(|(i, j)| (i * (crown + 1.0) / 4.0, j * (crown + 1.0) / 4.0))
                .filter(|(i, j)| i.hypot(*j) <= crown + 1.0)
                .map(|(i, j)| (x as f32 + 0.5 + i, z as f32 + 0.5 + j))
                .collect();
            let rows = (top + 3, top + 2 + trunk + crown.ceil() as i32 + 1);
            clear(shape, plans, &[n], &disc, rows).then_some((x, z))
        });
        let Some((x, z)) = found else {
            continue;
        };
        let tree = FloorTree {
            kind: TreeKind::Flowering,
            x,
            z,
            base: top + 2,
            trunk,
            crown,
        };
        let below = |x: i32, z: i32, from: i32| under(shape, x, z, from);
        lagoon::plant(shape, &tree, &[(x, z, top + 1)], mix(h), &below, planter);
        trees.push(tree);
    }
    trees
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::needles::solid;
    use crate::*;
    use {Cell::*, Material::*};

    /// Whether water beside the cell, or over it, would flow into it.
    fn open(cell: Cell) -> bool {
        match cell {
            Air => true,
            Put(m) | Face(m) | Fill(m) => matches!(
                m,
                Falls
                    | Liana
                    | HangingRoots
                    | Leaves
                    | OakLeaves
                    | JungleLeaves
                    | Blossom
                    | LeaningLeaves
                    | TallGrass
                    | Fern
                    | Glowcap
                    | Reed
                    | Plume
                    | Chain
                    | CliffBeard
                    | LanternFruit
                    | WyvernEgg
            ),
            Keep | Dam | Pruned => false,
        }
    }

    /// The columns of every basin's box of `shape`, and its rows, from the lowest to the highest.
    pub(crate) fn basin_columns(shape: &Shape) -> Vec<(i32, i32)> {
        let site = &shape.site;
        let all = &shape.basins;
        let mut columns: Vec<(i32, i32)> = Vec::new();
        for p in &all.plans {
            let (u0, u1) = p.u_box;
            let (v0, v1) = p.v_box;
            let corners = [(u0, v0), (u0, v1), (u1, v0), (u1, v1), (0.0, v0), (0.0, v1)];
            let pts: Vec<(f32, f32)> = corners.iter().map(|&c| p.world(site, c)).collect();
            let x0 = pts.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor() as i32 - 2;
            let x1 = pts.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil() as i32 + 2;
            let z0 = pts.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor() as i32 - 2;
            let z1 = pts.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as i32 + 2;
            for x in x0..=x1 {
                for z in z0..=z1 {
                    columns.push((x, z));
                }
            }
        }
        columns.sort_unstable();
        columns.dedup();
        columns
    }

    pub(crate) fn basin_rows(shape: &Shape) -> (i32, i32) {
        (shape.basins.lowest - 2, shape.basins.highest + 2)
    }

    /// The cells of the columns of every basin's box of `shape`, from the lowest of them to the
    /// highest, worked out on 16 threads: `[column][y - lowest]`.
    pub(crate) fn basin_cells(shape: &Shape) -> (HashMap<(i32, i32), Vec<Cell>>, i32, i32) {
        let all = &shape.basins;
        let (lo, hi) = (all.lowest - 2, all.highest + 2);
        let columns = basin_columns(shape);
        let cells = std::thread::scope(|scope| {
            let workers: Vec<_> = columns
                .chunks(columns.len().div_ceil(16).max(1))
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|&(x, z)| {
                                let c = column(shape, x, z, TEST_GROUND);
                                ((x, z), (lo..=hi).map(|y| c.cell(y)).collect::<Vec<_>>())
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|w| w.join().expect("a scan"))
                .collect()
        });
        (cells, lo, hi)
    }

    pub(super) fn shapes() -> Vec<Shape> {
        SITES
            .iter()
            .map(|&site| Shape::new(site, &|_, _| TEST_GROUND))
            .collect()
    }

    #[test]
    fn a_stair_of_tiers_steps_down_under_each_curtain() {
        // a stair under each curtain, of 8 tiers but the ones left out (6 at least, 7 on
        // average), their tops descending from -98 (lower where a cradle holds that row), the
        // first under the curtain, which ends at its water; side basins and flowering trees on
        // some
        let mut counts = Vec::new();
        for shape in shapes() {
            let site = shape.site;
            assert!(Shape::for_life(site, &|_, _| TEST_GROUND)
                .basins
                .plans
                .is_empty());
            let all = basins(&shape);
            let mut sides = 0;
            let mut stairs = Vec::new();
            for (k, river) in rivers(&shape).iter().enumerate() {
                let tiers: Vec<&Basin> =
                    all.iter().filter(|b| b.river == k && b.side == 0).collect();
                assert!(tiers.len() >= 6, "{site:?}: river {k}: {tiers:?}");
                assert_eq!(tiers[0].tier, 0, "{site:?}");
                assert!(
                    (FIRST_TOP - FIRST_DROP * FIRST_DROPS..=FIRST_TOP).contains(&tiers[0].top),
                    "{site:?}"
                );
                assert!(apart(tiers[0].angle, river.angle) < 1e-4);
                for w in tiers.windows(2) {
                    let step = w[0].top - w[1].top;
                    assert!(
                        w[0].tier < w[1].tier && step >= 12,
                        "{site:?}: river {k}: {:?} then {:?}",
                        w[0],
                        w[1]
                    );
                }
                for b in &tiers {
                    assert!(
                        b.depth >= 7.0 && b.along >= 0.4 * 15.0 && b.out <= 46.0,
                        "{site:?}: {b:?}"
                    );
                }
                assert_eq!(shape.rivers.plans[k].stop, tiers[0].top);
                sides += all.iter().filter(|b| b.river == k && b.side != 0).count();
                stairs.push(tiers.len());
            }
            // the flowering trees on some lips, their trunks on the travertine
            let trees = &shape.basins.trees;
            for t in trees {
                let c = column(&shape, t.x, t.z, TEST_GROUND);
                assert!(
                    matches!(c.cell(t.base - 1), Put(Travertine | Moss)),
                    "{site:?}: {t:?}"
                );
                assert_eq!(c.cell(t.base), Put(OakLog), "{site:?}: {t:?}");
            }
            assert!(trees.len() >= 2, "{site:?}: {} trees", trees.len());
            counts.push((stairs, sides, trees.len()));
        }
        println!("tiers of each stair, side basins and lip trees of each site: {counts:?}");
        let tiers: usize = counts.iter().flat_map(|c| &c.0).sum();
        let stairs: usize = counts.iter().map(|c| c.0.len()).sum();
        assert!(tiers >= 7 * stairs, "{counts:?}");
        assert!(counts.iter().all(|&(_, s, _)| s >= 3), "{counts:?}");
    }

    #[test]
    fn basins_hold_still_water() {
        // over every basin of every site: every cell of water has water or what holds it beside
        // it and under it, never air or a plant, and a fall beside it only where it spills;
        // each pool is 3 deep at least under its open top over its travertine, but in its
        // notch; each notch spills into a fall; nothing is within r 90
        for shape in shapes() {
            let site = shape.site;
            let (cells, lo, hi) = basin_cells(&shape);
            let plans = &shape.basins.plans;
            let at = |x: i32, y: i32, z: i32| -> Cell {
                if y < lo || y > hi {
                    return Keep;
                }
                cells.get(&(x, z)).map_or(Keep, |c| c[(y - lo) as usize])
            };
            let (mut water, mut tops, mut notches, mut cascade, mut travertine) = (0, 0, 0, 0, 0);
            for (&(x, z), column) in &cells {
                for (i, &cell) in column.iter().enumerate() {
                    let y = lo + i as i32;
                    match cell {
                        Put(Travertine) => travertine += 1,
                        Put(Falls) => cascade += 1,
                        _ => {}
                    }
                    if cell != Put(Water) {
                        continue;
                    }
                    water += 1;
                    let r = (x as f32).hypot(z as f32);
                    assert!(
                        r >= VOID_RADIUS as f32,
                        "{site:?}: water at ({x}, {y}, {z})"
                    );
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)] {
                        let next = at(x + dx, y + dy, z + dz);
                        let spills = dy == 0 && next == Put(Falls);
                        assert!(
                            next == Put(Water) || spills || !open(next),
                            "{site:?}: the water at ({x}, {y}, {z}) is open to {next:?} at \
                             ({}, {}, {})",
                            x + dx,
                            y + dy,
                            z + dz
                        );
                    }
                    if at(x, y + 1, z) != Put(Water) {
                        tops += 1;
                        let deep = (1..=3)
                            .take_while(|d| at(x, y - d, z) == Put(Water))
                            .count();
                        // (a pocket of the wall's rock it fills may be shallower)
                        // and a side basin over its tier's lip, 3 higher, is 2 deep there)
                        let floor = y - deep as i32 - 1;
                        let sill = plans.iter().any(|p| p.basin.top + 1 == floor);
                        let notch = || {
                            let c = crate::column(&shape, x, z, TEST_GROUND);
                            c.basin_hits().iter().any(|h| h.notch && h.top == y)
                        };
                        if y > WATER_TOP
                            && open(at(x, y + 1, z))
                            && at(x, floor, z) == Put(Travertine)
                            && !sill
                            && !notch()
                        {
                            assert!(
                                deep >= 2,
                                "{site:?}: the pool at ({x}, {y}, {z}) is shallow"
                            );
                        }
                    }
                }
            }
            for (n, p) in shape.basins.plans.iter().enumerate() {
                let Some(s) = p.sheet else { continue };
                let (x, z) = p.world(&site, s.point(0.0, -RING / 2.0));
                let (x, z) = (x.round() as i32, z.round() as i32);
                let notch = (-2..=2)
                    .flat_map(|dx| (-2..=2).map(move |dz| (x + dx, z + dz)))
                    .any(|(x, z)| at(x, p.basin.top, z) == Put(Falls));
                assert!(
                    notch,
                    "{site:?}: basin {n} {:?}: no fall at its notch",
                    p.basin
                );
                notches += 1;
            }
            println!(
                "{site:?}: {water} cells of water ({tops} at an open top), {travertine} of \
                 travertine, {cascade} of falls, {notches} notches"
            );
            assert!(water > 20_000 && travertine > 20_000 && cascade > 2_000);
        }
    }

    #[test]
    fn lianas_hang_under_the_mossy_lips_out_of_the_drips() {
        // under the rim of every stair's shells, lianas by the hundred, each straight under its
        // shell's travertine (or the rock it meets), and none where the drips gather
        for shape in shapes() {
            let site = shape.site;
            let (cells, ..) = basin_cells(&shape);
            let (mut lianas, mut columns) = (0, 0);
            for &(x, z) in cells.keys() {
                let c = column(&shape, x, z, TEST_GROUND);
                for h in c.basin_hits() {
                    let Some((lo, hi)) = h.liana else { continue };
                    columns += 1;
                    let what = format!("{site:?}: the liana of ({x}, {z}) from {hi} to {lo}");
                    assert!(lo <= hi && hi < h.top, "{what}");
                    // (behind the wall line, the shell meets the rock)
                    let above = c.cell(hi + 1);
                    assert!(
                        matches!(above, Put(Travertine) | Dam | Keep | Face(_) | Fill(_)),
                        "{what}: under {above:?}"
                    );
                    assert!(mossy(&c), "{what}");
                    let (salt, spacing, over) = DRIP_CLUSTER;
                    let (dx, dz) = ((x - site.x) as f32, (z - site.z) as f32);
                    assert!(plane(&site, salt, spacing, dx, dz) <= over, "{what}");
                    for y in lo..=hi {
                        if basin_cell(&c, y) == Some(Put(Liana)) {
                            lianas += 1;
                        }
                    }
                }
            }
            println!("{site:?}: {lianas} cells of lianas under the lips, {columns} columns");
            assert!(columns > 100, "{site:?}: {columns}");
        }
    }

    #[test]
    fn each_sheet_lands_in_a_pool_under_its_notch() {
        // at each sheet's middle, out of the notch: a fall from the water's top down, then
        // water of the target pool (or the Lagoon's ground or water)
        for shape in shapes() {
            let site = shape.site;
            for (n, p) in shape.basins.plans.iter().enumerate() {
                let s = p.sheet.expect("every basin spills");
                let what = format!("{site:?}: basin {n} {:?}, {:?}", p.basin, s.lands);
                let top = p.basin.top;
                let (x, z) = p.world(&site, s.point(0.0, 0.0));
                let (x, z) = (x.round() as i32, z.round() as i32);
                let (x, z) = (-2..=2)
                    .flat_map(|dx| (-2..=2).map(move |dz| (x + dx, z + dz)))
                    .find(|&(x, z)| column(&shape, x, z, TEST_GROUND).cell(top) == Put(Falls))
                    .unwrap_or_else(|| panic!("{what}: no fall at the notch"));
                let c = column(&shape, x, z, TEST_GROUND);
                let fall: Vec<i32> = (crate::FLOOR_Y..=top)
                    .rev()
                    .take_while(|&y| c.cell(y) == Put(Falls))
                    .collect();
                assert!(fall.len() >= 3, "{what}: {} cells fall", fall.len());
                let under = fall.last().expect("a fall") - 1;
                match s.lands {
                    Land::Basin(m) => {
                        let target = &shape.basins.plans[m].basin;
                        assert!(target.top < p.basin.top, "{what}");
                        assert_eq!(under, target.top, "{what}");
                        assert_eq!(c.cell(under), Put(Water), "{what}");
                    }
                    Land::Lagoon => {
                        assert!(
                            matches!(c.cell(under), Put(Water | Grass | Moss)),
                            "{what}: {:?} under",
                            c.cell(under)
                        );
                    }
                }
            }
            // and the last tier of each stair spills onto the Lagoon
            for k in 0..3 {
                let last = shape
                    .basins
                    .plans
                    .iter()
                    .rfind(|p| p.basin.river == k && p.basin.side == 0)
                    .expect("a tier");
                assert_eq!(last.sheet.map(|s| s.lands), Some(Land::Lagoon));
            }
        }
    }

    #[test]
    fn the_last_tier_stands_over_the_lagoon() {
        // every column of its water over the Lagoon's ground
        for shape in shapes() {
            let site = shape.site;
            for p in shape.basins.plans.iter().filter(|p| p.basin.tier == 7) {
                for (x, z) in p.points(&site, 1.0) {
                    let uv = p.local_of(&site, (x, z));
                    if p.over_water(uv) {
                        let g = floor_ground(&shape, x.round() as i32, z.round() as i32);
                        assert!(g < p.basin.top, "{site:?}: {:?} over {g}", p.basin);
                    }
                }
            }
        }
    }

    #[test]
    fn basins_sit_against_the_wall() {
        // at each row of a pool, along the basin: going out toward the wall from the middle of
        // its water, the basin's cells reach the wall's rock with no air between
        let shape = tested();
        let site = shape.site;
        let mut rays = 0;
        for p in &shape.basins.plans {
            let Basin {
                along, out, top, ..
            } = p.basin;
            for k in -4..=4 {
                let u = k as f32 / 5.0 * (along - RING);
                for y in [top - 1, top] {
                    let mut seen = false;
                    let mut v = out / 3.0;
                    while v >= -p.back - 3.0 {
                        let (x, z) = p.world(&site, (u, v));
                        let cell =
                            column(shape, x.round() as i32, z.round() as i32, TEST_GROUND).cell(y);
                        match cell {
                            Put(Travertine | Water) => seen = true,
                            Face(_) | Keep | Dam => break,
                            other => assert!(
                                !seen,
                                "{:?}: {other:?} at ({x}, {y}, {z}) between it and the wall",
                                p.basin
                            ),
                        }
                        v -= 0.5;
                    }
                    rays += 1;
                }
            }
        }
        assert!(rays > 100, "{rays}");
    }

    #[test]
    fn basins_keep_clear_of_the_gardens_and_the_mouths() {
        // no cell of a basin's plan, sheet or tree's room is a needle's or an island's, of a
        // terrace, or near a cradle's box
        for shape in &shapes() {
            let site = shape.site;
            let needles = &shape.needles;
            for p in &shape.basins.plans {
                let mut points = p.points(&site, 1.0);
                points.extend(p.sheet_points(&site, 1.0));
                let (lo, hi) = (p.shell_rows.0, p.basin.top + 2);
                for &(x, z) in &points {
                    let (x, z) = (x.round() as i32, z.round() as i32);
                    for y in (lo..=hi).step_by(2) {
                        for q in &needles.plans {
                            assert!(
                                !solid(needles, shape, q, x, y, z),
                                "{site:?}: ({x}, {y}, {z}) of {:?} is a needle's",
                                p.basin
                            );
                        }
                        assert!(crate::gardens::off_cradles(
                            shape,
                            (x as f32, z as f32),
                            y,
                            0.0
                        ));
                    }
                }
            }
        }
    }

    #[test]
    fn a_tier_meeting_an_island_is_moved_or_shrunk() {
        // an island stood in the last tier of a full stair, its top at the tier's water: planned
        // again, the tier moves or shrinks (or is left out, with the tier over it, which its
        // trees' room reaches), the stair's basins keep clear of it, its first 5 tiers stay as
        // they were, and its last still spills onto the Lagoon
        let mut shape = test_shape();
        let before = *basins(&shape)
            .iter()
            .find(|b| b.tier == 7 && b.side == 0)
            .expect("a tier 7");
        let k = before.river;
        let was = basins(&shape).to_vec();
        let p = shape
            .basins
            .plans
            .iter()
            .find(|p| p.basin == before)
            .expect("its plan");
        let (x, z) = p.world(&shape.site, (before.along * 0.5, before.out * 0.5));
        let island = Needle {
            x,
            z,
            base: 5.0,
            top: before.top,
            lean: [0.0, 0.0],
            pool: false,
            tree: NeedleTree::None,
        };
        let plan = crate::needles::NeedlePlan::island(island, 0.0, (12.0, WATER_TOP + 22, 22.0));
        shape.needles.plans.push(plan);
        shape.basins = Basins::default();
        Basins::plan(&mut shape);
        let stair: Vec<&BasinPlan> = shape
            .basins
            .plans
            .iter()
            .filter(|p| p.basin.river == k)
            .collect();
        let tiers: Vec<&BasinPlan> = stair
            .iter()
            .copied()
            .filter(|p| p.basin.side == 0)
            .collect();
        for t in 0..5 {
            let was = was
                .iter()
                .find(|b| b.river == k && b.tier == t && b.side == 0)
                .copied();
            assert_eq!(
                was,
                tiers.iter().find(|p| p.basin.tier == t).map(|p| p.basin)
            );
        }
        let last = tiers.last().expect("a tier");
        assert_eq!(last.sheet.map(|s| s.lands), Some(Land::Lagoon));
        if let Some(after) = stair
            .iter()
            .find(|p| p.basin.tier == 7 && p.basin.side == 0)
        {
            let after = after.basin;
            assert!(
                after.along < before.along || apart(after.angle, before.angle) > 1e-4,
                "{before:?} then {after:?}"
            );
        }
        let q = shape.needles.plans.last().expect("the island");
        for p in stair {
            for (x, z) in p.points(&shape.site, 1.0) {
                for y in p.shell_rows.0..=p.basin.top + 2 {
                    let (x, z) = (x.round() as i32, z.round() as i32);
                    assert!(
                        !solid(&shape.needles, &shape, q, x, y, z),
                        "({x}, {y}, {z})"
                    );
                }
            }
        }
    }

    #[test]
    fn the_basins_are_the_same_each_time() {
        let site = SITES[3];
        let (a, b) = (
            Shape::new(site, &|_, _| TEST_GROUND),
            Shape::new(site, &|_, _| TEST_GROUND),
        );
        assert_eq!(basins(&a), basins(&b));
        for p in a.basins.plans.iter().take(4) {
            for (x, z) in p.points(&a.site, 4.0) {
                let (x, z) = (x.round() as i32, z.round() as i32);
                let (ca, cb) = (column(&a, x, z, TEST_GROUND), column(&b, x, z, TEST_GROUND));
                for y in p.shell_rows.0 - 8..=p.basin.top + 4 {
                    assert_eq!(ca.cell(y), cb.cell(y), "({x}, {y}, {z})");
                }
            }
        }
    }
}
