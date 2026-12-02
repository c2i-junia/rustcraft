//! The time of each system, from the spans Bevy opens around every run of a system (its `trace`
//! feature), and of the spans our own crates open (`info_span!` in `client`, `server`,
//! `shared`). A layer of the log adds each run's time to the span's name while the measures are
//! on (`shared::perf`); the report drains the totals once a second and at each frame's end.
//!
//! Every other span is refused when its call site registers: Bevy's spans of schedules, of
//! conditions cost nothing then. A system's span is made once, when the system is added, and
//! only if the report was on when the game started (`want_spans`, from `main`): otherwise Bevy
//! holds an empty span, which costs nothing. Made, a run costs its enter and exit in the registry, about
//! 50 ns while the measures are off and 180 ns while they are on (`span_cost`).
//!
//! The commands a system queued are timed when they are applied, as `<system> [commands]`.
//! A system that runs a schedule (`run_fixed_main_schedule`, the state transitions) includes
//! the systems it runs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::subscriber::Interest;
use bevy::log::tracing::{span, Metadata, Subscriber};
use bevy::log::tracing_subscriber::layer::Context;
use bevy::log::tracing_subscriber::registry::LookupSpan;
use bevy::log::tracing_subscriber::Layer;

/// The runs of one name.
#[derive(Default)]
struct Timing {
    name: String,
    total_ns: AtomicU64,
    calls: AtomicU32,
    max_ns: AtomicU64,
    frame_ns: AtomicU64,
}

/// Whether the spans of the systems are made: set before the systems are added.
static SPANS_WANTED: AtomicBool = AtomicBool::new(false);

/// Makes the spans of the systems added from now on, to be timed.
pub fn want_spans(on: bool) {
    SPANS_WANTED.store(on, Ordering::Relaxed);
}

/// Every name timed so far, and the same by name (two spans of one name share it).
static TIMINGS: Mutex<Vec<Arc<Timing>>> = Mutex::new(Vec::new());
static BY_NAME: Mutex<Option<HashMap<String, Arc<Timing>>>> = Mutex::new(None);

thread_local! {
    /// The spans entered on this thread and not yet left, with when.
    static ENTERED: RefCell<Vec<(u64, Instant)>> = const { RefCell::new(Vec::new()) };
}

/// A name's time over a second: total, runs, longest run (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct SystemSecond {
    pub name: String,
    pub total_ms: f64,
    pub calls: u32,
    pub max_ms: f64,
}

/// Whether the spans of this call site are timed.
fn timed(meta: &Metadata<'_>) -> bool {
    let target = meta.target();
    (matches!(meta.name(), "system" | "system_commands") && target.starts_with("bevy_ecs"))
        || ["client", "server", "shared"]
            .iter()
            .any(|own| target == *own || target.starts_with(&format!("{own}::")))
}

fn timing_named(name: String) -> Arc<Timing> {
    let mut by_name = BY_NAME.lock().unwrap();
    let by_name = by_name.get_or_insert_with(HashMap::new);
    if let Some(timing) = by_name.get(&name) {
        return timing.clone();
    }
    let timing = Arc::new(Timing {
        name: name.clone(),
        ..Default::default()
    });
    by_name.insert(name, timing.clone());
    TIMINGS.lock().unwrap().push(timing.clone());
    timing
}

/// The layer, outermost of ours so that its refusals hold (`main.rs`).
pub struct SystemTimes;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for SystemTimes {
    fn register_callsite(&self, meta: &'static Metadata<'static>) -> Interest {
        if !meta.is_span() {
            Interest::always()
        } else if timed(meta) {
            // asked at each span made: made only while wanted
            Interest::sometimes()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, meta: &Metadata<'_>, _: Context<'_, S>) -> bool {
        !meta.is_span() || (timed(meta) && SPANS_WANTED.load(Ordering::Relaxed))
    }

    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        let meta = attrs.metadata();
        let name = if matches!(meta.name(), "system" | "system_commands") {
            struct Name(Option<String>);
            impl Visit for Name {
                fn record_str(&mut self, field: &Field, value: &str) {
                    if field.name() == "name" {
                        self.0 = Some(value.to_string());
                    }
                }
                fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
                    if field.name() == "name" {
                        self.0 = Some(format!("{value:?}").trim_matches('"').to_string());
                    }
                }
            }
            let mut name = Name(None);
            attrs.record(&mut name);
            let name = name.0.unwrap_or_else(|| "system".into());
            // the commands a system queued, applied later
            if meta.name() == "system_commands" {
                format!("{name} [commands]")
            } else {
                name
            }
        } else {
            format!("{}::{}", meta.target(), meta.name())
        };
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(timing_named(name));
        }
    }

    fn on_enter(&self, id: &span::Id, _: Context<'_, S>) {
        if shared::perf::enabled() {
            ENTERED.with(|entered| entered.borrow_mut().push((id.into_u64(), Instant::now())));
        }
    }

    fn on_exit(&self, id: &span::Id, ctx: Context<'_, S>) {
        let id_bits = id.into_u64();
        let start = ENTERED.with(|entered| {
            let mut entered = entered.borrow_mut();
            let at = entered
                .iter()
                .rposition(|(entered, _)| *entered == id_bits)?;
            Some(entered.remove(at).1)
        });
        let Some(start) = start else {
            return;
        };
        let ns = start.elapsed().as_nanos() as u64;
        if let Some(span) = ctx.span(id) {
            if let Some(timing) = span.extensions().get::<Arc<Timing>>() {
                timing.total_ns.fetch_add(ns, Ordering::Relaxed);
                timing.calls.fetch_add(1, Ordering::Relaxed);
                timing.max_ns.fetch_max(ns, Ordering::Relaxed);
                timing.frame_ns.fetch_add(ns, Ordering::Relaxed);
            }
        }
    }
}

