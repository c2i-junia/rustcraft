//! The arcs of the Tesla coils (`PowerMsg::Arc`): a jagged violet-white bolt from the top of a
//! coil to the mob it struck, shown `ARC_SECONDS` and fading, drawn by the pass of the
//! lightning (`lightning::render`) with the shape of its channels (`lightning::bolt`).

use bevy::prelude::*;

use crate::world::lightning::bolt::{channel, BoltRng};
use crate::world::lightning::render::{BoltVertex, FIRST, LAST};

/// How long an arc is seen, in seconds.
pub const ARC_SECONDS: f32 = 0.25;
/// The width of the hot core of an arc, in blocks: a thread beside the channel of a bolt.
const ARC_WIDTH: f32 = 0.06;
/// How bright an arc is as it strikes, as a part of a bolt's main channel.
const ARC_BRIGHTNESS: f32 = 0.6;

/// An arc being seen: the points of its channel, from the coil to the mob.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveArc {
    pub points: Vec<Vec3>,
    /// Seconds since it struck.
    pub age: f32,
}

/// The arcs being seen.
#[derive(Resource, Default, Debug)]
pub struct Arcs(pub Vec<LiveArc>);

/// How bright an arc `age` seconds old is drawn, from 1 as it strikes to 0 at `ARC_SECONDS`:
/// slowly at first, then quickly.
pub fn arc_brightness(age: f32) -> f32 {
    if !(0.0..ARC_SECONDS).contains(&age) {
        return 0.0;
    }
    let part = age / ARC_SECONDS;
    1.0 - part * part
}

impl Arcs {
    /// An arc struck from `from` to `to`, jagged as a bolt's channel, its shape drawn from its
    /// ends.
    pub fn strike(&mut self, from: Vec3, to: Vec3) {
        let seed = [from, to]
            .iter()
            .flat_map(|point| point.to_array())
            .fold(0u32, |seed, value| seed.rotate_left(5) ^ value.to_bits());
        let points = channel(&mut BoltRng::new(seed), from, to);
        self.0.push(LiveArc { points, age: 0.0 });
    }

    /// `seconds` later: the arcs `ARC_SECONDS` old are gone.
    pub fn advance(&mut self, seconds: f32) {
        for arc in &mut self.0 {
            arc.age += seconds;
        }
        self.0.retain(|arc| arc.age < ARC_SECONDS);
    }
}

/// The points the lightning pass draws for `arcs`: each its own channel, rooted at the coil.
pub fn arc_vertices(arcs: &Arcs) -> Vec<BoltVertex> {
    let mut vertices = Vec::new();
    for arc in &arcs.0 {
        let brightness = arc_brightness(arc.age) * ARC_BRIGHTNESS;
        if brightness <= 0.0 || arc.points.len() < 2 {
            continue;
        }
        let last = arc.points.len() - 1;
        let root = arc.points[0].xz();
        vertices.extend(
            arc.points
                .iter()
                .enumerate()
                .map(|(i, &position)| BoltVertex {
                    position,
                    width: ARC_WIDTH,
                    brightness,
                    ends: if i == 0 { FIRST } else { 0 } | if i == last { LAST } else { 0 },
                    root,
                }),
        );
    }
    vertices
}

/// Ages the arcs, and forgets those over.
pub fn age_arcs(time: Res<Time>, mut arcs: ResMut<Arcs>) {
    if !arcs.0.is_empty() {
        arcs.advance(time.delta_secs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_fades_after_its_time() {
        assert!(arc_brightness(0.0) > 0.0);
        let mut last = arc_brightness(0.0);
        for step in 1..=10 {
            let now = arc_brightness(ARC_SECONDS * step as f32 / 10.0);
            assert!(now <= last, "it only fades");
            last = now;
        }
        assert_eq!(arc_brightness(ARC_SECONDS), 0.0);

        let mut arcs = Arcs::default();
        let (from, to) = (Vec3::new(0.5, 1.9, 0.5), Vec3::new(4.5, 1.3, 0.5));
        arcs.strike(from, to);
        let drawn = arc_vertices(&arcs);
        // one channel from the coil to the mob
        assert!(drawn.len() >= 2);
        assert_eq!(drawn[0].position, from);
        assert_eq!(drawn.last().unwrap().position, to);
        assert_eq!(drawn[0].ends & FIRST, FIRST);
        assert_eq!(drawn.last().unwrap().ends & LAST, LAST);
        assert!(drawn.iter().all(|vertex| vertex.brightness > 0.0));

        arcs.advance(ARC_SECONDS / 2.0);
        assert_eq!(arcs.0.len(), 1);
        arcs.advance(ARC_SECONDS / 2.0);
        assert!(arcs.0.is_empty(), "gone after its time");
        assert!(arc_vertices(&arcs).is_empty());
    }
}
