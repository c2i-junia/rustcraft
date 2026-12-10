//! Where a vehicle is drawn: its motions as the server sent them, at the world rate, and its
//! pose at any time between them. Its centre of mass follows a Hermite curve through the
//! samples (positions and velocities), so that a vehicle turning drifts round the curve rather
//! than along its chords; its rotation is slerped. Past the last sample it goes on with its
//! velocity and its spin for a moment (`MAX_EXTRAPOLATION_TICKS`), then waits.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use shared::messages::vehicle::VehicleMotion;
use shared::vehicles::{Vehicle, VehicleId, VehiclePose};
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
        }
    }

    /// Takes the motion of the tick `tick`; one older than the newest is dropped.
    pub fn push(&mut self, sample: Sample) {
        if self
            .samples
            .back()
            .is_some_and(|last| last.tick >= sample.tick)
        {
            return;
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
        let (a, b) = (&self.samples[index - 1], &self.samples[index]);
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

    pub fn push(&mut self, id: VehicleId, tick: u64, motion: &VehicleMotion, vehicle: &Vehicle) {
        let track = self.tracks.entry(id).or_insert_with(|| Track::new(vehicle));
        track.push(Sample {
            tick,
            origin: motion.translation,
            rotation: motion.pose().rotation,
            velocity: motion.velocity(),
            spin: motion.spin(),
        });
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
            track.push(Sample {
                tick,
                origin: velocity * tick as f32 / 60.0,
                rotation: Quat::IDENTITY,
                velocity,
                spin: Vec3::ZERO,
            });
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
            track.push(Sample {
                tick: k * 3,
                // the origin goes round the centre of mass
                origin: centre - rotation * centre,
                rotation,
                velocity: Vec3::ZERO,
                spin: Vec3::Y * 4.0,
            });
        }
        let state = track.state_at(Some(4.0)).unwrap();
        assert!(state.pose.to_world(centre).abs_diff_eq(centre, 1e-4));
    }

    #[test]
    fn a_vehicle_whose_motions_stop_coming_waits_after_a_moment() {
        let mut track = track();
        track.push(Sample {
            tick: 0,
            origin: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            velocity: Vec3::X * 10.0,
            spin: Vec3::ZERO,
        });
        let soon = track.state_at(Some(6.0)).unwrap().pose.translation.x;
        let later = track.state_at(Some(600.0)).unwrap().pose.translation.x;
        let longer = track.state_at(Some(6000.0)).unwrap().pose.translation.x;
        assert!(soon > 0.0 && later > soon);
        assert_eq!(later, longer, "it stops going on");
    }
}
