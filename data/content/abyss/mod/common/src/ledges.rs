//! The ledges of the Hanging Woods and the root bridges between them.

use std::f32::consts::{PI, TAU};

use crate::galleries::{gallery_plans, GalleryPlan};
use crate::site::draw;
use crate::wall::WALL_MOST;
use crate::{wall_radius, Cell, Column, Material, Shape, Site, LEDGE_TOPS, SKIN};

/// A ledge: its level (0 the highest), the height of its flat top, the world angle of its ray,
/// how far it reaches from the wall into the shaft and how wide it is either side of its ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ledge {
    pub level: usize,
    pub top: i32,
    pub angle: f32,
    pub reach: i32,
    pub half_width: i32,
}

/// How thick a ledge is at the wall and at its tip.
const THICK_AT_WALL: i32 = 8;
const THICK_AT_TIP: i32 = 3;
/// The most a bridge sags, how far either side of its radius it runs, and how thick it is.
const SAG: f32 = 6.0;
const BRIDGE_HALF: f32 = 1.5;
const BRIDGE_THICK: i32 = 2;
/// How far a bridge runs into the ledges it joins, along its arc, so that it meets them at
/// every radius of its width.
const BRIDGE_INTO: f32 = 2.0;
/// How far out of its ledges' tips a bridge runs.
const BRIDGE_OUT: f32 = 2.0;
/// How far a ledge's reach from the wall into the shaft is, at least and at most.
const REACH_LEAST: i32 = 40;
const REACH_MOST: i32 = 60;
/// The farthest out a ledge reaches: the widest wall and its skin.
const LEDGE_FARTHEST: f32 = WALL_MOST + SKIN as f32;

/// The smallest radius of the wall at `top` across the width of a ledge: at 65 angles from
/// one side of it to the other, its width seen from 150 blocks out.
pub(crate) fn ledge_wall(shape: &Shape, top: i32, angle: f32, half_width: i32) -> f32 {
    (-32..=32)
        .map(|i| {
            let side = half_width as f32 * i as f32 / 32.0;
            wall_radius(shape, top, angle + (side / 150.0).asin())
        })
        .fold(f32::INFINITY, f32::min)
}

/// The 12 ledges, by level then around: `angle = turn + level * 40° + j * 120°`.
pub fn ledges(shape: &Shape) -> Vec<Ledge> {
    shape.plan.ledges.iter().map(|plan| plan.ledge).collect()
}

/// A ledge and what its cells need: its ray's direction and the radius of its tip.
pub(crate) struct LedgePlan {
    pub(crate) ledge: Ledge,
    cos: f32,
    sin: f32,
    tip: f32,
}

/// The arc of a bridge at `top` and `radius`, between the ledges `ledges` (their indices in
/// the plan): from the world angle `from`, `span` radians on.
struct BridgePlan {
    #[cfg_attr(not(test), allow(dead_code))]
    ledges: (usize, usize),
    top: i32,
    radius: f32,
    from: f32,
    span: f32,
}

/// The ledges, bridges and galleries of a shape, worked out once (`Shape::plan`).
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) ledges: Vec<LedgePlan>,
    bridges: Vec<BridgePlan>,
    pub(crate) galleries: Vec<GalleryPlan>,
}

/// A number in `[0, 1)` drawn from the site and `n`.
fn unit(shape: &Shape, n: u64) -> f32 {
    (draw(&shape.site, n) >> 40) as f32 / (1u64 << 24) as f32
}

