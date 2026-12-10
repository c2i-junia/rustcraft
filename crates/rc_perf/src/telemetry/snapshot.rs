//! Snapshots: the whole report of a moment (the JSON the viewer reads, `report::json`), sent when
//! the player marks a lag (F9), when a frame takes over 250 ms or over a second (a stall), when
//! the game runs under 30 FPS for 30 seconds in a row, and the last batch of a session written by
//! a panic. Three a session at most, ten a day, a minute apart (`Triggers`, the day's count in
//! `snapshots.ron`).

use std::path::Path;

use bevy::log::warn;
use rustcraft_protocol::telemetry::{gzip, EventKind, EventSample, SecondSample};
use serde::{Deserialize, Serialize};

use super::spool::{Item, Spool};

/// What the day's count is kept in, in the telemetry folder.
pub const DAY_FILE: &str = "snapshots.ron";

/// The caps of the snapshots.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub per_session: u32,
    pub per_day: u32,
    /// Seconds between two of a session.
    pub gap: f32,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            per_session: 3,
            per_day: 10,
            gap: 60.,
        }
    }
}

/// A frame this long (ms) calls for a snapshot, and one this long is a stall.
const LONG_FRAME_MS: f32 = 250.;
const STALL_MS: f32 = 1000.;
/// Under this many frames a second in game, for this many seconds in a row, calls for one.
const LOW_FPS: u32 = 30;
const LOW_FPS_SECONDS: f32 = 30.;
/// A long frame counts once the game has been in a world this long: entering one is slow.
const SETTLE_SECONDS: f32 = 5.;

/// When a session takes its snapshots.
#[derive(Debug)]
pub struct Triggers {
    caps: Caps,
    taken: u32,
    /// When the last was taken, in the session's time.
    last: Option<f32>,
    /// Since when the game runs under `LOW_FPS` in game, and whether that stretch took one.
    slow_since: Option<f32>,
    slow_fired: bool,
    /// Since when the game is in a world (the state `Game`).
    game_since: Option<f32>,
}

impl Triggers {
    pub fn new(caps: Caps) -> Self {
        Self {
            caps,
            taken: 0,
            last: None,
            slow_since: None,
            slow_fired: false,
            game_since: None,
        }
    }

    /// The reason of a snapshot that the new `seconds` and `events` of the session call for,
    /// if the caps allow one: `today` were taken today already. Counts it as taken.
    pub fn check(
        &mut self,
        seconds: &[SecondSample],
        events: &[EventSample],
        today: u32,
    ) -> Option<(&'static str, f32)> {
        let mut wanted: Option<(&'static str, f32)> = None;
        let mut want = |reason: &'static str, t: f32, rank: u8| {
            let ranks = ["mark", "stall", "frame", "low_fps"];
            let better = wanted
                .is_none_or(|(r, _)| rank < ranks.iter().position(|x| *x == r).unwrap_or(9) as u8);
            if better {
                wanted = Some((reason, t));
            }
        };
        for second in seconds {
            if second.state == "Game" {
                // a second ends at `t`
                self.game_since.get_or_insert(second.t - 1.);
            } else {
                self.game_since = None;
            }
            let slow = second.state == "Game" && second.frames < LOW_FPS;
            if !slow {
                self.slow_since = None;
                self.slow_fired = false;
                continue;
            }
            // a second ends at `t`: the stretch began a second before the first slow one
            let since = *self.slow_since.get_or_insert(second.t - 1.);
            if !self.slow_fired && second.t - since >= LOW_FPS_SECONDS {
                self.slow_fired = true;
                want("low_fps", second.t, 3);
            }
        }
        let settled = |t: f32| {
            self.game_since
                .is_some_and(|since| t >= since + SETTLE_SECONDS)
        };
        for event in events {
            match &event.kind {
                EventKind::Mark => want("mark", event.t, 0),
                EventKind::Hitch { frame_ms, .. } if *frame_ms > STALL_MS && settled(event.t) => {
                    want("stall", event.t, 1)
                }
                EventKind::Hitch { frame_ms, .. }
                    if *frame_ms > LONG_FRAME_MS && settled(event.t) =>
                {
                    want("frame", event.t, 2)
                }
                _ => {}
            }
        }
        let (reason, t) = wanted?;
        let apart = self.last.is_none_or(|last| t - last >= self.caps.gap);
        if self.taken >= self.caps.per_session || today >= self.caps.per_day || !apart {
            return None;
        }
        self.taken += 1;
        self.last = Some(t);
        Some((reason, t))
    }
}

/// The snapshots taken on a day, as `snapshots.ron` keeps them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Day {
    /// `YYYY-MM-DD`, the local date.
    pub day: String,
    pub count: u32,
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// How many snapshots were taken on `day`.
pub fn taken_on(folder: &Path, day: &str) -> u32 {
    std::fs::read_to_string(folder.join(DAY_FILE))
        .ok()
        .and_then(|text| ron::from_str::<Day>(&text).ok())
        .filter(|kept| kept.day == day)
        .map_or(0, |kept| kept.count)
}

