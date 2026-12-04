//! Wind rivers: long tubes of moving air high in the sky, which carry the gliders along them
//! (`players::wings::ride_wind`). They are placed by the seed of the world alone, a pure function
//! of it and of the position, with no time and no randomness at run time, so that the client
//! (prediction, streaks, sound) and the server find the very same rivers. Their geometry is
//! made of arithmetic and square roots only, as the rest of the movement simulation.
//!
//! The sky is cut into regions of `REGION` blocks; each holds one or two rivers, a chain of
//! `SEGMENTS` straight pieces of `SEGMENT_LENGTH` blocks, each turned a little from the one
//! before, between `RIVER_LOW` and `RIVER_HIGH`, around the height of the clouds. A river starts
//! inside its region, far enough from its edges that it reaches no region but the next ones:
//! a lookup checks at most the four regions around a point, each river first by its box.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// The side of a region of the sky, in blocks.
pub const REGION: i32 = 512;
/// How far from the edges of its region a river starts, in blocks.
const START_MARGIN: f32 = 64.0;
/// How many straight pieces a river is made of, and how long each is, in blocks: 240 in all.
pub const SEGMENTS: usize = 6;
pub const SEGMENT_LENGTH: f32 = 40.0;
/// The heights the axis of a river keeps between, in blocks: around the clouds (192).
pub const RIVER_LOW: f32 = 176.0;
pub const RIVER_HIGH: f32 = 216.0;
/// The radius of a river, from the thinnest to the widest, in blocks.
pub const RADIUS_MIN: f32 = 5.0;
pub const RADIUS_MAX: f32 = 8.0;
/// The most a piece turns from the one before it, as the share of its length it goes sideways
/// (about 19°), and the most it rises or falls, in blocks.
const TURN: f32 = 0.35;
const CLIMB: f32 = 3.0;
/// How many blocks inside its edge, and from its ends, a river pushes fully: it fades to nothing
/// across them.
const EDGE_FADE: f32 = 2.0;
const END_FADE: f32 = 12.0;
/// The most rivers a region holds.
pub const RIVERS_PER_REGION: usize = 2;

/// The wind rivers of a world: the seed they are placed by. `ChunkMap::wind_rivers`, set by the
/// server and the client from the world's seed when its sky has them (not in a void world).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindRivers {
    seed: u32,
}

/// A river: its axis, a chain of points of the world the air flows along from the first to the
/// last, and its radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindRiver {
    pub points: [Vec3; SEGMENTS + 1],
    pub radius: f32,
}

/// The air of a river at a point inside it: where it flows (a unit vector), the nearest point of
/// its axis, and how hard it pushes there, from 0 at its edge and ends to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draught {
    pub axis: Vec3,
    pub centre: Vec3,
    pub strength: f32,
}

/// A small generator of numbers from a seed: splitmix64, integers only.
struct Mix(u64);

impl Mix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in [0, 1), exact in an `f32`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A number in [-1, 1).
    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

impl WindRivers {
    pub fn of(seed: u32) -> Self {
        Self { seed }
    }

    /// The rivers that start in the region `region` (its x and z in regions).
    pub fn in_region(&self, region: IVec2) -> [Option<WindRiver>; RIVERS_PER_REGION] {
        let key = (u64::from(self.seed) << 32)
            ^ (region.x as u32 as u64).wrapping_mul(0x632B_E59B_D9B4_E019)
            ^ (region.y as u32 as u64).wrapping_mul(0x8CB9_2BA7_2F3D_8DD7);
        let mut mix = Mix(key);
        let count = 1 + (mix.next() % RIVERS_PER_REGION as u64) as usize;
        std::array::from_fn(|index| (index < count).then(|| river(&mut mix, region)))
    }

