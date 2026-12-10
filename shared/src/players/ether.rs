//! The passage spells: the ether step (a blink), the rising column (a thermal at the feet) and
//! the ether bridge (slabs of light under the feet over the void). The spells study casts them
//! by glyphs traced in the air, which are not decided yet: they are cast from **ether runes**
//! for now, accessories worn in the active slot (`accessories::ACTIVE_SLOT`) and cast by the key
//! of the accessory (`cast_rune`), each resting for its cooldown after a cast. Each
//! spell is its own function (`blink`, `rising_column`, `open_bridge`), which a glyph can cast
//! the same way later.
//!
//! The casts and their state are part of the movement (`Footwork::ether`), which the client
//! predicts and replays: everything here is arithmetic over ms of input. What the spells leave
//! in the world, the columns and the slabs, is in `world::ether`.
//!
//! Under a gravity crystal's gravity the ether step blinks along the look in the frame of the
//! player, as every move; the column and the bridge stand along the world's up, so a turned
//! player does not cast them (the rune does not rest).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{
    accessories::AccessoryMove,
    constants::{
        BLINK_COOLDOWN_MS, BLINK_MIN, BLINK_RANGE, BLINK_SHOW_MS, BLINK_SWEEP_STEP, BRIDGE_CATCH,
        BRIDGE_COOLDOWN_MS, BRIDGE_MS, BRIDGE_SLAB_MS, COLUMN_COOLDOWN_MS, COLUMN_GRIP,
        COLUMN_HEIGHT, COLUMN_MS, COLUMN_RISE, COLUMN_SINK,
    },
    movement::MAX_FRAME_DELTA_MS,
    turned::Turned,
    Player,
};
use crate::{
    gravity::Gravity,
    messages::{NetworkAction, PlayerFrameInput},
    world::{world_position_to_chunk_position, ChunkMap, EtherColumn, ItemId},
};

/// The ether runes, each the spell it casts.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rune {
    EtherStep,
    RisingColumn,
    EtherBridge,
}

impl Rune {
    pub const ALL: [Self; 3] = [Self::EtherStep, Self::RisingColumn, Self::EtherBridge];

    /// The rune `item` is, if it is one.
    pub fn of(item: ItemId) -> Option<Self> {
        match item {
            ItemId::EtherStepRune => Some(Self::EtherStep),
            ItemId::RisingColumnRune => Some(Self::RisingColumn),
            ItemId::EtherBridgeRune => Some(Self::EtherBridge),
            _ => None,
        }
    }

    pub fn item(self) -> ItemId {
        match self {
            Self::EtherStep => ItemId::EtherStepRune,
            Self::RisingColumn => ItemId::RisingColumnRune,
            Self::EtherBridge => ItemId::EtherBridgeRune,
        }
    }

    /// The move the rune grants worn (`Player::may`): all three under the rule `blinking`.
    pub fn granted(self) -> AccessoryMove {
        match self {
            Self::EtherStep => AccessoryMove::Blink,
            Self::RisingColumn => AccessoryMove::RisingColumn,
            Self::EtherBridge => AccessoryMove::EtherBridge,
        }
    }

    /// How long the rune rests after a cast, in ms of input.
    pub fn cooldown_ms(self) -> u32 {
        match self {
            Self::EtherStep => BLINK_COOLDOWN_MS,
            Self::RisingColumn => COLUMN_COOLDOWN_MS,
            Self::EtherBridge => BRIDGE_COOLDOWN_MS,
        }
    }
}

/// The state of the ether runes of a player, part of its `Footwork`.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy, Default)]
pub struct Ether {
    /// Whether the press of the key of the accessory still held cast a rune, or was refused: it
    /// casts again once let go.
    pub spent: bool,
    /// Left of the rest of each rune, in ms of input, in the order of `Rune::ALL`.
    pub cooldown_ms: [u32; 3],
    /// The ether bridge open, if any.
    pub bridge: Option<Bridge>,
    /// The last blink, while it shows (`BLINK_SHOW_MS`): the client draws its afterimages.
    pub blink: Option<Blink>,
}

impl Ether {
    /// Left of the rest of `rune`, in ms.
    pub fn cooldown(&self, rune: Rune) -> u32 {
        self.cooldown_ms[rune as usize]
    }
}

/// An open ether bridge: a slab is laid at the height `level` under the feet of its caster
/// while their feet are at its top, for `left_ms` more.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct Bridge {
    pub level: i32,
    pub left_ms: u32,
}

