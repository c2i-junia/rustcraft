//! The tornado: a path drawn from the seed, and the wind of a Rankine vortex along it.
//!
//! The storm comes along a straight line during the omen, touches down at the spec's origin when
//! the funnel starts to come down (the start of `Rise`), then wanders: its heading drifts by
//! slow sines drawn from the seed and its speed with them, between 4 and 8 blocks per second.
//! The path ignores the land (the land does not exist on every side the same), and the ground
//! height of its wind is the origin's.

use bevy::math::{Vec2, Vec3};

use super::{DisasterSpec, Phase};

/// The seconds between two points of a path.
const PATH_STEP: f32 = 1.0;
/// The sub-steps the path is integrated with between two of its points.
const PATH_SUBSTEPS: usize = 4;

/// The radius of the core, in blocks: where the wind turns fastest.
pub fn core_radius(spec: &DisasterSpec) -> f32 {
    6.0 + 3.0 * f32::from(spec.power)
}

/// The fastest the wind turns, at the core's edge, in blocks per second.
pub fn peak_speed(spec: &DisasterSpec) -> f32 {
    20.0 + 12.0 * f32::from(spec.power)
}

/// How far from the centre the wind can tear blocks off, in blocks.
pub fn damage_radius(spec: &DisasterSpec) -> f32 {
    core_radius(spec) * 1.6
}

/// The height under which the air flows in toward the funnel along the ground, in blocks.
const INFLOW_HEIGHT: f32 = 20.0;
/// Where the updraft stops lifting, in blocks above the ground: the debris falls out there.
const UPDRAFT_TOP: f32 = 70.0;

/// The path of a tornado: its centre on the ground every `PATH_STEP` seconds of its life.
#[derive(Debug, Clone, PartialEq)]
pub struct TornadoPath {
    points: Vec<Vec2>,
}

impl TornadoPath {
    pub fn of(spec: &DisasterSpec) -> Self {
        let touchdown = spec.phase_start(Phase::Rise);
        let total = spec.total();
        let base_speed = 4.0 + 4.0 * spec.unit(1);
        let heading = spec.heading.normalize_or(Vec2::X);
        let base_angle = heading.y.atan2(heading.x);
        let (phase_a, phase_b, phase_c) = (
            spec.unit(2) * std::f32::consts::TAU,
            spec.unit(3) * std::f32::consts::TAU,
            spec.unit(4) * std::f32::consts::TAU,
        );
        let origin = Vec2::new(spec.origin.x as f32 + 0.5, spec.origin.z as f32 + 0.5);
        let count = (total / PATH_STEP).ceil() as usize + 2;
        let first = (touchdown / PATH_STEP).floor() as usize;
        let mut points = vec![origin; count];
        // before the touchdown: a straight line toward the origin
        for (index, point) in points.iter_mut().enumerate().take(first) {
            let before = touchdown - index as f32 * PATH_STEP;
            *point = origin - heading * base_speed * before;
        }
        // after: a wandering walk
        let mut position = origin;
        let dt = PATH_STEP / PATH_SUBSTEPS as f32;
        for (index, point) in points.iter_mut().enumerate().take(count).skip(first) {
            *point = position;
            for sub in 0..PATH_SUBSTEPS {
                let t = (index - first) as f32 * PATH_STEP + sub as f32 * dt;
                let angle = base_angle
                    + 0.35 * (0.045 * t + phase_a).sin()
                    + 0.2 * (0.12 * t + phase_b).sin();
                let speed = base_speed * (1.0 + 0.25 * (0.08 * t + phase_c).sin());
                position += Vec2::new(angle.cos(), angle.sin()) * speed * dt;
            }
        }
        Self { points }
    }

    /// The centre at `seconds` since the disaster started.
    pub fn centre(&self, seconds: f32) -> Vec2 {
        let at = (seconds / PATH_STEP).max(0.0);
        let index = (at.floor() as usize).min(self.points.len() - 2);
        let fraction = (at - index as f32).min(1.0);
        self.points[index].lerp(self.points[index + 1], fraction)
    }

