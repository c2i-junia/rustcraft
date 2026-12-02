//! What the performance report (`client/src/perf_report`) measures in code both sides run: one
//! switch for every measure, the timed zones of code (`perf_scope!`), and the name of a message.
//!
//! Off, a timed zone costs one atomic read and nothing is stored. On, each zone adds its time to
//! a table that the report drains once a second (`take_scopes`) and reads at the end of each
//! frame (`take_frame_scopes`), to tell where the time of a slow frame went. The integrated
//! server runs in the client's process: its zones land in the same table, named `server.*`.

use std::collections::HashMap;
use std::fmt::{self, Debug, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

static ENABLED: AtomicBool = AtomicBool::new(false);
static SCOPES: Mutex<Option<HashMap<&'static str, ScopeTotals>>> = Mutex::new(None);

/// Whether the measures are on: the client's report is recording, or `RUSTCRAFT_PERF` is set.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Turns the measures on or off. Off, the table of the zones is emptied.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        *SCOPES.lock().unwrap() = None;
    }
}

#[derive(Default, Clone, Copy)]
struct ScopeTotals {
    /// Since the last `take_scopes`: the time, the runs and the longest run (ms).
    total_ms: f64,
    calls: u32,
    max_ms: f64,
    /// Since the last `take_frame_scopes` (ms).
    frame_ms: f64,
}

/// A zone's time over a second: its total, its runs and its longest run (ms).
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeSecond {
    pub name: &'static str,
    pub total_ms: f64,
    pub calls: u32,
    pub max_ms: f64,
}

/// Times the zone `name` until it is dropped, when the measures are on.
pub struct ScopeGuard {
    name: &'static str,
    start: Option<Instant>,
}

/// Starts timing the zone `name`: see `perf_scope!`.
#[inline]
pub fn scope(name: &'static str) -> ScopeGuard {
    ScopeGuard {
        name,
        start: enabled().then(Instant::now),
    }
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            record(self.name, start.elapsed().as_secs_f64() * 1e3);
        }
    }
}

/// The zones whose every run is kept (`keep_samples`), with the runs since the last
/// `take_samples`. Read only by the benchmarks.
static SAMPLED: AtomicBool = AtomicBool::new(false);
static SAMPLES: Mutex<Option<HashMap<&'static str, Vec<f64>>>> = Mutex::new(None);

/// Keeps the time of each run of the zone `name` from now on, for `take_samples`: a benchmark
/// reads the spread of its runs (median, p99), which the totals of a second do not tell.
pub fn keep_samples(name: &'static str) {
    SAMPLES
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .entry(name)
        .or_default();
    SAMPLED.store(true, Ordering::Relaxed);
}

/// The time of each run of the zone `name` since the last call (ms), if it is kept
/// (`keep_samples`).
pub fn take_samples(name: &'static str) -> Vec<f64> {
    SAMPLES
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|samples| samples.get_mut(name))
        .map(std::mem::take)
        .unwrap_or_default()
}

/// Adds a run of `ms` to the zone `name`.
pub fn record(name: &'static str, ms: f64) {
    if SAMPLED.load(Ordering::Relaxed) {
        if let Some(runs) = SAMPLES
            .lock()
            .unwrap()
            .as_mut()
            .and_then(|samples| samples.get_mut(name))
        {
            runs.push(ms);
        }
    }
    let mut scopes = SCOPES.lock().unwrap();
    let totals = scopes
        .get_or_insert_with(HashMap::new)
        .entry(name)
        .or_default();
    totals.total_ms += ms;
    totals.calls += 1;
    totals.max_ms = totals.max_ms.max(ms);
    totals.frame_ms += ms;
}

/// Times the rest of the enclosing block as the zone named so, when the measures are on:
/// `perf_scope!("chunks.receive");`.
#[macro_export]
macro_rules! perf_scope {
    ($name:expr) => {
        let _perf_scope = $crate::perf::scope($name);
    };
}

/// The zones that ran since the last call, by name, and starts over.
pub fn take_scopes() -> Vec<ScopeSecond> {
    let mut scopes = SCOPES.lock().unwrap();
    let Some(scopes) = scopes.as_mut() else {
        return Vec::new();
    };
    let mut taken: Vec<ScopeSecond> = scopes
        .iter_mut()
        .filter(|(_, t)| t.calls > 0)
        .map(|(name, t)| {
            let second = ScopeSecond {
                name,
                total_ms: t.total_ms,
                calls: t.calls,
                max_ms: t.max_ms,
            };
            (t.total_ms, t.calls, t.max_ms) = (0., 0, 0.);
            second
        })
        .collect();
    taken.sort_by(|a, b| a.name.cmp(b.name));
    taken
}

/// The `count` zones that took the most time since the last call (name, ms), and starts over.
pub fn take_frame_scopes(count: usize) -> Vec<(&'static str, f64)> {
    let mut scopes = SCOPES.lock().unwrap();
    let Some(scopes) = scopes.as_mut() else {
        return Vec::new();
    };
    let mut frame: Vec<(&'static str, f64)> = scopes
        .iter_mut()
        .filter(|(_, t)| t.frame_ms > 0.)
        .map(|(name, t)| (*name, std::mem::take(&mut t.frame_ms)))
        .collect();
    frame.sort_by(|a, b| b.1.total_cmp(&a.1));
    frame.truncate(count);
    frame
}

/// The name of the variant of `value`, an enum deriving `Debug`, without writing the rest:
/// `WorldUpdate` for a `ServerToClientMessage::WorldUpdate(..)`, at the cost of its name.
pub fn variant_name(value: &impl Debug) -> String {
    struct UpToFields(String);
    impl Write for UpToFields {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            match s.find(['(', ' ', '{']) {
                Some(end) => {
                    self.0.push_str(&s[..end]);
                    Err(fmt::Error)
                }
                None => {
                    self.0.push_str(s);
                    Ok(())
                }
            }
        }
    }
    let mut name = UpToFields(String::new());
    let _ = write!(name, "{value:?}");
    name.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The switch and the table are global: the tests that touch them run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn a_zone_counts_nothing_while_the_measures_are_off() {
        let _serial = SERIAL.lock().unwrap();
        set_enabled(false);
        {
            perf_scope!("test.off");
        }
        assert!(take_scopes().is_empty());
    }

    #[test]
    fn a_zone_adds_its_runs_to_the_second_and_to_the_frame() {
        let _serial = SERIAL.lock().unwrap();
        set_enabled(true);
        record("test.a", 2.);
        record("test.a", 3.);
        record("test.b", 1.);
        let frame = take_frame_scopes(1);
        assert_eq!(frame, vec![("test.a", 5.)]);
        // the frame starts over, the second goes on
        assert!(take_frame_scopes(5).is_empty());
        let second = take_scopes();
        assert_eq!(second.len(), 2);
        assert_eq!(second[0].name, "test.a");
        assert_eq!(
            (second[0].total_ms, second[0].calls, second[0].max_ms),
            (5., 2, 3.)
        );
        assert!(take_scopes().is_empty());
        set_enabled(false);
    }

    #[test]
    fn the_variant_is_named_without_its_fields() {
        #[allow(dead_code)]
        #[derive(Debug)]
        enum Message {
            Tuple(Vec<u32>),
            Fields { at: u32 },
            Unit,
        }
        assert_eq!(variant_name(&Message::Tuple(vec![1; 1000])), "Tuple");
        assert_eq!(variant_name(&Message::Fields { at: 3 }), "Fields");
        assert_eq!(variant_name(&Message::Unit), "Unit");
    }
}
