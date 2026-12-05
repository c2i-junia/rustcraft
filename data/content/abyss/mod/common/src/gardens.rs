//! The needles' gardens under the Veil (`docs/design/abyss-depths.md`, 3): terraces on the
//! needles and the islands.
//!
//! A terrace is an arc around a needle's axis at a height `y`, from the angle `from` over `span`
//! (1.5 to 3.5 rad), reaching `reach` (6 to 12) out of the needle's skin: `reach` narrowing to 0
//! over the last fifth of the arc at either end (as a square root, so that its ends are round),
//! times `1 + 0.3 V` along the arc (its edge wavers), out of the skin the needle has at `y`
//! toward each angle (`skin`, sampled along the arc when it is drawn). A column `o` out of that
//! skin holds its rows from `y + 1 - th` up to `y + rise`: `th = 1 + 3 (1 - o / reach)`, 4 at the
//! skin to 1 at the edge, so that its underside is a wedge carried by the needle, and `rise` 0
//! to 2 along the arc, so that its grass steps up and down rather than lying flat. Its top cell
//! is grass, the 2 under it dirt, then the needle's bed stone, moss on its underside in patches.
//! It is part of the needle's plan: a column the needle's plan holds finds its terraces' rows
//! (`TerracePlan::rows`), and the needle's skin, moss and lianas take them in.
//!
//! The terraces are drawn by rejection: 2 to 4 on each needle (1 or 2 on each island), at
//! heights 25 apart, each arc kept clear of the centre's void, the wall, the galleries' plan, the
//! rivers' curtains, the pools' cascades and the Lagoon.
//!
//! An island is a needle standing from the Lagoon and stopping under the Veil: its radius
//! narrowing over `ISLAND_TAPER` rows under its top, a skirt at its foot, its top rounded, grass
//! and 3 of dirt on it. Five are drawn by rejection, `r` in `[100, Rw - 30]`, 24 from any
//! needle's skin and from each other over their feet (their skins taken halfway between the
//! least and the most of their radius at each y: the most, every lump at its highest all
//! around, leaves no room; the feet's skirts may meet, as the needles' do), out of the void (by
//! the most), 0.35 rad from each river's angle, and clear of the cradles.
//!
//! On the terraces' grass and the islands' tops, the trees and the plants are planted in
//! `Shape::new` (`plant`): small oaks and broad oaks of half the floor's size on the terraces,
//! one per ~25 cells of grass; 2 to 4 of the floor's kinds at 0.85 of its size on each island;
//! ferns and tall grass.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::lagoon::{self, FloorTree, TreeKind, HANGER, LEAF, LOG};
use crate::leaning::Planter;
use crate::needles::{self, moss, Needle, NeedlePlan, NeedleTree, Needles, DEEP_MOSS_PATCH};
use crate::noise::plane;
use crate::rivers::SPILL;
use crate::site::{draw, mix};
use crate::wall::{apart, bed};
use crate::{
    floor_ground, wall_radius, Column, Material, Shape, Site, FLOOR_Y, VOID_RADIUS, WATER_TOP,
};

/// A terrace: the axis of its needle (or island) at its height, its height, the angle its arc
/// starts at around the axis (from +x, turning to +z), its span and how far it reaches out of
/// the skin; whether it is an island's, and the index of its needle in `needles` or of its
/// island in `islands`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terrace {
    pub x: f32,
    pub z: f32,
    pub y: i32,
    pub from: f32,
    pub span: f32,
    pub reach: f32,
    pub island: bool,
    pub of: usize,
}

/// A terrace and what its cells need: the needle's skin at its height along the arc, sampled
/// every `SKIN_STEP`, the radius its noise runs along the arc at, its noises' offset, the
/// farthest its cells are from the axis, and the rows they cover.
pub(crate) struct TerracePlan {
    pub(crate) terrace: Terrace,
    skin: Vec<f32>,
    arc: f32,
    offset: f32,
    pub(crate) out: f32,
    pub(crate) lo: i32,
    pub(crate) hi: i32,
}

/// The terraces on a needle, and on an island; their heights; how far apart; their span and
/// reach; their thickness at the skin; the share of the arc they narrow over at either end; how
/// much their reach wavers and its noise's spacing along the arc; how high their grass rises and
/// its noise's spacing.
const TERRACES: (u64, u64) = (2, 4);
const ISLAND_TERRACES: (u64, u64) = (1, 2);
const HEIGHTS: (i32, i32) = (-235, -105);
const HEIGHTS_APART: i32 = 25;
const SPAN: (f32, f32) = (1.5, 3.5);
const REACH: (f32, f32) = (6.0, 12.0);
const THICK: i32 = 4;
const ENDS: f32 = 0.2;
const WOBBLE: f32 = 0.3;
const WOBBLE_SPACING: f32 = 9.0;
const RISE: f32 = 2.0;
const RISE_SPACING: f32 = 16.0;
/// An island's terraces stay this far under its top.
const UNDER_ISLAND_TOP: i32 = 20;
/// The skin's samples along an arc, in rad.
const SKIN_STEP: f32 = 0.04;
/// What a terrace keeps clear of: the centre's void, the wall, the galleries' plan, a curtain,
/// a pool's cascade, the Lagoon's ground under it (the galleries' plan is the old ledges' and
/// their bridges', of which only the cradles are left: `off_cradles`).
const OFF_VOID: f32 = 2.0;
const OFF_WALL: f32 = 8.0;
const OFF_CURTAIN: f32 = 6.0;
const OFF_CASCADE: f32 = 3.0;
const OVER_FLOOR: i32 = 8;
/// The heights drawn for a terrace, and the arcs drawn at a height.
const HEIGHT_TRIES: u64 = 16;
const ARC_TRIES: u64 = 24;

