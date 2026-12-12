//! Where a vehicle is drawn: its motions as the server sent them, at the world rate, and its
//! pose at any time between them. Its centre of mass follows a Hermite curve through the
//! samples (positions and velocities), so that a vehicle turning drifts round the curve rather
//! than along its chords; its rotation is slerped. Past the last sample it goes on with its
//! velocity and its spin for a moment (`MAX_EXTRAPOLATION_TICKS`), then waits.
//!
//! Two samples on either side of a crossing between two frames of the solar system
//! (`world::solar`) are far apart in the map: the curve goes to the later one brought back into
//! the frame of the earlier, then the vehicle is drawn in the new frame from that sample on.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use shared::messages::vehicle::VehicleMotion;
use shared::vehicles::{Vehicle, VehicleId, VehiclePose};
use shared::world::solar::{Crossing, PlanetClock, Solar};
use shared::REALTIME_TICKS_PER_SECOND;

/// How many samples a track keeps: a second of them at the world rate.
const MAX_SAMPLES: usize = 24;
/// How far past its last sample a vehicle is drawn going on, in real-time ticks.
const MAX_EXTRAPOLATION_TICKS: f64 = 15.0;

/// A motion of a vehicle, at a real-time tick of the server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub tick: u64,
    /// The world position of the grid's origin.
    pub origin: Vec3,
    pub rotation: Quat,
    /// The velocity of the centre of mass, and the spin.
    pub velocity: Vec3,
    pub spin: Vec3,
    /// The crossing that led here from the frame of the sample before, and how many led to this
    /// one since the track started.
    crossed: Option<Crossing>,
    crossings: u32,
}

impl Sample {
    pub fn new(tick: u64, pose: VehiclePose, velocity: Vec3, spin: Vec3) -> Self {
        Self {
            tick,
            origin: pose.translation,
            rotation: pose.rotation,
            velocity,
            spin,
            crossed: None,
            crossings: 0,
        }
    }

    /// The sample in the frame of the one before.
    fn before_its_crossing(&self) -> Self {
        let Some(back) = self.crossed.map(|crossing| crossing.inverse()) else {
            return *self;
        };
        Self {
            origin: back.point(self.origin),
            rotation: back.turn * self.rotation,
            velocity: back.velocity(self.velocity),
            spin: back.turn * self.spin,
            crossed: None,
            ..*self
        }
    }
}

/// Where a vehicle is and how it moves, at a time drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub pose: VehiclePose,
    pub velocity: Vec3,
    pub spin: Vec3,
}

/// The samples of a vehicle.
#[derive(Clone, Debug, Default)]
pub struct Track {
    samples: VecDeque<Sample>,
    /// The centre of mass in grid coordinates, which the curve runs through.
    centre: Vec3,
    /// Where it was told it was before any motion: where it rests.
    first: Option<State>,
    /// The crossings of the sample last drawn from (`Sample::crossings`).
    drawn: u32,
}

impl Track {
    fn new(vehicle: &Vehicle) -> Self {
        Self {
            samples: VecDeque::new(),
            centre: vehicle.mass().centre,
            first: Some(State {
                pose: vehicle.pose,
                velocity: vehicle.velocity,
                spin: vehicle.spin,
            }),
            drawn: 0,
        }
    }

    /// Takes the motion of the tick `tick`; one older than the newest is dropped. One in another
    /// frame of the solar system of `space` than the one before is joined to it by the crossing
    /// that leads there, or the track starts again from it: the vehicle was put there.
    pub fn push(&mut self, mut sample: Sample, space: Option<(&Solar, PlanetClock)>) {
        if let Some(last) = self.samples.back() {
            if last.tick >= sample.tick {
                return;
            }
            sample.crossings = last.crossings;
            let (before, after) = (self.com(last), self.com(&sample));
            let space = space.filter(|(solar, _)| solar.frame_of(before) != solar.frame_of(after));
            if let Some((solar, clock)) = space {
                let seconds = (sample.tick - last.tick) as f32 / REALTIME_TICKS_PER_SECOND as f32;
                let about = before + last.velocity * seconds;
                let time = clock.at(sample.tick as f64);
                sample.crossed = solar.crossing_between(about, after, time, clock.is_running());
                if sample.crossed.is_some() {
                    sample.crossings += 1;
                } else {
                    self.samples.clear();
                }
            }
        }
        self.samples.push_back(sample);
        while self.samples.len() > MAX_SAMPLES {
            self.samples.pop_front();
        }
    }

    fn com(&self, sample: &Sample) -> Vec3 {
        sample.origin + sample.rotation * self.centre
    }

    fn state_of(&self, com: Vec3, rotation: Quat, velocity: Vec3, spin: Vec3) -> State {
        State {
            pose: VehiclePose {
                translation: com - rotation * self.centre,
                rotation,
            },
            velocity,
            spin,
        }
    }

