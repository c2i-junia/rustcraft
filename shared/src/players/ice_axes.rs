//! The ice axes: with the ice axes worn in an open passive slot (`accessories`, one item for
//! the pair), a player in the air, after a jump or a fall, who holds jump and presses into a
//! wall, of any solid block, bites into it and climbs it; walking into a wall catches nothing.
//! On the wall, forward climbs, back goes down, the strafe keys go along the wall, sneak (or no
//! key) holds still, and a press of jump kicks off it (`movement::wall_kick`). Climbing spends a stamina, `Footwork::climb_spent_ms`,
//! that holding still spends slower and that only the ground gives back; out of it, the axes
//! slip down the wall for a while, then let go. A climber whose head comes near the top of its
//! wall mantles onto it (`movement::start_mantle`).
//!
//! It is the ladder of `movement::climb` for any wall, in the shared simulation, so that the
//! client predicts it: its state, the wall clung to (`Cling`), the stamina and the bites, is in
//! the `Footwork` of the `MovementState`. It runs in the frame of the player's gravity
//! (`Turned`), so a player turned by a crystal climbs the walls of its frame; a turn of the
//! gravity lets go (`Player::set_gravity`).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::accessories::AccessoryMove;
use super::constants::{
    CLIMB_BITE_MS, CLIMB_DOWN_SPEED, CLIMB_HOLD_SHARE, CLIMB_SIDE_SPEED, CLIMB_SLIP_MS,
    CLIMB_SLIP_SPEED, CLIMB_STAMINA_MS, CLIMB_UP_SPEED, WALL_REACH,
};
use super::movement::{
    apply_wished_direction, goes_into_portal, move_vertically, on_ladder, start_mantle, wall_kick,
};
use super::turned::Turned;
use super::Player;
use crate::messages::{NetworkAction, PlayerFrameInput};

/// The wall a climber clings to: `wall` is the axis from the player into it, in the frame of its
/// gravity (horizontal, one of ±X and ±Z). Part of the `Footwork`.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct Cling {
    pub wall: Vec3,
    /// How long the axes have slipped, out of stamina (`CLIMB_SLIP_MS`).
    pub slip_ms: u32,
    /// The ms moved since the last bite (`CLIMB_BITE_MS`).
    pub bite_ms: u32,
}

/// What the ice axes did in an input (`climb_wall`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Climb {
    /// Nothing: the player moves as it would without them.
    None,
    /// The player kicked off its wall: it moves on as a wall-kick, without another kick.
    Kicked,
    /// The player moved on its wall, biting it as it goes (`Footwork::bites`): the climb was its
    /// whole input.
    Climbed,
}

/// The part of its stamina a climber has left, from 0 to 1.
pub fn stamina_left(climb_spent_ms: u32) -> f32 {
    1.0 - climb_spent_ms.min(CLIMB_STAMINA_MS) as f32 / CLIMB_STAMINA_MS as f32
}

/// Whether `player` touches a wall along `axis`, within `WALL_REACH` (the wall-kick's test),
/// and not the cells of a portal that lets it through.
fn touches(player: &Player, world_map: &Turned, axis: Vec3) -> bool {
    let probe = player.position + axis * WALL_REACH;
    world_map.collides(&probe, player) && !goes_into_portal(player, world_map, probe)
}

/// The keys of `action` as a climber reads them: forward minus back, and right minus left.
fn keys(action: &PlayerFrameInput) -> (f32, f32) {
    let pressed = |a| f32::from(u8::from(action.is_pressed(a)));
    (
        pressed(NetworkAction::MoveForward) - pressed(NetworkAction::MoveBackward),
        pressed(NetworkAction::MoveRight) - pressed(NetworkAction::MoveLeft),
    )
}

