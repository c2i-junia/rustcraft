//! The spooling thread's copy of the recorder, which the snapshots are made from: the main thread
//! hands it what the recorder added, a second at a time (`Follower::take`), so that a snapshot
//! copies nothing on the main thread. It follows the recorder from the moment telemetry is on:
//! a snapshot taken soon after sees only that much.

use std::collections::HashMap;
use std::time::Instant;

use super::super::recorder::{Event, Frame, Place, Recorder, Second};

/// What the recorder added since the last feed.
pub struct Feed {
    /// The recorder's start: another one starts the copy over.
    origin: Instant,
    started_at: chrono::DateTime<chrono::Local>,
    frames: Vec<Frame>,
    seconds: Vec<Second>,
    events: Vec<Event>,
    /// The names added (the recorder only ever adds to its list).
    names: Vec<String>,
    /// The places, when there are new ones.
    places: Option<HashMap<u16, Place>>,
}

/// Where the main thread is in the recorder: what it handed over already.
#[derive(Default)]
pub struct Follower {
    origin: Option<Instant>,
    last_frame: f32,
    last_second: f32,
    events_seen: u64,
    names: usize,
    places: usize,
}

impl Follower {
    /// Whether the recorder ended a second since the last feed, or is another recorder.
    pub fn due(&self, recorder: &Recorder) -> bool {
        self.origin != Some(recorder.origin)
            || recorder
                .seconds
                .back()
                .is_some_and(|s| s.t > self.last_second)
    }

    /// What `recorder` added since the last call. A recorder not followed yet is followed from
    /// now on: its past is never copied.
    pub fn take(&mut self, recorder: &Recorder) -> Feed {
        if self.origin != Some(recorder.origin) {
            *self = Follower {
                origin: Some(recorder.origin),
                last_frame: recorder.frames.back().map_or(f32::MIN, |f| f.t),
                last_second: recorder.seconds.back().map_or(f32::MIN, |s| s.t),
                events_seen: recorder.events_pushed,
                names: 0,
                places: 0,
            };
        }
        let fresh = recorder
            .frames
            .iter()
            .rev()
            .take_while(|f| f.t > self.last_frame)
            .count();
        let frames: Vec<Frame> = recorder
            .frames
            .range(recorder.frames.len() - fresh..)
            .copied()
            .collect();
        let fresh = recorder
            .seconds
            .iter()
            .rev()
            .take_while(|s| s.t > self.last_second)
            .count();
        let seconds: Vec<Second> = recorder
            .seconds
            .range(recorder.seconds.len() - fresh..)
            .cloned()
            .collect();
        let fresh = recorder
            .events_pushed
            .saturating_sub(self.events_seen)
            .min(recorder.events.len() as u64) as usize;
        let events: Vec<Event> = recorder
            .events
            .range(recorder.events.len() - fresh..)
            .cloned()
            .collect();
        self.last_frame = frames.last().map_or(self.last_frame, |f| f.t);
        self.last_second = seconds.last().map_or(self.last_second, |s| s.t);
        self.events_seen = recorder.events_pushed;
        let names = recorder.names.list[self.names.min(recorder.names.list.len())..].to_vec();
        self.names = recorder.names.list.len();
        let places = (recorder.places.len() != self.places).then(|| recorder.places.clone());
        self.places = recorder.places.len();
        Feed {
            origin: recorder.origin,
            started_at: recorder.started_at,
            frames,
            seconds,
            events,
            names,
            places,
        }
    }
}

/// Adds `feed` to the copy, made anew for another recorder.
pub fn apply(mirror: &mut Option<Recorder>, feed: Feed) {
    let mirror = match mirror {
        Some(mirror) if mirror.origin == feed.origin => mirror,
        _ => {
            let mut fresh = Recorder::new();
            fresh.origin = feed.origin;
            fresh.started_at = feed.started_at;
            mirror.insert(fresh)
        }
    };
    for frame in feed.frames {
        mirror.keep_frame(frame);
    }
    for second in feed.seconds {
        mirror.push_second(second);
    }
    for event in feed.events {
        mirror.push_event(event.t, event.kind);
    }
    for name in &feed.names {
        mirror.names.id(name);
    }
    if let Some(places) = feed.places {
        mirror.places = places;
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::recorder::EventKind;
    use super::*;

    fn frame(t: f32) -> Frame {
        Frame {
            t,
            frame: 16.,
            ..Default::default()
        }
    }

    #[test]
    fn the_copy_follows_the_recorder_from_the_moment_it_is_fed() {
        let mut recorder = Recorder::new();
        recorder.keep_frame(frame(0.5));
        recorder.push_event(0.5, EventKind::Mark);
        let early = recorder.names.id("before");
        let mut follower = Follower::default();
        let mut mirror = None;
        assert!(follower.due(&recorder));
        apply(&mut mirror, follower.take(&recorder));
        // the past is not copied, the names and places are
        let copy = mirror.as_ref().unwrap();
        assert!(copy.frames.is_empty() && copy.events.is_empty());
        assert_eq!(copy.names.list, vec!["before".to_string()]);

        recorder.keep_frame(frame(1.0));
        recorder.keep_frame(frame(1.5));
        let id = recorder.names.id("client::system");
        recorder.places.insert(id, Place::Update);
        recorder.push_second(Second {
            t: 2.,
            systems: vec![(id, 1., 1, 1.), (early, 1., 1, 1.)],
            ..Default::default()
        });
        recorder.push_event(1.6, EventKind::Mark);
        assert!(follower.due(&recorder));
        apply(&mut mirror, follower.take(&recorder));
        assert!(!follower.due(&recorder));
        let copy = mirror.as_ref().unwrap();
        assert_eq!(copy.origin, recorder.origin);
        assert_eq!(
            copy.frames.iter().map(|f| f.t).collect::<Vec<_>>(),
            [1.0, 1.5]
        );
        assert_eq!(copy.seconds.len(), 1);
        assert_eq!(copy.events.len(), 1);
        assert_eq!(copy.names.list, recorder.names.list);
        assert_eq!(copy.places, recorder.places);

        // nothing twice
        apply(&mut mirror, follower.take(&recorder));
        let copy = mirror.as_ref().unwrap();
        assert_eq!(
            (copy.frames.len(), copy.seconds.len(), copy.events.len()),
            (2, 1, 1)
        );

        // another recorder starts the copy over
        let other = Recorder::new();
        assert!(follower.due(&other));
        apply(&mut mirror, follower.take(&other));
        let copy = mirror.as_ref().unwrap();
        assert_eq!(copy.origin, other.origin);
        assert!(copy.frames.is_empty() && copy.names.list.is_empty());
    }
}
