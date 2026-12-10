//! The accessories of weightlessness (`docs/rfcs/space-floating.md`, section 3).
//!
//! The jetpack, worn on the back, pushes a player that weighs less than `JETPACK_MAX_WEIGHT`
//! along where its keys lead: forward and the strafe keys along the camera, in full 3D, jump and
//! sneak up and down the frame of its gravity. With no key held, its dampeners brake it to rest
//! at the same rate, without overshoot, unless the player turned them off
//! (`NetworkAction::ToggleDampeners`). Thrust and braking burn its fuel, which comes back while
//! the player stands where it weighs (`jetpack`, `refill_jetpack`).
//!
//! The magnetic boots, worn in a passive slot, catch what a player that weighs little meets on
//! one of the six sides of its box: its gravity turns toward that side, re-anchored as at a
//! crystal (`crystals::reanchor_where`), and it is held there as at the world's weight, so that
//! it walks on the wall (`magnetise`). It is held while the face under its feet holds; walking off
//! the edge, or a jump, lets go, and it drifts again.
//!
//! In the shared simulation, so that the client predicts them as the server does: their state,
//! the fuel spent, the dampeners, the thrust of the input and the hold, is in the `Footwork` of
//! the `MovementState`. A held player weighs the world's (`movement::weight_at`), its gravity is
//! the boots' (the crystals do not turn it), and a client that resumes from the server's state
//! holds as the server does.

use bevy::math::bounding::Aabb3d;
use bevy::prelude::*;

use super::accessories::AccessoryMove;
use super::constants::{
    JETPACK_FUEL_MS, JETPACK_MAX_WEIGHT, JETPACK_REFUEL, JETPACK_THRUST, MAGNET_GRIP, MAGNET_REACH,
};
use super::Player;
use crate::gravity::Gravity;
use crate::messages::{NetworkAction, PlayerFrameInput};
use crate::world::{crystals, ChunkMap};

/// The part of the fuel of the jetpack left, from 0 to 1.
pub fn jet_fuel_left(jet_spent_ms: u32) -> f32 {
    1.0 - jet_spent_ms.min(JETPACK_FUEL_MS) as f32 / JETPACK_FUEL_MS as f32
}

/// Turns the dampeners of the jetpack on or off on a press of their key
/// (`NetworkAction::ToggleDampeners`, sent while it is held).
pub(super) fn toggle_dampeners(player: &mut Player, action: &PlayerFrameInput) {
    let held = action.is_pressed(NetworkAction::ToggleDampeners);
    let footwork = &mut player.footwork;
    if held && !footwork.dampeners_key_held {
        footwork.dampeners_off = !footwork.dampeners_off;
    }
    footwork.dampeners_key_held = held;
}

/// Whether `player` weighs little enough for its jetpack to push, and its magnetic boots to
/// catch: less than `JETPACK_MAX_WEIGHT`.
pub fn weighs_little(player: &Player) -> bool {
    !player.is_flying && player.weight < JETPACK_MAX_WEIGHT
}

/// One input of `delta` seconds of the jetpack of `player`, in the frame of its gravity, its
/// camera looking along `forward` with its right along `right` (both of the frame): in the air,
/// where it weighs little (`weighs_little`), neither gliding nor `blocked` (in a liquid, on its
/// chain, on a ladder or carried by a rising column), with fuel left, where the jetpack is worn
/// and the rules let it (`Player::may(AccessoryMove::Jetpack)`). The keys held push it by
/// `JETPACK_THRUST` toward where they lead together: forward and back along the look, the strafe
/// keys along the right, jump and sneak up and down the frame. With none held, the dampeners, on
/// unless turned off, brake its velocity toward rest by as much, and no more than it has. Each
/// burns the share of the input it pushed. Returns whether it pushed: the walking keys then walk
/// no more on top of it.
pub(super) fn jetpack(
    player: &mut Player,
    action: &PlayerFrameInput,
    forward: Vec3,
    right: Vec3,
    blocked: bool,
    delta: f32,
    delta_ms: u32,
) -> bool {
    if blocked
        || player.on_ground
        || player.is_gliding
        || !weighs_little(player)
        || player.footwork.jet_spent_ms >= JETPACK_FUEL_MS
        || !player.may(AccessoryMove::Jetpack)
    {
        return false;
    }
    let axis = |plus: NetworkAction, minus: NetworkAction| {
        f32::from(u8::from(action.is_pressed(plus))) - f32::from(u8::from(action.is_pressed(minus)))
    };
    let wish = forward.normalize_or_zero()
        * axis(NetworkAction::MoveForward, NetworkAction::MoveBackward)
        + right.normalize_or_zero() * axis(NetworkAction::MoveRight, NetworkAction::MoveLeft)
        + Vec3::Y * axis(NetworkAction::JumpOrFlyUp, NetworkAction::SneakOrFlyDown);
    let full = JETPACK_THRUST * delta;
    if full <= 0.0 {
        return false;
    }
    let (push, share) = if let Some(way) = wish.try_normalize() {
        player.velocity += way * full;
        (way * full, 1.0)
    } else if !player.footwork.dampeners_off {
        let speed = player.velocity.length();
        if speed == 0.0 {
            return false;
        }
        let before = player.velocity;
        // To rest exactly, never past it
        player.velocity = if speed <= full {
            Vec3::ZERO
        } else {
            before * ((speed - full) / speed)
        };
        (player.velocity - before, speed.min(full) / full)
    } else {
        return false;
    };
    let footwork = &mut player.footwork;
    let burnt = (delta_ms as f32 * share).ceil() as u32;
    footwork.jet_spent_ms = (footwork.jet_spent_ms + burnt).min(JETPACK_FUEL_MS);
    footwork.jet_thrust = player.gravity.to_world(push.normalize_or_zero() * share);
    true
}