/// The islands: how many, their tops, base radii, how far their centre stands from the centre
/// and in from the wall, from a needle's skin and another's, and from a river's angle; their
/// radius's narrowing under the top, the skirt at their foot; the candidates drawn for each.
const ISLANDS: usize = 5;
const ISLAND_TOPS: (i32, i32) = (-205, -125);
const ISLAND_BASES: (f32, f32) = (9.0, 14.0);
const ISLAND_NEAREST: f32 = 100.0;
const ISLAND_FROM_WALL: f32 = 30.0;
const ISLAND_APART: f32 = 24.0;
const OFF_RIVER: f32 = 0.35;
const ISLAND_TAPER: f32 = 12.0;
const FOOT_FROM: i32 = WATER_TOP + 22;
const FOOT_OVER: f32 = 22.0;
const ISLAND_ATTEMPTS: u64 = 4_000;
/// The most an island leans along x and along z, in blocks per 100.
const ISLAND_LEAN: f32 = 6.0;
/// The box of a cradle (`cradles`) around its gallery's mouth: how far from the mouth across,
/// over and under its top, and how far anything keeps from it.
const CRADLE_ACROSS: f32 = 14.0;
const CRADLE_OVER: i32 = 10;
const CRADLE_UNDER: i32 = 16;
const OFF_CRADLE: f32 = 4.0;

/// How far under a terrace its lianas may hang.
const LIANA_UNDER: i32 = 13;
/// The trees: one on a terrace per `TERRACE_CELLS` cells of its grass, their trunks
/// `TREE_APART` apart at least; 2 to 4 on an island, at `ISLAND_SCALE` of the floor's; the small
/// oaks' trunk and leaves; the half broad oaks' trunk and crown.
const TERRACE_CELLS: usize = 25;
const TREE_APART: i32 = 5;
const ISLAND_TREES: (u64, u64) = (2, 4);
const ISLAND_SCALE: f32 = 0.85;
const SMALL_TRUNK: (u64, u64) = (3, 5);
const SMALL_LEAVES: (u64, u64) = (2, 3);
const HALF_OAK_TRUNK: (u64, u64) = (5, 8);
const HALF_OAK_CROWN: (f32, f32) = (2.5, 3.5);
/// The plants on the grass, one in so many cells.
const FERN_ONE_IN: u64 = 7;
const TALL_GRASS_ONE_IN: u64 = 4;
/// The first numbers drawn for the islands and the terraces, far from all the others.
const ISLAND_DRAWS: u64 = 1 << 32;
const TERRACE_DRAWS: u64 = 2 << 32;
/// The noises of the terraces (`plane`), clear of the needles' 20 to 22 and the Lagoon's 40 to
/// 43; the key of the hashes of the gardens' cells.
const WOBBLE_SALT: u64 = 60;
const RISE_SALT: u64 = 61;
const KEY: u64 = 0x4741_5244_454E_5321;

/// A number in `[0, 1)` drawn from the site and `n`.
fn unit(site: &Site, n: u64) -> f32 {
    (draw(site, n) >> 40) as f32 / (1u64 << 24) as f32
}

/// A number in `[0, 1)` from 24 bits of `h` from `shift`.
fn bits(h: u64, shift: u32) -> f32 {
    (h >> shift & 0xFF_FFFF) as f32 / (1u64 << 24) as f32
}

/// A number drawn from the site, a salt and the column `(x, z)`.
fn hash(site: &Site, salt: u64, x: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(KEY ^ salt) ^ mix(column))
}

/// How much of a terrace's reach is left at `u` along its arc, from 0 to 1.
fn taper(u: f32) -> f32 {
    (u.min(1.0 - u) / ENDS).clamp(0.0, 1.0).sqrt()
}

impl TerracePlan {
    /// The skin toward `phi` along the arc, between its samples.
    fn skin_at(&self, phi: f32) -> f32 {
        let at = phi / SKIN_STEP;
        let i = (at as usize).min(self.skin.len() - 1);
        let j = (i + 1).min(self.skin.len() - 1);
        let f = (at - i as f32).clamp(0.0, 1.0);
        self.skin[i] + (self.skin[j] - self.skin[i]) * f
    }

    /// The terrace's reach out of the skin at `phi` along its arc.
    fn reach_at(&self, site: &Site, phi: f32) -> f32 {
        let t = &self.terrace;
        let wobble = plane(
            site,
            WOBBLE_SALT,
            WOBBLE_SPACING,
            phi * self.arc,
            self.offset,
        );
        t.reach * taper(phi / t.span) * (1.0 + WOBBLE * wobble)
    }

    /// The lowest and the highest row of the terrace in the column `(x, z)`, if it holds it.
    pub(crate) fn rows(&self, shape: &Shape, x: i32, z: i32) -> Option<(i32, i32)> {
        let t = &self.terrace;
        let (dx, dz) = (x as f32 - t.x, z as f32 - t.z);
        let d2 = dx * dx + dz * dz;
        if d2 >= self.out * self.out {
            return None;
        }
        let phi = (dz.atan2(dx) - t.from).rem_euclid(TAU);
        if phi > t.span {
            return None;
        }
        let site = &shape.site;
        let reach = self.reach_at(site, phi);
        let o = d2.sqrt() - self.skin_at(phi);
        if o >= reach {
            return None;
        }
        // never in the centre's void
        let (rx, rz) = ((x - site.x) as f32, (z - site.z) as f32);
        if rx * rx + rz * rz < (VOID_RADIUS * VOID_RADIUS) as f32 {
            return None;
        }
        let rise = plane(site, RISE_SALT, RISE_SPACING, phi * self.arc, self.offset);
        let rise = (RISE * (rise + 1.0) / 2.0).round() as i32;
        let th = if o <= 0.0 {
            THICK
        } else {
            (1.0 + (THICK - 1) as f32 * (1.0 - o / reach)).round() as i32
        };
        Some((t.y + 1 - th.clamp(1, THICK), t.y + rise))
    }
}

