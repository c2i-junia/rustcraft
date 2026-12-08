//! A blow on a player is judged where its striker saw the target, not where the target is when
//! the blow reaches the server (`docs/design/combat.md`, A1).
//!
//! A client draws the other players a little in the past, between the states the server sent
//! of the ticks around the time it draws (`RemoteClock::render_tick`), and each of its inputs
//! tells that time (`PlayerFrameInput::remote_tick`). The server keeps the box of each player at
//! the end of each of the last `HISTORY_TICKS` ticks (`BoxHistory`), the very states it sent,
//! and tests a blow against the target's box between the two around that time, as the client
//! drew it. A claim older than `REWIND_CAP_TICKS` is taken at that limit. Only the hit test goes
//! back: the target's shield, its invulnerability and its death are judged at present
//! (`combat::land`), and its present box must still be within reach of the striker, by
//! `PRESENT_LEEWAY` more, with nothing solid between them (`combat::interact`).

use std::collections::VecDeque;

use bevy::math::bounding::Aabb3d;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::Player;

use crate::init::ServerTime;
use crate::world::data::ServerWorldMap;

/// The ticks of boxes kept of each player: 500 ms.
pub const HISTORY_TICKS: usize = 10;
/// How far behind the present a blow is judged at most, in ticks: 300 ms. A client draws the
/// others `INTERPOLATION_DELAY` (100 ms) and half its ping behind the server, and its click
/// takes the other half of its ping and up to a tick more to be read: 250 to 300 ms at 150 ms
/// of ping. The design's 200 ms refused a third of the blows seen on screen at that ping
/// (`server/tests/fair_hits.rs`).
pub const REWIND_CAP_TICKS: f64 = 6.0;
/// How much farther than its reach the striker may be from the target's present box, in blocks.
pub const PRESENT_LEEWAY: f32 = 1.0;
/// How fast a player may go before a move between two ticks is a teleport, which the clients
/// draw at once (`player::interpolation::TELEPORT_SPEED`), in blocks per tick: 100 blocks/s.
const TELEPORT_PER_TICK: f32 = 100.0 / shared::TICKS_PER_SECOND as f32;
/// The ticks between two states that the teleport speed counts at most, as the clients do.
const TELEPORT_GAP_TICKS: u64 = 4;

/// The box of a player at the end of a tick: its middle and its half size.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    tick: u64,
    centre: Vec3,
    half: Vec3,
}

impl Sample {
    /// Whether going from `self` to `to` is too fast to be a move, as a client tells it.
    fn teleports_to(&self, to: &Sample) -> bool {
        let ticks = to
            .tick
            .saturating_sub(self.tick)
            .clamp(1, TELEPORT_GAP_TICKS);
        self.centre.distance(to.centre) > TELEPORT_PER_TICK * ticks as f32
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
            });
            while samples.len() > HISTORY_TICKS {
                samples.pop_front();
            }
        }
        self.boxes.retain(|id, _| here.contains(id));
    }

    /// The box of the player `id` as a client that drew the others at the tick `seen` saw it,
    /// its present box being of middle `centre` and half size `half`: between the boxes of the
    /// ticks around `seen`, taken no further back than `REWIND_CAP_TICKS`, nor after the
    /// present. A teleport is seen at once, as the clients draw it. The present box without
    /// `seen`, or without a box kept.
    pub fn seen_box(&self, id: PlayerId, centre: Vec3, half: Vec3, seen: Option<f64>) -> Aabb3d {
        let present = Aabb3d::new(centre, half);
        let (Some(last), Some(seen), Some(kept)) = (
            self.last,
            seen.filter(|seen| seen.is_finite()),
            self.boxes.get(&id),
        ) else {
            return present;
        };
        let now = last + 1;
        let at = seen.clamp(now as f64 - REWIND_CAP_TICKS, now as f64);
        let mut samples: Vec<Sample> = kept.iter().copied().filter(|s| s.tick < now).collect();
        samples.push(Sample {
            tick: now,
            centre,
            half,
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
                }
            }
        };
        Aabb3d::new(sample.centre, sample.half)
    }
}

