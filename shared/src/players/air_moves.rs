//! The moves of the air accessories (`docs/design/air-accessories.md`): the air jump of the Gust
//! Anklet and the thrust of the Rocket Boots, both worn in a passive slot. All on the jump key,
//! in the order of the "air chain": on the ground the jump; a press in the air with an air jump
//! left the air jump (`air_jump`); held in the air, rising slowly or falling, the rockets
//! (`thrust`); a new press with no air jump left opens the wings, which the rockets then push
//! forward while jump is held again (`glide_thrust`).
//!
//! It is in the shared simulation, called by `movement::move_in_frame` in the frame of the
//! player's gravity, so that the client predicts it: its state, the air jumps spent, the fuel
//! spent and whether the boots thrust, is in the `Footwork` of the `MovementState`.

use bevy::prelude::*;

use super::accessories::AccessoryMove;
use super::constants::{
    AIR_JUMPS, ROCKET_ENGAGE, ROCKET_FUEL_MS, ROCKET_GLIDE_THRUST, ROCKET_REFUEL,
    ROCKET_THERMAL_REFUEL_MS, ROCKET_THRUST,
};
use super::game_mode::impact_height;
use super::movement::{jump_velocity, on_ladder, wished_direction};
use super::thermal::thermal_under;
use super::turned::Turned;
use super::Player;
use crate::gravity::Gravity;
use crate::messages::{NetworkAction, PlayerFrameInput};
use crate::world::ChunkMap;

/// The part of the fuel of the Rocket Boots left, from 0 to 1.
pub fn fuel_left(rocket_spent_ms: u32) -> f32 {
    1.0 - rocket_spent_ms.min(ROCKET_FUEL_MS) as f32 / ROCKET_FUEL_MS as f32
}

/// Gives the air jumps of the Gust Anklet back: on the ground, on a ladder, in a liquid, on a
/// hooked grapple, a wall-kick, a bounce, a zipline or the ice axes.
pub fn give_air_jumps_back(player: &mut Player) {
    player.footwork.air_jumps = 0;
}

/// The air jump of the Gust Anklet, on a press of jump (`NetworkAction::Glide`) by `player` in
/// the air, in the frame of its gravity: on foot, out of the coyote time (that press is a
/// ground jump), with an air jump left (`AIR_JUMPS`), where the anklet is worn and the rules let
/// it (`Player::may(AccessoryMove::AirJump)`), neither flying, gliding (the press flaps), on a
/// ladder nor `blocked` (in a liquid or on its chain). A press that toggles the flight, the
/// double tap of Creative, is not one. The vertical velocity becomes a jump's, whatever it was,
/// and the fall so far is forgotten; the horizontal velocity turns toward where the keys lead,
/// keeping its speed (none: it keeps its heading). The press is spent, so that the wings do not
/// open on it. Returns whether it jumped.
pub(super) fn air_jump(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    blocked: bool,
) -> bool {
    let footwork = &player.footwork;
    let jumps = player.on_ground || footwork.coyote_ms > 0 && player.velocity.y <= 0.0;
    if !action.is_pressed(NetworkAction::Glide)
        || action.is_pressed(NetworkAction::ToggleFlyMode)
        || jumps
        || blocked
        || player.is_flying
        || player.is_gliding
        || footwork.mantle.is_some()
        || footwork.air_jumps >= AIR_JUMPS
        || !player.may(AccessoryMove::AirJump)
        || on_ladder(player, world_map)
    {
        return false;
    }
    let wish = wished_direction(player, action).xz().normalize_or_zero();
    let speed = player.velocity.xz().length();
    if wish != Vec2::ZERO {
        player.velocity.x = wish.x * speed;
        player.velocity.z = wish.y * speed;
    }
    player.velocity.y = jump_velocity(player.jump_boost);
    player.fall_distance = 0.0;
    let footwork = &mut player.footwork;
    footwork.air_jumps += 1;
    footwork.air_jumped = footwork.air_jumped.wrapping_add(1);
    footwork.jump_spent = true;
    footwork.jump_buffer_ms = 0;
    true
}

/// Whether the Rocket Boots of `player` have fuel left, where they are worn and the rules let
/// them (`Player::may(AccessoryMove::Rocket)`).
fn may_thrust(player: &Player) -> bool {
    player.footwork.rocket_spent_ms < ROCKET_FUEL_MS && player.may(AccessoryMove::Rocket)
}