    /// The rivers that may come within `reach` blocks of `at` across, by their regions: those
    /// of the regions around it, every river that reaches it among them.
    pub fn near(&self, at: Vec2, reach: f32) -> impl Iterator<Item = WindRiver> + '_ {
        let span = (SEGMENTS as f32 * SEGMENT_LENGTH + RADIUS_MAX + reach) / REGION as f32;
        let low = ((at / REGION as f32) - span).floor().as_ivec2();
        let high = ((at / REGION as f32) + span).floor().as_ivec2();
        (low.x..=high.x)
            .flat_map(move |x| (low.y..=high.y).map(move |z| IVec2::new(x, z)))
            .flat_map(|region| self.in_region(region).into_iter().flatten())
    }

    /// The air of the strongest river `at` is in, if any. Out of the band of heights of the
    /// rivers, nothing is computed; else the regions around, each river by its box first.
    pub fn draught_at(&self, at: Vec3) -> Option<Draught> {
        if at.y < RIVER_LOW - RADIUS_MAX || at.y > RIVER_HIGH + RADIUS_MAX {
            return None;
        }
        let mut strongest: Option<Draught> = None;
        for river in self.near(at.xz(), 0.0) {
            let Some(draught) = river.draught_at(at) else {
                continue;
            };
            if strongest.is_none_or(|best| draught.strength > best.strength) {
                strongest = Some(draught);
            }
        }
        strongest
    }
}

/// A river of `region`, from the numbers of `mix`.
fn river(mix: &mut Mix, region: IVec2) -> WindRiver {
    let inside = REGION as f32 - 2.0 * START_MARGIN;
    let corner = region.as_vec2() * REGION as f32 + START_MARGIN;
    let start = Vec3::new(
        corner.x + mix.unit() * inside,
        RIVER_LOW + mix.unit() * (RIVER_HIGH - RIVER_LOW),
        corner.y + mix.unit() * inside,
    );
    let radius = RADIUS_MIN + mix.unit() * (RADIUS_MAX - RADIUS_MIN);
    let mut heading = Vec2::new(mix.signed(), mix.signed());
    heading = if heading.length_squared() < 0.01 {
        Vec2::X
    } else {
        heading.normalize()
    };
    let mut points = [start; SEGMENTS + 1];
    for k in 1..=SEGMENTS {
        let side = heading.perp() * (mix.signed() * TURN);
        heading = (heading + side).normalize();
        let previous = points[k - 1];
        let y = (previous.y + mix.signed() * CLIMB).clamp(RIVER_LOW, RIVER_HIGH);
        points[k] = Vec3::new(
            previous.x + heading.x * SEGMENT_LENGTH,
            y,
            previous.z + heading.y * SEGMENT_LENGTH,
        );
    }
    WindRiver { points, radius }
}