/// Keeps the box of every player at the end of the tick, as it is sent to the clients.
pub fn record_boxes_system(mut world_map: ResMut<ServerWorldMap>, time: Res<ServerTime>) {
    let map = &mut *world_map;
    map.boxes.record(time.0, map.players.values());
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

    fn seen_x(history: &BoxHistory, present: f32, seen: Option<f64>) -> f32 {
        let seen = history.seen_box(1, Vec3::new(present, 0.0, 0.0), HALF, seen);
        assert!(Vec3::from(seen.half_size()).abs_diff_eq(HALF, 1e-5));
        seen.center().x
    }

    #[test]
    fn a_blow_is_judged_on_the_box_between_the_two_ticks_around_the_time_seen() {
        // Ticks 10 to 13 recorded; the present is tick 14
        let history = history(&[0.0, 1.0, 2.0, 3.0]);
        assert!((seen_x(&history, 4.0, Some(11.0)) - 1.0).abs() < 1e-5);
        assert!((seen_x(&history, 4.0, Some(11.25)) - 1.25).abs() < 1e-5);
        assert!((seen_x(&history, 4.0, Some(13.5)) - 3.5).abs() < 1e-5);
        // Between the last tick kept and the present box
        assert!((seen_x(&history, 5.0, Some(13.5)) - 4.0).abs() < 1e-5);
    }

    #[test]
    fn a_claim_too_old_is_taken_at_the_limit_and_one_ahead_at_the_present() {
        let xs: Vec<f32> = (0..10).map(|i| i as f32).collect();
        // Ticks 10 to 19 recorded; the present, tick 20, at x = 10
        let history = history(&xs);
        let limit = 10.0 - REWIND_CAP_TICKS as f32;
        assert!((seen_x(&history, 10.0, Some(2.0)) - limit).abs() < 1e-5);
        // A claim within the limit is taken as it is
        let within = 20.0 - REWIND_CAP_TICKS + 0.5;
        assert!((seen_x(&history, 10.0, Some(within)) - (limit + 0.5)).abs() < 1e-5);
        assert_eq!(seen_x(&history, 10.0, Some(25.0)), 10.0);
        // No time seen, or none that is a number: the present
        assert_eq!(seen_x(&history, 10.0, None), 10.0);
        assert_eq!(seen_x(&history, 10.0, Some(f64::NAN)), 10.0);
    }

    #[test]
    fn only_the_last_ticks_are_kept_and_the_players_gone_forgotten() {
        let xs: Vec<f32> = (0..30).map(|i| i as f32 * 0.1).collect();
        let mut history = history(&xs);
        assert_eq!(history.boxes[&1].len(), HISTORY_TICKS);
        assert_eq!(history.boxes[&1][0].tick, 10 + 30 - HISTORY_TICKS as u64);
        history.record(40, []);
        assert!(history.boxes.is_empty());
        // A player with no box kept is judged at present
        assert_eq!(seen_x(&history, 7.0, Some(39.0)), 7.0);
    }

    #[test]
    fn a_teleport_is_seen_at_once_as_the_clients_draw_it() {
        // At x = 0, then sent 300 blocks away at tick 12
        let teleported = history(&[0.0, 0.0, 300.0, 300.0]);
        assert_eq!(seen_x(&teleported, 300.0, Some(11.0)), 300.0);
        assert_eq!(seen_x(&teleported, 300.0, Some(12.5)), 300.0);
        // The fastest fall is no teleport
        let fall = shared::players::constants::TERMINAL_VELOCITY / 20.0;
        let falling = history(&[0.0, fall]);
        assert!((seen_x(&falling, 2.0 * fall, Some(10.5)) - fall * 0.5).abs() < 1e-4);
    }
}
