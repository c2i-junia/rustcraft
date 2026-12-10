//! The helm and the Core (`docs/rfcs/vehicles.md`, Driving, Building on a vehicle): the player
//! seated at a vehicle's helm steers it with its movement keys, and a Core placed in the world
//! makes a vehicle of itself.

use bevy::math::{IVec3, Vec3};
use shared::{
    messages::{NetworkAction, PlayerFrameInput, PlayerId},
    players::Player,
    vehicles::{aboard::helm_of, Controls, Vehicle, VehicleId, VehiclePose, MAX_VEHICLES},
    world::{BlockId, ChunkMap},
};

/// The controls of the vehicle whose helm `player` sits at, from the keys of `input`: forward
/// and back, left and right, jump to rise and sprint to sink. A driver in Creative burns no
/// fuel (`Vehicle::free_fuel`).
pub fn steer(player: &Player, input: &PlayerFrameInput, chunks: &mut ChunkMap) {
    let Some(id) = helm_of(player, chunks) else {
        return;
    };
    let Some(vehicle) = chunks.vehicles_mut().get_mut(id) else {
        return;
    };
    let axis = |plus, minus| {
        f32::from(u8::from(input.is_pressed(plus))) - f32::from(u8::from(input.is_pressed(minus)))
    };
    vehicle.controls = Controls {
        forward: axis(NetworkAction::MoveForward, NetworkAction::MoveBackward),
        turn: axis(NetworkAction::MoveRight, NetworkAction::MoveLeft),
        rise: axis(NetworkAction::JumpOrFlyUp, NetworkAction::Sprint),
    };
    vehicle.free_fuel = player.game_mode.is_creative();
}

/// Leaves idle the controls of every vehicle that no player sits at the helm of: a driver who
/// stood up, left or died lets go of them, and of its Creative's free fuel.
pub fn idle_unmanned<'a>(
    chunks: &mut ChunkMap,
    players: impl Iterator<Item = (&'a PlayerId, &'a Player)>,
) {
    let manned: Vec<VehicleId> = players
        .filter(|(_, player)| !player.is_dead())
        .filter_map(|(_, player)| helm_of(player, chunks))
        .collect();
    for (id, vehicle) in chunks.vehicles_mut().iter_mut() {
        if !manned.contains(&id) {
            vehicle.controls = Controls::IDLE;
            vehicle.free_fuel = false;
        }
    }
}

/// Makes a vehicle of each Core placed in the world at `placed_at`: the block leaves the world
/// for the cell `(0, 0, 0)` of a new vehicle there, anchored, so that it does not fall while it
/// is built on. Past `MAX_VEHICLES`, the Core stays a block of the world.
pub fn found_on_cores(chunks: &mut ChunkMap, placed_at: &[IVec3]) {
    for &cell in placed_at {
        let Some(block) = chunks.get_block(cell).copied() else {
            continue;
        };
        if block.id != BlockId::VehicleCore || chunks.vehicles().len() >= MAX_VEHICLES {
            continue;
        }
        chunks.remove_block(cell);
        let mut vehicle =
            Vehicle::from_blocks([(IVec3::ZERO, block)], VehiclePose::at(cell.as_vec3()));
        vehicle.anchored = true;
        vehicle.velocity = Vec3::ZERO;
        let id = super::command::new_id(chunks);
        chunks.vehicles_mut().insert(id, vehicle);
    }
}
