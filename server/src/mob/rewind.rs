//! A blow on a player is judged where its striker saw the target, not where the target is when
//! the blow reaches the server (`docs/design/combat.md`, A1).
//!
//! A client draws the other players a little in the past, between the states the server sent
//! of the ticks around the time it draws (`RemoteClock::render_tick`), and each of its inputs
//! tells that time (`PlayerFrameInput::remote_tick`), in real-time ticks (`RealtimeTick`). The
//! server keeps the box of each player at the end of each of the last `HISTORY_TICKS` real-time
//! ticks (`BoxHistory`), the very states it sent,
//! and tests a blow against the target's box between the two around that time, as the client
//! drew it. A claim older than the cap of its client (`rewind_cap_ticks`, from its round trip) is
//! taken at that limit, and none goes back across a teleport of the target (`teleport_epoch`).
//! Only the hit test goes back (the geometry favours the striker): the target's defences (its
//! guard, its shield, a dodge, a spawn shield), its invulnerability and its death are judged at
//! present (`combat::land`, the defences favour the defender), and the only present test of the
//! blow is a wall between the striker and where the target is now (`combat::strike`).

use std::collections::VecDeque;

use bevy::math::bounding::Aabb3d;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::Player;

use bevy_renet::RenetServer;

use crate::init::RealtimeTick;
use crate::world::data::ServerWorldMap;

/// The real-time ticks of boxes kept of each player: 500 ms, past the longest cap.
pub const HISTORY_TICKS: usize = 30;
/// How long an input waits in the server's queue for its tick, in seconds: the depth the queue
/// aims at (`input_queue::INPUT_BUFFER_TARGET`), in real-time ticks.
const INPUT_BUFFER_SECS: f64 = crate::network::input_queue::INPUT_BUFFER_TARGET as f64
    / shared::REALTIME_TICKS_PER_SECOND as f64;
/// What a cap allows beyond the round trip, the interpolation delay and the wait in the queue,
/// in seconds: the jitter.
const REWIND_MARGIN_SECS: f64 = 0.03;
/// The least and the most a blow is judged behind the present, in seconds.
const MIN_REWIND_SECS: f64 = 0.10;
const MAX_REWIND_SECS: f64 = 0.25;

/// The interpolation delay a client told in an input (`PlayerFrameInput::interpolation_ms`), in
/// seconds, within the bounds of the clients' clock (`MIN_INTERPOLATION_DELAY_SECS` and
/// `MAX_INTERPOLATION_DELAY_SECS`): 0, an input of no client, is the least.
pub fn interpolation_secs(told_ms: u8) -> f64 {
    (f64::from(told_ms) / 1000.0).clamp(
        shared::MIN_INTERPOLATION_DELAY_SECS,
        shared::MAX_INTERPOLATION_DELAY_SECS,
    )
}

/// How far behind the present a blow of a client of round trip `rtt_secs` is judged at most, in
/// seconds: a client draws the others its interpolation delay (`interpolation_ms`, which grows
/// with the jitter of its link, `interpolation_secs`) and half its round trip behind the server,
/// and its click takes the other half to come, then waits in the queue of its inputs for its
/// tick (`INPUT_BUFFER_SECS`); with the jitter's margin, between `MIN_REWIND_SECS` and
/// `MAX_REWIND_SECS` (`docs/design/netcode-v2.md`, §4). A client whose round trip is not known
/// (a bot, a server without a network) gets the most.
pub fn rewind_cap_secs(rtt_secs: Option<f64>, interpolation_ms: u8) -> f64 {
    rtt_secs
        .filter(|rtt| rtt.is_finite() && *rtt >= 0.0)
        .map_or(MAX_REWIND_SECS, |rtt| {
            (rtt + interpolation_secs(interpolation_ms) + INPUT_BUFFER_SECS + REWIND_MARGIN_SECS)
                .clamp(MIN_REWIND_SECS, MAX_REWIND_SECS)
        })
}