    /// The crossings the vehicle drawn at the tick `tick` made since it was last drawn, in
    /// order.
    pub fn crossings_to(&mut self, tick: Option<f64>) -> Vec<Crossing> {
        let reached = self
            .samples
            .iter()
            .rev()
            .find(|sample| tick.is_none_or(|tick| sample.tick as f64 <= tick))
            .or(self.samples.front())
            .map_or(0, |sample| sample.crossings);
        let last = self.drawn;
        // the time drawn may step back a little: it is drawn crossed once
        self.drawn = reached.max(last);
        self.samples
            .iter()
            .filter(|sample| sample.crossings > last && sample.crossings <= reached)
            .filter_map(|sample| sample.crossed)
            .collect()
    }

    /// The state at the real-time tick `tick`, fractional; the newest without a time.
    pub fn state_at(&self, tick: Option<f64>) -> Option<State> {
        let (Some(first), Some(last)) = (self.samples.front(), self.samples.back()) else {
            return self.first;
        };
        let at = |sample: &Sample| {
            self.state_of(
                self.com(sample),
                sample.rotation,
                sample.velocity,
                sample.spin,
            )
        };
        let Some(tick) = tick else {
            return Some(at(last));
        };
        if tick <= first.tick as f64 {
            return Some(at(first));
        }
        if tick >= last.tick as f64 {
            let ahead = (tick - last.tick as f64).min(MAX_EXTRAPOLATION_TICKS);
            let seconds = (ahead / REALTIME_TICKS_PER_SECOND as f64) as f32;
            let com = self.com(last) + last.velocity * seconds;
            let rotation =
                (Quat::from_scaled_axis(last.spin * seconds) * last.rotation).normalize();
            return Some(self.state_of(com, rotation, last.velocity, last.spin));
        }
        let index = self.samples.iter().position(|s| s.tick as f64 > tick)?;
        let (a, b) = (
            &self.samples[index - 1],
            &self.samples[index].before_its_crossing(),
        );
        let span = (b.tick - a.tick) as f64;
        let s = ((tick - a.tick as f64) / span) as f32;
        let dt = (span / REALTIME_TICKS_PER_SECOND as f64) as f32;
        let (p0, p1) = (self.com(a), self.com(b));
        let (s2, s3) = (s * s, s * s * s);
        let com = p0 * (2.0 * s3 - 3.0 * s2 + 1.0)
            + a.velocity * dt * (s3 - 2.0 * s2 + s)
            + p1 * (-2.0 * s3 + 3.0 * s2)
            + b.velocity * dt * (s3 - s2);
        let rotation = a.rotation.slerp(b.rotation, s).normalize();
        Some(self.state_of(
            com,
            rotation,
            a.velocity.lerp(b.velocity, s),
            a.spin.lerp(b.spin, s),
        ))
    }
}

/// The tracks of the vehicles in view.
#[derive(Resource, Default, Debug)]
pub struct VehicleTracks {
    tracks: HashMap<VehicleId, Track>,
}

impl VehicleTracks {
    /// Starts the track of a vehicle told of, where it is.
    pub fn start(&mut self, id: VehicleId, vehicle: &Vehicle) {
        self.tracks.insert(id, Track::new(vehicle));
    }

    /// Follows the new centre of mass of a vehicle whose blocks changed.
    pub fn reweigh(&mut self, id: VehicleId, vehicle: &Vehicle) {
        if let Some(track) = self.tracks.get_mut(&id) {
            track.centre = vehicle.mass().centre;
        }
    }

    /// Takes a motion of `vehicle`, in the solar system of `space`.
    pub fn push(
        &mut self,
        id: VehicleId,
        tick: u64,
        motion: &VehicleMotion,
        vehicle: &Vehicle,
        space: Option<(&Solar, PlanetClock)>,
    ) {
        let track = self.tracks.entry(id).or_insert_with(|| Track::new(vehicle));
        let sample = Sample::new(tick, motion.pose(), motion.velocity(), motion.spin());
        track.push(sample, space);
    }

    /// The crossings the vehicle `id` drawn at `tick` made since it was last drawn
    /// (`Track::crossings_to`).
    pub fn crossings_to(&mut self, id: VehicleId, tick: Option<f64>) -> Vec<Crossing> {
        self.tracks
            .get_mut(&id)
            .map(|track| track.crossings_to(tick))
            .unwrap_or_default()
    }

    pub fn remove(&mut self, id: VehicleId) {
        self.tracks.remove(&id);
    }

