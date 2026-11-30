//! The ledges of the Hanging Woods and the root bridges between them.

use std::f32::consts::{PI, TAU};

use crate::galleries::{gallery_plans, GalleryPlan};
use crate::site::draw;
use crate::wall::WALL_MOST;
use crate::{wall_radius, Cell, Column, Material, Shape, BRIDGE_RADIUS, LEDGE_TOPS, SKIN};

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
/// The most a bridge sags, how far either side of `BRIDGE_RADIUS` it runs, and how thick it is.
const SAG: f32 = 6.0;
const BRIDGE_HALF: f32 = 1.5;
const BRIDGE_THICK: i32 = 2;
/// How far a bridge runs into the ledges it joins, along its arc, so that it meets them at
/// every radius of its width.
const BRIDGE_INTO: f32 = 2.0;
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

/// The 18 ledges, by level then around: `angle = turn + level * 40° + j * 120°`.
pub fn ledges(shape: &Shape) -> Vec<Ledge> {
    let site = &shape.site;
    let mut all = Vec::with_capacity(18);
    for (level, &top) in LEDGE_TOPS.iter().enumerate() {
        for j in 0..3 {
            let n = (level * 3 + j) as u64;
            let angle = site.turn + (level as f32 * 40.0 + j as f32 * 120.0).to_radians();
            let half_width = 24 + (draw(site, n) % 9) as i32;
            let span = (REACH_MOST - REACH_LEAST + 1) as u64;
            let reach = REACH_LEAST + (draw(site, 18 + n) % span) as i32;
            all.push(Ledge {
                level,
                top,
                angle,
                reach,
                half_width,
            });
        }
    }
    all
}

/// A ledge and what its cells need: its ray's direction and the radius of its tip.
pub(crate) struct LedgePlan {
    pub(crate) ledge: Ledge,
    cos: f32,
    sin: f32,
    tip: f32,
}

/// The arc of a bridge at `top`: from the world angle `from`, `span` radians on.
struct BridgePlan {
    top: i32,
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

impl Plan {
    /// The plan on the wall of `shape`, whose own plan is not made yet.
    pub(crate) fn new(shape: &Shape) -> Self {
        let ledges: Vec<LedgePlan> = ledges(shape)
            .into_iter()
            .map(|ledge| LedgePlan {
                ledge,
                cos: ledge.angle.cos(),
                sin: ledge.angle.sin(),
                tip: ledge_wall(shape, ledge.top, ledge.angle, ledge.half_width)
                    - ledge.reach as f32,
            })
            .collect();
        let bridges = (0..LEDGE_TOPS.len())
            .map(|level| {
                let (a, b) = (&ledges[3 * level].ledge, &ledges[3 * level + 1].ledge);
                let radius = BRIDGE_RADIUS as f32;
                let from = a.angle + (a.half_width as f32 / radius).asin() - BRIDGE_INTO / radius;
                let to = b.angle - (b.half_width as f32 / radius).asin() + BRIDGE_INTO / radius;
                BridgePlan {
                    top: a.top,
                    from,
                    span: to - from,
                }
            })
            .collect();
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
    if (r - BRIDGE_RADIUS as f32).abs() < BRIDGE_HALF {
        for bridge in &plan.bridges {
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

    use crate::*;
    use {Cell::*, Material::*};

    /// Whether one stands on the cell: a block under two cells of air.
    pub(crate) fn standable(x: i32, y: i32, z: i32) -> bool {
        let column = column(tested(), x, z, TEST_GROUND);
        let solid = match column.cell(y) {
            Put(m) | Face(m) => m != Water,
            Keep | Dam => true,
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

    #[test]
    #[ignore = "Task 2"]
    fn eighteen_ledges_on_six_levels_reach_40_to_60_blocks_into_the_shaft() {
        let all = ledges(tested());
        assert_eq!(all.len(), 18);
        for (n, ledge) in all.iter().enumerate() {
            assert_eq!((ledge.level, ledge.top), (n / 3, LEDGE_TOPS[n / 3]));
            assert!((40..=60).contains(&ledge.reach) && (24..=32).contains(&ledge.half_width));
            let top = ledge.top;
            let wall = ledge_wall(tested(), top, ledge.angle, ledge.half_width);
            let tip = wall - ledge.reach as f32;
            assert!((90.0..=106.0).contains(&tip), "ledge {n}: its tip at {tip}");
            for t in 60..=wall.floor() as i32 {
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
                    for y in top..=top + 2 {
                        assert_eq!(c.cell(y), Air, "ledge {n}: ({x}, {y}, {z})");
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
        for dx in (-89..=89).step_by(3) {
            for dz in (-89..=89).step_by(3) {
                if dx * dx + dz * dz >= VOID_RADIUS * VOID_RADIUS {
                    continue;
                }
                let c = column(tested(), dx, dz, TEST_GROUND);
                for y in -251..=-1 {
                    assert_eq!(c.cell(y), Air, "({dx}, {y}, {dz})");
                }
            }
        }
    }

    #[test]
    #[ignore = "Task 2"]
    fn a_root_bridge_joins_two_ledges_of_each_level() {
        let all = ledges(tested());
        for level in 0..6 {
            let (from, to) = (&all[3 * level], &all[3 * level + 1]);
            let top = from.top;
            let (x, z) = on_ray(from.angle, BRIDGE_RADIUS as f32);
            let (gx, gz) = on_ray(to.angle, BRIDGE_RADIUS as f32);
            let near = |x: i32, y: i32, z: i32| {
                let r2 = x * x + z * z;
                (100 * 100..=116 * 116).contains(&r2) && (top - 8..=top + 1).contains(&y)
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
