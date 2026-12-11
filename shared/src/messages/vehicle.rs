//! What the server tells its clients of the vehicles (`docs/rfcs/vehicles.md`, Network).

use std::collections::HashMap;

use bevy::math::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::vehicles::{Controls, Vehicle, VehicleId, VehiclePose};
use crate::world::{BlockData, BlockId, Chunk};

/// The news of a vehicle that are never lost (`STC_GAMEPLAY_CHANNEL`).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum VehicleNews {
    /// A vehicle came into the view of the client, or was made: all of it.
    Spawned(Box<VehicleView>),
    /// Blocks of its grid changed: each cell's new block, `None` for air.
    Blocks {
        id: VehicleId,
        updates: Vec<(IVec3, Option<BlockData>)>,
    },
    /// The vehicle is gone, or left the view of the client.
    Removed(VehicleId),
    /// An impact tore these blocks off the vehicle, their centres where they were in the world:
    /// the client hears the crash and sees the pieces fly. The blocks themselves go as `Blocks`.
    Torn {
        id: VehicleId,
        blocks: Vec<(Vec3, BlockId)>,
    },
}

/// A whole vehicle as a client receives it.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct VehicleView {
    pub id: VehicleId,
    /// The chunks of its grid that hold blocks.
    #[serde(with = "crate::codec::wire_chunks")]
    pub chunks: HashMap<IVec3, Chunk>,
    pub pose: VehiclePose,
    pub velocity: Vec3,
    pub spin: Vec3,
    pub anchored: bool,
    pub fuel: f32,
    pub free_fuel: bool,
    /// The ergol in its tanks (`vehicles::ergol`).
    pub ergol: f32,
    pub gear_held: bool,
    pub chute_open: bool,
    /// How full its batteries are, in hundredths (`Vehicle::charge`).
    pub charge: Option<u8>,
    /// Whether its motors got what they asked (`Vehicle::powered`).
    pub powered: bool,
}

impl VehicleView {
    pub fn of(id: VehicleId, vehicle: &Vehicle) -> Self {
        Self {
            id,
            chunks: vehicle.chunks(),
            pose: vehicle.pose,
            velocity: vehicle.velocity,
            spin: vehicle.spin,
            anchored: vehicle.anchored,
            fuel: vehicle.fuel,
            free_fuel: vehicle.free_fuel,
            ergol: vehicle.ergol(),
            gear_held: vehicle.gear_held,
            chute_open: vehicle.chute_open,
            charge: vehicle.charge,
            powered: vehicle.powered,
        }
    }

    /// The vehicle it shows.
    pub fn vehicle(self) -> Vehicle {
        let mut vehicle = Vehicle::from_chunks(self.chunks, self.pose);
        vehicle.velocity = self.velocity;
        vehicle.spin = self.spin;
        vehicle.anchored = self.anchored;
        vehicle.fuel = self.fuel;
        vehicle.free_fuel = self.free_fuel;
        vehicle.set_ergol(self.ergol);
        vehicle.gear_held = self.gear_held;
        vehicle.chute_open = self.chute_open;
        vehicle.charge = self.charge;
        vehicle.powered = self.powered;
        vehicle
    }
}

/// Where the vehicles in view of the client are at a world tick (unreliable,
/// `STC_SNAPSHOT_CHANNEL`): the newest one wins.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct VehicleMotions {
    /// The real-time tick of the server (`RealtimeTick`).
    pub tick: u64,
    pub motions: Vec<VehicleMotion>,
}

