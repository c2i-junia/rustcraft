//! The time of each system, from the spans Bevy opens around every run of a system (its `trace`
//! feature), and of the spans our own crates open (`info_span!` in `client`, `server`,
//! `shared`). A layer of the log adds each run's time to the span's name while the measures are
//! on (`rc_core::perf`); the report drains the totals once a second and at each frame's end.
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
//!
//! Where each system runs (`Place`): the step of the main schedule whose schedule holds it, the
//! render world, or elsewhere (the integrated server, our spans outside systems). Read from the
//! schedules of both worlds once they run (`learn_places`), so that the systems of a slow frame
//! are told by step. A system of the main schedule tells `rc_core::perf` while it runs, so that
//! the zones it runs count as the main schedule's.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use web_time::Instant;

use bevy::ecs::schedule::Schedules;
use bevy::ecs::world::World;
use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::subscriber::Interest;
use bevy::log::tracing::{span, Metadata, Subscriber};
use bevy::log::tracing_subscriber::layer::Context;
use bevy::log::tracing_subscriber::registry::LookupSpan;
use bevy::log::tracing_subscriber::Layer;

use super::recorder::PHASE_NAMES;

/// Where a system runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Place {
    /// The steps of the main schedule, in the order of `PHASE_NAMES`.
    First = 1,
    Fixed,
    Update,
    Post,
    Last,
    /// A schedule of the main world that no step names (one a system of ours runs).
    MainOther,
    /// The extract of the render world, on the main thread between two frames.
    Extract,
    /// The render world, on its own thread beside the main schedule.
    Render,
    /// A system that runs a schedule: its time is that of the systems it runs.
    Wrapper,
    /// The integrated server, our spans outside systems, a system not seen in a schedule.
    #[default]
    Elsewhere = 10,
}

impl Place {
    const ALL: [Place; 10] = [
        Place::Elsewhere,
        Place::First,
        Place::Fixed,
        Place::Update,
        Place::Post,
        Place::Last,
        Place::MainOther,
        Place::Extract,
        Place::Render,
        Place::Wrapper,
    ];

    fn from_u8(value: u8) -> Self {
        Self::ALL
            .into_iter()
            .find(|place| *place as u8 == value)
            .unwrap_or_default()
    }

    /// Whether its systems hold the main schedule back.
    pub fn is_main(self) -> bool {
        matches!(
            self,
            Place::First
                | Place::Fixed
                | Place::Update
                | Place::Post
                | Place::Last
                | Place::MainOther
        )
    }

    /// Its name in the report: a step's (`PHASE_NAMES`), or what it is.
    pub fn name(self) -> &'static str {
        match self {
            Place::First | Place::Fixed | Place::Update | Place::Post | Place::Last => {
                PHASE_NAMES[self as usize - 1]
            }
            Place::MainOther => "main, other schedules",
            Place::Extract => "extract",
            Place::Render => "render world",
            Place::Wrapper => "schedule runners",
            Place::Elsewhere => "elsewhere",
        }
    }

    /// The place of the systems of the main world's schedule labelled `label` (its `Debug`).
    fn of_main_schedule(label: &str) -> Self {
        match label {
            "First" | "PreUpdate" | "StateTransition" | "FrameStart" => Place::First,
            "RunFixedMainLoop" | "FixedMain" | "FixedFirst" | "FixedPreUpdate" | "FixedUpdate"
            | "FixedPostUpdate" | "FixedLast" => Place::Fixed,
            "Update" | "SpawnScene" => Place::Update,
            "PostUpdate" => Place::Post,
            "Last" | "FrameEnd" => Place::Last,
            "Main" => Place::Wrapper,
            "PreStartup" | "Startup" | "PostStartup" => Place::Elsewhere,
            // the state transitions run in StateTransition
            label
                if label.starts_with("OnEnter(")
                    || label.starts_with("OnExit(")
                    || label.starts_with("OnTransition") =>
            {
                Place::First
            }
            _ => Place::MainOther,
        }
    }
}

/// Systems that run schedules: their time is that of the systems they run.
pub const WRAPPERS: [&str; 8] = [
    "run_fixed_main_schedule",
    "run_render_schedule",
    "StateTransition",
    "run_enter_schedule",
    "transitions::run_enter",
    "transitions::run_exit",
    "FixedMain::run_fixed_main",
    "Main::run_main",
];