impl Plan {
    /// The plan on the wall of `shape`, whose own plan is not made yet. On each level, the two
    /// neighbouring ledges whose walls are the nearest in radius are bridged: their tips are
    /// drawn level, `reach` from each wall, so that the bridge, 2 out of them, lands on both;
    /// the third ledge's reach is drawn alone.
    pub(crate) fn new(shape: &Shape) -> Self {
        let site = &shape.site;
        let span = (REACH_MOST - REACH_LEAST + 1) as u64;
        let mut ledges = Vec::with_capacity(3 * LEDGE_TOPS.len());
        let mut bridges = Vec::with_capacity(LEDGE_TOPS.len());
        for (level, &top) in LEDGE_TOPS.iter().enumerate() {
            let first = ledges.len();
            let around: Vec<(f32, i32, f32)> = (0..3)
                .map(|j| {
                    let n = (level * 3 + j) as u64;
                    let angle = site.turn + (level as f32 * 40.0 + j as f32 * 120.0).to_radians();
                    let half_width = 24 + (draw(site, n) % 9) as i32;
                    (angle, half_width, ledge_wall(shape, top, angle, half_width))
                })
                .collect();
            let gap = |j: usize| (around[j].2 - around[(j + 1) % 3].2).abs();
            let pair = (0..3)
                .min_by(|&i, &j| gap(i).total_cmp(&gap(j)))
                .expect("three ledges");
            let (a, b) = (around[pair].2, around[(pair + 1) % 3].2);
            // the tips' radius, within `REACH_LEAST` to `REACH_MOST` of both walls (on the
            // sites tried, the nearest walls are never more than 18 apart, under the 20 that
            // leaves; were they farther, the tips would be the nearest they can)
            let (lo, hi) = (a.max(b) - REACH_MOST as f32, a.min(b) - REACH_LEAST as f32);
            let tips = if lo <= hi {
                lo + unit(shape, 30 + level as u64) * (hi - lo)
            } else {
                (lo + hi) / 2.0
            };
            for (j, &(angle, half_width, wall)) in around.iter().enumerate() {
                let n = (level * 3 + j) as u64;
                let reach = if j == pair || j == (pair + 1) % 3 {
                    ((wall - tips).round() as i32).clamp(REACH_LEAST, REACH_MOST)
                } else {
                    REACH_LEAST + (draw(site, 18 + n) % span) as i32
                };
                ledges.push(LedgePlan {
                    ledge: Ledge {
                        level,
                        top,
                        angle,
                        reach,
                        half_width,
                    },
                    cos: angle.cos(),
                    sin: angle.sin(),
                    tip: wall - reach as f32,
                });
            }
            let ends = (first + pair, first + (pair + 1) % 3);
            let (a, b) = (&ledges[ends.0], &ledges[ends.1]);
            let radius = (a.tip + b.tip) / 2.0 + BRIDGE_OUT;
            let (a, b) = (&a.ledge, &b.ledge);
            let from = a.angle + (a.half_width as f32 / radius).asin() - BRIDGE_INTO / radius;
            // the next ledge around is 120° on
            let to = a.angle + 120f32.to_radians() - (b.half_width as f32 / radius).asin()
                + BRIDGE_INTO / radius;
            bridges.push(BridgePlan {
                ledges: ends,
                top,
                radius,
                from,
                span: to - from,
            });
        }
        Self {
            galleries: gallery_plans(shape, &ledges),
            ledges,
            bridges,
        }
    }
}

impl LedgePlan {
    /// How far along the ledge's ray, and to its side, the point `(dx, dz)` from the centre is.
    pub(crate) fn local(&self, dx: f32, dz: f32) -> (f32, f32) {
        (dx * self.cos + dz * self.sin, dz * self.cos - dx * self.sin)
    }

    /// How far the point `(dx, dz)` from the centre is from the ledge's plan: along its ray,
    /// out of its tip's radius, within its width. Out of it, the nearest point is on the arc of
    /// its tip, or on one of its sides from the corner where they meet.
    fn distance(&self, dx: f32, dz: f32) -> f32 {
        let (along, side) = self.local(dx, dz);
        let (r, half) = (along.hypot(side), self.ledge.half_width as f32);
        if along > 0.0 && side.abs() <= half && r > self.tip {
            return 0.0;
        }
        let mut nearest = f32::INFINITY;
        if r > 0.0 && along > 0.0 && (side * self.tip / r).abs() <= half {
            nearest = (r - self.tip).abs();
        }
        let corner = (self.tip * self.tip - half * half).max(0.0).sqrt();
        for edge in [-half, half] {
            nearest = nearest.min((corner - along).max(0.0).hypot(side - edge));
        }
        nearest
    }
}

impl BridgePlan {
    /// How far the point `(dx, dz)` from the centre, `r` out, is from the bridge's plan.
    fn distance(&self, dx: f32, dz: f32, r: f32) -> f32 {
        let along = (dz.atan2(dx) - self.from).rem_euclid(TAU);
        let line = if along <= self.span {
            (r - self.radius).abs()
        } else {
            [self.from, self.from + self.span]
                .iter()
                .map(|a| (dx - self.radius * a.cos()).hypot(dz - self.radius * a.sin()))
                .fold(f32::INFINITY, f32::min)
        };
        (line - BRIDGE_HALF).max(0.0)
    }
}