/// A vehicle's pose, velocities and controls, packed.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct VehicleMotion {
    pub id: VehicleId,
    pub translation: Vec3,
    /// The rotation's components in 1/32767.
    pub rotation: [i16; 4],
    /// In 1/64 block per second: up to 512 blocks per second.
    pub velocity: [i16; 3],
    /// In 1/512 radian per second: up to 64 radians per second.
    pub spin: [i16; 3],
    pub controls: [i8; 4],
    /// How hard its jets push each way (`flight::Way`), in 255ths.
    pub throttles: [u8; 6],
    pub anchored: bool,
    /// The fuel in the tank, in whole ticks of a furnace's burning (`fuel::MAX_FUEL` fits).
    pub fuel: u16,
    pub free_fuel: bool,
    /// The ergol in its tanks, in whole units (`vehicles::ergol`).
    pub ergol: u32,
    pub gear_held: bool,
    pub chute_open: bool,
    /// How full its batteries are, in hundredths: none without a battery (`Vehicle::charge`).
    pub charge: Option<u8>,
    /// Whether its electric motors and ion thrusters got at least half of what they asked at
    /// the last world tick (`Vehicle::powered`).
    pub powered: bool,
}

const VELOCITY_STEP: f32 = 64.0;
const SPIN_STEP: f32 = 512.0;

impl VehicleMotion {
    pub fn of(id: VehicleId, vehicle: &Vehicle) -> Self {
        let q = vehicle.pose.rotation.normalize();
        Self {
            id,
            translation: vehicle.pose.translation,
            rotation: [q.x, q.y, q.z, q.w].map(|c| (c.clamp(-1.0, 1.0) * 32767.0).round() as i16),
            velocity: pack(vehicle.velocity, VELOCITY_STEP),
            spin: pack(vehicle.spin, SPIN_STEP),
            controls: vehicle.controls.to_wire(),
            // a push, however small, shows
            throttles: vehicle
                .throttles
                .map(|t| (t.clamp(0.0, 1.0) * 255.0).ceil() as u8),
            anchored: vehicle.anchored,
            fuel: vehicle.fuel.round().clamp(0.0, f32::from(u16::MAX)) as u16,
            free_fuel: vehicle.free_fuel,
            ergol: vehicle.ergol().ceil().max(0.0) as u32,
            gear_held: vehicle.gear_held,
            chute_open: vehicle.chute_open,
            charge: vehicle.charge,
            powered: vehicle.powered,
        }
    }

    pub fn pose(&self) -> VehiclePose {
        let [x, y, z, w] = self.rotation.map(|c| f32::from(c) / 32767.0);
        VehiclePose {
            translation: self.translation,
            rotation: Quat::from_xyzw(x, y, z, w).normalize(),
        }
    }

    pub fn velocity(&self) -> Vec3 {
        unpack(self.velocity, VELOCITY_STEP)
    }

    pub fn spin(&self) -> Vec3 {
        unpack(self.spin, SPIN_STEP)
    }

    pub fn controls(&self) -> Controls {
        Controls::from_wire(self.controls)
    }

    pub fn throttles(&self) -> [f32; 6] {
        self.throttles.map(|t| f32::from(t) / 255.0)
    }
}

fn pack(v: Vec3, step: f32) -> [i16; 3] {
    v.to_array()
        .map(|c| (c * step).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16)
}

fn unpack(v: [i16; 3], step: f32) -> Vec3 {
    Vec3::from_array(v.map(|c| f32::from(c) / step))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_keeps_the_pose_within_a_hair_at_the_far_end_of_a_grid() {
        let mut vehicle = Vehicle::new(VehiclePose {
            translation: Vec3::new(1000.5, 70.25, -3000.75),
            rotation: Quat::from_euler(bevy::math::EulerRot::YXZ, 2.1, -0.3, 0.45),
        });
        vehicle.velocity = Vec3::new(30.0, -4.0, 12.5);
        vehicle.spin = Vec3::new(0.0, 1.5, -0.25);
        vehicle.charge = Some(42);
        vehicle.powered = true;
        let motion = VehicleMotion::of(VehicleId(7), &vehicle);
        assert_eq!((motion.charge, motion.powered), (Some(42), true));
        let pose = motion.pose();
        let far = Vec3::splat(64.0);
        assert!(pose.to_world(far).distance(vehicle.pose.to_world(far)) < 0.02);
        assert!(motion.velocity().distance(vehicle.velocity) < 0.02);
        assert!(motion.spin().distance(vehicle.spin) < 0.01);
    }
}