/// Counts one more snapshot taken on `day`.
pub fn count_one(folder: &Path, day: &str) {
    let count = taken_on(folder, day) + 1;
    let day = Day {
        day: day.to_string(),
        count,
    };
    if let Ok(text) = ron::ser::to_string(&day) {
        let _ = std::fs::create_dir_all(folder);
        let _ =
            rc_core::atomic_write::write_atomically(&folder.join(DAY_FILE), text.as_bytes(), false);
    }
}

/// Writes the report's JSON of a snapshot, compressed, into the spool.
pub fn spool_snapshot(spool: &Spool, item: &Item, json: &str) {
    if let Err(error) = spool.push(item, &gzip(json.as_bytes())) {
        warn!("Telemetry: a snapshot could not be spooled: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn second(t: f32, frames: u32) -> SecondSample {
        SecondSample {
            t,
            frames,
            state: "Game".into(),
            ..Default::default()
        }
    }

    fn event(t: f32, kind: EventKind) -> EventSample {
        EventSample { t, kind }
    }

    fn hitch(frame_ms: f32) -> EventKind {
        EventKind::Hitch {
            frame_ms,
            main_ms: frame_ms,
            render_ms: 0.,
            culprit: rustcraft_protocol::telemetry::Culprit::Unknown,
            top: vec![],
        }
    }

    #[test]
    fn each_cause_calls_for_a_snapshot_a_minute_apart_three_a_session() {
        let mut triggers = Triggers::new(Caps::default());
        assert_eq!(triggers.check(&[second(1., 60)], &[], 0), None);
        assert_eq!(
            triggers.check(&[], &[event(2., hitch(100.))], 0),
            None,
            "a hitch under 250 ms"
        );
        assert_eq!(
            triggers.check(&[], &[event(3., hitch(300.))], 0),
            None,
            "entering the world is slow"
        );
        assert_eq!(
            triggers.check(&[], &[event(6., hitch(300.))], 0),
            Some(("frame", 6.))
        );
        // too soon after the last
        assert_eq!(triggers.check(&[], &[event(30., EventKind::Mark)], 0), None);
        // a mark wins over a stall of the same frame
        assert_eq!(
            triggers.check(
                &[],
                &[event(70., hitch(1500.)), event(70.5, EventKind::Mark)],
                0
            ),
            Some(("mark", 70.5))
        );
        assert_eq!(
            triggers.check(&[], &[event(140., hitch(1500.))], 0),
            Some(("stall", 140.))
        );
        // the session took its three
        assert_eq!(
            triggers.check(&[], &[event(300., EventKind::Mark)], 0),
            None
        );

        // out of the world (loading, or in the menus), a long frame does not call for one
        let mut loading = Triggers::new(Caps::default());
        let second = SecondSample {
            state: "PreGameLoading".into(),
            ..second(10., 5)
        };
        assert_eq!(
            loading.check(&[second], &[event(9.5, hitch(2000.))], 0),
            None
        );
    }

    #[test]
    fn thirty_slow_seconds_in_a_row_call_for_one_snapshot() {
        let mut triggers = Triggers::new(Caps::default());
        let slow: Vec<SecondSample> = (1..=29).map(|t| second(t as f32, 20)).collect();
        assert_eq!(triggers.check(&slow, &[], 0), None);
        // a fast second starts the count over
        assert_eq!(triggers.check(&[second(30., 60)], &[], 0), None);
        let slow: Vec<SecondSample> = (31..=60).map(|t| second(t as f32, 20)).collect();
        assert_eq!(triggers.check(&slow, &[], 0), Some(("low_fps", 60.)));
        // the same stretch does not call again
        let slow: Vec<SecondSample> = (61..=200).map(|t| second(t as f32, 20)).collect();
        assert_eq!(triggers.check(&slow, &[], 0), None);
        // in the menus, slow seconds do not count
        let mut menus = Triggers::new(Caps::default());
        let slow: Vec<SecondSample> = (1..=60)
            .map(|t| SecondSample {
                state: "PreGameLoading".into(),
                ..second(t as f32, 5)
            })
            .collect();
        assert_eq!(menus.check(&slow, &[], 0), None);
    }

    #[test]
    fn ten_a_day_at_most() {
        let folder = tempfile::tempdir().unwrap();
        let day = "2026-12-03";
        for _ in 0..10 {
            count_one(folder.path(), day);
        }
        assert_eq!(taken_on(folder.path(), day), 10);
        assert_eq!(taken_on(folder.path(), "2026-12-04"), 0);
        let mut triggers = Triggers::new(Caps::default());
        assert_eq!(
            triggers.check(
                &[],
                &[event(1., EventKind::Mark)],
                taken_on(folder.path(), day)
            ),
            None
        );
        assert_eq!(
            triggers.check(&[], &[event(2., EventKind::Mark)], 0),
            Some(("mark", 2.))
        );
    }
}