/// `rewind_cap_secs`, in real-time ticks.
pub fn rewind_cap_ticks(rtt_secs: Option<f64>, interpolation_ms: u8) -> f64 {
    rewind_cap_secs(rtt_secs, interpolation_ms) * shared::REALTIME_TICKS_PER_SECOND as f64
}
/// How fast a player may go before a move between two ticks is a teleport, which the clients
/// draw at once (`player::interpolation::TELEPORT_SPEED`), in blocks per real-time tick: 100
/// blocks/s.
const TELEPORT_PER_TICK: f32 = 100.0 / shared::REALTIME_TICKS_PER_SECOND as f32;
/// The real-time ticks between two states that the teleport speed counts at most, as the
/// clients do: 200 ms.
const TELEPORT_GAP_TICKS: u64 = 12;

/// The box of a player at the end of a tick: its middle and its half size, and the count of its
/// teleports (`Player::teleport_epoch`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    tick: u64,
    centre: Vec3,
    half: Vec3,
    epoch: u16,
}

impl Sample {
    /// Whether going from `self` to `to` is a teleport: the player counted one, or went too fast
    /// for a move, as a client tells it.
    fn teleports_to(&self, to: &Sample) -> bool {
        let ticks = to
            .tick
            .saturating_sub(self.tick)
            .clamp(1, TELEPORT_GAP_TICKS);
        self.epoch != to.epoch || self.centre.distance(to.centre) > TELEPORT_PER_TICK * ticks as f32
    }
}

/// The boxes of the players at the end of the last `HISTORY_TICKS` ticks, oldest first. Not
/// saved.
#[derive(Default, Debug)]
pub struct BoxHistory {
    /// The tick last recorded: the inputs read now are of the tick after it.
    last: Option<u64>,
    boxes: HashMap<PlayerId, VecDeque<Sample>>,
}

impl BoxHistory {
    /// The present: the real-time tick after the last recorded, whose inputs are being read.
    /// None before the first record.
    pub fn now(&self) -> Option<u64> {
        self.last.map(|last| last + 1)
    }

    /// Keeps the box of each of `players` at the end of the tick `tick`, and forgets those gone.
    pub fn record<'a>(&mut self, tick: u64, players: impl IntoIterator<Item = &'a Player>) {
        self.last = Some(tick);
        let mut here = HashSet::new();
        for player in players {
            here.insert(player.id);
            let samples = self.boxes.entry(player.id).or_default();
            samples.push_back(Sample {
                tick,
                centre: player.position,
                half: player.half_size(),
                epoch: player.teleport_epoch,
            });
            while samples.len() > HISTORY_TICKS {
                samples.pop_front();
            }
        }
        self.boxes.retain(|id, _| here.contains(id));
    }

    /// The box of `player` as a client that drew the others at the tick `seen` saw it: between
    /// the boxes of the ticks around `seen`, taken no further back than `cap_ticks`
    /// (`rewind_cap_ticks`), nor after the present. A teleport is seen at once, as the clients
    /// draw it: nothing before it is judged. The present box without `seen`, or without a box
    /// kept.
    pub fn seen_box(&self, player: &Player, seen: Option<f64>, cap_ticks: f64) -> Aabb3d {
        let (centre, half) = (player.position, player.half_size());
        let present = Aabb3d::new(centre, half);
        let (Some(last), Some(seen), Some(kept)) = (
            self.last,
            seen.filter(|seen| seen.is_finite()),
            self.boxes.get(&player.id),
        ) else {
            return present;
        };
        let now = last + 1;
        let at = seen.clamp(now as f64 - cap_ticks.max(0.0), now as f64);
        let mut samples: Vec<Sample> = kept.iter().copied().filter(|s| s.tick < now).collect();
        samples.push(Sample {
            tick: now,
            centre,
            half,
            epoch: player.teleport_epoch,
        });
        // What came before the last teleport is not drawn
        if let Some(teleport) = samples
            .windows(2)
            .rposition(|pair| pair[0].teleports_to(&pair[1]))
        {
            samples.drain(..=teleport);
        }
        let after = samples.iter().position(|sample| sample.tick as f64 > at);
        let sample = match after {
            None => samples[samples.len() - 1],
            Some(0) => samples[0],
            Some(i) => {
                let (from, to) = (samples[i - 1], samples[i]);
                let t = ((at - from.tick as f64) / (to.tick - from.tick) as f64) as f32;
                Sample {
                    tick: from.tick,
                    centre: from.centre.lerp(to.centre, t),
                    half: from.half.lerp(to.half, t),
                    epoch: to.epoch,
                }
            }
        };
        Aabb3d::new(sample.centre, sample.half)
    }
}