/// The material of a terrace's cell at `y` of the column, out of its needle's rock, its rows in
/// the column being `lo` to `hi`, and `over(y)` whether the needle's plan holds the cell at `y`:
/// grass on top under the open air, dirt under it, the needle's bed stone under that, moss in
/// patches on its underside.
pub(crate) fn terrace_material(
    column: &Column,
    y: i32,
    (lo, hi): (i32, i32),
    over: impl Fn(i32) -> bool,
) -> Material {
    let shape = column.shape;
    if y == hi && !over(y + 1) {
        Material::Grass
    } else if y == lo && moss(&shape.site, column.x, y, column.z) > DEEP_MOSS_PATCH {
        Material::Moss
    } else if y > lo && y >= hi - 2 {
        Material::Dirt
    } else {
        Material::Stone(bed(shape, y, column.angle).0)
    }
}

/// The terraces of the shape: on the needles, then on the islands.
pub fn terraces(shape: &Shape) -> Vec<Terrace> {
    shape
        .needles
        .plans
        .iter()
        .flat_map(|p| p.terraces.iter().map(|t| t.terrace))
        .collect()
}

/// The islands of the shape.
pub fn islands(shape: &Shape) -> &[Needle] {
    &shape.needles.islands
}

/// Whether a planned tree, `margin` around the world point `(x, z)` from `lo` to `hi`, comes
/// near a terrace of `p` or the lianas under it.
pub(crate) fn near_terrace(
    p: &NeedlePlan,
    (x, z): (f32, f32),
    (lo, hi): (i32, i32),
    margin: f32,
) -> bool {
    p.terraces.iter().any(|t| {
        lo <= t.hi + 1
            && hi >= t.lo - LIANA_UNDER
            && (x - t.terrace.x).hypot(z - t.terrace.z) < t.out + margin
    })
}

/// Whether the disc of `radius` around the world point `(x, z)` at `y` keeps clear of the box of
/// each cradle at a gallery's mouth (the cradles are planned after the gardens, from the
/// galleries alone).
pub(crate) fn off_cradles(shape: &Shape, (x, z): (f32, f32), y: i32, radius: f32) -> bool {
    let plan = &shape.plan;
    plan.galleries.iter().zip(&plan.ledges).all(|(g, l)| {
        let top = l.ledge.top - 1;
        let (mx, mz) = g.mouth;
        !(top - CRADLE_UNDER..=top + CRADLE_OVER).contains(&y)
            || (x - mx).hypot(z - mz) >= radius + CRADLE_ACROSS + OFF_CRADLE
    })
}

/// Whether the discs of `radius` around the world points `points`, in the rows `lo` to `hi`,
/// keep clear of the box of each cradle at a gallery's mouth (as `off_cradles` at each row).
pub(crate) fn clear_of_cradles(
    shape: &Shape,
    points: &[(f32, f32)],
    (lo, hi): (i32, i32),
    radius: f32,
) -> bool {
    let plan = &shape.plan;
    plan.galleries.iter().zip(&plan.ledges).all(|(g, l)| {
        let top = l.ledge.top - 1;
        let (mx, mz) = g.mouth;
        hi < top - CRADLE_UNDER
            || lo > top + CRADLE_OVER
            || points
                .iter()
                .all(|&(x, z)| (x - mx).hypot(z - mz) >= radius + CRADLE_ACROSS + OFF_CRADLE)
    })
}

/// Plans the islands of `shape`, whose needles, rivers and galleries are planned, after its
/// needles' plans.
pub(crate) fn plan_islands(shape: &mut Shape) {
    let mut placed: Vec<NeedlePlan> = Vec::new();
    for i in 0..ISLANDS as u64 {
        if let Some(plan) = (0..ISLAND_ATTEMPTS).find_map(|attempt| {
            island(
                shape,
                &placed,
                ISLAND_DRAWS + (i * ISLAND_ATTEMPTS + attempt) * 8,
            )
        }) {
            placed.push(plan);
        }
    }
    let needles = &mut shape.needles;
    needles.islands = placed.iter().map(|p| p.needle).collect();
    needles.plans.extend(placed);
}

