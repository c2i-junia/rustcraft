//! The three species of wings (`WingKind`), worn in the back slot, and what each adds to the
//! glide of `movement`: the Ember Wings flap and dive, the Storm Wings glide as those and dash
//! on a charge a thunderstorm fills, the Veil Wings float slowly and hover. And the wind rivers
//! (`world::wind`), which carry every glider along them. All of it is in the shared simulation,
//! its state in `Footwork`, so that the client predicts it.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::constants::*;
use super::Player;
use crate::world::{ChunkMap, ItemId};

/// The species of wings, by the item worn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WingKind {
    /// The Ember Mother's (`ItemId::Elytra`): fast, three flaps, the ember dive.
    Ember,
    /// The Ember Wings struck by lightning in flight: their glide, and a dash a thunderstorm
    /// charges.
    Storm,
    /// The Abyss's: more lift and more drag, a low top speed, a slow descent, and a hover in
    /// place of the flaps.
    Veil,
}

/// How a species glides (`movement::glide`): the shares and rates of the air on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glide {
    /// The share of the gravity the wings bear, looking at the horizon.
    pub lift: f32,
    /// How fast a sink turns into speed forward, per second, looking at the horizon.
    pub dive: f32,
    /// How fast the speed forward turns into height, per second, looking straight up, and how
    /// many blocks/s of height a block/s of speed gives.
    pub climb: f32,
    pub climb_gain: f32,
    /// How fast the velocity turns to where the player looks, per second.
    pub steer: f32,
    /// The share of the horizontal and of the vertical velocity the air takes, per second.
    pub drag: f32,
    pub vertical_drag: f32,
    /// The fastest the glide goes across, and sinks, in blocks/s.
    pub top_speed: f32,
    pub max_sink: f32,
}

/// The Ember Wings' glide, which the Storm Wings share: Minecraft's elytra, from its blocks per
/// tick to blocks per second. Looking at the horizon, it sinks a block for ten it goes forward,
/// at about 30 blocks/s.
pub const EMBER_GLIDE: Glide = Glide {
    lift: 0.75,
    dive: 2.0,
    climb: 0.8,
    climb_gain: 3.2,
    steer: 2.0,
    drag: 0.2,
    vertical_drag: 0.4,
    top_speed: f32::INFINITY,
    max_sink: f32::INFINITY,
};

/// The Veil Wings' glide: more lift, more drag, a tighter turn, at most `top_speed` across and
/// `max_sink` down. Looking at the horizon, it sinks about 1.25 blocks/s at about 8 blocks/s (a
/// block for 6.7); looking straight down, it sinks no faster than 6: circling, a slow spiral
/// down a shaft of the Abyss.
pub const VEIL_GLIDE: Glide = Glide {
    lift: 0.9,
    dive: 2.0,
    climb: 0.8,
    climb_gain: 3.2,
    steer: 3.0,
    drag: 0.3,
    vertical_drag: 0.4,
    top_speed: 14.0,
    max_sink: 6.0,
};

impl WingKind {
    /// The species of wings `item` is, if it is wings.
    pub fn of(item: ItemId) -> Option<Self> {
        match item {
            ItemId::Elytra => Some(Self::Ember),
            ItemId::StormWings => Some(Self::Storm),
            ItemId::VeilWings => Some(Self::Veil),
            _ => None,
        }
    }

    /// The item of the species.
    pub fn item(self) -> ItemId {
        match self {
            Self::Ember => ItemId::Elytra,
            Self::Storm => ItemId::StormWings,
            Self::Veil => ItemId::VeilWings,
        }
    }

    /// How the species glides.
    pub fn glide(self) -> &'static Glide {
        match self {
            Self::Ember | Self::Storm => &EMBER_GLIDE,
            Self::Veil => &VEIL_GLIDE,
        }
    }

    /// Whether a press of jump while gliding flaps the wings (`FLAPS`) and a steep look dives:
    /// the Veil Wings hover instead.
    pub fn flaps(self) -> bool {
        self != Self::Veil
    }
}

/// Fills the charge of the Storm Wings worn, by `delta_ms` while a thunderstorm rages over the
/// player (`Player::in_storm`): full in `STORM_CHARGE_MS`, gliding or not.
pub fn charge_in_storm(player: &mut Player, delta_ms: u32) {
    if !player.in_storm || player.inventory.wings() != Some(WingKind::Storm) {
        return;
    }
    let footwork = &mut player.footwork;
    footwork.storm_charge_ms = (footwork.storm_charge_ms + delta_ms).min(STORM_CHARGE_MS);
}