    /// The state of the vehicle `id` at the real-time tick `tick`.
    pub fn state_at(&self, id: VehicleId, tick: Option<f64>, _vehicle: &Vehicle) -> Option<State> {
        self.tracks.get(&id)?.state_at(tick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, BlockId};

    fn track() -> Track {
        let vehicle = Vehicle::from_blocks(
            [
                (
                    IVec3::ZERO,
                    BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
                ),
                (
                    IVec3::new(3, 0, 0),
                    BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
                ),
            ],
            VehiclePose::default(),
        );
        Track::new(&vehicle)
    }

    #[test]
    fn a_vehicle_going_straight_is_drawn_on_its_line_between_its_motions() {
        let mut track = track();
        let velocity = Vec3::new(6.0, 0.0, -3.0);
        for k in 0..4u64 {
            let tick = k * 3;
            let pose = VehiclePose::at(velocity * tick as f32 / 60.0);
            track.push(Sample::new(tick, pose, velocity, Vec3::ZERO), None);
        }
        for tick in [1.0, 4.5, 7.25] {
            let state = track.state_at(Some(tick)).unwrap();
            let expected = velocity * tick as f32 / 60.0;
            assert!(
                state.pose.translation.abs_diff_eq(expected, 1e-4),
                "{tick}: {} for {expected}",
                state.pose.translation
            );
        }
    }

    #[test]
    fn a_vehicle_spinning_on_the_spot_keeps_its_centre_of_mass_still() {
        let mut track = track();
        let centre = Vec3::new(2.0, 0.5, 0.5);
        for k in 0..3u64 {
            let rotation = Quat::from_rotation_y(0.2 * k as f32);
            let pose = VehiclePose {
                // the origin goes round the centre of mass
                translation: centre - rotation * centre,
                rotation,
            };
            track.push(Sample::new(k * 3, pose, Vec3::ZERO, Vec3::Y * 4.0), None);
        }
        let state = track.state_at(Some(4.0)).unwrap();
        assert!(state.pose.to_world(centre).abs_diff_eq(centre, 1e-4));
    }

    #[test]
    fn a_vehicle_whose_motions_stop_coming_waits_after_a_moment() {
        let mut track = track();
        let pose = VehiclePose::default();
        track.push(Sample::new(0, pose, Vec3::X * 10.0, Vec3::ZERO), None);
        let soon = track.state_at(Some(6.0)).unwrap().pose.translation.x;
        let later = track.state_at(Some(600.0)).unwrap().pose.translation.x;
        let longer = track.state_at(Some(6000.0)).unwrap().pose.translation.x;
        assert!(soon > 0.0 && later > soon);
        assert_eq!(later, longer, "it stops going on");
    }

    /// The bug caught: a ship crossing into another frame of the solar system drawn sliding
    /// across the thousands of blocks between its two places of the map, or jerking against the
    /// planets around it.
    #[test]
    fn a_vehicle_crossing_to_another_frame_is_drawn_going_on_smoothly_in_space() {
        let solar = shared::world::solar::test_system();
        let clock = PlanetClock::running(9000, 0);
        let time = |tick: f64| clock.at(tick);
        let moon = &solar.planets[0];
        let delta = 1.0 / 60.0;
        let starts = [
            // up out of the world
            (Vec3::new(700.0, 1612.0, 500.0), Vec3::new(10.0, 60.0, -5.0)),
            // toward the moon
            (
                solar.place(moon, time(0.0)) + Vec3::X * (moon.domain() + 6.0),
                Vec3::new(-110.0, 0.0, 10.0),
            ),
            // back to the Earth, from its side
            (
                solar.centre + Vec3::new(0.8, -0.2, 0.5).normalize() * 3144.0,
                Vec3::new(0.8, -0.2, 0.5).normalize() * -60.0,
            ),
        ];
        for (start, start_velocity) in starts {
            let mut track = track();
            let mut anchor = IVec2::ZERO;
            let (mut at, mut velocity) = (start, start_velocity);
            let mut rotation = Quat::from_rotation_y(0.3);
            for tick in 0..30u64 {
                at += velocity * delta;
                if let Some(crossing) = solar.crossing(at, time(tick as f64), true, &mut anchor) {
                    at = crossing.point(at);
                    velocity = crossing.velocity(velocity);
                    rotation = crossing.turn * rotation;
                }
                if tick % 3 == 0 {
                    let pose = VehiclePose {
                        translation: at - rotation * track.centre,
                        rotation,
                    };
                    let sample = Sample::new(tick, pose, velocity, Vec3::ZERO);
                    track.push(sample, Some((&solar, clock)));
                }
            }
            // where it is and how it is turned, in space
            let mut crossings = 0;
            let mut last: Option<(Vec3, Vec3)> = None;
            for step in 0..270 {
                let tick = f64::from(step) / 10.0;
                let made = track.crossings_to(Some(tick));
                let state = track.state_at(Some(tick)).unwrap();
                let com = state.pose.to_world(track.centre);
                crossings += made.len();
                let view = solar.view(com, time(tick), anchor);
                let heading = view.turn * (state.pose.rotation * Vec3::NEG_Z);
                if let Some((before, ahead)) = last {
                    let moved = before.distance(view.at);
                    assert!(moved < 0.5, "it jumps by {moved} at {tick} from {start}");
                    assert!(heading.distance(ahead) < 0.02, "it turns at {tick}");
                }
                last = Some((view.at, heading));
            }
            assert_eq!(crossings, 1, "from {start}");
        }
    }
}