impl Plan {
    /// Whether the disc of `radius` around the world point `(x, z)` stays out of the plans of
    /// every ledge, bridge and gallery.
    pub(crate) fn clear(&self, site: &Site, x: f32, z: f32, radius: f32) -> bool {
        let (dx, dz) = (x - site.x as f32, z - site.z as f32);
        let r = dx.hypot(dz);
        self.ledges
            .iter()
            .all(|l| r + radius <= l.tip || l.distance(dx, dz) >= radius)
            && self.bridges.iter().all(|b| {
                (r - b.radius).abs() >= radius + BRIDGE_HALF || b.distance(dx, dz, r) >= radius
            })
            && self.galleries.iter().all(|g| g.clear(x, z, radius))
    }
}

/// What of the ledges and bridges a column holds, found once per column.
#[derive(Default)]
pub(crate) struct LedgeHits {
    /// The ledges whose plan holds the column, and the thickness of each there.
    ledges: Vec<(i32, i32)>,
    /// The bridges over the column: their top there, and their level's top.
    bridges: Vec<(i32, i32)>,
}

impl LedgeHits {
    pub(crate) fn is_empty(&self) -> bool {
        self.ledges.is_empty() && self.bridges.is_empty()
    }

    /// The y under each ledge and bridge over the column, its underside's first cell below,
    /// whether it is a ledge's, and its level's top.
    pub(crate) fn undersides(&self) -> impl Iterator<Item = (i32, bool, i32)> + '_ {
        let ledges = self
            .ledges
            .iter()
            .map(|&(top, thick)| (top - thick, true, top));
        let bridges = self
            .bridges
            .iter()
            .map(|&(top, level)| (top - BRIDGE_THICK, false, level));
        ledges.chain(bridges)
    }
}

pub(crate) fn ledge_hits(plan: &Plan, dx: f32, dz: f32, r: f32, angle: f32) -> LedgeHits {
    let mut hits = LedgeHits::default();
    if r >= LEDGE_FARTHEST {
        return hits;
    }
    for ledge in &plan.ledges {
        let (along, side) = ledge.local(dx, dz);
        let top = ledge.ledge.top;
        if along > 0.0 && r > ledge.tip && side.abs() <= ledge.ledge.half_width as f32 {
            let frac = ((r - ledge.tip) / ledge.ledge.reach as f32).clamp(0.0, 1.0);
            let thick =
                THICK_AT_TIP + ((THICK_AT_WALL - THICK_AT_TIP) as f32 * frac).round() as i32;
            hits.ledges.push((top, thick));
        }
    }
    for bridge in &plan.bridges {
        if (r - bridge.radius).abs() < BRIDGE_HALF {
            let along = (angle - bridge.from).rem_euclid(TAU);
            if along <= bridge.span {
                let sag = SAG * (PI * along / bridge.span).sin();
                hits.bridges
                    .push((bridge.top - sag.round() as i32, bridge.top));
            }
        }
    }
    hits
}

