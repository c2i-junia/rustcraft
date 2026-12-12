//! What time it is for the planets (`shared::world::solar`): kept in the map for the crossings of
//! the tick, and told to the clients when it changes, which then find the planets where the
//! server does.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::world::solar::PlanetClock;
use shared::WORLD_TICK_RATIO;

use crate::init::{RealtimeTick, ServerLobby, ServerTime};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The clock of the planets at the real-time tick `tick`, before its world tick if it is one:
/// `time` counts a world tick once it is done.
fn clock_of(time: u64, tick: RealtimeTick, frozen: Option<u64>) -> PlanetClock {
    if let Some(frozen) = frozen {
        return PlanetClock::Still(frozen);
    }
    let since = tick.0 % WORLD_TICK_RATIO;
    let world = if since == 0 {
        time
    } else {
        time.saturating_sub(1)
    };
    PlanetClock::running(world, tick.0 - since)
}

/// Sets the clock of the planets of the tick, and tells it to who does not know it.
pub fn planet_clock_system(
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    tick: Res<RealtimeTick>,
    lobby: Res<ServerLobby>,
    server: Option<ResMut<RenetServer>>,
    mut told: Local<HashSet<PlayerId>>,
) {
    if world_map.chunks.solar().is_none() {
        return;
    }
    let clock = clock_of(time.0, *tick, world_map.day_frozen_at);
    if world_map.chunks.planet_clock() != clock {
        world_map.chunks.set_planet_clock(clock);
        told.clear();
    }
    told.retain(|id| lobby.players.contains_key(id));
    let Some(mut server) = server else { return };
    for &id in lobby.players.keys() {
        if told.insert(id) {
            server.send_game_message(id, ServerToClientMessage::PlanetClock(clock));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bug caught: a clock a world tick off between two world ticks, told again at each,
    /// and the moon going to and fro.
    #[test]
    fn the_clock_of_the_planets_stays_the_same_from_tick_to_tick() {
        let mut time = 700;
        let first = clock_of(time, RealtimeTick(30), None);
        for tick in 30..60 {
            let clock = clock_of(time, RealtimeTick(tick), None);
            assert_eq!(clock, first, "at {tick}");
            let at = clock.at(tick as f64);
            assert!((at - (700.0 + (tick - 30) as f64 / 3.0)).abs() < 1e-9);
            // counted once the world tick is done
            time += u64::from(RealtimeTick(tick).is_world_tick());
        }
        assert_eq!(
            clock_of(time, RealtimeTick(60), Some(42)),
            PlanetClock::Still(42)
        );
    }
}