/// The wall `player` presses into with the keys of `action`, if one is within reach: the axis
/// the keys lead along most, against a wall it touches.
fn wall_pressed(player: &Player, world_map: &Turned, action: &PlayerFrameInput) -> Option<Vec3> {
    let horizontal = |direction: Dir3| {
        world_map
            .to_local(direction.as_vec3())
            .with_y(0.0)
            .normalize_or_zero()
    };
    let (ahead, aside) = keys(action);
    let wish = (horizontal(action.camera.forward()) * ahead
        + horizontal(action.camera.right()) * aside)
        .normalize_or_zero();
    [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
        .into_iter()
        .filter(|axis| wish.dot(*axis) > 0.5 && touches(player, world_map, *axis))
        .max_by(|a, b| wish.dot(*a).total_cmp(&wish.dot(*b)))
}

/// One input of `delta_ms` of the ice axes of `player`, in the frame of its gravity, before its
/// other moves. A player wearing the ice axes where the rules let it climb
/// (`Player::may(AccessoryMove::Climb)`), on foot, neither flying, gliding, hooked, mantling,
/// on a ladder nor `blocked` (in a liquid or on its chain), catches the wall it presses into
/// (`wall_pressed`) while it has stamina left and did not just kick off one: in the air only,
/// jump held. Caught on the press of jump, it kicks off at once, as from a wall it clung to.
/// Clinging, it climbs it by the keys (`climb_on`), jump held or not.
pub(super) fn climb_wall(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    blocked: bool,
    delta_ms: u32,
) -> Climb {
    let may = !blocked
        && !player.is_flying
        && !player.is_gliding
        && player.footwork.mantle.is_none()
        && player.footwork.rope.is_none()
        && player.may(AccessoryMove::Climb)
        && !on_ladder(player, world_map);
    if !may {
        player.footwork.cling = None;
        return Climb::None;
    }
    let (cling, caught) = match player.footwork.cling {
        Some(cling) => (cling, false),
        None => {
            if player.footwork.kick_ms > 0 || player.footwork.climb_spent_ms >= CLIMB_STAMINA_MS {
                return Climb::None;
            }
            // Walking into a wall catches nothing: the axes catch in the air, jump held
            if player.on_ground || !action.is_pressed(NetworkAction::JumpOrFlyUp) {
                return Climb::None;
            }
            let Some(wall) = wall_pressed(player, world_map, action) else {
                return Climb::None;
            };
            let cling = Cling {
                wall,
                slip_ms: 0,
                bite_ms: 0,
            };
            (cling, true)
        }
    };
    if !touches(player, world_map, cling.wall) {
        player.footwork.cling = None;
        return Climb::None;
    }
    // A press of jump kicks off the wall, up and away, wall-kicks spent or not
    if action.is_pressed(NetworkAction::Glide) {
        player.footwork.cling = None;
        wall_kick(player, -cling.wall.xz());
        return Climb::Kicked;
    }
    let bites = climb_on(player, world_map, action, cling, delta_ms) + u8::from(caught);
    player.footwork.bites = player.footwork.bites.wrapping_add(bites);
    Climb::Climbed
}

/// One input of `delta_ms` of `player` clinging to `cling`: the keys move it on the wall
/// (forward up, back down, the strafe keys along it, to the right of a player facing it), sneak
/// holds it still; moving spends the stamina, holding still `CLIMB_HOLD_SHARE` times slower,
/// and out of it the axes slip. It lets go when it stands on the ground without climbing, when
/// the wall is no longer beside it, or once it slipped `CLIMB_SLIP_MS`; near the top of the wall
/// it mantles onto it. Returns the bites of the axes in the input.
fn climb_on(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    mut cling: Cling,
    delta_ms: u32,
) -> u8 {
    let delta = delta_ms as f32 / 1000.0;
    let (mut up, mut side) = keys(action);
    if action.is_pressed(NetworkAction::SneakOrFlyDown) {
        (up, side) = (0.0, 0.0);
    }
    let footwork = &mut player.footwork;
    let empty = footwork.climb_spent_ms >= CLIMB_STAMINA_MS;
    let mut bites = 0;
    if empty {
        cling.slip_ms += delta_ms;
        up = 0.0;
        player.velocity = Vec3::NEG_Y * CLIMB_SLIP_SPEED;
    } else {
        let moving = up != 0.0 || side != 0.0;
        let spent = if moving {
            delta_ms
        } else {
            delta_ms / CLIMB_HOLD_SHARE
        };
        footwork.climb_spent_ms = (footwork.climb_spent_ms + spent).min(CLIMB_STAMINA_MS);
        if moving {
            cling.bite_ms += delta_ms;
            while cling.bite_ms >= CLIMB_BITE_MS {
                cling.bite_ms -= CLIMB_BITE_MS;
                bites += 1;
            }
        }
        let vertical = if up > 0.0 {
            CLIMB_UP_SPEED
        } else {
            CLIMB_DOWN_SPEED
        };
        // To the right of a player facing the wall
        let along = cling.wall.cross(Vec3::Y);
        player.velocity = Vec3::Y * up * vertical + along * side * CLIMB_SIDE_SPEED;
    }
    footwork.sliding = false;
    footwork.coyote_ms = 0;
    footwork.kicks = 0;
    player.is_sneaking = false;
    player.is_sprinting = false;
    player.is_swimming = false;
    player.fall_distance = 0.0;
    move_vertically(player, world_map, delta);
    apply_wished_direction(player, world_map, Vec3::ZERO, false, false, delta);
    player.fall_distance = 0.0;
    // Near the top, the hands go over it
    if up > 0.0 && !player.forbidden_moves.mantling {
        start_mantle(player, world_map, cling.wall, Vec3::ZERO);
        if player.footwork.mantle.is_some() {
            player.footwork.cling = None;
            return bites;
        }
    }
    let lets_go = player.on_ground && up <= 0.0
        || cling.slip_ms >= CLIMB_SLIP_MS
        || !touches(player, world_map, cling.wall);
    player.footwork.cling = (!lets_go).then_some(cling);
    bites
}

#[cfg(test)]
mod tests;