pub fn is_wrapper(name: &str) -> bool {
    WRAPPERS.iter().any(|w| name.contains(w))
}

/// The runs of one name.
#[derive(Default)]
struct Timing {
    name: String,
    /// A `Place` as `u8`.
    place: AtomicU8,
    /// Of a span of another app (`on_main_thread`): always `Place::Elsewhere`.
    elsewhere: bool,
    total_ns: AtomicU64,
    calls: AtomicU32,
    max_ns: AtomicU64,
    frame_ns: AtomicU64,
    render_stage: Option<usize>,
}

/// Whether the spans of the systems are made: set before the systems are added.
static SPANS_WANTED: AtomicBool = AtomicBool::new(false);

/// Makes the spans of the systems added from now on, to be timed.
pub fn want_spans(on: bool) {
    SPANS_WANTED.store(on, Ordering::Relaxed);
    MAIN_THREAD.with(|main| main.set(true));
}

thread_local! {
    /// Whether this thread builds the app, its main and render worlds (the one that called
    /// `want_spans`): a system made on another thread is of another app, as the integrated
    /// server's, whose systems of Bevy bear the same names as the client's.
    static MAIN_THREAD: Cell<bool> = const { Cell::new(false) };
}

fn on_main_thread() -> bool {
    MAIN_THREAD.with(Cell::get)
}

/// Every name timed so far, and the same by name (two spans of one name share it).
static TIMINGS: Mutex<Vec<Arc<Timing>>> = Mutex::new(Vec::new());
/// By name, and whether made off the main thread (`on_main_thread`).
static BY_NAME: Mutex<Option<HashMap<(String, bool), Arc<Timing>>>> = Mutex::new(None);
/// The place of each system seen in a schedule (`learn_places`).
static PLACES: Mutex<Option<HashMap<String, Place>>> = Mutex::new(None);

thread_local! {
    /// The spans entered on this thread and not yet left, with when, and the time of the systems
    /// run inside them (ns), which is not theirs (`on_exit`).
    static ENTERED: RefCell<Vec<Entered>> = const { RefCell::new(Vec::new()) };
}

/// A span entered on this thread (`ENTERED`).
struct Entered {
    id: u64,
    at: Instant,
    nested_ns: u64,
}

/// A name's time over a second: total, runs, longest run (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct SystemSecond {
    pub name: String,
    pub place: Place,
    pub total_ms: f64,
    pub calls: u32,
    pub max_ms: f64,
}

/// A name's time in a frame (ms).
pub type FrameSystem = (String, f32, Place);

/// Whether `target`, the module of a call site, is of a crate of the game.
fn is_ours(target: &str) -> bool {
    let krate = target.split("::").next().unwrap_or(target);
    ["client", "server", "shared"].contains(&krate) || krate.starts_with("rc_")
}

/// Whether the spans of this call site are timed.
fn timed(meta: &Metadata<'_>) -> bool {
    let target = meta.target();
    super::render_trace::stage(target, meta.name()).is_some()
        || (matches!(meta.name(), "system" | "system_commands") && target.starts_with("bevy_ecs"))
        || is_ours(target)
}

/// The place of the system named `name` (`<system> [commands]` is its system's) in `places`.
fn place_in(places: &HashMap<String, Place>, name: &str) -> Place {
    let system = name.strip_suffix(" [commands]").unwrap_or(name);
    places.get(system).copied().unwrap_or_default()
}

/// The timing of the spans named `name`, those of another app (`elsewhere`) apart.
fn timing_named(name: String, elsewhere: bool, render_stage: Option<usize>) -> Arc<Timing> {
    let mut by_name = BY_NAME.lock().unwrap();
    let by_name = by_name.get_or_insert_with(HashMap::new);
    let key = (name, elsewhere);
    if let Some(timing) = by_name.get(&key) {
        return timing.clone();
    }
    let name = key.0.clone();
    let place = match elsewhere {
        _ if render_stage.is_some() => Place::Render,
        true => Place::Elsewhere,
        false => PLACES
            .lock()
            .unwrap()
            .as_ref()
            .map_or(Place::Elsewhere, |places| place_in(places, &name)),
    };
    let timing = Arc::new(Timing {
        name,
        place: AtomicU8::new(place as u8),
        elsewhere,
        render_stage,
        ..Default::default()
    });
    by_name.insert(key, timing.clone());
    TIMINGS.lock().unwrap().push(timing.clone());
    timing
}