/// The dash of the Storm Wings, on a press of sneak (`tapped`) while gliding on them with a
/// full charge: the velocity goes straight along `look` at `STORM_DASH_SPEED` (or faster, if
/// the glide already was), for `STORM_DASH_MS` without gravity nor glide (`dashing`). The
/// charge is spent. Returns whether it dashed.
pub fn storm_dash(player: &mut Player, look: Vec3, tapped: bool) -> bool {
    let footwork = &player.footwork;
    if !tapped
        || !player.is_gliding
        || player.forbidden_moves.flapping
        || footwork.storm_charge_ms < STORM_CHARGE_MS
        || footwork.dash_ms > 0
        || player.inventory.wings() != Some(WingKind::Storm)
    {
        return false;
    }
    let Some(look) = look.try_normalize() else {
        return false;
    };
    let speed = player.velocity.dot(look).max(STORM_DASH_SPEED);
    player.velocity = look * speed;
    let footwork = &mut player.footwork;
    footwork.storm_charge_ms = 0;
    footwork.dash_ms = STORM_DASH_MS;
    footwork.dive_ms = 0;
    true
}

/// One input of a dash under way (`Footwork::dash_ms`), `delta_ms` of it: the velocity is
/// kept as it is. Returns whether the player dashes, which replaces the glide.
pub fn dashing(player: &mut Player, delta_ms: u32) -> bool {
    let footwork = &mut player.footwork;
    if footwork.dash_ms == 0 {
        return false;
    }
    footwork.dash_ms = footwork.dash_ms.saturating_sub(delta_ms);
    true
}

/// The hover of the Veil Wings, while jump is `held` by a glider on them, not the press that
/// opened them (`Footwork::jump_spent`), for at most `VEIL_HOVER_MS` before it touches the ground
/// again: the sink eases toward `VEIL_HOVER_SINK` and the speed across is braked by
/// `VEIL_HOVER_BRAKE`. Returns whether it hovers.
pub fn hover(player: &mut Player, held: bool, delta: f32, delta_ms: u32) -> bool {
    let footwork = &player.footwork;
    let hovers = held
        && !footwork.jump_spent
        && player.is_gliding
        && !player.forbidden_moves.flapping
        && footwork.hover_ms < VEIL_HOVER_MS
        && player.inventory.wings() == Some(WingKind::Veil);
    player.footwork.hovering = hovers;
    if !hovers {
        return false;
    }
    let velocity = &mut player.velocity;
    let grip = (VEIL_HOVER_GRIP * delta).min(1.0);
    velocity.y += (-VEIL_HOVER_SINK - velocity.y) * grip;
    let brake = (1.0 - VEIL_HOVER_BRAKE * delta).max(0.0);
    velocity.x *= brake;
    velocity.z *= brake;
    let footwork = &mut player.footwork;
    footwork.hover_ms = (footwork.hover_ms + delta_ms).min(VEIL_HOVER_MS);
    true
}

/// The push of the wind river a glider on wings gliding as `glide` is in
/// (`ChunkMap::wind_rivers`), by `delta` seconds: along its axis toward `WIND_SPEED` at
/// `WIND_GRIP` per second, a lift that bears what the wings do not of the gravity at the
/// horizon, and a pull of `WIND_CENTRING` per second toward the axis, all by the strength of the
/// air there. Walkers and fallers feel nothing: only gliders look it up. Returns whether the
/// glider is in a river.
pub fn ride_wind(player: &mut Player, world_map: &ChunkMap, glide: &Glide, delta: f32) -> bool {
    let weight = player.weight;
    let Some(draught) = world_map
        .wind_rivers()
        .and_then(|rivers| rivers.draught_at(player.position))
    else {
        return false;
    };
    let strength = draught.strength;
    let velocity = &mut player.velocity;
    let along = velocity.dot(draught.axis);
    if along < WIND_SPEED {
        let push = ((WIND_SPEED - along) * WIND_GRIP * strength * delta).min(WIND_SPEED - along);
        *velocity += draught.axis * push;
    }
    velocity.y -= weight * GRAVITY * (1.0 - glide.lift) * strength * delta;
    let off = draught.centre - player.position;
    let across = off - draught.axis * off.dot(draught.axis);
    *velocity += across * (WIND_CENTRING * strength * delta);
    true
}
