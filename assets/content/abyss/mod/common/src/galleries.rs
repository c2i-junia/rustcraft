//! The galleries of the Hanging Woods: one behind every ledge's place, 5 by 5, winding out
//! through the rock from a cradle on the wall to a round chamber.

use std::f32::consts::{PI, TAU};

use crate::ledges::LedgePlan;
use crate::site::draw;
use crate::{wall_radius, Shape, Site};

/// A gallery, in world coordinates: its mouth, the first point of its floor's line in the rock
/// of the wall (over its cradle), and the centre of the floor of its chamber.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gallery {
    pub mouth: [i32; 3],
    pub end: [i32; 3],
}

/// The first ledge with a gallery: every ledge has one.
const FIRST: usize = 0;
/// Half the width of a gallery's air, and how thick its skin of rootstone is.
const HALF_WIDTH: f32 = 2.5;
const HEIGHT: i32 = 5;
const GALLERY_SKIN: i32 = 2;
const CHAMBER_RADIUS: i32 = 9;
/// How far from the centre a chamber ends, at least and at most: 280 or more, and within 309
/// along x and z at any angle.
const CHAMBER_NEAREST: u64 = 284;
const CHAMBER_FARTHEST: u64 = 300;
/// The most a gallery winds from its ledge's ray, in radians: the bow of its middle, and the
/// turn of its end.
const BOW: f32 = 0.15;
const TURN: f32 = 0.1;
/// The points a gallery's plan is drawn through.
const POINTS: usize = 33;
/// How far from its plan a gallery reaches: its chamber and skin.
const OUTER: f32 = (CHAMBER_RADIUS + GALLERY_SKIN) as f32;

/// A gallery's plan: its floor's height and the points of its line, in world coordinates, the
/// last its chamber's centre, with the box that holds it and its skin.
pub(crate) struct GalleryPlan {
    top: i32,
    points: Vec<(f32, f32)>,
    /// Its mouth (`entry`).
    pub(crate) mouth: (f32, f32),
    end: [i32; 3],
    /// The amber in the dome of its chamber (`chamber_amber`).
    amber: Vec<[i32; 3]>,
    min: (f32, f32),
    max: (f32, f32),
}