/// The island drawn from the numbers from `n`, if it keeps its distances to the needles and to
/// the islands `placed`.
fn island(shape: &Shape, placed: &[NeedlePlan], n: u64) -> Option<NeedlePlan> {
    let site = &shape.site;
    let u = |k: u64| unit(site, n + k);
    let angle = u(0) * TAU;
    if shape
        .rivers
        .plans
        .iter()
        .any(|p| apart(angle, p.river.angle) < OFF_RIVER)
    {
        return None;
    }
    let (lo, hi) = ISLAND_TOPS;
    let top = lo + (u(4) * (hi - lo + 1) as f32) as i32;
    let farthest = wall_radius(shape, top, angle) - ISLAND_FROM_WALL;
    let r = ISLAND_NEAREST + u(1) * (farthest - ISLAND_NEAREST);
    let needle = Needle {
        x: site.x as f32 + r * angle.cos(),
        z: site.z as f32 + r * angle.sin(),
        base: ISLAND_BASES.0 + u(5) * (ISLAND_BASES.1 - ISLAND_BASES.0),
        top,
        lean: [
            (u(2) * 2.0 - 1.0) * ISLAND_LEAN,
            (u(3) * 2.0 - 1.0) * ISLAND_LEAN,
        ],
        pool: false,
        tree: NeedleTree::None,
    };
    let plan = NeedlePlan::island(needle, u(6) * TAU, (ISLAND_TAPER, FOOT_FROM, FOOT_OVER));
    let others = shape.needles.plans.iter().chain(placed);
    // apart from every needle and island at every y they share over their feet (whose skirts
    // may meet, as the needles' do), then out of the void, the wall and the cradles
    for q in others {
        let ok = (FOOT_FROM..=top.min(q.top())).all(|y| {
            let ((ax, az), (bx, bz)) = (plan.axis(y), q.axis(y));
            (ax - bx).hypot(az - bz) >= plan.skin(y) + q.skin(y) + ISLAND_APART
        });
        if !ok {
            return None;
        }
    }
    (FLOOR_Y + 1..=top)
        .all(|y| {
            let (ax, az) = plan.axis(y);
            let (dx, dz) = (ax - site.x as f32, az - site.z as f32);
            let r = dx.hypot(dz);
            r - plan.most(y) >= VOID_RADIUS as f32
                && r >= ISLAND_NEAREST
                && r <= wall_radius(shape, y, dz.atan2(dx)) - ISLAND_FROM_WALL
                && off_cradles(shape, (ax, az), y, plan.most(y))
        })
        .then_some(plan)
}

/// Plans the terraces of each needle and island of `shape`, whose rivers are planned, and
/// widens their plans' reach to them.
pub(crate) fn plan_terraces(shape: &mut Shape) {
    let all: Vec<Vec<TerracePlan>> = (0..shape.needles.plans.len())
        .map(|k| terraces_of(shape, k))
        .collect();
    for (p, terraces) in shape.needles.plans.iter_mut().zip(all) {
        for t in &terraces {
            p.terrace_rows = (p.terrace_rows.0.min(t.lo), p.terrace_rows.1.max(t.hi));
            p.reach = p.reach.max(t.out + 1.0);
        }
        p.terraces = terraces;
    }
}

/// The terraces of the plan `k` of `shape`.
fn terraces_of(shape: &Shape, k: usize) -> Vec<TerracePlan> {
    let site = &shape.site;
    let p = &shape.needles.plans[k];
    let (count, (lo, hi)) = if p.island {
        (ISLAND_TERRACES, (HEIGHTS.0, p.top() - UNDER_ISLAND_TOP))
    } else {
        (TERRACES, HEIGHTS)
    };
    if hi < lo {
        return Vec::new();
    }
    let n = TERRACE_DRAWS + k as u64 * 4096;
    let count = count.0 + draw(site, n) % (count.1 - count.0 + 1);
    let mut terraces: Vec<TerracePlan> = Vec::new();
    for j in 0..count {
        for h in 0..HEIGHT_TRIES {
            let m = n + 1 + (j * HEIGHT_TRIES + h) * (1 + ARC_TRIES * 4);
            let y = lo + (unit(site, m) * (hi - lo + 1) as f32) as i32;
            if terraces
                .iter()
                .any(|t| (t.terrace.y - y).abs() < HEIGHTS_APART)
            {
                continue;
            }
            let found = (0..ARC_TRIES).find_map(|a| {
                let u = |i: u64| unit(site, m + 1 + a * 4 + i);
                let from = u(0) * TAU;
                let span = SPAN.0 + u(1) * (SPAN.1 - SPAN.0);
                let reach = REACH.0 + u(2) * (REACH.1 - REACH.0);
                let of = k - if p.island {
                    shape.needles.plans.len() - shape.needles.islands.len()
                } else {
                    0
                };
                arc(
                    shape,
                    (p, of),
                    y,
                    (from, span, reach),
                    (k * 8 + j as usize) as f32 * 1000.0,
                )
            });
            if let Some(t) = found {
                terraces.push(t);
                break;
            }
        }
    }
    terraces
}