/// The cell at `y` of a ledge or a bridge, if the column holds one there; `wall` is the wall's
/// radius at `y`. A ledge runs into the wall's skin, so that it is held by the rock.
pub(crate) fn ledge_cell(column: &Column, y: i32, wall: f32) -> Option<Cell> {
    use Material::*;
    let hits = &column.ledges;
    let in_reach = column.r < wall + SKIN as f32;
    for &(top, thick) in &hits.ledges {
        if (top - thick + 1..=top).contains(&y) && in_reach {
            return Some(Cell::Put(Rootstone));
        }
    }
    for &(top, _) in &hits.bridges {
        if (top - BRIDGE_THICK + 1..=top).contains(&y) {
            return Some(Cell::Put(Root));
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::{HashSet, VecDeque};

    use super::{ledge_wall, BRIDGE_HALF, BRIDGE_THICK, LEDGE_FARTHEST, SAG, THICK_AT_WALL};
    use crate::flora;
    use crate::needles::tests::of_a_needle;
    use crate::*;
    use {Cell::*, Material::*};

    /// Whether one stands on the cell: a block under two cells of air.
    pub(crate) fn standable(x: i32, y: i32, z: i32) -> bool {
        let column = column(tested(), x, z, TEST_GROUND);
        let solid = match column.cell(y) {
            Put(m) | Face(m) | Fill(m) => m != Water,
            Keep | Dam | Pruned => true,
            Air => false,
        };
        solid && column.cell(y + 1) == Air && column.cell(y + 2) == Air
    }

    /// From `start`, every standable cell reached by stepping to one of the 4 neighbours, up or
    /// down 1, among those `allowed`.
    pub(crate) fn reach_from(
        start: (i32, i32, i32),
        allowed: impl Fn(i32, i32, i32) -> bool,
    ) -> HashSet<(i32, i32, i32)> {
        assert!(
            standable(start.0, start.1, start.2),
            "{start:?} is not standable"
        );
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((x, y, z)) = queue.pop_front() {
            for (nx, nz) in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                for ny in y - 1..=y + 1 {
                    let next = (nx, ny, nz);
                    if allowed(nx, ny, nz) && !seen.contains(&next) && standable(nx, ny, nz) {
                        seen.insert(next);
                        queue.push_back(next);
                    }
                }
            }
        }
        seen
    }

    /// The column `t` blocks out on the ray of `angle`.
    pub(crate) fn on_ray(angle: f32, t: f32) -> (i32, i32) {
        (
            (t * angle.cos()).round() as i32,
            (t * angle.sin()).round() as i32,
        )
    }

    /// Whether the cell at `y` is of the Hanging Woods: a ledge, a bridge or their forest, or a
    /// liana in the Veil (the wall's hang over and under it).
    fn woods(cell: Cell, y: i32) -> bool {
        matches!(cell, Put(Rootstone | Root | Leaves | HangingRoots | Amber))
            || cell == Put(Liana) && y <= VEIL_TOP
    }

    #[test]
    fn the_ledges_are_four_levels_under_the_veil() {
        let all = ledges(tested());
        assert_eq!(all.len(), 12);
        for (n, ledge) in all.iter().enumerate() {
            assert_eq!((ledge.level, ledge.top), (n / 3, LEDGE_TOPS[n / 3]));
            assert!((40..=60).contains(&ledge.reach) && (24..=32).contains(&ledge.half_width));
            let top = ledge.top;
            let wall = ledge_wall(tested(), top, ledge.angle, ledge.half_width);
            let tip = wall - ledge.reach as f32;
            for t in (tip - 20.0) as i32..=wall.floor() as i32 {
                let (x, z) = on_ray(ledge.angle, t as f32);
                let c = column(tested(), x, z, TEST_GROUND);
                let t = t as f32;
                if t >= tip + 1.0 {
                    assert_eq!(c.cell(top), Put(Rootstone), "ledge {n}: ({x}, {top}, {z})");
                    for y in [top + 1, top + 2] {
                        if c.r < wall_radius(tested(), y, c.angle) {
                            assert_eq!(c.cell(y), Air, "ledge {n}: ({x}, {y}, {z})");
                        }
                    }
                    for y in top - 12..=top - 8 {
                        assert_ne!(c.cell(y), Put(Rootstone), "ledge {n}: ({x}, {y}, {z})");
                    }
                } else if t <= tip - 1.0 {
                    for y in top - 8..=top + 2 {
                        assert_ne!(c.cell(y), Put(Rootstone), "ledge {n}: ({x}, {y}, {z})");
                    }
                }
                // nothing of the woods from the Veil's bottom up, across the ledge's width
                for side in [-1.0, 0.0, 1.0] {
                    let (x, z) = on_ray(ledge.angle, t);
                    let s = side * ledge.half_width as f32;
                    let (x, z) = (
                        x + (-s * ledge.angle.sin()).round() as i32,
                        z + (s * ledge.angle.cos()).round() as i32,
                    );
                    let c = column(tested(), x, z, TEST_GROUND);
                    for y in VEIL_BOTTOM..0 {
                        assert!(!woods(c.cell(y), y), "ledge {n}: ({x}, {y}, {z})");
                    }
                }
            }
        }
        assert!((all[3].angle - all[0].angle - 40f32.to_radians()).abs() < 1e-4);
        assert!((all[1].angle - all[0].angle - 120f32.to_radians()).abs() < 1e-4);
    }

    #[test]
    fn the_top_of_each_ledge_is_rootstone() {
        for (n, site) in SITES.iter().enumerate() {
            let shape = Shape::new(*site, &|_, _| TEST_GROUND);
            for (i, ledge) in ledges(&shape).iter().enumerate() {
                let top = ledge.top;
                let tip =
                    ledge_wall(&shape, top, ledge.angle, ledge.half_width) - ledge.reach as f32;
                let (c, s) = (ledge.angle.cos(), ledge.angle.sin());
                let mut dry = Vec::new();
                for x in -170..=170 {
                    for z in -170..=170 {
                        let (dx, dz) = (x as f32, z as f32);
                        let (along, side) = (dx * c + dz * s, dz * c - dx * s);
                        let col = column(&shape, x, z, TEST_GROUND);
                        // its footprint, 0.5 in from its edges, in the shaft's air
                        if along <= 0.0
                            || side.abs() > ledge.half_width as f32 - 0.5
                            || col.r <= tip + 0.5
                            || col.r >= wall_radius(&shape, top, col.angle)
                        {
                            continue;
                        }
                        let cell = col.cell(top);
                        if cell != Put(Rootstone) {
                            dry.push((x, z, cell));
                        }
                    }
                }
                assert!(
                    dry.is_empty(),
                    "site {n}, ledge {i}: {} cells of its top are not rootstone, e.g. {:?}",
                    dry.len(),
                    &dry[..dry.len().min(3)]
                );
            }
        }
    }

    #[test]
    fn the_middle_of_the_shaft_stays_empty() {
        // of the woods: only the needles stand there
        for dx in (-89..=89).step_by(3) {
            for dz in (-89..=89).step_by(3) {
                if dx * dx + dz * dz >= VOID_RADIUS * VOID_RADIUS {
                    continue;
                }
                let c = column(tested(), dx, dz, TEST_GROUND);
                for y in -251..=-1 {
                    if !of_a_needle(&c, y) {
                        assert_eq!(c.cell(y), Air, "({dx}, {y}, {dz})");
                    }
                }
            }
        }
    }

    #[test]
    fn bridges_join_neighbouring_ledges() {
        use std::collections::HashMap;
        let shape = tested();
        let plan = &shape.plan;
        assert_eq!(plan.bridges.len(), LEDGE_TOPS.len());
        for (level, bridge) in plan.bridges.iter().enumerate() {
            let (a, b) = (&plan.ledges[bridge.ledges.0], &plan.ledges[bridge.ledges.1]);
            let (from, to) = (&a.ledge, &b.ledge);
            let turn = (to.angle - from.angle).rem_euclid(std::f32::consts::TAU);
            assert!(
                (from.level, to.level, bridge.top) == (level, level, from.top)
                    && (turn - 120f32.to_radians()).abs() < 1e-4,
                "bridge {level}: from {from:?} to {to:?}"
            );
            let top = from.top;
            let radius = (a.tip + b.tip) / 2.0 + 2.0;
            assert!((bridge.radius - radius).abs() < 1e-4, "bridge {level}");
            // its cells, the root of its level along its arc: within 2 of its radius, and the
            // top of each column within 1 of those of the columns beside it
            let mut tops: HashMap<(i32, i32), i32> = HashMap::new();
            let steps = (turn * (radius + 12.0) * 2.0) as i32;
            for k in 0..=steps {
                let angle = from.angle + turn * k as f32 / steps as f32;
                for t in (radius - 12.0) as i32..=(radius + 12.0) as i32 {
                    let (x, z) = on_ray(angle, t as f32);
                    if tops.contains_key(&(x, z)) {
                        continue;
                    }
                    let c = column(shape, x, z, TEST_GROUND);
                    if let Some(y) = (top - 12..=top).rev().find(|&y| c.cell(y) == Put(Root)) {
                        assert!(
                            (c.r - radius).abs() <= 2.0,
                            "bridge {level}: ({x}, {y}, {z}) is {} from its radius {radius}",
                            c.r - radius
                        );
                        tops.insert((x, z), y);
                    }
                }
            }
            assert!(tops.len() >= 300, "bridge {level}: {} columns", tops.len());
            for (&(x, z), &y) in &tops {
                for next in [(x + 1, z), (x, z + 1)] {
                    if let Some(&u) = tops.get(&next) {
                        assert!((y - u).abs() <= 1, "bridge {level}: ({x}, {z}) to {next:?}");
                    }
                }
            }
            // and one walks it from one ledge to the other
            let (x, z) = on_ray(from.angle, radius);
            let (gx, gz) = on_ray(to.angle, radius);
            let near = |x: i32, y: i32, z: i32| {
                let r = ((x * x + z * z) as f32).sqrt();
                (r - radius).abs() <= 4.0 && (top - 8..=top + 1).contains(&y)
            };
            let walked = reach_from((x, top, z), near);
            assert!(
                walked.contains(&(gx, top, gz)),
                "level {level}: no way from ({x}, {top}, {z}) to ({gx}, {top}, {gz})"
            );
            for &(x, y, z) in &walked {
                let c = cell(x, y, z);
                assert!(
                    c == Put(Rootstone) || c == Put(Root) && y >= top - 6,
                    "level {level}: ({x}, {y}, {z}) stood on is {c:?}"
                );
            }
        }
        // on every site, each bridge lands on both its ledges, short of their wall
        for s in 0..64 {
            let shape = hashed_shape(s);
            for bridge in &shape.plan.bridges {
                for n in [bridge.ledges.0, bridge.ledges.1] {
                    let ledge = &shape.plan.ledges[n];
                    let l = &ledge.ledge;
                    let wall = ledge_wall(&shape, l.top, l.angle, l.half_width);
                    assert!(
                        ledge.tip < bridge.radius - BRIDGE_HALF
                            && bridge.radius + BRIDGE_HALF < wall,
                        "site {s}: the bridge at {} misses ledge {n} ({} to {wall})",
                        bridge.radius,
                        ledge.tip
                    );
                }
            }
        }
    }

    /// The shape of a site drawn from `s`, centred on the origin, over the flat test ground.
    pub(crate) fn hashed_shape(s: u64) -> Shape {
        let h = crate::site::mix(s);
        let site = Site {
            x: 0,
            z: 0,
            phases: [(h & 0xFFFF) as f32 / 1e4, (h >> 16 & 0xFFFF) as f32 / 1e4],
            turn: (h >> 32 & 0xFFFF) as f32 / 1e4,
        };
        Shape::new(site, &|_, _| TEST_GROUND)
    }

    #[test]
    fn every_bridge_stays_clear_of_the_wall() {
        // along its whole arc, over its rows from the deepest of its sag to 2 over its ends,
        // the wall stays out of the bridge's outer edge by more than a block
        for s in 0..64 {
            let shape = hashed_shape(s);
            for (level, bridge) in shape.plan.bridges.iter().enumerate() {
                let steps = (2.0 * bridge.span * bridge.radius).ceil() as i32;
                let lowest = bridge.top - SAG.ceil() as i32 - BRIDGE_THICK + 1;
                for k in 0..=steps {
                    let angle = bridge.from + bridge.span * k as f32 / steps as f32;
                    for y in lowest..=bridge.top + 2 {
                        let wall = wall_radius(&shape, y, angle);
                        assert!(
                            wall > bridge.radius + BRIDGE_HALF + 1.0,
                            "site {s}, bridge {level} at r {}: the wall at {wall} (y {y}, angle \
                             {angle})",
                            bridge.radius
                        );
                    }
                }
            }
        }
    }

    /// Whether `(x, y, z)` of `shape` is under a ledge or a bridge, down to the deepest its
    /// forest hangs: where the woods may put something in the open shaft.
    fn in_footprint(shape: &Shape, x: i32, y: i32, z: i32) -> bool {
        let (dx, dz) = ((x - shape.site.x) as f32, (z - shape.site.z) as f32);
        let (r, angle) = (dx.hypot(dz), dz.atan2(dx));
        let hang = |top: i32, thick: i32| (top - thick - flora::DEEPEST..=top).contains(&y);
        let ledge = shape.plan.ledges.iter().any(|l| {
            let (along, side) = l.local(dx, dz);
            along > 0.0
                && r > l.tip
                && side.abs() <= l.ledge.half_width as f32
                && hang(l.ledge.top, THICK_AT_WALL)
        });
        ledge
            || shape.plan.bridges.iter().any(|b| {
                (r - b.radius).abs() < BRIDGE_HALF
                    && (angle - b.from).rem_euclid(std::f32::consts::TAU) <= b.span
                    && hang(b.top, SAG.ceil() as i32 + BRIDGE_THICK)
            })
    }

    /// Whether the world point `(x, z)` of `shape` is in the plan of a ledge, a bridge or a
    /// gallery, at any height.
    pub(crate) fn in_plan(shape: &Shape, x: f32, z: f32) -> bool {
        let (dx, dz) = (x - shape.site.x as f32, z - shape.site.z as f32);
        let (r, angle) = (dx.hypot(dz), dz.atan2(dx));
        let ledge = shape.plan.ledges.iter().any(|l| {
            let (along, side) = l.local(dx, dz);
            along > 0.0 && r > l.tip && side.abs() <= l.ledge.half_width as f32
        });
        let bridge = shape.plan.bridges.iter().any(|b| {
            (r - b.radius).abs() < BRIDGE_HALF
                && (angle - b.from).rem_euclid(std::f32::consts::TAU) <= b.span
        });
        let (x, z) = (x.round() as i32, z.round() as i32);
        ledge || bridge || !crate::galleries::gallery_hits(&shape.plan.galleries, x, z).is_empty()
    }

    /// Whether the liana at `y` of the column is the wall's: its run hangs from the rock.
    fn wall_liana(c: &Column, y: i32) -> bool {
        let above = (y..)
            .find(|&y| c.cell(y) != Put(Liana))
            .expect("a liana's top");
        matches!(
            c.cell(above),
            Face(Stone(_) | Moss) | Fill(Stone(_) | Moss) | Dam | Keep | Pruned
        )
    }

    #[test]
    fn nothing_of_the_woods_floats_in_the_shaft() {
        // over a grid of the columns within the farthest wall, on both shapes: nothing of the
        // woods from the Veil's bottom to the ground, in the shaft or in the rock, and no
        // liana in the Veil (the wall's or a needle's, where it stands); under it, each cell of the woods in the shaft's air is under a
        // ledge or a bridge, or the floor
        type Ground = fn(i32, i32) -> i32;
        let shapes: [(Shape, Ground); 2] = [
            (test_shape(), |_, _| TEST_GROUND),
            (sloped_shape(), sloped_ground),
        ];
        for (n, (shape, ground)) in shapes.iter().enumerate() {
            for x in (-276..=276).step_by(4) {
                for z in (-276..=276).step_by(4) {
                    let g = ground(x, z);
                    let c = column(shape, x, z, g);
                    if c.r >= LEDGE_FARTHEST {
                        continue;
                    }
                    for y in FLOOR_Y..=g {
                        let here = c.cell(y);
                        let woods = matches!(
                            here,
                            Put(Rootstone | Root | Leaves | HangingRoots | Amber | Liana)
                                | Face(Rootstone | Amber)
                        );
                        if !woods {
                            continue;
                        }
                        let what = format!("shape {n}: ({x}, {y}, {z}) is {here:?}");
                        // a needle's liana, under its rock, where it stands
                        if here == Put(Liana) && (wall_liana(&c, y) || of_a_needle(&c, y)) {
                            assert!(!(VEIL_BOTTOM..=VEIL_TOP).contains(&y), "{what}");
                            continue;
                        }
                        assert!(y < VEIL_BOTTOM, "{what}");
                        let floor = y == FLOOR_Y && here == Put(Rootstone);
                        assert!(
                            floor || c.r >= c.radius(y) || in_footprint(shape, x, y, z),
                            "{what}, out of every ledge and bridge"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_changed_cell_is_in_a_region() {
        let boxes = regions(&TEST_SITE);
        for x in (-335..=335).step_by(5) {
            for z in (-335..=335).step_by(5) {
                let c = column(tested(), x, z, TEST_GROUND);
                for y in -262..=262 {
                    if c.cell(y) == Keep {
                        continue;
                    }
                    let p = [x, y, z];
                    assert!(
                        boxes
                            .iter()
                            .any(|(lo, hi)| (0..3).all(|k| (lo[k]..=hi[k]).contains(&p[k]))),
                        "({x}, {y}, {z}) is changed out of the regions"
                    );
                }
            }
        }
    }
}