/// The round trip of each client, in seconds, as renet measures it (`record_round_trips_system`),
/// which the cap of the rewind of its blows follows (`rewind_cap_ticks`). None for a bot, nor
/// for a client renet has not measured yet.
#[derive(Resource, Default, Debug)]
pub struct RoundTrips(pub HashMap<PlayerId, f64>);

impl RoundTrips {
    pub fn of(&self, id: PlayerId) -> Option<f64> {
        self.0.get(&id).copied().filter(|&rtt| rtt > 0.0)
    }
}

/// Keeps the round trip of each player's client renet measured, before its inputs are read.
/// One without a connection (a bot) keeps none, or the one it was given.
pub fn record_round_trips_system(
    server: Res<RenetServer>,
    world_map: Res<ServerWorldMap>,
    mut trips: ResMut<RoundTrips>,
) {
    trips.0.retain(|id, _| world_map.players.contains_key(id));
    for &id in world_map.players.keys() {
        if let Ok(info) = server.network_info(id) {
            trips.0.insert(id, info.rtt);
        }
    }
}

/// Keeps the box of every player at the end of the real-time tick, as it is sent to the clients.
pub fn record_boxes_system(mut world_map: ResMut<ServerWorldMap>, tick: Option<Res<RealtimeTick>>) {
    let map = &mut *world_map;
    let tick = tick.map_or(0, |tick| tick.0);
    map.boxes.record(tick, map.players.values());
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::bounding::BoundingVolume;

    const HALF: Vec3 = Vec3::new(0.4, 0.9, 0.4);

    /// A player whose middle is at `x` along the x axis.
    fn at(x: f32) -> Player {
        Player::new(
            1,
            "target".into(),
            Vec3::new(x, 0.0, 0.0),
            Transform::default(),
        )
    }

    /// The boxes of a player at the end of the ticks 10, 11, 12... at each of `xs`.
    fn history(xs: &[f32]) -> BoxHistory {
        let mut history = BoxHistory::default();
        for (i, &x) in xs.iter().enumerate() {
            history.record(10 + i as u64, [&at(x)]);
        }
        history
    }

    /// The cap of a client whose round trip is not known: 15 real-time ticks.
    fn cap() -> f64 {
        rewind_cap_ticks(None, 0)
    }

    fn seen_x(history: &BoxHistory, present: f32, seen: Option<f64>) -> f32 {
        let seen = history.seen_box(&at(present), seen, cap());
        assert!(Vec3::from(seen.half_size()).abs_diff_eq(HALF, 1e-5));
        seen.center().x
    }

    #[test]
    fn the_cap_is_the_round_trip_and_the_interpolation_delay_within_its_bounds() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // 33 ms of interpolation and 33 ms in the queue of the inputs (two real-time ticks each),
        // and 30 ms of jitter over the round trip
        let delay = 2.0 / 60.0 + 2.0 / 60.0;
        assert!(close(rewind_cap_secs(Some(0.1), 0), 0.1 + delay + 0.03));
        assert!(close(rewind_cap_secs(Some(0.15), 0), 0.15 + delay + 0.03));
        // At most 250 ms, which a round trip not known gets
        assert!(close(rewind_cap_secs(Some(0.2), 0), 0.25));
        assert!(close(rewind_cap_secs(Some(2.0), 0), 0.25));
        assert!(close(rewind_cap_secs(None, 0), 0.25));
        assert!(close(rewind_cap_secs(Some(f64::NAN), 0), 0.25));
        assert!(close(rewind_cap_ticks(None, 0), 15.0));
        // A blow of a close client is judged at least 100 ms back
        assert!(close(rewind_cap_secs(Some(0.0), 0), MIN_REWIND_SECS));
        assert!(close(rewind_cap_secs(Some(0.05), 0), 0.05 + delay + 0.03));
    }

    #[test]
    fn the_cap_counts_the_interpolation_delay_the_client_told_within_its_bounds() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let queue = 2.0 / 60.0;
        // A client whose jitter drew the others 80 ms behind
        assert!(close(
            rewind_cap_secs(Some(0.05), 80),
            0.05 + 0.08 + queue + 0.03
        ));
        // Under the least delay, two ticks; over the most, 120 ms
        assert!(close(interpolation_secs(5), 2.0 / 60.0));
        assert!(close(interpolation_secs(250), 0.12));
        assert!(close(
            rewind_cap_secs(Some(0.02), 250),
            0.02 + 0.12 + queue + 0.03
        ));
        // Still at most 250 ms
        assert!(close(rewind_cap_secs(Some(0.15), 120), 0.25));
    }

    #[test]
    fn a_blow_is_judged_on_the_box_between_the_two_ticks_around_the_time_seen() {
        // Ticks 10 to 13 recorded; the present is tick 14
        let history = history(&[0.0, 1.0, 2.0, 3.0]);
        assert!((seen_x(&history, 4.0, Some(11.0)) - 1.0).abs() < 1e-5);
        assert!((seen_x(&history, 4.0, Some(11.25)) - 1.25).abs() < 1e-5);
        assert!((seen_x(&history, 4.0, Some(13.5)) - 3.5).abs() < 1e-5);
        // Between the last tick kept and the present box
        assert!((seen_x(&history, 4.5, Some(13.5)) - 3.75).abs() < 1e-5);
    }

    #[test]
    fn a_claim_too_old_is_taken_at_the_limit_and_one_ahead_at_the_present() {
        let xs: Vec<f32> = (0..20).map(|i| i as f32).collect();
        // Ticks 10 to 29 recorded; the present, tick 30, at x = 20
        let history = history(&xs);
        let limit = 20.0 - cap() as f32;
        assert!((seen_x(&history, 20.0, Some(2.0)) - limit).abs() < 1e-5);
        // A claim within the limit is taken as it is
        let within = 30.0 - cap() + 0.5;
        assert!((seen_x(&history, 20.0, Some(within)) - (limit + 0.5)).abs() < 1e-5);
        assert_eq!(seen_x(&history, 20.0, Some(35.0)), 20.0);
        // No time seen, or none that is a number: the present
        assert_eq!(seen_x(&history, 20.0, None), 20.0);
        assert_eq!(seen_x(&history, 20.0, Some(f64::NAN)), 20.0);
    }

    #[test]
    fn only_the_last_ticks_are_kept_and_the_players_gone_forgotten() {
        let xs: Vec<f32> = (0..50).map(|i| i as f32 * 0.03).collect();
        let mut history = history(&xs);
        assert_eq!(history.boxes[&1].len(), HISTORY_TICKS);
        assert_eq!(history.boxes[&1][0].tick, 10 + 50 - HISTORY_TICKS as u64);
        history.record(60, []);
        assert!(history.boxes.is_empty());
        // A player with no box kept is judged at present
        assert_eq!(seen_x(&history, 7.0, Some(59.0)), 7.0);
    }

    #[test]
    fn a_teleport_is_seen_at_once_as_the_clients_draw_it() {
        // At x = 0, then sent 300 blocks away at tick 12
        let teleported = history(&[0.0, 0.0, 300.0, 300.0]);
        assert_eq!(seen_x(&teleported, 300.0, Some(11.0)), 300.0);
        assert_eq!(seen_x(&teleported, 300.0, Some(12.5)), 300.0);
        // The fastest fall is no teleport
        let fall = shared::players::constants::TERMINAL_VELOCITY / 60.0;
        let falling = history(&[0.0, fall]);
        assert!((seen_x(&falling, 2.0 * fall, Some(10.5)) - fall * 0.5).abs() < 1e-4);
    }

    #[test]
    fn no_blow_goes_back_across_a_teleport_the_player_counted_however_short() {
        // A pearl two blocks away at tick 12: slower than a fall, but counted
        let mut history = BoxHistory::default();
        let mut player = at(0.0);
        for tick in 10..12 {
            history.record(tick, [&player]);
        }
        player.teleport(Vec3::new(2.0, 0.0, 0.0), Default::default());
        for tick in 12..14 {
            history.record(tick, [&player]);
        }
        let seen = |seen: f64| history.seen_box(&player, Some(seen), cap()).center().x;
        assert_eq!(seen(11.0), 2.0);
        assert_eq!(seen(11.5), 2.0);
        assert_eq!(seen(13.0), 2.0);
    }
}
