//! The lines of the game's log the performance report keeps while it records: each warning and
//! error once, with how many times and when it was written, and the last info lines.

use std::collections::VecDeque;
use std::fmt::Debug;
use std::sync::Mutex;
use std::time::Instant;

use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::{Event, Level, Subscriber};
use bevy::log::tracing_subscriber::{layer::Context, Layer};
use bevy::log::BoxedLayer;
use bevy::prelude::*;

/// The distinct warnings and errors kept at most, and the info lines.
const MAX_PROBLEMS: usize = 300;
const MAX_INFOS: usize = 200;
/// A line is cut beyond this many characters.
const MAX_CHARS: usize = 400;

/// A warning or an error, written `count` times from `first` to `last`.
#[derive(Clone, Debug)]
pub struct Problem {
    pub level: Level,
    pub target: String,
    pub message: String,
    pub count: u32,
    pub first: Instant,
    pub last: Instant,
}

#[derive(Default)]
struct Kept {
    problems: Vec<Problem>,
    infos: VecDeque<(Instant, String, String)>,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    problems: Vec::new(),
    infos: VecDeque::new(),
});

/// What the log kept, as the report reads it.
#[derive(Clone, Debug, Default)]
pub struct LogSnapshot {
    pub problems: Vec<Problem>,
    /// When, the target, the message.
    pub infos: Vec<(Instant, String, String)>,
}

/// What the log kept since `since`.
pub fn snapshot(since: Instant) -> LogSnapshot {
    let kept = KEPT.lock().unwrap();
    LogSnapshot {
        problems: kept
            .problems
            .iter()
            .filter(|p| p.last >= since)
            .cloned()
            .collect(),
        infos: kept
            .infos
            .iter()
            .filter(|(at, _, _)| *at >= since)
            .cloned()
            .collect(),
    }
}

/// Keeps a line of the log.
pub fn keep(level: Level, target: &str, message: &str, at: Instant) {
    let mut message: String = message.chars().take(MAX_CHARS).collect();
    if message.is_empty() {
        message.push('-');
    }
    let mut kept = KEPT.lock().unwrap();
    if level > Level::WARN {
        if level == Level::INFO {
            kept.infos.push_back((at, target.to_string(), message));
            if kept.infos.len() > MAX_INFOS {
                kept.infos.pop_front();
            }
        }
        return;
    }
    if let Some(problem) = kept
        .problems
        .iter_mut()
        .find(|p| p.level == level && p.target == target && p.message == message)
    {
        problem.count += 1;
        problem.last = at;
        return;
    }
    if kept.problems.len() >= MAX_PROBLEMS {
        // the one last seen longest ago goes
        if let Some(oldest) = (0..kept.problems.len()).min_by_key(|&i| kept.problems[i].last) {
            kept.problems.swap_remove(oldest);
        }
    }
    kept.problems.push(Problem {
        level,
        target: target.to_string(),
        message,
        count: 1,
        first: at,
        last: at,
    });
}

/// The log layer that keeps the lines while the report records (`LogPlugin::custom_layer`).
pub fn layer() -> BoxedLayer {
    Box::new(KeepLines)
}

struct KeepLines;

impl<S: Subscriber> Layer<S> for KeepLines {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = *event.metadata().level();
        if !shared::perf::enabled() || level > Level::INFO {
            return;
        }
        struct Message(String);
        impl Visit for Message {
            fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                } else if self.0.len() < MAX_CHARS {
                    self.0 += &format!(" {}={value:?}", field.name());
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        keep(level, event.metadata().target(), &message.0, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_written_again_is_counted_not_kept_twice() {
        let start = Instant::now();
        let target = "perf_report::log::tests::counted";
        keep(Level::WARN, target, "the same", start);
        keep(Level::WARN, target, "the same", Instant::now());
        keep(Level::ERROR, target, "the same", Instant::now());
        keep(Level::DEBUG, target, "not kept", Instant::now());
        let kept = snapshot(start);
        let mine: Vec<_> = kept
            .problems
            .iter()
            .filter(|p| p.target == target)
            .collect();
        assert_eq!(mine.len(), 2);
        assert_eq!(mine[0].count, 2);
        assert!(!kept.infos.iter().any(|(_, t, _)| t == target));
    }
}
