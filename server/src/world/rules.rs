//! The rules of the world (`shared::world::WorldRules`), a resource of the server that its mods
//! and `/gamerule` set. Most are read by the systems they rule (`simulation`, `mob::spawning`,
//! `mob::wildlife`, `weather`); here, what a rule keeps up from tick to tick: no item dropped
//! (`DroppedItems::off`), the dead who keep their inventory (`DroppedItems::keep_inventory`), and
//! the time of day that stands still.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::world::WorldRules;
use shared::DAY_DURATION_IN_TICKS;

use crate::init::{ServerLobby, ServerTime};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The rules of the world, the defaults where the server has none (the apps of the tests).
pub fn rules_of(rules: Option<&WorldRules>) -> WorldRules {
    rules.copied().unwrap_or_default()
}

/// Puts the rules that the world keeps in force: whether the items drop, whether the dead keep
/// their inventory, and whether the players may hurt each other (`ServerWorldMap::duels`). Runs first in the tick, before the
/// mobs die of anything.
pub fn apply_rules_system(mut world_map: ResMut<ServerWorldMap>, rules: Option<Res<WorldRules>>) {
    let rules = rules_of(rules.as_deref());
    let off = !rules.item_drops;
    if world_map.dropped_items.off != off {
        world_map.dropped_items.off = off;
    }
    if world_map.dropped_items.keep_inventory != rules.keep_inventory {
        world_map.dropped_items.keep_inventory = rules.keep_inventory;
    }
    if world_map.duels.pvp != rules.pvp {
        world_map.duels.pvp = rules.pvp;
    }
}

/// The first tick from `now` on whose time of day is that of `tick`: where the day goes on
/// from, after it stood still at `tick`. The clock only moves forward.
pub fn next_tick_like(now: u64, tick: u64) -> u64 {
    let at = now - now % DAY_DURATION_IN_TICKS + tick % DAY_DURATION_IN_TICKS;
    if at < now {
        at + DAY_DURATION_IN_TICKS
    } else {
        at
    }
}

/// What the players were told of the day: the tick it stands still at, and who was told.
#[derive(Default)]
pub struct DayTold {
    frozen: Option<u64>,
    players: HashSet<PlayerId>,
}

/// Stops the time of day when `WorldRules::daylight_cycle` goes off, where it is
/// (`ServerWorldMap::day_frozen_at`), and starts it again from there when it goes on: the clock
/// of the server jumps forward to the next tick of that time of day, told as by `/time set`.
/// The time of day a mod asked for (`ServerWorldMap::day_time_asked`) is where the day stands
/// still, or else the next tick of the clock at it. A player who joins a world whose day stands
/// still is told so.
pub fn daylight_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut time: ResMut<ServerTime>,
    rules: Option<Res<WorldRules>>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
    mut told: Local<DayTold>,
) {
    let cycle = rules_of(rules.as_deref()).daylight_cycle;
    match (cycle, world_map.day_frozen_at) {
        (false, None) => world_map.day_frozen_at = Some(time.0),
        (true, Some(frozen)) => {
            world_map.day_frozen_at = None;
            time.0 = next_tick_like(time.0, frozen);
            for &id in lobby.players.keys() {
                server.send_game_message(id, ServerToClientMessage::DayFrozen(None));
                server.send_game_message(id, ServerToClientMessage::TimeSet(time.0));
            }
        }
        _ => {}
    }
    // the time of day a mod set: where the day stands, or the next such tick of the clock
    if let Some(in_day) = world_map.day_time_asked {
        world_map.day_time_asked = None;
        let at = next_tick_like(time.0, in_day);
        if world_map.day_frozen_at.is_some() {
            world_map.day_frozen_at = Some(at);
        } else {
            time.0 = at;
            for &id in lobby.players.keys() {
                server.send_game_message(id, ServerToClientMessage::TimeSet(time.0));
            }
        }
    }
    let frozen = world_map.day_frozen_at;
    // stood still somewhere else (`/time set`): everyone is told again
    if told.frozen != frozen {
        *told = DayTold {
            frozen,
            players: HashSet::new(),
        };
    }
    told.players.retain(|id| lobby.players.contains_key(id));
    let Some(frozen) = frozen else {
        return;
    };
    for &id in lobby.players.keys() {
        if told.players.insert(id) {
            server.send_game_message(id, ServerToClientMessage::DayFrozen(Some(frozen)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_goes_on_from_the_next_tick_of_its_time() {
        let day = DAY_DURATION_IN_TICKS;
        assert_eq!(next_tick_like(10 * day + 5, 3 * day + 7), 10 * day + 7);
        assert_eq!(next_tick_like(10 * day + 9, 3 * day + 7), 11 * day + 7);
        assert_eq!(next_tick_like(10 * day + 7, 7), 10 * day + 7);
    }
}