impl WindRiver {
    /// The box the river fills.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (low, high) = self.points.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(low, high), &point| (low.min(point), high.max(point)),
        );
        (low - self.radius, high + self.radius)
    }

    /// The length of its axis, in blocks.
    pub fn length(&self) -> f32 {
        self.points.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    /// The air of the river at `at`, if it is inside: along the nearest piece of the axis,
    /// fading over `EDGE_FADE` blocks inside its edge and `END_FADE` from its ends.
    pub fn draught_at(&self, at: Vec3) -> Option<Draught> {
        let (low, high) = self.bounds();
        if at.cmplt(low).any() || at.cmpgt(high).any() {
            return None;
        }
        let total = self.length();
        let mut travelled = 0.0;
        let mut best: Option<(f32, Draught)> = None;
        for piece in self.points.windows(2) {
            let (from, to) = (piece[0], piece[1]);
            let length = from.distance(to);
            let axis = (to - from) / length;
            let along = (at - from).dot(axis).clamp(0.0, length);
            let centre = from + axis * along;
            let distance_squared = at.distance_squared(centre);
            if distance_squared <= self.radius * self.radius
                && best.is_none_or(|(nearest, _)| distance_squared < nearest)
            {
                let edge = ((self.radius - distance_squared.sqrt()) / EDGE_FADE).clamp(0.0, 1.0);
                let s = travelled + along;
                let ends = (s / END_FADE).min((total - s) / END_FADE).clamp(0.0, 1.0);
                let draught = Draught {
                    axis,
                    centre,
                    strength: edge * ends,
                };
                best = Some((distance_squared, draught));
            }
            travelled += length;
        }
        best.map(|(_, draught)| draught)
            .filter(|d| d.strength > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rivers_are_a_pure_function_of_the_seed() {
        let (a, b) = (WindRivers::of(42), WindRivers::of(42));
        for x in -3..3 {
            for z in -3..3 {
                let region = IVec2::new(x, z);
                assert_eq!(a.in_region(region), b.in_region(region));
            }
        }
        // Another seed places them elsewhere
        let other = WindRivers::of(43);
        assert_ne!(a.in_region(IVec2::ZERO), other.in_region(IVec2::ZERO));
    }

    #[test]
    fn every_river_stays_in_its_band_and_near_its_region() {
        let rivers = WindRivers::of(7);
        let mut count = 0;
        for x in -8..8 {
            for z in -8..8 {
                let region = IVec2::new(x, z);
                for river in rivers.in_region(region).into_iter().flatten() {
                    count += 1;
                    assert!((RADIUS_MIN..=RADIUS_MAX).contains(&river.radius));
                    for point in river.points {
                        assert!((RIVER_LOW..=RIVER_HIGH).contains(&point.y));
                        // It reaches no region but the next ones
                        let cell = (point.xz() / REGION as f32).floor().as_ivec2();
                        assert!((cell - region).abs().max_element() <= 1, "{point}");
                    }
                    let length = river.length();
                    assert!(length >= SEGMENTS as f32 * SEGMENT_LENGTH - 1e-3);
                    // Gently curving: no piece turns more than about 20° from the one before
                    for w in river.points.windows(3) {
                        let (a, b) = ((w[1] - w[0]).xz(), (w[2] - w[1]).xz());
                        assert!(a.normalize().dot(b.normalize()) > 0.93);
                    }
                }
            }
        }
        // One or two per region
        assert!((256..=512).contains(&count), "{count}");
    }

    #[test]
    fn the_air_flows_along_the_axis_inside_the_river_only() {
        let rivers = WindRivers::of(1);
        let river = rivers.in_region(IVec2::ZERO)[0].unwrap();
        let (from, to) = (river.points[2], river.points[3]);
        let axis = (to - from).normalize();
        let middle = (from + to) / 2.0;
        let draught = rivers.draught_at(middle).unwrap();
        assert!(draught.axis.dot(axis) > 0.999);
        assert!((draught.strength - 1.0).abs() < 1e-6);
        assert!(draught.centre.distance(middle) < 1e-3);
        // Across the axis, a little inside the edge it fades; outside it, nothing
        let across = axis.cross(Vec3::Y).normalize();
        let near_edge = middle + across * (river.radius - 1.0);
        let faded = river.draught_at(near_edge).unwrap();
        assert!(faded.strength > 0.0 && faded.strength < 1.0);
        assert_eq!(
            river.draught_at(middle + across * (river.radius + 0.5)),
            None
        );
        // Far under it, nothing is looked for
        assert_eq!(rivers.draught_at(middle.with_y(64.0)), None);
    }

    #[test]
    fn every_river_is_found_by_a_lookup_from_any_point_of_its_axis() {
        let rivers = WindRivers::of(99);
        for x in -2..2 {
            for z in -2..2 {
                for river in rivers.in_region(IVec2::new(x, z)).into_iter().flatten() {
                    for w in river.points.windows(2) {
                        let at = (w[0] + w[1]) / 2.0;
                        let found = rivers.draught_at(at).expect("in a river");
                        assert!(found.strength > 0.0);
                    }
                }
            }
        }
    }
}