/// The terrace of `p` (the needle or island `of`) at `y` on the arc `(from, span, reach)`, its
/// noises at `offset`, if it keeps clear of all it must.
fn arc(
    shape: &Shape,
    (p, of): (&NeedlePlan, usize),
    y: i32,
    (from, span, reach): (f32, f32, f32),
    offset: f32,
) -> Option<TerracePlan> {
    let site = &shape.site;
    let (cx, cz) = (site.x as f32, site.z as f32);
    let (ax, az) = p.axis(y);
    let samples = (span / SKIN_STEP).ceil() as usize + 1;
    // the curtains' points on the wall at `y`, and how far to keep from each
    let curtains: Vec<(f32, f32, f32)> = shape
        .rivers
        .plans
        .iter()
        .map(|rp| {
            let a = rp.river.angle;
            let at = wall_radius(shape, y, a);
            (at * a.cos(), at * a.sin(), rp.half + SPILL + OFF_CURTAIN)
        })
        .collect();
    let mut skin = Vec::with_capacity(samples);
    let mut out: f32 = 0.0;
    for i in 0..samples {
        let phi = (i as f32 * SKIN_STEP).min(span);
        let alpha = from + phi;
        let (c, s) = (alpha.cos(), alpha.sin());
        let near = p.most(y) * 0.7;
        let (px, pz) = (
            (ax + near * c).round() as i32,
            (az + near * s).round() as i32,
        );
        let radius = needles::radius(shape, p, px, y, pz, c, s).0;
        skin.push(radius);
        let most = reach * taper(phi / span) * (1.0 + WOBBLE);
        out = out.max(radius + most);
        if most < 0.5 {
            continue;
        }
        // the outer point, and the segment from the skin out to it
        let (qx, qz) = (ax + (radius + most) * c, az + (radius + most) * s);
        let (rx, rz) = (qx - cx, qz - cz);
        let r = rx.hypot(rz);
        // (well in from the least the wall can be, it is not looked at)
        let off_wall = || {
            r <= shape.needles.safe - OFF_WALL
                || r <= wall_radius(shape, y, rz.atan2(rx)) - OFF_WALL
        };
        // the nearest the segment comes to the centre's axis
        let (bx, bz) = (ax - cx, az - cz);
        let along = (-(bx * c + bz * s)).clamp(radius, radius + most);
        let nearest = (bx + along * c).hypot(bz + along * s);
        let ground = |x: f32, z: f32| floor_ground(shape, x.round() as i32, z.round() as i32);
        let (sx, sz) = (ax + radius * c, az + radius * s);
        // (over the highest the Lagoon's ground can be, it is not looked at)
        let over_floor = || {
            y + 1 - THICK >= lagoon::HIGHEST + OVER_FLOOR
                || ground(qx, qz).max(ground(sx, sz)) + OVER_FLOOR <= y + 1 - THICK
        };
        let clear = nearest >= VOID_RADIUS as f32 + OFF_VOID
            && off_wall()
            && off_cradles(shape, (qx, qz), y, 0.0)
            && over_floor()
            && curtains
                .iter()
                .all(|&(wx, wz, off)| (rx - wx).hypot(rz - wz) >= off)
            && shape.needles.plans.iter().all(|q| {
                let pts = [(qx, qz), ((qx + sx) / 2.0, (qz + sz) / 2.0)];
                pts.iter()
                    .all(|&(x, z)| q.off_cascade(x, z, y) >= OFF_CASCADE)
            });
        if !clear {
            return None;
        }
    }
    let arc = skin.iter().sum::<f32>() / skin.len() as f32 + reach / 2.0;
    let rise = RISE as i32;
    Some(TerracePlan {
        terrace: Terrace {
            x: ax,
            z: az,
            y,
            from,
            span,
            reach,
            island: p.island,
            of,
        },
        skin,
        arc,
        offset,
        out,
        lo: y + 1 - THICK,
        hi: y + rise,
    })
}

/// Plants the trees and the plants of the terraces' grass and of the islands' tops of `shape`,
/// whose needles, islands and terraces are planned.
pub(crate) fn plant(shape: &Shape, planter: &mut Planter) {
    let needles = &shape.needles;
    for (k, p) in needles.plans.iter().enumerate() {
        for j in 0..p.terraces.len() {
            let mut grass = terrace_grass(needles, shape, p, j);
            // none under a root lying over the terrace
            grass.retain(|&(x, y, z)| !crate::roots::holds(shape, x, y + 1, z));
            let trees = grass.len().div_ceil(TERRACE_CELLS) as u64;
            let salt = (k * 8 + j) as u64;
            let trunks = trunks(shape, &grass, trees, salt);
            for &(x, g, z) in &trunks {
                let h = hash(&shape.site, salt ^ 0x5452, x, z);
                if h.is_multiple_of(2) {
                    small_oak(planter, (x, g, z), h);
                } else {
                    let trunk = span(HALF_OAK_TRUNK, h >> 8) as i32;
                    let crown =
                        HALF_OAK_CROWN.0 + bits(h, 16) * (HALF_OAK_CROWN.1 - HALF_OAK_CROWN.0);
                    let tree = (TreeKind::BroadOak, trunk, crown);
                    floor_kind(shape, planter, (x, g, z), tree, mix(h));
                }
            }
            cover(shape, planter, &grass, &trunks);
        }
        if !p.island {
            continue;
        }
        let grass = island_grass(needles, shape, p);
        let h = hash(&shape.site, 0x4953 ^ k as u64, 0, 0);
        let trees = span(ISLAND_TREES, h);
        let trunks = trunks(shape, &grass, trees, 0x100 + k as u64);
        for &(x, g, z) in &trunks {
            let h = hash(&shape.site, 0x4954 ^ k as u64, x, z);
            let kind = match h % 10 {
                0..=3 => TreeKind::Jungle,
                4..=7 => TreeKind::BroadOak,
                _ => TreeKind::Flowering,
            };
            let ((short, tall), (small, big), _) = kind.sizes();
            let trunk = (short as f32 + bits(h, 8) * (tall - short + 1) as f32) * ISLAND_SCALE;
            let crown = (small + bits(h, 32) * (big - small)) * ISLAND_SCALE;
            let tree = (kind, trunk as i32, crown);
            floor_kind(shape, planter, (x, g, z), tree, mix(h));
        }
        cover(shape, planter, &grass, &trunks);
    }
}

/// A number in `[lo, hi]` from `h`.
fn span((lo, hi): (u64, u64), h: u64) -> u64 {
    lo + h % (hi - lo + 1)
}