    /// The way the centre moves at `seconds`, in blocks per second.
    pub fn velocity(&self, seconds: f32) -> Vec2 {
        (self.centre(seconds + 0.5) - self.centre(seconds - 0.5)) / 1.0
    }

    /// The shortest distance from `point` to the path, over its whole life.
    pub fn distance_to(&self, point: Vec2) -> f32 {
        self.points
            .windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let along = b - a;
                let t = if along.length_squared() > 0.0 {
                    ((point - a).dot(along) / along.length_squared()).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                point.distance(a + along * t)
            })
            .fold(f32::INFINITY, f32::min)
    }

    pub fn points(&self) -> &[Vec2] {
        &self.points
    }
}

/// How strong the vortex is at `seconds`, from 0 to 1, and how wide relative to its core
/// radius: it spins up during the rise, holds at the peak, and thins as it ropes out.
pub fn strength(spec: &DisasterSpec, seconds: f32) -> (f32, f32) {
    match spec.phase_at(seconds) {
        Some((Phase::Omen, progress)) => (0.12 * progress, 1.4),
        Some((Phase::Rise, progress)) => (smoothstep(progress).max(0.12), 1.4 - 0.4 * progress),
        Some((Phase::Peak, _)) => (1.0, 1.0),
        Some((Phase::Wane, progress)) => (1.0 - 0.75 * progress, 1.0 - 0.6 * progress),
        Some((Phase::Scar, progress)) => (0.25 * (1.0 - progress), 0.4),
        None => (0.0, 0.4),
    }
}

/// Whether the funnel touches the ground at `seconds`: from the end of the rise to the end of
/// the wane. Only then does the wind tear blocks.
pub fn touching(spec: &DisasterSpec, seconds: f32) -> bool {
    matches!(
        spec.phase_at(seconds),
        Some((Phase::Peak | Phase::Wane, _)) | Some((Phase::Rise, 0.7..))
    )
}

/// The wind of the tornado at `pos` at `seconds` since it started, in blocks per second: a
/// Rankine vortex turning counterclockwise seen from above (speed growing linearly to the core
/// radius, then falling as its inverse), air flowing in along the ground, rising in and around
/// the core, and carried along with the storm.
pub fn wind(spec: &DisasterSpec, path: &TornadoPath, pos: Vec3, seconds: f32) -> Vec3 {
    let (strength, width) = strength(spec, seconds);
    if strength <= 0.0 {
        return Vec3::ZERO;
    }
    let core = core_radius(spec) * width;
    let centre = path.centre(seconds);
    let offset = Vec2::new(pos.x, pos.z) - centre;
    let distance_sq = offset.length_squared();
    let reach = core * 8.0;
    if distance_sq > reach * reach {
        return Vec3::ZERO;
    }
    let distance = distance_sq.sqrt().max(0.01);
    let peak = peak_speed(spec) * strength;
    let tangential = if distance < core {
        peak * distance / core
    } else {
        peak * core / distance
    };
    // fade to nothing at the reach so that the field has no edge
    let fade = 1.0 - smoothstep(((distance / reach) - 0.6) / 0.4);
    let outward = offset / distance;
    let around = Vec2::new(-outward.y, outward.x);
    let height = pos.y - spec.origin.y as f32;
    let low = (1.0 - height / INFLOW_HEIGHT).clamp(0.0, 1.0);
    let inflow = if distance > core * 0.5 {
        0.45 * tangential * low
    } else {
        0.0
    };
    let ratio = distance / (core * 1.3);
    let lift_height = ((height + 3.0) / 10.0).clamp(0.0, 1.0)
        * (1.0 - ((height - UPDRAFT_TOP * 0.6) / (UPDRAFT_TOP * 0.4)).clamp(0.0, 1.0));
    let updraft = 0.6 * peak * (-ratio * ratio).exp() * lift_height;
    let travel = path.velocity(seconds) * strength;
    let horizontal = (around * tangential - outward * inflow) * fade + travel;
    Vec3::new(horizontal.x, updraft * fade, horizontal.y)
}

fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::tests::spec;
    use crate::world::disasters::DisasterKind;

    fn at_peak() -> (DisasterSpec, TornadoPath, f32) {
        let spec = spec(DisasterKind::Tornado, 3);
        let path = TornadoPath::of(&spec);
        let seconds = spec.phase_start(Phase::Peak) + 10.0;
        (spec, path, seconds)
    }

    fn ground_wind(distance: f32) -> f32 {
        let (spec, path, seconds) = at_peak();
        let centre = path.centre(seconds);
        let pos = Vec3::new(centre.x + distance, spec.origin.y as f32 + 30.0, centre.y);
        let travel = path.velocity(seconds);
        let wind = wind(&spec, &path, pos, seconds) - Vec3::new(travel.x, 0.0, travel.y);
        Vec2::new(wind.x, wind.z).length()
    }

    #[test]
    fn the_wind_turns_fastest_at_the_core_radius_and_falls_outside() {
        let (spec, _, _) = at_peak();
        let core = core_radius(&spec);
        let at_core = ground_wind(core);
        assert!(at_core > ground_wind(core * 0.3));
        assert!(at_core > ground_wind(core * 2.0));
        assert!(ground_wind(core * 2.0) > ground_wind(core * 4.0));
    }

    #[test]
    fn the_air_flows_in_along_the_ground() {
        let (spec, path, seconds) = at_peak();
        let centre = path.centre(seconds);
        let core = core_radius(&spec);
        let pos = Vec3::new(centre.x + core * 2.0, spec.origin.y as f32 + 1.0, centre.y);
        let travel = path.velocity(seconds);
        let wind = wind(&spec, &path, pos, seconds) - Vec3::new(travel.x, 0.0, travel.y);
        assert!(
            wind.x < 0.0,
            "the wind at the ground does not flow in: {wind}"
        );
    }

    #[test]
    fn the_core_lifts() {
        let (spec, path, seconds) = at_peak();
        let centre = path.centre(seconds);
        let pos = Vec3::new(centre.x, spec.origin.y as f32 + 10.0, centre.y);
        assert!(wind(&spec, &path, pos, seconds).y > 0.0);
    }

    #[test]
    fn the_same_seed_draws_the_same_path_and_another_seed_another() {
        let spec = spec(DisasterKind::Tornado, 3);
        assert_eq!(TornadoPath::of(&spec), TornadoPath::of(&spec));
        let other = DisasterSpec { seed: 7, ..spec };
        assert_ne!(TornadoPath::of(&spec), TornadoPath::of(&other));
    }

    #[test]
    fn the_tornado_touches_down_at_its_origin_and_travels_its_heading() {
        let spec = spec(DisasterKind::Tornado, 3);
        let path = TornadoPath::of(&spec);
        let touchdown = path.centre(spec.phase_start(Phase::Rise));
        let origin = Vec2::new(spec.origin.x as f32 + 0.5, spec.origin.z as f32 + 0.5);
        assert!(touchdown.distance(origin) < 1.0);
        let later = path.centre(spec.phase_start(Phase::Peak) + 20.0);
        assert!((later - touchdown).dot(spec.heading) > 0.0);
    }

    #[test]
    fn no_wind_before_it_starts_or_after_it_ends() {
        let spec = spec(DisasterKind::Tornado, 3);
        let path = TornadoPath::of(&spec);
        let centre = path.centre(spec.total() + 5.0);
        let pos = Vec3::new(centre.x + 5.0, spec.origin.y as f32 + 2.0, centre.y);
        assert_eq!(wind(&spec, &path, pos, spec.total() + 5.0), Vec3::ZERO);
    }
}
