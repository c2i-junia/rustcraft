//! The helm and the Core (`docs/rfcs/vehicles.md`, Driving, Building on a vehicle): the player
//! seated at a vehicle's helm steers it with its movement keys, and a Core placed in the world
//! makes a vehicle of itself.

use bevy::math::{IVec2, IVec3, Vec3};
use shared::vehicles::flight::{in_space, is_ship, reference_velocity, Flight, Lock};
use shared::world::solar::Frame;
use shared::{
    messages::{NetworkAction, PlayerFrameInput, PlayerId},
    players::Player,
    vehicles::{aboard::helm_of, Controls, Vehicle, VehicleId, VehiclePose, MAX_VEHICLES},
    world::{BlockId, ChunkMap},
};

/// The controls of the vehicle whose helm `player` sits at, from the keys of `input`: forward
/// and back, left and right, jump to rise and sprint to sink. A ship in space goes aside by the
/// left and right keys, and takes the attitude and the dampeners of `input.flight`, beside the
/// body locked as it goes at `clock` (the time of the planets, and whether it runs). A driver in
/// Creative burns no fuel (`Vehicle::free_fuel`). `input` is the client's, its `deck_frame` as it
/// saw it.
pub fn steer(player: &Player, input: &PlayerFrameInput, chunks: &mut ChunkMap, clock: (f64, bool)) {
    let Some(id) = helm_of(player, chunks) else {
        return;
    };
    let flight = input.flight.and_then(|flight| {
        // the client chose, a little behind: near enough to where it may
        let vehicle = chunks.vehicles().get(id)?;
        let may = in_space(chunks, vehicle.pose.translation.y, true) && is_ship(vehicle);
        may.then(|| checked(flight, id, input, vehicle, chunks))
    });
    let reference = flight.and_then(|flight| {
        let vehicle = chunks.vehicles().get(id)?;
        let at = vehicle.pose.translation;
        reference_velocity(chunks, at, clock, vehicle.sky_anchor, flight.lock)
    });
    let Some(vehicle) = chunks.vehicles_mut().get_mut(id) else {
        return;
    };
    let axis = |plus, minus| {
        f32::from(u8::from(input.is_pressed(plus))) - f32::from(u8::from(input.is_pressed(minus)))
    };
    let aside = axis(NetworkAction::MoveRight, NetworkAction::MoveLeft);
    let (turn, strafe) = match flight {
        Some(_) => (0.0, aside),
        None => (aside, 0.0),
    };
    vehicle.controls = Controls {
        forward: axis(NetworkAction::MoveForward, NetworkAction::MoveBackward),
        turn,
        rise: axis(NetworkAction::JumpOrFlyUp, NetworkAction::Sprint),
        strafe,
        flight,
    };
    vehicle.reference = reference.unwrap_or(Vec3::ZERO);
    vehicle.free_fuel = player.game_mode.is_creative();
}

/// What the client asks of the ship `id`, as the server may follow it: no lock on itself, and no
/// attitude given in a frame the ship left since, whose axes are turned (`Solar::crossing`): it
/// keeps its own until the client crossed too.
fn checked(
    flight: Flight,
    id: VehicleId,
    input: &PlayerFrameInput,
    vehicle: &Vehicle,
    chunks: &ChunkMap,
) -> Flight {
    let on_earth = |at: Vec3| {
        chunks
            .solar()
            .map(|solar| solar.frame_of(at) == Frame::Earth)
    };
    let crossed = input.deck_frame.is_some_and(|frame| {
        on_earth(frame.pose.translation) != on_earth(vehicle.pose.translation)
    });
    Flight {
        attitude: if crossed {
            vehicle.pose.rotation
        } else {
            flight.attitude
        },
        lock: flight.lock.filter(|&lock| lock != Lock::Vehicle(id)),
        ..flight
    }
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
pub fn found_on_cores(chunks: &mut ChunkMap, placed_at: &[IVec3], sky_anchor: IVec2) {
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
        vehicle.sky_anchor = sky_anchor;
        let id = super::command::new_id(chunks);
        chunks.vehicles_mut().insert(id, vehicle);
    }
}