/// The names that ran since the last call, and starts over.
pub fn take_seconds() -> Vec<SystemSecond> {
    let timings = TIMINGS.lock().unwrap();
    timings
        .iter()
        .filter_map(|t| {
            let calls = t.calls.swap(0, Ordering::Relaxed);
            let total = t.total_ns.swap(0, Ordering::Relaxed);
            let max = t.max_ns.swap(0, Ordering::Relaxed);
            (calls > 0).then(|| SystemSecond {
                name: t.name.clone(),
                total_ms: total as f64 / 1e6,
                calls,
                max_ms: max as f64 / 1e6,
            })
        })
        .collect()
}

/// The `count` names that took the most time since the last call (name, ms), and starts over.
pub fn take_frame(count: usize) -> Vec<(String, f32)> {
    let timings = TIMINGS.lock().unwrap();
    let mut frame: Vec<(&Arc<Timing>, u64)> = timings
        .iter()
        .map(|t| (t, t.frame_ns.swap(0, Ordering::Relaxed)))
        .filter(|(_, ns)| *ns > 0)
        .collect();
    frame.sort_by_key(|(_, ns)| std::cmp::Reverse(*ns));
    frame
        .into_iter()
        .take(count)
        .map(|(t, ns)| (t.name.clone(), ns as f32 / 1e6))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::log::tracing;
    use bevy::log::tracing_subscriber::layer::SubscriberExt;
    use bevy::log::tracing_subscriber::Registry;

    #[test]
    fn a_span_of_ours_is_timed_and_another_is_refused() {
        let subscriber = Registry::default().with(SystemTimes);
        tracing::subscriber::with_default(subscriber, || {
            want_spans(true);
            shared::perf::set_enabled(true);
            take_seconds();
            for _ in 0..3 {
                let _ours = tracing::info_span!(target: "client::test", "timed").entered();
                let _theirs = tracing::info_span!(target: "bevy_render::x", "refused").entered();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let seconds = take_seconds();
            let ours = seconds
                .iter()
                .find(|s| s.name == "client::test::timed")
                .expect("timed");
            assert_eq!(ours.calls, 3);
            assert!(ours.total_ms >= 3.);
            assert!(!seconds.iter().any(|s| s.name.contains("refused")));
        });
    }

    /// The cost of a system's span on each run, measures off and on, in a stack of layers like
    /// Bevy's: `cargo test -p client --release span_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, not a test"]
    fn span_cost() {
        use bevy::log::tracing_subscriber::{fmt, EnvFilter, Layer as _};
        let subscriber = Registry::default()
            .with(Some(crate::perf_report::log::layer().and_then(SystemTimes)))
            .with(EnvFilter::new("info,wgpu=error"))
            .with(fmt::layer().with_writer(std::io::sink));
        tracing::subscriber::with_default(subscriber, || {
            want_spans(false);
            let unwanted = tracing::info_span!(target: "bevy_ecs::system::function_system", "system", name = "unwanted");
            assert!(unwanted.is_disabled());
            let start = Instant::now();
            for _ in 0..2_000_000 {
                let _entered = unwanted.enter();
            }
            let ns = start.elapsed().as_nanos() as f64 / 2e6;
            println!("span not made: {ns:.1} ns per run");
            want_spans(true);
            let span = tracing::info_span!(target: "bevy_ecs::system::function_system", "system", name = "bench");
            let refused =
                tracing::info_span!(target: "bevy_ecs::schedule", "schedule", name = "bench");
            assert!(refused.is_disabled());
            const RUNS: u32 = 2_000_000;
            for on in [false, true] {
                shared::perf::set_enabled(on);
                let start = Instant::now();
                for _ in 0..RUNS {
                    let _entered = span.enter();
                }
                let ns = start.elapsed().as_nanos() as f64 / RUNS as f64;
                println!(
                    "measures {}: {ns:.1} ns per run",
                    if on { "on" } else { "off" }
                );
            }
            shared::perf::set_enabled(false);
        });
    }
}