/// A blink: where the centre of the body was and went to, points of the world, and how long it
/// shows yet.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct Blink {
    pub from: Vec3,
    pub to: Vec3,
    pub left_ms: u32,
}

/// What a cast did: the rune cast, and the column raised, for the server to raise the column,
/// and for the client to raise it in its prediction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cast {
    pub rune: Rune,
    pub raised: Option<EtherColumn>,
}

/// Counts the runes' rests, the bridge and the blink down by `delta_ms`.
fn count_down(player: &mut Player, delta_ms: u32) {
    let ether = &mut player.footwork.ether;
    for cooldown in &mut ether.cooldown_ms {
        *cooldown = cooldown.saturating_sub(delta_ms);
    }
    if let Some(bridge) = &mut ether.bridge {
        bridge.left_ms = bridge.left_ms.saturating_sub(delta_ms);
        if bridge.left_ms == 0 {
            ether.bridge = None;
        }
    }
    if let Some(blink) = &mut ether.blink {
        blink.left_ms = blink.left_ms.saturating_sub(delta_ms);
        if blink.left_ms == 0 {
            ether.blink = None;
        }
    }
}

/// Casts the rune worn in the active slot by the key of the accessory in `action`
/// (`NetworkAction::UseAccessory`), for `player` in the frame of its gravity (`world_map`). A
/// press casts once, when the rune rests no more, and is spent until it is let go. Nothing is
/// cast in flight, during a mantle, or when a mod or a kit forbids it (`Player::may`, the rule
/// `blinking` for every rune). A cast that does nothing (a blink against a wall, a column under
/// a turned gravity) leaves the rune unrested.
pub fn cast_rune(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
) -> Option<Cast> {
    let delta_ms = action.delta_ms.min(MAX_FRAME_DELTA_MS) as u32;
    count_down(player, delta_ms);
    let pressed = action.is_pressed(NetworkAction::UseAccessory);
    player.footwork.ether.spent &= pressed;
    let rune = player.inventory.active().and_then(Rune::of)?;
    let may = pressed
        && !player.footwork.ether.spent
        && !player.is_flying
        && player.may(rune.granted())
        && player.footwork.mantle.is_none();
    if !may {
        return None;
    }
    player.footwork.ether.spent = true;
    if player.footwork.ether.cooldown(rune) > 0 {
        return None;
    }
    let raised = match rune {
        Rune::EtherStep => {
            let look = world_map.to_local(action.camera.forward().as_vec3());
            if !blink(player, world_map, look) {
                return None;
            }
            None
        }
        Rune::RisingColumn => Some(rising_column(player, action.time_ms)?),
        Rune::EtherBridge => {
            if !open_bridge(player) {
                return None;
            }
            None
        }
    };
    player.footwork.ether.cooldown_ms[rune as usize] = rune.cooldown_ms();
    Some(Cast { rune, raised })
}

/// The ether step: `player`, in the frame of its gravity (`world_map`), goes at once up to
/// `BLINK_RANGE` along `look`, a direction of the frame, to the furthest place its box was
/// swept to, by `BLINK_SWEEP_STEP`, without touching a block, leaving the loaded terrain or
/// crossing a portal. Its velocity is kept; a chain it hangs from is let go. Returns whether it
/// went at least `BLINK_MIN`, else it stays.
pub fn blink(player: &mut Player, world_map: &Turned, look: Vec3) -> bool {
    blink_along(player, world_map, look, BLINK_RANGE)
}

/// The blink of `blink`, up to `range` along `look`: the shadow step of a glyph goes further
/// (`spells`).
pub fn blink_along(player: &mut Player, world_map: &Turned, look: Vec3, range: f32) -> bool {
    let look = look.normalize_or_zero();
    if look == Vec3::ZERO {
        return false;
    }
    let start = player.position;
    let passer = player.passer();
    let steps = (range / BLINK_SWEEP_STEP).round() as u32;
    let mut reached = start;
    for step in 1..=steps {
        let candidate = start + look * (step as f32 * BLINK_SWEEP_STEP);
        let chunk = world_position_to_chunk_position(world_map.to_world(candidate));
        if !world_map.map.is_chunk_loaded(chunk)
            || world_map.collides(&candidate, player)
            || world_map
                .portals()
                .crossed_by(reached, candidate, passer)
                .is_some()
        {
            break;
        }
        reached = candidate;
    }
    if reached.distance(start) < BLINK_MIN {
        return false;
    }
    player.position = reached;
    // A blink down counts as a fall, one up takes nothing back
    player.fall_distance += (start.y - reached.y).max(0.0);
    player.footwork.rope = None;
    player.footwork.ether.blink = Some(Blink {
        from: world_map.to_world(start),
        to: world_map.to_world(reached),
        left_ms: BLINK_SHOW_MS,
    });
    true
}