/// The cells of grass of the terrace `j` of `p`, each `(x, y, z)`.
fn terrace_grass(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    j: usize,
) -> Vec<(i32, i32, i32)> {
    let t = &p.terraces[j];
    let (x0, z0, out) = (t.terrace.x, t.terrace.z, t.out.ceil() as i32 + 1);
    // the columns of the box of its arc (its axis, its ends and the quarters it passes, at its
    // farthest), a block wider: no other column holds it (`rows`)
    let tr = &t.terrace;
    let mut quarter = (tr.from / FRAC_PI_2).ceil() * FRAC_PI_2;
    let mut ends = vec![(0.0f32, 0.0f32)];
    for a in [tr.from, tr.from + tr.span] {
        ends.push((t.out * a.cos(), t.out * a.sin()));
    }
    while quarter < tr.from + tr.span {
        ends.push((t.out * quarter.cos(), t.out * quarter.sin()));
        quarter += FRAC_PI_2;
    }
    let (mut bx0, mut bx1, mut bz0, mut bz1) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (ex, ez) in ends {
        (bx0, bx1, bz0, bz1) = (bx0.min(ex), bx1.max(ex), bz0.min(ez), bz1.max(ez));
    }
    let xs = ((x0 + bx0 - 1.0).floor() as i32).max(x0 as i32 - out)
        ..=((x0 + bx1 + 1.0).ceil() as i32).min(x0 as i32 + out);
    let zs = ((z0 + bz0 - 1.0).floor() as i32).max(z0 as i32 - out)
        ..=((z0 + bz1 + 1.0).ceil() as i32).min(z0 as i32 + out);
    let mut grass = Vec::new();
    for x in xs {
        for z in zs.clone() {
            let Some(rows) = t.rows(shape, x, z) else {
                continue;
            };
            let hi = rows.1;
            if needles::terrace_grass(needles, shape, p, [x, hi, z], (j, rows)) {
                grass.push((x, hi, z));
            }
        }
    }
    grass
}

/// The cells of dry grass of the island `p`'s top, each `(x, y, z)`.
fn island_grass(needles: &Needles, shape: &Shape, p: &NeedlePlan) -> Vec<(i32, i32, i32)> {
    let (ax, az) = p.axis(p.top());
    let out = p.most(p.top() - needles::CAP_DEPTH).ceil() as i32 + 1;
    let mut grass = Vec::new();
    for x in ax as i32 - out..=ax as i32 + out {
        for z in az as i32 - out..=az as i32 + out {
            if let Some(cap) = needles::cap(needles, shape, p, x, z).filter(|c| !c.wet) {
                grass.push((x, cap.surface, z));
            }
        }
    }
    grass
}

/// At most `count` cells of `grass` for trunks, `TREE_APART` apart, in the order of a hash of
/// their column with `salt`.
fn trunks(shape: &Shape, grass: &[(i32, i32, i32)], count: u64, salt: u64) -> Vec<(i32, i32, i32)> {
    let mut order: Vec<(u64, (i32, i32, i32))> = grass
        .iter()
        .map(|&(x, y, z)| (hash(&shape.site, salt, x, z), (x, y, z)))
        .collect();
    order.sort_unstable();
    let mut chosen: Vec<(i32, i32, i32)> = Vec::new();
    for (_, (x, y, z)) in order {
        if chosen.len() as u64 >= count {
            break;
        }
        if chosen
            .iter()
            .all(|&(cx, _, cz)| (cx - x).pow(2) + (cz - z).pow(2) >= TREE_APART * TREE_APART)
        {
            chosen.push((x, y, z));
        }
    }
    chosen
}

/// Plants a small oak on the grass at `(x, g, z)`, as the needles' tops grow: 3 to 5 logs under
/// leaves of radius 2 or 3.
fn small_oak(planter: &mut Planter, (x, g, z): (i32, i32, i32), h: u64) {
    let trunk = span(SMALL_TRUNK, h >> 8) as i32;
    let leaves = span(SMALL_LEAVES, h >> 16) as i32;
    for y in g + 1..=g + trunk {
        planter.put(x, y, z, LOG, Material::OakLog);
    }
    let crown = g + trunk;
    for lx in x - leaves..=x + leaves {
        for lz in z - leaves..=z + leaves {
            for y in crown - 1..=crown + leaves {
                let d = (lx - x).pow(2) + (lz - z).pow(2) + (y - crown).pow(2);
                if d <= leaves * leaves + 1 {
                    planter.put(lx, y, lz, LEAF, Material::OakLeaves);
                }
            }
        }
    }
}

/// Plants a tree of the floor's kinds, `(kind, trunk, crown)`, on the grass at `(x, g, z)`, its
/// lianas stopping a block over what any needle's plan holds under them.
fn floor_kind(
    shape: &Shape,
    planter: &mut Planter,
    (x, g, z): (i32, i32, i32),
    (kind, trunk, crown): (TreeKind, i32, f32),
    h: u64,
) {
    let tree = FloorTree {
        kind,
        x,
        z,
        base: g + 1,
        trunk: trunk.max(2),
        crown,
    };
    let needles = &shape.needles;
    let under = |x: i32, z: i32, from: i32| {
        let at = std::cell::OnceCell::new();
        (from - 12..from)
            .rev()
            .find(|&y| {
                needles
                    .plans
                    .iter()
                    .any(|p| needles::solid_in(needles, shape, p, [x, y, z], &at))
            })
            .unwrap_or(from - 13)
            .max(floor_ground(shape, x, z).max(WATER_TOP))
    };
    lagoon::plant(shape, &tree, &[(x, z, g)], h, &under, planter);
}

