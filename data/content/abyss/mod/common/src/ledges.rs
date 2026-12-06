//! The plan of the ledges of the Hanging Woods and the root bridges between them. No cell of
//! theirs is left (the Green Deep has none: `docs/design/abyss-depths.md`), but their plan stays:
//! a gallery is drawn behind each ledge and a cradle holds its mouth where the ledge stood, and
//! the needles keep clear of where the ledges and bridges were, so that they stand where they
//! always stood.

use std::f32::consts::TAU;

use crate::galleries::{gallery_plans, GalleryPlan};
use crate::site::draw;
use crate::{wall_radius, Shape, Site, LEDGE_TOPS};

/// A ledge: its level (0 the highest), the height of its flat top, the world angle of its ray,
/// how far it reached from the wall into the shaft and how wide it was either side of its ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ledge {
    pub level: usize,
    pub top: i32,
    pub angle: f32,
    pub reach: i32,
    pub half_width: i32,
}

/// How far either side of its radius a bridge ran.
const BRIDGE_HALF: f32 = 1.5;
/// How far a bridge runs into the ledges it joins, along its arc, so that it meets them at
/// every radius of its width.
const BRIDGE_INTO: f32 = 2.0;
/// How far out of its ledges' tips a bridge runs.
const BRIDGE_OUT: f32 = 2.0;
/// How far a ledge's reach from the wall into the shaft is, at least and at most.
const REACH_LEAST: i32 = 40;
const REACH_MOST: i32 = 60;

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

/// A ledge and what its cells need: its ray's direction and the radius of its tip.
pub(crate) struct LedgePlan {
    pub(crate) ledge: Ledge,
    cos: f32,
    sin: f32,
    tip: f32,
}

/// The arc of a bridge at `radius`: from the world angle `from`, `span` radians on.
struct BridgePlan {
    radius: f32,
    from: f32,
    span: f32,
}

/// The ledges (12, by level then around: `angle = turn + level * 40° + j * 120°`), bridges and
/// galleries of a shape, worked out once (`Shape::plan`).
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

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::{HashSet, VecDeque};

    use super::BRIDGE_HALF;
    use crate::*;
    use {Cell::*, Material::*};

    /// Whether one stands on the cell: a block (no water, cascade or plant) under two cells one
    /// walks through (air, or a plant).
    pub(crate) fn standable(x: i32, y: i32, z: i32) -> bool {
        let column = column(tested(), x, z, TEST_GROUND);
        let plant = |m| matches!(m, Liana | TallGrass | Fern | Glowcap | Reed);
        let solid = match column.cell(y) {
            Put(m) | Face(m) | Fill(m) => !(m == Water || m == Falls || plant(m)),
            Keep | Dam | Pruned => true,
            Air => false,
        };
        let through = |cell| cell == Air || matches!(cell, Put(m) if plant(m));
        solid && through(column.cell(y + 1)) && through(column.cell(y + 2))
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

    /// A site drawn from `s`, centred on the origin.
    pub(crate) fn hashed_site(s: u64) -> Site {
        let h = crate::site::mix(s);
        Site {
            x: 0,
            z: 0,
            phases: [(h & 0xFFFF) as f32 / 1e4, (h >> 16 & 0xFFFF) as f32 / 1e4],
            turn: (h >> 32 & 0xFFFF) as f32 / 1e4,
        }
    }

    /// The shape of a hashed site over the flat test ground.
    pub(crate) fn hashed_shape(s: u64) -> Shape {
        Shape::new(hashed_site(s), &|_, _| TEST_GROUND)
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