/// The place of every system of the schedules of `world`, added to `places`: the render
/// world's are `Place::Render` (its extract's `Place::Extract`), the main world's by the step
/// that runs their schedule. A name already there keeps its place: give the main world first.
pub fn places_of(world: &World, render: bool, places: &mut HashMap<String, Place>) {
    let Some(schedules) = world.get_resource::<Schedules>() else {
        return;
    };
    for (label, schedule) in schedules.iter() {
        let label = format!("{label:?}");
        let place = match (render, label.as_str()) {
            (true, "ExtractSchedule") => Place::Extract,
            (true, _) => Place::Render,
            (false, label) => Place::of_main_schedule(label),
        };
        let mut add = |name: String| {
            let place = if is_wrapper(&name) {
                Place::Wrapper
            } else {
                place
            };
            places.entry(name).or_insert(place);
        };
        // A schedule that ran holds its systems apart from its graph
        match schedule.systems() {
            Ok(systems) => systems.for_each(|(_, system)| add(system.name().to_string())),
            Err(_) => schedule
                .graph()
                .systems
                .iter()
                .for_each(|(_, system, _)| add(system.name().to_string())),
        }
    }
}

/// How many systems the schedules of `world` hold: they are read again when it changes.
pub fn systems_count(world: &World) -> usize {
    world.get_resource::<Schedules>().map_or(0, |schedules| {
        schedules.iter().map(|(_, s)| s.systems_len()).sum()
    })
}

/// Sets where each system runs (`places_of`), for the names timed so far and to come.
pub fn learn_places(places: HashMap<String, Place>) {
    for timing in TIMINGS
        .lock()
        .unwrap()
        .iter()
        .filter(|t| !t.elsewhere && t.render_stage.is_none())
    {
        let place = place_in(&places, &timing.name);
        timing.place.store(place as u8, Ordering::Relaxed);
    }
    *PLACES.lock().unwrap() = Some(places);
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
        let render_stage = super::render_trace::stage(meta.target(), meta.name());
        let name = if let Some(stage) = render_stage {
            format!("wgpu.{}", super::render_trace::STAGES[stage])
        } else if matches!(meta.name(), "system" | "system_commands") {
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
            // a system is made with its app: off the main thread, in another app
            let system = matches!(meta.name(), "system" | "system_commands");
            let elsewhere = system && !on_main_thread();
            span.extensions_mut()
                .insert(timing_named(name, elsewhere, render_stage));
        }
    }

    fn on_enter(&self, id: &span::Id, ctx: Context<'_, S>) {
        if !rc_core::perf::enabled() {
            return;
        }
        let main = ctx.span(id).is_some_and(|span| {
            span.extensions()
                .get::<Arc<Timing>>()
                .is_some_and(|timing| {
                    Place::from_u8(timing.place.load(Ordering::Relaxed)).is_main()
                })
        });
        rc_core::perf::enter_system(main);
        ENTERED.with(|entered| {
            entered.borrow_mut().push(Entered {
                id: id.into_u64(),
                at: Instant::now(),
                nested_ns: 0,
            })
        });
    }

    fn on_exit(&self, id: &span::Id, ctx: Context<'_, S>) {
        let id_bits = id.into_u64();
        // A system that waits on a task pool (a `scope`) runs other systems' tasks on its thread
        // meanwhile: their time is theirs, not the waiting system's, nor that of the spans it is
        // in. So a span's time is its own, and the span around it is told what to take off.
        let system = ctx
            .span(id)
            .is_some_and(|span| matches!(span.name(), "system" | "system_commands"));
        let ns = ENTERED.with(|entered| {
            let mut entered = entered.borrow_mut();
            let at = entered.iter().rposition(|entered| entered.id == id_bits)?;
            let left = entered.remove(at);
            let elapsed = left.at.elapsed().as_nanos() as u64;
            let own = elapsed.saturating_sub(left.nested_ns);
            if let Some(around) = at.checked_sub(1).and_then(|at| entered.get_mut(at)) {
                around.nested_ns += if system { elapsed } else { left.nested_ns };
            }
            Some(own)
        });
        let Some(ns) = ns else {
            return;
        };
        rc_core::perf::leave_system();
        if let Some(span) = ctx.span(id) {
            if let Some(timing) = span.extensions().get::<Arc<Timing>>() {
                if let Some(stage) = timing.render_stage {
                    super::render_trace::add_call(stage, ns);
                }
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
                place: Place::from_u8(t.place.load(Ordering::Relaxed)),
                total_ms: total as f64 / 1e6,
                calls,
                max_ms: max as f64 / 1e6,
            })
        })
        .collect()
}