/// A number in `[-1, 1]` drawn from the site and `n`.
fn signed(site: &Site, n: u64) -> f32 {
    (draw(site, n) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// From the ledge's top at 2 blocks inside the wall, the nearest of the rows of its height (the
/// beds step in and out), out to the chamber: the radius grows evenly while the angle bows to
/// one side and turns.
pub(crate) fn gallery_plans(shape: &Shape, ledges: &[LedgePlan]) -> Vec<GalleryPlan> {
    let site = &shape.site;
    (FIRST..ledges.len())
        .map(|n| {
            let ledge = &ledges[n].ledge;
            let salt = 36 + 3 * n as u64;
            let (bow, turn) = (BOW * signed(site, salt), TURN * signed(site, salt + 1));
            let far = (CHAMBER_NEAREST
                + draw(site, salt + 2) % (CHAMBER_FARTHEST - CHAMBER_NEAREST + 1))
                as f32;
            let near = (ledge.top..=ledge.top + HEIGHT)
                .map(|y| crate::ledges::ledge_wall(shape, y, ledge.angle, HALF_WIDTH.ceil() as i32))
                .fold(f32::INFINITY, f32::min)
                - 2.0;
            let at = |t: f32| {
                let (radius, angle) = (
                    near + t * (far - near),
                    ledge.angle + bow * (PI * t).sin() + turn * t,
                );
                (radius * angle.cos(), radius * angle.sin())
            };
            let (ex, ez) = at(1.0);
            let end = [
                site.x + ex.round() as i32,
                ledge.top,
                site.z + ez.round() as i32,
            ];
            let mut points: Vec<(f32, f32)> = (0..POINTS - 1)
                .map(|i| {
                    let (x, z) = at(i as f32 / (POINTS - 1) as f32);
                    (site.x as f32 + x, site.z as f32 + z)
                })
                .collect();
            points.push((end[0] as f32, end[2] as f32));
            let fold = |pick: fn(f32, f32) -> f32, of: fn(&(f32, f32)) -> f32| {
                points.iter().map(of).reduce(pick).expect("points")
            };
            GalleryPlan {
                top: ledge.top,
                mouth: entry(shape, &points, ledge.top),
                min: (
                    fold(f32::min, |p| p.0) - OUTER,
                    fold(f32::min, |p| p.1) - OUTER,
                ),
                max: (
                    fold(f32::max, |p| p.0) + OUTER,
                    fold(f32::max, |p| p.1) + OUTER,
                ),
                amber: chamber_amber(site, n as u64, end),
                end,
                points,
            }
        })
        .collect()
}

/// Where the line `points` of a gallery whose floor is at `top` enters the wall, its floor's
/// cell a block into the rock: its first point, half a block apart, that far out of the wall's
/// radius at `top`. The line starts in the shaft and may run along the wall a while, where the
/// wall steps back as fast as it goes out.
fn entry(shape: &Shape, points: &[(f32, f32)], top: i32) -> (f32, f32) {
    let site = &shape.site;
    points
        .windows(2)
        .flat_map(|w| {
            let steps = ((w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) * 2.0).ceil() as i32;
            (0..steps).map(move |k| {
                let t = k as f32 / steps as f32;
                (
                    w[0].0 + t * (w[1].0 - w[0].0),
                    w[0].1 + t * (w[1].1 - w[0].1),
                )
            })
        })
        .find(|&(x, z)| {
            let (dx, dz) = (x - site.x as f32, z - site.z as f32);
            dx.hypot(dz) >= wall_radius(shape, top, dz.atan2(dx)) + 1.0
        })
        .unwrap_or(points[points.len() - 1])
}

/// The amber of the dome of gallery `n`'s chamber, whose floor's centre is `end`: 2 to 4 cells,
/// evenly around, 3 to 6 blocks from its axis, each in the first cell of rock over the dome's
/// air.
fn chamber_amber(site: &Site, n: u64, end: [i32; 3]) -> Vec<[i32; 3]> {
    let h = draw(site, 200 + n);
    let count = 2 + h % 3;
    let phase = (h >> 8 & 0xFFFF) as f32 / 65536.0 * TAU;
    (0..count)
        .map(|k| {
            let angle = phase + k as f32 * TAU / count as f32;
            let out = (3 + (h >> (24 + 4 * k) & 3)) as f32;
            let (dx, dz) = (
                (out * angle.cos()).round() as i32,
                (out * angle.sin()).round() as i32,
            );
            let d2 = dx * dx + dz * dz;
            let up = (1..)
                .find(|&h| d2 + h * h >= CHAMBER_RADIUS * CHAMBER_RADIUS)
                .expect("a dome");
            [end[0] + dx, end[1] + up, end[2] + dz]
        })
        .collect()
}

impl GalleryPlan {
    /// Whether the disc of `radius` around the world point `(x, z)` stays out of the gallery's
    /// plan: its line and its chamber, with their skin.
    pub(crate) fn clear(&self, x: f32, z: f32, radius: f32) -> bool {
        if x + radius < self.min.0
            || x - radius > self.max.0
            || z + radius < self.min.1
            || z - radius > self.max.1
        {
            return true;
        }
        let line = self
            .points
            .windows(2)
            .map(|w| segment_distance((x, z), w[0], w[1]))
            .fold(f32::INFINITY, f32::min);
        let chamber = (x - self.end[0] as f32).hypot(z - self.end[2] as f32);
        line >= radius + HALF_WIDTH + GALLERY_SKIN as f32 && chamber >= radius + OUTER
    }
}

/// The 12 galleries, one behind each ledge's place, in the order of the cradles.
pub fn galleries(shape: &Shape) -> Vec<Gallery> {
    shape
        .plan
        .galleries
        .iter()
        .map(|g| Gallery {
            mouth: [g.mouth.0.round() as i32, g.top, g.mouth.1.round() as i32],
            end: g.end,
        })
        .collect()
}

/// A gallery whose plan holds a column: its floor's height, how far the column is from its
/// line, and the square of how far from its chamber's centre.
pub(crate) struct GalleryHit {
    top: i32,
    line: f32,
    chamber: i32,
    /// The y of the amber of its chamber's dome in the column, if any.
    amber: Option<i32>,
}

/// The galleries whose plan holds the column `(x, z)`.
pub(crate) fn gallery_hits(plans: &[GalleryPlan], x: i32, z: i32) -> Vec<GalleryHit> {
    let (px, pz) = (x as f32, z as f32);
    let mut hits = Vec::new();
    for g in plans {
        if px < g.min.0 || px > g.max.0 || pz < g.min.1 || pz > g.max.1 {
            continue;
        }
        let line = g
            .points
            .windows(2)
            .map(|w| segment_distance((px, pz), w[0], w[1]))
            .fold(f32::INFINITY, f32::min);
        let chamber = (x - g.end[0]).pow(2) + (z - g.end[2]).pow(2);
        let outer = CHAMBER_RADIUS + GALLERY_SKIN;
        if line <= HALF_WIDTH + GALLERY_SKIN as f32 || chamber < outer * outer {
            hits.push(GalleryHit {
                top: g.top,
                line,
                chamber,
                amber: g
                    .amber
                    .iter()
                    .find(|a| a[0] == x && a[2] == z)
                    .map(|a| a[1]),
            });
        }
    }
    hits
}

/// How far the point `p` is from the segment from `a` to `b`.
pub(crate) fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, abz) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * abx + (p.1 - a.1) * abz) / (abx * abx + abz * abz)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * abx).hypot(p.1 - a.1 - t * abz)
}