/// The rising column `player` raises at its feet by the input of `time_ms`: `None` under a
/// turned gravity, as a column stands along the world's up.
pub fn rising_column(player: &Player, time_ms: u64) -> Option<EtherColumn> {
    if player.gravity != Gravity::Down {
        return None;
    }
    Some(EtherColumn {
        base: player.position - Vec3::Y * (player.height / 2.0),
        left_ms: COLUMN_MS,
        height: COLUMN_HEIGHT,
        caster: player.id,
        cast_ms: time_ms,
    })
}

/// Opens an ether bridge under the feet of `player`, for `BRIDGE_MS`: at the height of the
/// block it stands on, or of the first whole block under its feet in the air. `false` under a
/// turned gravity.
pub fn open_bridge(player: &mut Player) -> bool {
    if player.gravity != Gravity::Down {
        return false;
    }
    let feet = player.position.y - player.height / 2.0;
    player.footwork.ether.bridge = Some(Bridge {
        level: (feet + 0.01).floor() as i32 - 1,
        left_ms: BRIDGE_MS,
    });
    true
}

/// Lays the slabs of the open bridge of `player` before its input `action` moves it: under
/// each column of blocks its box stands over, at the bridge's level, where that cell is empty,
/// while its feet are at the top of that level or above it by no more than the input may make
/// it fall (`BRIDGE_CATCH`); and lays again those already there, which last anew. The server
/// lays them as the client's prediction does, before the same inputs, so that the caster never
/// falls through a slab it waits for. Returns the cells laid.
pub fn lay_bridge(
    player: &Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
) -> Vec<IVec3> {
    let Some(bridge) = player.footwork.ether.bridge else {
        return Vec::new();
    };
    if player.is_dead()
        || player.gravity != Gravity::Down
        || player.is_flying
        || player.riding.is_some()
        || player.sitting.is_some()
        || player.sleeping.is_some()
    {
        return Vec::new();
    }
    let delta = action.delta_ms.min(MAX_FRAME_DELTA_MS) as f32 / 1000.0;
    let feet = player.position.y - player.height / 2.0;
    let top = (bridge.level + 1) as f32;
    let fall = (-player.velocity.y).max(0.0) * delta - player.felt_gravity() * delta * delta;
    if feet < top - 1e-3 || feet - top > BRIDGE_CATCH + fall {
        return Vec::new();
    }
    let half = player.width / 2.0 - 1e-3;
    let (low, high) = (
        (player.position.xz() - half).floor().as_ivec2(),
        (player.position.xz() + half).floor().as_ivec2(),
    );
    let mut laid = Vec::new();
    for x in low.x..=high.x {
        for z in low.y..=high.y {
            let cell = IVec3::new(x, bridge.level, z);
            if world_map.lay_ether_slab(cell, BRIDGE_SLAB_MS) {
                laid.push(cell);
            }
        }
    }
    laid
}

/// How strongly the rising columns lift `player` in its input `action` (`EtherColumn`): 0
/// under a turned gravity.
pub fn column_lift(player: &Player, world_map: &ChunkMap, action: &PlayerFrameInput) -> f32 {
    let columns = world_map.ether_columns();
    if player.gravity != Gravity::Down || columns.is_empty() {
        return 0.0;
    }
    let feet = player.position - Vec3::Y * (player.height / 2.0);
    columns.strength_at(feet, player.id, action.time_ms)
}

/// Carries a walker up a rising column of `strength` for `delta` seconds, after the first half
/// of the gravity was added (`movement::apply_vertical_velocity`), which it takes back: its
/// vertical velocity eases toward `COLUMN_RISE` times the strength, or down at `COLUMN_SINK`
/// while it sneaks (`sinks`), at `COLUMN_GRIP`. Its fall is forgotten. Returns whether it
/// carried it: the second half of the gravity is not added then.
pub fn levitate(player: &mut Player, strength: f32, sinks: bool, delta: f32) -> bool {
    if strength <= 0.0 || player.is_flying {
        return false;
    }
    player.velocity.y -= player.felt_gravity() * delta / 2.0;
    let target = if sinks {
        -COLUMN_SINK
    } else {
        COLUMN_RISE * strength
    };
    player.velocity.y += (target - player.velocity.y) * (COLUMN_GRIP * delta).min(1.0);
    player.fall_distance = 0.0;
    true
}

#[cfg(test)]
mod tests;