/// The names that took the most time since the last call, at most `count` of each place, the
/// longest first (name, ms, place), and starts over. Those that run schedules are left out.
pub fn take_frame(count: usize) -> Vec<FrameSystem> {
    let timings = TIMINGS.lock().unwrap();
    // The longest `count` of each place, the longest first, kept as the names are read: no list
    // of every name that ran, no sort of it, and only the names kept are cloned. Called on each
    // frame of a recording, which times thousands of names.
    let mut longest: [Vec<(u64, usize)>; 16] = Default::default();
    for (index, t) in timings.iter().enumerate() {
        let ns = t.frame_ns.swap(0, Ordering::Relaxed);
        if ns == 0 || count == 0 {
            continue;
        }
        let place = Place::from_u8(t.place.load(Ordering::Relaxed));
        if place == Place::Wrapper {
            continue;
        }
        let kept = &mut longest[place as usize];
        if kept.len() == count && kept.last().is_some_and(|&(shortest, _)| shortest >= ns) {
            continue;
        }
        let at = kept.partition_point(|&(other, _)| other >= ns);
        kept.insert(at, (ns, index));
        kept.truncate(count);
    }
    let mut frame: Vec<FrameSystem> = longest
        .iter()
        .flatten()
        .map(|&(ns, index)| {
            let t = &timings[index];
            (
                t.name.clone(),
                ns as f32 / 1e6,
                Place::from_u8(t.place.load(Ordering::Relaxed)),
            )
        })
        .collect();
    frame.sort_by(|a, b| b.1.total_cmp(&a.1));
    frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::log::tracing;
    use bevy::log::tracing_subscriber::layer::SubscriberExt;
    use bevy::log::tracing_subscriber::Registry;

    // Running a report drains the process-wide counters. Exercise the real collector in a
    // separate process so neither this test nor a concurrent client can drain the other's data.
    #[test]
    fn the_profiler_times_and_attributes_spans() {
        const CHILD: &str = "RUSTCRAFT_TEST_SYSTEM_TIMES";
        if std::env::var_os(CHILD).is_none() {
            let name = std::thread::current().name().unwrap().to_owned();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &name, "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        a_span_of_ours_is_timed_and_another_is_refused();
        a_system_run_inside_another_counts_for_itself_alone();
        the_zones_of_a_system_of_main_count_for_the_main_schedule();
    }

    fn a_span_of_ours_is_timed_and_another_is_refused() {
        let subscriber = Registry::default().with(SystemTimes);
        tracing::subscriber::with_default(subscriber, || {
            want_spans(true);
            rc_core::perf::set_enabled(true);
            take_seconds();
            for _ in 0..3 {
                let _ours = tracing::info_span!(target: "client::test", "timed").entered();
                let _theirs = tracing::info_span!(target: "bevy_render::x", "refused").entered();
                std::thread::sleep(web_time::Duration::from_millis(1));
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

    /// A system waiting on a task pool runs other systems on its thread: their time is theirs
    /// alone, not that of the waiting system nor of the span of ours it waits in.
    fn a_system_run_inside_another_counts_for_itself_alone() {
        let subscriber = Registry::default().with(SystemTimes);
        tracing::subscriber::with_default(subscriber, || {
            want_spans(true);
            rc_core::perf::set_enabled(true);
            take_seconds();
            let system = |name: &str| tracing::info_span!(target: "bevy_ecs::system::function_system", "system", name = name);
            {
                let _waiting = system("nested_waiting").entered();
                let _ours = tracing::info_span!(target: "client::test", "nested_zone").entered();
                std::thread::sleep(web_time::Duration::from_millis(1));
                let _stolen = system("nested_stolen").entered();
                std::thread::sleep(web_time::Duration::from_millis(40));
            }
            let seconds = take_seconds();
            let ms = |name: &str| {
                seconds
                    .iter()
                    .find(|s| s.name == name)
                    .unwrap_or_else(|| panic!("{name} timed"))
                    .total_ms
            };
            assert!(ms("nested_stolen") >= 40.);
            assert!(ms("nested_waiting") < 30., "{}", ms("nested_waiting"));
            assert!(ms("client::test::nested_zone") < 30.);
            assert!(ms("client::test::nested_zone") >= 1.);
        });
    }

    #[test]
    fn the_systems_are_placed_by_the_schedule_that_runs_them() {
        use bevy::prelude::*;
        fn early() {}
        fn late() {}
        fn drawn() {}
        fn other() {}
        let mut main = App::new();
        main.add_systems(PreUpdate, early)
            .add_systems(PostUpdate, late)
            .add_systems(TestSchedule, other);
        let mut render = World::new();
        render.init_resource::<Schedules>();
        render
            .resource_mut::<Schedules>()
            .add_systems(bevy::render::Render, (drawn, late));
        let mut places = HashMap::new();
        places_of(main.world(), false, &mut places);
        places_of(&render, true, &mut places);
        let name = |system: &str| {
            places
                .iter()
                .find(|(name, _)| name.ends_with(system))
                .map(|(_, place)| *place)
        };
        assert_eq!(name("::early"), Some(Place::First));
        // in both worlds: the main one's
        assert_eq!(name("::late"), Some(Place::Post));
        assert_eq!(name("::drawn"), Some(Place::Render));
        assert_eq!(name("::other"), Some(Place::MainOther));
        assert_eq!(name("Main::run_main"), Some(Place::Wrapper));
        assert_eq!(
            place_in(
                &places,
                &format!(
                    "{} [commands]",
                    places.keys().find(|n| n.ends_with("::late")).unwrap()
                )
            ),
            Place::Post
        );
        assert_eq!(place_in(&places, "server::tick"), Place::Elsewhere);
        assert_eq!(Place::Post.name(), "post");
        assert_eq!(Place::from_u8(Place::Render as u8), Place::Render);
    }

    #[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
    struct TestSchedule;

    /// A zone run in a system of the main schedule counts as the main schedule's; one in a span
    /// of another place does not.
    fn the_zones_of_a_system_of_main_count_for_the_main_schedule() {
        let subscriber = Registry::default().with(SystemTimes);
        tracing::subscriber::with_default(subscriber, || {
            want_spans(true);
            rc_core::perf::set_enabled(true);
            learn_places(HashMap::from([
                ("main_system".to_string(), Place::Update),
                ("render_system".to_string(), Place::Render),
            ]));
            rc_core::perf::take_frame_main_scopes(100);
            let system = |name: &str| tracing::info_span!(target: "bevy_ecs::system::function_system", "system", name = name);
            {
                let _main = system("main_system").entered();
                rc_core::perf::record("test.main_zone", 2.);
            }
            {
                let _render = system("render_system").entered();
                rc_core::perf::record("test.render_zone", 3.);
            }
            let main = rc_core::perf::take_frame_main_scopes(100);
            assert!(main.contains(&("test.main_zone", 2.)), "{main:?}");
            assert!(!main.iter().any(|(name, _)| *name == "test.render_zone"));
            let frame = take_frame(5);
            let placed = |name: &str| frame.iter().find(|s| s.0 == name).map(|s| s.2);
            assert_eq!(placed("main_system"), Some(Place::Update));
            assert_eq!(placed("render_system"), Some(Place::Render));
        });
    }

    /// The cost of a system's span on each run, measures off and on, in a stack of layers like
    /// Bevy's: `cargo test -p client --release span_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, not a test"]
    fn span_cost() {
        use bevy::log::tracing_subscriber::{fmt, EnvFilter, Layer as _};
        let subscriber = Registry::default()
            .with(Some(crate::log::layer().and_then(SystemTimes)))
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
                rc_core::perf::set_enabled(on);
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
            rc_core::perf::set_enabled(false);
        });
    }
}