/// Whether the cell at `y` is in a gallery's air: 5 by 5 over its floor, or under the dome of
/// its chamber.
pub(crate) fn gallery_air(hits: &[GalleryHit], y: i32) -> bool {
    hits.iter().any(|g| {
        let h = y - g.top;
        h >= 1
            && (h <= HEIGHT && g.line <= HALF_WIDTH
                || g.chamber + h * h < CHAMBER_RADIUS * CHAMBER_RADIUS)
    })
}

/// The rows where the galleries may put a cell that hides the sky over the shaft's air: the
/// amber of their chambers' domes. Their air is the shaft's, their skin only in the rock.
pub(crate) fn hiding_rows(hits: &[GalleryHit]) -> impl Iterator<Item = (i32, i32)> + '_ {
    hits.iter().filter_map(|g| g.amber.map(|y| (y, y)))
}

/// Whether the cell at `y` is amber in the dome of a gallery's chamber.
pub(crate) fn gallery_amber(hits: &[GalleryHit], y: i32) -> bool {
    hits.iter().any(|g| g.amber == Some(y))
}

/// Whether the cell at `y` is in a gallery's skin, `GALLERY_SKIN` around its air.
pub(crate) fn gallery_skin(hits: &[GalleryHit], y: i32) -> bool {
    hits.iter().any(|g| {
        let h = y - g.top;
        let outer = CHAMBER_RADIUS + GALLERY_SKIN;
        h >= 1 - GALLERY_SKIN
            && (h <= HEIGHT + GALLERY_SKIN && g.line <= HALF_WIDTH + GALLERY_SKIN as f32
                || g.chamber + h.max(0).pow(2) < outer * outer)
    })
}

#[cfg(test)]
mod tests {
    use crate::ledges::tests::reach_from;
    use crate::*;

    #[test]
    fn a_gallery_behind_every_cradle() {
        let all = galleries(tested());
        let cradles = cradles(tested());
        assert_eq!((all.len(), cradles.len()), (12, 12));
        for (gallery, cradle) in all.iter().zip(cradles) {
            let [ex, ey, ez] = gallery.end;
            let r = f64::from(ex.pow(2) + ez.pow(2)).sqrt();
            // the chamber, of radius 9 under 2 blocks of skin, stays in the region
            assert!(r >= 280.0 && ex.abs().max(ez.abs()) <= 309, "{gallery:?}");
            // its dome under `GALLERY_TOP`, its floor a block over the cradle's top
            assert!(ey == cradle.y + 1 && ey + 9 <= GALLERY_TOP, "{gallery:?}");
            // walked from the cradle's grass, halfway out of the wall on the ledge's ray
            let wall = wall_radius(tested(), cradle.y, cradle.angle);
            let t = wall - cradle.out / 2.0;
            let (x, z) = (
                (t * cradle.angle.cos()).round() as i32,
                (t * cradle.angle.sin()).round() as i32,
            );
            let walked = reach_from((x, cradle.y, z), |x, y, z| {
                (ey - 2..=ey + 1).contains(&y) && x.abs().max(z.abs()) <= REACH
            });
            assert!(
                walked.contains(&(ex, ey, ez)),
                "{gallery:?}: not reached from ({x}, {}, {z}) on {cradle:?}",
                cradle.y
            );
        }
        // no air of the woods out of the shaft's wall over `GALLERY_TOP`: the galleries' is
        // all under it (the Vire's headroom is cut in the wall there)
        for x in (-320..=320).step_by(3) {
            for z in (-320..=320).step_by(3) {
                let c = column(tested(), x, z, TEST_GROUND);
                for y in GALLERY_TOP + 1..0 {
                    if c.r >= c.radius(y) && !crate::traces::in_headroom(&c, y) {
                        assert_ne!(c.cell(y), Cell::Air, "({x}, {y}, {z})");
                    }
                }
            }
        }
    }
}