/// Burns `delta_ms` of the fuel of the Rocket Boots, which thrust in this input.
fn burn(player: &mut Player, delta_ms: u32) {
    let footwork = &mut player.footwork;
    footwork.rocket_spent_ms = (footwork.rocket_spent_ms + delta_ms).min(ROCKET_FUEL_MS);
    footwork.rocketing = true;
}

/// One input of `delta` seconds of the thrust of the Rocket Boots, in the frame of the player's
/// gravity, after the first half of the gravity: while jump is `held` in the air by a player on
/// foot, not gliding nor flying nor `blocked` (in a liquid, on its chain, on a ladder or carried
/// by a rising column), rising slower than `ROCKET_ENGAGE` or falling, with fuel left, the boots
/// push it up by `ROCKET_THRUST`, but not past `ROCKET_ENGAGE`, and burn the share of the input
/// they push: held through a jump, they hold its climb at `ROCKET_ENGAGE` while their fuel lasts,
/// two thirds of the thrust bearing the gravity. A fall they brake lands as hard as the player
/// goes into the ground, as a glider's: its fall is the one its speed ends. Returns whether they
/// thrust.
pub(super) fn thrust(
    player: &mut Player,
    held: bool,
    blocked: bool,
    delta: f32,
    delta_ms: u32,
) -> bool {
    if !held
        || blocked
        || player.on_ground
        || player.is_flying
        || player.is_gliding
        || player.velocity.y >= ROCKET_ENGAGE
        || !may_thrust(player)
    {
        return false;
    }
    // Pushed whole, an input would overshoot `ROCKET_ENGAGE` by up to a frame of thrust, and a
    // held jump would climb higher the longer the inputs
    let full = ROCKET_THRUST * delta;
    let push = (ROCKET_ENGAGE - player.velocity.y).min(full);
    if push <= 0.0 {
        return false;
    }
    player.velocity.y += push;
    player.fall_distance = impact_height(player.velocity.y.min(0.0));
    burn(player, (delta_ms as f32 * push / full).ceil() as u32);
    true
}

/// One input of `delta` seconds of the Rocket Boots of a glider on wings that flap (the Ember
/// and the Storm Wings) looking along `look`: while jump is `held`, but not the press that
/// opened the wings (`Footwork::opening_held`), they push it along the look by
/// `ROCKET_GLIDE_THRUST`, out of the same fuel. Returns whether they pushed.
pub(super) fn glide_thrust(
    player: &mut Player,
    look: Vec3,
    held: bool,
    delta: f32,
    delta_ms: u32,
) -> bool {
    if !held || player.footwork.opening_held || !player.is_gliding || !may_thrust(player) {
        return false;
    }
    let Some(look) = look.try_normalize() else {
        return false;
    };
    player.velocity += look * (ROCKET_GLIDE_THRUST * delta);
    burn(player, delta_ms);
    true
}

/// Fills the fuel of the Rocket Boots of `player` by an input of `delta_ms`, after its move:
/// fully in `ROCKET_FUEL_MS / ROCKET_REFUEL` on the ground; in the air, gliding or falling, over
/// a thermal or in a rising column of strength `column` (`ether::column_lift`), at the rate a
/// thermal gives the flaps back (`ROCKET_THERMAL_REFUEL_MS`). Not while they thrust.
pub(super) fn refuel(player: &mut Player, world_map: &ChunkMap, column: f32, delta_ms: u32) {
    let footwork = &player.footwork;
    if footwork.rocket_spent_ms == 0 || footwork.rocketing {
        return;
    }
    let refill = if player.on_ground {
        delta_ms * ROCKET_REFUEL
    } else if player.is_gliding || player.velocity.y < 0.0 {
        let feet = player.position - Vec3::Y * (player.height / 2.0);
        // The thermals rise to the world's up: a turned player is over none
        let thermal = player.gravity == Gravity::Down
            && thermal_under(world_map, feet).is_some_and(|thermal| thermal.strength() > 0.0);
        if thermal || column > 0.0 {
            delta_ms * ROCKET_FUEL_MS / ROCKET_THERMAL_REFUEL_MS
        } else {
            0
        }
    } else {
        0
    };
    let footwork = &mut player.footwork;
    footwork.rocket_spent_ms = footwork.rocket_spent_ms.saturating_sub(refill);
}

#[cfg(test)]
mod tests;