/// Fills the fuel of the jetpack of `player` by an input of `delta_ms`, after its move: fully in
/// `JETPACK_FUEL_MS / JETPACK_REFUEL` standing where it weighs at least `JETPACK_MAX_WEIGHT`,
/// on the ground or held by its magnetic boots. Not while it pushes.
pub(super) fn refill_jetpack(player: &mut Player, delta_ms: u32) {
    let footwork = &mut player.footwork;
    if footwork.jet_spent_ms == 0
        || footwork.jet_thrust != Vec3::ZERO
        || !player.on_ground
        || player.weight < JETPACK_MAX_WEIGHT
    {
        return;
    }
    footwork.jet_spent_ms = footwork
        .jet_spent_ms
        .saturating_sub(delta_ms * JETPACK_REFUEL);
}

/// Whether a box of `width` across and `height` along `gravity`, centred at `centre`, has a
/// block under its feet within `MAGNET_GRIP`: the face the magnetic boots hold.
fn grips(map: &ChunkMap, centre: Vec3, gravity: Gravity, width: f32, height: f32) -> bool {
    let under = centre + gravity.pull().as_vec3() * MAGNET_GRIP;
    map.check_collision_box(&Aabb3d::new(under, gravity.half_size(width, height)))
}

/// Lets go of the hold of the magnetic boots of `player`, before its input, where they hold no
/// more: in flight or a liquid, where the place weighs at least `JETPACK_MAX_WEIGHT` without
/// them (a crystal's field, the world), and once they are taken off or forbidden. A player
/// still held weighs the world's (`movement::weight_at`).
pub(super) fn keep_hold(player: &mut Player, map: &ChunkMap) {
    if !player.footwork.magnetised {
        return;
    }
    let weight = crystals::select_pull(map, player.position, player.gravity).weight;
    let liquid = map.touches_liquid(&Aabb3d::new(player.position, player.half_size()));
    if player.is_flying
        || liquid
        || weight >= JETPACK_MAX_WEIGHT
        || !player.may(AccessoryMove::Magnetise)
    {
        player.footwork.magnetised = false;
    }
}

/// Lets the hold of the magnetic boots go when `player` jumps off the face it walks on.
pub(super) fn jump_off(player: &mut Player) {
    player.footwork.magnetised = false;
}

/// The magnetic boots of `player` after its move, `going` its velocity before it, `was_held`
/// whether they held it as the input began. Held, they let go once the face under its feet no
/// longer holds (`MAGNET_GRIP`): an edge walked off. Not held, nor let go in this input (by a
/// jump), they catch where the player weighs little (`weighs_little`) on foot, its box against
/// a block on one of its six sides (`MAGNET_REACH`) that it does not leave: the side it went
/// into the most, the one under its feet first among equals. Its gravity turns toward that side,
/// re-anchored as at a crystal (`crystals::reanchor_where`, the new place holding that face), and
/// they hold it. Returns the gravity it had, when they turned it.
pub(super) fn magnetise(
    player: &mut Player,
    map: &ChunkMap,
    going: Vec3,
    was_held: bool,
) -> Option<Gravity> {
    let (width, height) = (player.width, player.height);
    if player.footwork.magnetised {
        if !player.on_ground && !grips(map, player.position, player.gravity, width, height) {
            player.footwork.magnetised = false;
            // Off the edge, it goes on at the pace it walked
            let gravity = player.gravity;
            let rise = gravity.to_local(player.velocity).y;
            let pace = player.pace;
            player.velocity = gravity.to_world(Vec3::new(pace.x, rise, pace.y));
        }
        return None;
    }
    let footwork = &player.footwork;
    if was_held
        || player.is_dead()
        || player.is_gliding
        || !weighs_little(player)
        || footwork.rope.is_some()
        || footwork.zip.is_some()
        || footwork.cling.is_some()
        || footwork.mantle.is_some()
        || !player.may(AccessoryMove::Magnetise)
        || map.touches_liquid(&Aabb3d::new(player.position, player.half_size()))
    {
        return None;
    }
    let half_size = player.half_size();
    let from = player.gravity;
    let side = std::iter::once(from)
        .chain(Gravity::ALL)
        .filter(|side| {
            let toward = side.pull().as_vec3();
            player.velocity.dot(toward) >= 0.0
                && map.check_collision_box(&Aabb3d::new(
                    player.position + toward * MAGNET_REACH,
                    half_size,
                ))
        })
        .fold(None, |best: Option<(Gravity, f32)>, side| {
            let into = going.dot(side.pull().as_vec3());
            match best {
                Some((_, most)) if most >= into => best,
                _ => Some((side, into)),
            }
        })?
        .0;
    let position =
        crystals::reanchor_where(map, player.position, from, side, width, height, |place| {
            if grips(map, place, side, width, height) {
                side
            } else {
                from
            }
        })?;
    player.set_gravity(side, position);
    player.footwork.magnetised = true;
    player.footwork.magnet_catches = player.footwork.magnet_catches.wrapping_add(1);
    (side != from).then_some(from)
}

#[cfg(test)]
mod tests;
