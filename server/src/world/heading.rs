//! Where each player travels, which orders the chunks the server loads and sends to it: those
//! ahead before those behind at equal distance (`shared::world::heading_offsets`). A player's
//! velocity says nothing of a flight, which moves it without one: its heading is read from how
//! far it went over the last half second.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bevy::math::{Vec3, Vec3Swizzles};
use shared::messages::PlayerId;
use shared::players::Player;
use shared::world::heading_of;

/// How often a heading is worked out anew.
const SAMPLE: Duration = Duration::from_millis(500);

/// The heading of each player (`heading_of`), from where it was at the last sample.
#[derive(Default, Debug)]
pub struct Headings(HashMap<PlayerId, Track>);

#[derive(Debug)]
struct Track {
    from: Vec3,
    at: Instant,
    heading: Option<u8>,
}

impl Headings {
    /// Follows `players`, at `now`: a player's heading changes at most every `SAMPLE`.
    pub fn update<'a>(&mut self, players: impl IntoIterator<Item = &'a Player>, now: Instant) {
        let mut seen = Vec::new();
        for player in players {
            seen.push(player.id);
            let track = self.0.entry(player.id).or_insert(Track {
                from: player.position,
                at: now,
                heading: None,
            });
            let elapsed = now.saturating_duration_since(track.at);
            if elapsed < SAMPLE {
                continue;
            }
            let moved = (player.position - track.from).xz();
            let speed = moved.length() / elapsed.as_secs_f32();
            track.heading = heading_of(moved, speed, track.heading);
            track.from = player.position;
            track.at = now;
        }
        self.0.retain(|id, _| seen.contains(id));
    }

    /// The heading of `player`: none until it moves fast enough.
    pub fn of(&self, player: PlayerId) -> Option<u8> {
        self.0.get(&player).and_then(|track| track.heading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_flying_east_heads_east_after_half_a_second_and_one_standing_has_none() {
        let mut flyer = Player {
            id: 1,
            ..Default::default()
        };
        let still = Player {
            id: 2,
            ..Default::default()
        };
        let mut headings = Headings::default();
        let start = Instant::now();
        headings.update([&flyer, &still], start);
        flyer.position.x += 10.0;
        headings.update([&flyer, &still], start + Duration::from_millis(250));
        assert_eq!(headings.of(1), None, "not sampled yet");
        flyer.position.x += 10.0;
        headings.update([&flyer, &still], start + Duration::from_millis(500));
        assert_eq!(headings.of(1), Some(0));
        assert_eq!(headings.of(2), None);
        // gone, forgotten
        headings.update([&still], start + Duration::from_secs(1));
        assert_eq!(headings.of(1), None);
    }
}