/// Plants ferns and tall grass on the cells of `grass` out of the trunks.
fn cover(
    shape: &Shape,
    planter: &mut Planter,
    grass: &[(i32, i32, i32)],
    trunks: &[(i32, i32, i32)],
) {
    for &(x, y, z) in grass {
        if trunks.iter().any(|&(tx, _, tz)| (tx, tz) == (x, z)) {
            continue;
        }
        let h = hash(&shape.site, 0x434F, x, z);
        if mix(h ^ 1).is_multiple_of(FERN_ONE_IN) {
            planter.put(x, y + 1, z, HANGER, Material::Fern);
        } else if mix(h ^ 2).is_multiple_of(TALL_GRASS_ONE_IN) {
            planter.put(x, y + 1, z, HANGER, Material::TallGrass);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;
    use crate::needles::solid;
    use crate::*;
    use {Cell::*, Material::*};

    /// Whether any needle's or island's plan, the Lagoon's ground or the wall holds the cell.
    fn held(shape: &Shape, x: i32, y: i32, z: i32) -> bool {
        let needles = &shape.needles;
        let (r, angle) = crate::centre_polar(&shape.site, x, z);
        y <= floor_ground(shape, x, z)
            || r >= wall_radius(shape, y, angle)
            || needles
                .plans
                .iter()
                .any(|p| solid(needles, shape, p, x, y, z))
    }

    /// Whether the cell `(x, y, z)`, held, is carried: held under it, or beside it toward the
    /// axis `(ax, az)`.
    fn carried(shape: &Shape, (x, y, z): (i32, i32, i32), (ax, az): (f32, f32)) -> bool {
        let (dx, dz) = (x as f32 - ax, z as f32 - az);
        let toward = |d: f32| {
            if d >= 0.5 {
                -1
            } else if d <= -0.5 {
                1
            } else {
                0
            }
        };
        let (sx, sz) = (toward(dx), toward(dz));
        held(shape, x, y - 1, z)
            || sx != 0 && held(shape, x + sx, y, z)
            || sz != 0 && held(shape, x, y, z + sz)
    }

    #[test]
    fn five_islands_stand_clear_of_the_needles_the_void_and_the_rivers() {
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let all = islands(&shape);
            assert_eq!(all.len(), 5, "{site:?}");
            assert!(islands(&Shape::for_life(site, &|_, _| TEST_GROUND)).is_empty());
            let plans = &shape.needles.plans;
            let first = needles(&shape).len();
            assert_eq!(plans.len(), first + 5, "{site:?}");
            for (i, p) in plans[first..].iter().enumerate() {
                let n = &p.needle;
                let what = format!("{site:?}, island {i}: {n:?}");
                assert!(p.island && n.top >= -205 && n.top <= -125, "{what}");
                assert!((9.0..=14.0).contains(&n.base), "{what}");
                for y in FLOOR_Y + 1..=n.top {
                    let (ax, az) = p.axis(y);
                    let (dx, dz) = (ax - site.x as f32, az - site.z as f32);
                    let r = dx.hypot(dz);
                    let wall = wall_radius(&shape, y, dz.atan2(dx));
                    assert!(
                        r >= 100.0 && r <= wall - 30.0,
                        "{what}: r {r} at y {y}, wall {wall}"
                    );
                    assert!(
                        r - p.most(y) >= VOID_RADIUS as f32,
                        "{what}: in the void at y {y}"
                    );
                    for (j, q) in plans.iter().enumerate() {
                        // over the feet, whose skirts may meet
                        if std::ptr::eq(p, q) || y > q.top() || y < WATER_TOP + 22 {
                            continue;
                        }
                        let (bx, bz) = q.axis(y);
                        let apart = (ax - bx).hypot(az - bz) - p.skin(y) - q.skin(y);
                        assert!(apart >= 24.0, "{what}: {apart} from plan {j} at y {y}");
                    }
                }
                let angle = (n.z - site.z as f32).atan2(n.x - site.x as f32);
                for river in rivers(&shape) {
                    let off = crate::wall::apart(angle, river.angle);
                    assert!(off >= 0.35, "{what}: {off} rad from a river");
                }
                // its top: grass on 3 of dirt, and trees on it
                let (x, z) = (n.x.round() as i32, n.z.round() as i32);
                let top = (FLOOR_Y..=n.top)
                    .rev()
                    .find(|&y| column(&shape, x, z, TEST_GROUND).cell(y) == Put(Grass));
                assert!(top.is_some_and(|t| t >= n.top - 2), "{what}: {top:?}");
                let c = column(&shape, x, z, TEST_GROUND);
                let t = top.expect("a top");
                assert_eq!([c.cell(t - 1), c.cell(t - 3)], [Put(Dirt); 2], "{what}");
            }
        }
    }

    #[test]
    fn terraces_stand_25_apart_on_the_needles_and_the_islands() {
        let mut counts = Vec::new();
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            assert!(terraces(&Shape::for_life(site, &|_, _| TEST_GROUND)).is_empty());
            let (mut on_needles, mut on_islands) = (0, 0);
            for p in &shape.needles.plans {
                let ys: Vec<i32> = p.terraces.iter().map(|t| t.terrace.y).collect();
                let (lo, hi, most) = if p.island {
                    on_islands += ys.len();
                    (-235, p.top() - 20, 2)
                } else {
                    on_needles += ys.len();
                    (-235, -105, 4)
                };
                assert!(ys.len() <= most, "{site:?}: {ys:?}");
                for (i, t) in p.terraces.iter().enumerate() {
                    let t = &t.terrace;
                    assert!((lo..=hi).contains(&t.y), "{site:?}: {t:?}");
                    assert!((1.5..=3.5).contains(&t.span) && (6.0..=12.0).contains(&t.reach));
                    for u in &ys[i + 1..] {
                        assert!((t.y - u).abs() >= 25, "{site:?}: {ys:?}");
                    }
                }
            }
            counts.push((on_needles, on_islands));
            // most needles have 2 or more
            assert!(
                on_needles >= 2 * 11 - 6,
                "{site:?}: {on_needles} on the needles"
            );
            assert!(on_islands >= 4, "{site:?}: {on_islands} on the islands");
        }
        println!("terraces on the needles and on the islands of each site: {counts:?}");
    }

    #[test]
    fn terraces_and_islands_are_carried() {
        // every cell of a terrace (out of its needle's rock) and of an island has a held cell
        // under it, or beside it toward the axis; none is in the void; the terraces have grass,
        // trees and lianas
        for site in &SITES[..3] {
            let shape = Shape::new(*site, &|_, _| TEST_GROUND);
            let needles = &shape.needles;
            let (mut terrace_cells, mut island_cells, mut grass, mut lianas) = (0, 0, 0, 0);
            let mut trees = 0;
            for p in &needles.plans {
                for t in &p.terraces {
                    let (ax, az) = (t.terrace.x, t.terrace.z);
                    let out = t.out.ceil() as i32 + 1;
                    for x in ax as i32 - out..=ax as i32 + out {
                        for z in az as i32 - out..=az as i32 + out {
                            let Some((lo, hi)) = t.rows(&shape, x, z) else {
                                continue;
                            };
                            let c = column(&shape, x, z, TEST_GROUND);
                            for y in lo..=hi {
                                if !solid(needles, &shape, p, x, y, z) {
                                    continue;
                                }
                                terrace_cells += 1;
                                let what = format!("{site:?}: ({x}, {y}, {z}) of {:?}", t.terrace);
                                assert!(c.r >= VOID_RADIUS as f32, "{what}: in the void");
                                assert!(carried(&shape, (x, y, z), (ax, az)), "{what}");
                                grass += usize::from(c.cell(y) == Put(Grass));
                            }
                            for y in lo - 12..lo {
                                match c.cell(y) {
                                    Put(Liana) => lianas += 1,
                                    Put(OakLog) => trees += 1,
                                    _ => {}
                                }
                            }
                            trees += (hi + 1..hi + 6)
                                .filter(|&y| matches!(c.cell(y), Put(OakLog)))
                                .count();
                        }
                    }
                }
                if !p.island {
                    continue;
                }
                let out = p.most(FLOOR_Y + 1).ceil() as i32 + 1;
                for y in (FLOOR_Y + 1..=p.top()).step_by(3) {
                    let (ax, az) = p.axis(y);
                    for x in ax as i32 - out..=ax as i32 + out {
                        for z in az as i32 - out..=az as i32 + out {
                            if !solid(needles, &shape, p, x, y, z) {
                                continue;
                            }
                            island_cells += 1;
                            let what = format!("{site:?}: ({x}, {y}, {z}) of {:?}", p.needle);
                            assert!(carried(&shape, (x, y, z), (ax, az)), "{what}");
                        }
                    }
                }
            }
            println!(
                "{site:?}: {terrace_cells} cells of terraces, {grass} of their grass, {lianas} of \
                 lianas and {trees} logs near them; {island_cells} cells of islands (a row in 3)"
            );
            assert!(
                terrace_cells >= 5000 && grass >= 1500,
                "{terrace_cells}, {grass}"
            );
            assert!(
                lianas >= 100 && trees >= 40,
                "{lianas} lianas, {trees} logs"
            );
        }
    }

    #[test]
    fn the_skin_under_the_veil_is_mossed() {
        // on the needles' skin under the Veil, out of the terraces, about half the rock is moss
        let shape = tested();
        let (mut moss, mut stone) = (0, 0);
        for n in needles(shape) {
            for y in (-230..-100).step_by(10) {
                let h = (n.top - y) as f32 / 100.0;
                let (ax, az) = (n.x + n.lean[0] * h, n.z + n.lean[1] * h);
                for k in 0..32 {
                    let a = k as f32 * TAU / 32.0;
                    // out along the ray, the last cell of rock
                    let last = (0..120)
                        .map(|t| {
                            let t = t as f32 * 0.5;
                            (
                                (ax + t * a.cos()).round() as i32,
                                (az + t * a.sin()).round() as i32,
                            )
                        })
                        .map(|(x, z)| column(shape, x, z, TEST_GROUND).cell(y))
                        .take_while(|c| matches!(c, Put(Stone(_) | Moss)))
                        .last();
                    match last {
                        Some(Put(Moss)) => moss += 1,
                        Some(_) => stone += 1,
                        None => {}
                    }
                }
            }
        }
        let share = moss as f32 / (moss + stone) as f32;
        println!(
            "moss on {share:.2} of the skin under the Veil ({moss} of {})",
            moss + stone
        );
        assert!(share >= 0.4, "{share}");
    }

    #[test]
    fn the_gardens_are_the_same_each_time() {
        let site = SITES[2];
        let (a, b) = (
            Shape::new(site, &|_, _| TEST_GROUND),
            Shape::new(site, &|_, _| TEST_GROUND),
        );
        assert_eq!(islands(&a), islands(&b));
        assert_eq!(terraces(&a), terraces(&b));
        for t in terraces(&a).iter().take(6) {
            let (x0, z0) = (t.x as i32, t.z as i32);
            for x in (x0 - 30..=x0 + 30).step_by(3) {
                for z in (z0 - 30..=z0 + 30).step_by(3) {
                    let (ca, cb) = (column(&a, x, z, TEST_GROUND), column(&b, x, z, TEST_GROUND));
                    for y in t.y - 16..=t.y + 10 {
                        assert_eq!(ca.cell(y), cb.cell(y), "({x}, {y}, {z})");
                    }
                }
            }
        }
    }
}
