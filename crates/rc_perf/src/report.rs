//! The text of a performance report, written for a person or an agent who will make the game
//! faster: a verdict first, then the worst moments with what surrounded them, then the detail
//! (where the time goes, the GPU, the server, the network, a line per second, the events and
//! the log), and a glossary that says where each measure is taken in the code.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use web_time::Instant;

use super::log::LogSnapshot;
use super::recorder::{
    Event, EventKind, Frame, FrameSystem, Place, RenderLoad, Second, ServerSecond, Stats, OUTSIDE,
    OUTSIDE_NAMES, PHASES, PHASE_NAMES, WINDOW_SECS,
};
use super::systems::{is_wrapper, WRAPPERS};

mod json;
pub use json::json;

/// What each step of main runs, in the order of `PHASE_NAMES`.
const STEP_CONTENTS: [&str; PHASES] = [
    "First, PreUpdate, StateTransition",
    "the fixed-rate loop",
    "Update, SpawnScene",
    "PostUpdate: transforms, visibility, UI layout",
    "Last",
];

/// What a report is written from.
pub struct Recording {
    pub written_at: chrono::DateTime<chrono::Local>,
    pub started_at: chrono::DateTime<chrono::Local>,
    pub origin: Instant,
    /// Now, in seconds since the recording began.
    pub now: f32,
    /// Why it is written: "left the world", "asked from the pause menu", "the game quit".
    pub reason: String,
    /// The session's lines: build, system, GPU, window, settings, world.
    pub header: Vec<(&'static str, String)>,
    pub refresh_hz: Option<f32>,
    pub gpu_timing: bool,
    pub debug_build: bool,
    pub frames: Vec<Frame>,
    pub(super) render_traces: Vec<super::render_trace::RenderTrace>,
    pub pending_ticks: Vec<shared::perf::server::SlowTick>,
    pub pending_loops: Vec<shared::perf::server::SlowLoop>,
    pub seconds: Vec<Second>,
    pub events: Vec<Event>,
    pub names: Vec<String>,
    /// Where each system of `Second::systems` runs, by its name's id.
    pub places: HashMap<u16, Place>,
    pub log: LogSnapshot,
}

impl Recording {
    fn t(&self, at: Instant) -> f32 {
        at.saturating_duration_since(self.origin).as_secs_f32()
    }

    fn includes(&self, at: Instant) -> bool {
        at >= self.origin && self.t(at) >= (self.now - WINDOW_SECS).max(0.)
    }

    fn slow_ticks(&self) -> impl Iterator<Item = &shared::perf::server::SlowTick> {
        self.seconds
            .iter()
            .flat_map(|s| &s.slow_ticks)
            .chain(&self.pending_ticks)
            .filter(|s| self.includes(s.start))
    }

    fn slow_loops(&self) -> impl Iterator<Item = &shared::perf::server::SlowLoop> {
        self.seconds
            .iter()
            .flat_map(|s| &s.slow_loops)
            .chain(&self.pending_loops)
            .filter(|s| self.includes(s.start))
    }
}

/// Seconds of the game, not of the menus or of the loading.
fn in_game(second: &Second) -> bool {
    second.state == "Game"
}

/// What held the frames back during a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bound {
    Gpu,
    Main,
    Render,
    Extract,
    Vsync,
    Mixed,
}

impl Bound {
    fn name(self) -> &'static str {
        match self {
            Bound::Gpu => "GPU",
            Bound::Main => "main thread",
            Bound::Render => "render thread",
            Bound::Extract => "the extract to the render world",
            Bound::Vsync => "vsync (the screen's rate)",
            Bound::Mixed => "nothing in particular",
        }
    }
}

/// What held a second's frames back: the GPU, the main thread or the render thread when one
/// of them takes nearly the whole frame, the screen when frames come at its rate.
pub fn bound(second: &Second, refresh_hz: Option<f32>) -> Option<Bound> {
    let frame = second.frame?.p50;
    let near = |part: Option<Stats>| part.is_some_and(|p| p.p50 >= 0.85 * frame);
    Some(if near(second.gpu) {
        Bound::Gpu
    } else if near(second.main) {
        Bound::Main
    } else if refresh_hz.is_some_and(|hz| (frame - 1000. / hz).abs() < 0.08 * 1000. / hz) {
        // at the screen's rate, the render thread waits for the screen in its present
        Bound::Vsync
    } else if near(second.render_total) {
        Bound::Render
    } else if second.outside_mean[1] >= 0.5 * frame {
        Bound::Extract
    } else {
        Bound::Mixed
    })
}

fn fps(ms: f32) -> f32 {
    if ms > 0. {
        1000. / ms
    } else {
        0.
    }
}

fn stats_text(s: &Stats) -> String {
    format!(
        "p50 {:.1} ({:.0} FPS), p95 {:.1}, p99 {:.1}, max {:.1}, mean {:.1}",
        s.p50,
        fps(s.p50),
        s.p95,
        s.p99,
        s.max,
        s.mean
    )
}

fn short_stats(s: Option<Stats>) -> String {
    s.map_or("n/a".into(), |s| {
        format!("p50 {:.1}, p99 {:.1}, max {:.1}", s.p50, s.p99, s.max)
    })
}

fn second_at(seconds: &[Second], t: f32) -> Option<&Second> {
    // a second is sampled at its end
    seconds.iter().find(|s| s.t > t)
}

fn compass(yaw: f32) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    POINTS[((yaw.rem_euclid(360.) + 22.5) / 45.) as usize % 8]
}

fn player_text(second: &Second) -> String {
    second.player.map_or("no player".into(), |p| {
        format!(
            "at {:.0} {:.0} {:.0}, {}{:.1} blocks/s, looking {} (pitch {:.0}°)",
            p.position.x,
            p.position.y,
            p.position.z,
            if p.flying { "flying " } else { "" },
            p.speed,
            compass(p.yaw),
            p.pitch
        )
    })
}

/// The chunks received and not applied at the end of a second past which the client is
/// behind the server: two frames of its budget (`CHUNKS_APPLIED_PER_FRAME` in
/// client/src/network/world.rs).
const PENDING_BEHIND: u32 = 1000;

/// Whether the generation queue of the integrated server was full (9 in 10 of its places or
/// more) at the end of the second: the generation did not keep up with what the player needs.
fn queue_full(server: &ServerSecond) -> bool {
    server.generation_queue_limit > 0
        && server.generation_queue * 10 >= server.generation_queue_limit * 9
}

/// The chunks of the integrated server during a second, in words.
fn server_chunks_text(server: &ServerSecond) -> String {
    format!(
        "server: generation queue {}/{}, {:.0} generated/s, {:.0} sent/s ({:.0} KiB/s), {:.0} \
         dropped/s, {} unsaved",
        server.generation_queue,
        server.generation_queue_limit,
        server.generated_s + server.read_s,
        server.sent_chunks_s,
        server.sent_chunk_kib_s,
        server.dropped_s,
        server.dirty_chunks
    )
}

fn context_text(second: &Second) -> String {
    let mut parts = vec![
        format!("{} chunks applied", second.chunks_received),
        format!(
            "{} waiting to be applied{}",
            second.chunks_pending,
            if second.messages_decoding > 0 {
                format!(" (and {} messages decoding)", second.messages_decoding)
            } else {
                String::new()
            }
        ),
        format!("{} meshes shown", second.meshes_shown),
        format!("meshing backlog {}", second.backlog),
    ];
    if let Some(server) = second.server {
        parts.push(format!(
            "server fixed tick max {}",
            server
                .fixed_ticks
                .map_or("n/a".into(), |s| format!("{:.1}", s.max))
        ));
        parts.push(server_chunks_text(&server));
    }
    if let Some(net) = second.net {
        parts.push(format!("ping {:.0}", net.rtt_ms));
    }
    parts.push(format!("RSS {:.0} MiB", second.rss_mib));
    if second.cpu_busy > 0. {
        parts.push(format!(
            "CPU {:.0} % (the game {:.0} %)",
            second.cpu_busy, second.cpu_game
        ));
    }
    parts.join(", ")
}

/// Up to `count` of the events `keep` takes within `within` s of `t`, the nearest, in order.
fn nearest(
    events: &[Event],
    t: f32,
    within: f32,
    count: usize,
    keep: impl Fn(&Event) -> bool,
) -> Vec<&Event> {
    let mut near: Vec<&Event> = events
        .iter()
        .filter(|e| keep(e) && (e.t - t).abs() <= within)
        .collect();
    near.sort_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()));
    near.truncate(count);
    near.sort_by(|a, b| a.t.total_cmp(&b.t));
    near
}

/// The hitches, worst first, one per second at most.
fn worst_hitches(events: &[Event], count: usize) -> Vec<&Event> {
    let mut hitches: Vec<&Event> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Hitch { .. }))
        .collect();
    let frame_of = |e: &Event| match &e.kind {
        EventKind::Hitch { frame, .. } => *frame,
        _ => 0.,
    };
    hitches.sort_by(|a, b| frame_of(b).total_cmp(&frame_of(a)));
    let mut kept: Vec<&Event> = Vec::new();
    for hitch in hitches {
        if kept.iter().all(|k| (k.t - hitch.t).abs() >= 1.) {
            kept.push(hitch);
        }
        if kept.len() == count {
            break;
        }
    }
    kept
}

/// The suspects: what the hitches coincide with, and where the time goes.
/// The machine's CPU busy and the game's share of it, mean percents over the seconds measured.
fn cpu_means(game: &[&Second]) -> Option<(f32, f32)> {
    let measured: Vec<&&Second> = game.iter().filter(|s| s.cpu_busy > 0.).collect();
    let n = measured.len() as f32;
    (n > 0.).then(|| {
        (
            measured.iter().map(|s| s.cpu_busy).sum::<f32>() / n,
            measured.iter().map(|s| s.cpu_game).sum::<f32>() / n,
        )
    })
}

fn suspects(rec: &Recording, game: &[&Second], hitches: &[&Event]) -> Vec<String> {
    let mut lines = Vec::new();
    if rec.debug_build {
        lines.push(
            "This is a debug build: its times are not those of a release, judge with care.".into(),
        );
    }
    if let Some((busy, own)) = cpu_means(game).filter(|(busy, own)| busy - own >= 25.) {
        lines.push(format!(
            "Other programs kept {:.0} % of the machine's CPU busy while playing (the game {own:.0} \
             %, the machine {busy:.0} %): the game shared the machine, which slows each of its \
             threads. Compare with a report made while nothing else runs.",
            busy - own
        ));
    }
    if !hitches.is_empty() {
        let n = hitches.len();
        type Exposure = (&'static str, fn(&Second) -> bool);
        let exposures: [Exposure; 5] = [
            ("20 or more chunks arrived", |s| s.chunks_received >= 20),
            ("20 or more meshes were shown", |s| s.meshes_shown >= 20),
            ("the server's generation queue was full", |s| {
                s.server.as_ref().is_some_and(queue_full)
            }),
            ("1000 or more chunks received waited to be applied", |s| {
                s.chunks_pending >= PENDING_BEHIND
            }),
            ("a fixed server tick took over 50 ms", |s| {
                s.server.is_some_and(|server| server.slow_ticks_count > 0)
            }),
        ];
        for (what, applies) in exposures {
            let hits = hitches
                .iter()
                .filter(|h| {
                    rec.seconds
                        .iter()
                        .filter(|s| s.t > h.t && s.t - h.t <= 2.)
                        .take(2)
                        .any(applies)
                })
                .count();
            if hits * 3 >= n && hits > 0 {
                let base = game.iter().filter(|s| applies(s)).count();
                lines.push(format!(
                    "{hits} of the {n} worst hitches came within 2 s of a second where {what}. \
                     Baseline: {base} of {} play intervals.",
                    game.len()
                ));
            }
        }
        // a zone explains a hitch when it took a quarter of its frame or more
        let mut zones: BTreeMap<&str, (u32, f32)> = BTreeMap::new();
        let mut main_zones: BTreeMap<&str, (u32, f32)> = BTreeMap::new();
        let mut steps = [(0u32, 0f32); PHASES];
        for hitch in hitches {
            if let EventKind::Hitch {
                frame,
                phases,
                scopes,
                main_scopes,
                ..
            } = &hitch.kind
            {
                if let Some((name, ms)) = scopes.first().filter(|(_, ms)| *ms >= 0.25 * frame) {
                    let zone = zones.entry(name).or_default();
                    zone.0 += 1;
                    zone.1 += ms;
                }
                let main_zone = main_scopes.first().filter(|(_, ms)| *ms >= 0.25 * frame);
                if let Some((name, ms)) = main_zone {
                    let zone = main_zones.entry(name).or_default();
                    zone.0 += 1;
                    zone.1 += ms;
                }
                if let Some((step, ms)) =
                    phases.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))
                {
                    steps[step].0 += 1;
                    steps[step].1 += ms;
                }
            }
        }
        if let Some((name, (hits, ms))) = zones.iter().max_by_key(|(_, (hits, _))| *hits) {
            lines.push(format!(
                "The timed zone {name} took a quarter or more of {hits} of the {n} worst \
                 hitches ({:.1} ms in each on average).",
                ms / *hits as f32
            ));
        }
        if let Some((name, (hits, ms))) = main_zones.iter().max_by_key(|(_, (hits, _))| *hits) {
            lines.push(format!(
                "In the main schedule's systems, the timed zone {name} took a quarter or more \
                 of {hits} of the {n} worst hitches ({:.1} ms in each on average).",
                ms / *hits as f32
            ));
        }
        if let Some((step, (hits, ms))) = steps
            .iter()
            .enumerate()
            .max_by_key(|(_, (hits, _))| *hits)
            .filter(|(_, (hits, _))| *hits * 2 >= n as u32)
        {
            lines.push(format!(
                "In {hits} of the {n} worst hitches the longest step of main was {} ({}), \
                 {:.1} ms on average{}.",
                PHASE_NAMES[step],
                STEP_CONTENTS[step],
                ms / *hits as f32,
                if zones.is_empty() {
                    "; no timed zone explains them: time that step's systems with perf_scope!"
                } else {
                    ""
                }
            ));
        }
    }
    let all_hitches: Vec<f32> = rec
        .events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Hitch { .. }))
        .map(|e| e.t)
        .collect();
    if let Some((period, on_beat, of)) = beat(&all_hitches) {
        let rate = 1. / period;
        // messages that come at that rate
        let mut kinds: BTreeMap<u16, u32> = BTreeMap::new();
        for second in game {
            for &(id, n) in &second.messages {
                *kinds.entry(id).or_default() += n;
            }
        }
        let n = game.len().max(1) as f32;
        let same_rate: Vec<String> = kinds
            .iter()
            .map(|(id, total)| (&rec.names[*id as usize], *total as f32 / n))
            .filter(|(_, per_s)| (per_s - rate).abs() <= 0.15 * rate)
            .map(|(name, per_s)| format!("{name} ({per_s:.1}/s)"))
            .collect();
        lines.push(format!(
            "The hitches come at a steady beat: {on_beat} of {of} hitches are {period:.2} s (or \
             2 or 3 times that) apart. Something runs every {period:.2} s: a timer, a message \
             at that rate, a regular save or rebuild{}.",
            if same_rate.is_empty() {
                String::new()
            } else {
                format!("; messages received at that rate: {}", same_rate.join(", "))
            }
        ));
    }
    // where the worst hitches' time went: main, or outside it
    let mut outside_hits = [(0u32, 0f32); OUTSIDE];
    let mut top_systems: BTreeMap<String, (u32, f32)> = BTreeMap::new();
    for hitch in hitches {
        if let EventKind::Hitch {
            frame,
            main,
            outside,
            systems,
            ..
        } = &hitch.kind
        {
            if let Some((part, ms)) = outside
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .filter(|(_, ms)| **ms > *main && **ms >= 0.4 * frame)
            {
                outside_hits[part].0 += 1;
                outside_hits[part].1 += ms;
            }
            // the main schedule's: those of the render world and of the server run beside it
            let first = systems
                .iter()
                .find(|(name, _, place)| place.is_main() && !is_wrapper(name));
            if let Some((name, ms, place)) = first.filter(|(_, ms, _)| *ms >= 0.25 * frame) {
                let top = top_systems
                    .entry(format!("{} ({})", short_name(name), place.name()))
                    .or_default();
                top.0 += 1;
                top.1 += ms;
            }
        }
    }
    let n = hitches.len() as u32;
    for (part, (hits, ms)) in outside_hits.iter().enumerate() {
        if *hits * 3 >= n && *hits > 0 {
            lines.push(format!(
                "In {hits} of the {n} worst hitches most of the frame was outside main, in \
                 \"{}\" ({:.1} ms on average): {}",
                OUTSIDE_NAMES[part],
                ms / *hits as f32,
                [
                    "the render thread was late to hand its world back; see render50 and the \
                     GPU in the timeline.",
                    "copying to the render world (systems in ExtractSchedule) took it.",
                    "not the game's schedule: the window's events, the OS, or the screen's pacing \
                     (vsync, present). Compare with vsync off, windowed, another refresh rate.",
                ][part]
            ));
        }
    }
    if let Some((name, (hits, ms))) = top_systems.iter().max_by_key(|(_, (hits, _))| *hits) {
        lines.push(format!(
            "The system {name} of the main schedule took a quarter or more of {hits} of the \
             {n} worst hitches ({:.1} ms in each on average).",
            ms / *hits as f32
        ));
    }
    let mut bounds: BTreeMap<Bound, u32> = BTreeMap::new();
    for second in game {
        if let Some(bound) = bound(second, rec.refresh_hz) {
            *bounds.entry(bound).or_default() += 1;
        }
    }
    let worst = bounds.iter().max_by_key(|(_, n)| **n);
    if let Some((&Bound::Gpu, n)) = worst {
        let mut passes = pass_means(rec);
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        let heaviest: Vec<String> = passes
            .iter()
            .take(3)
            .map(|(name, gpu, _)| format!("{name} {gpu:.2} ms"))
            .collect();
        lines.push(format!(
            "The GPU holds the frames back in {n} of the {} seconds of play{}.",
            game.len(),
            if heaviest.is_empty() {
                String::new()
            } else {
                format!("; heaviest passes: {}", heaviest.join(", "))
            }
        ));
    }
    if let Some((&Bound::Main, n)) = worst {
        let mut steps = [0f32; PHASES];
        for second in game {
            for (sum, ms) in steps.iter_mut().zip(second.phases_mean) {
                *sum += ms / game.len() as f32;
            }
        }
        let (step, step_ms) = steps
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map_or((0, 0.), |(i, ms)| (i, *ms));
        let zones = zone_totals(rec, true);
        let heaviest: Vec<String> = zones
            .iter()
            .take(3)
            .map(|z| format!("{} {:.2} ms/frame", z.name, z.per_frame))
            .collect();
        let systems: Vec<String> = system_totals(rec)
            .iter()
            .filter(|z| z.place.is_main() && !is_wrapper(&z.name))
            .take(5)
            .map(|z| {
                format!(
                    "{} ({}) {:.2}",
                    short_name(&z.name),
                    z.place.name(),
                    z.per_frame
                )
            })
            .collect();
        if !systems.is_empty() {
            lines.push(format!(
                "Heaviest systems of the main schedule, ms per frame: {}.",
                systems.join(", ")
            ));
        }
        lines.push(format!(
            "The main thread holds the frames back in {n} of the {} seconds of play; its \
             heaviest step is {} ({}), {step_ms:.2} ms of the {:.2} ms of main per frame. \
             Heaviest timed zones, on any thread (tasks and the server included): {}.",
            game.len(),
            PHASE_NAMES[step],
            STEP_CONTENTS[step],
            steps.iter().sum::<f32>(),
            if heaviest.is_empty() {
                "none timed".into()
            } else {
                heaviest.join(", ")
            }
        ));
    }
    let behind: Vec<u32> = game
        .iter()
        .map(|s| s.chunks_pending)
        .filter(|&pending| pending >= PENDING_BEHIND)
        .collect();
    if let Some(most) = behind.iter().max() {
        lines.push(format!(
            "The server sent more chunks than the client applied: {} seconds of play ended with \
             {PENDING_BEHIND} or more chunks received and not applied (most {most}). The client \
             applies 512 chunks or 3 ms of them a frame (client/src/network/world.rs); the server \
             paces what it sends (server/src/world/broadcast_world.rs). Compare pend and rcv \
             with sent in the timeline.",
            behind.len()
        ));
    }
    let servers: Vec<&ServerSecond> = game.iter().filter_map(|s| s.server.as_ref()).collect();
    let full = servers.iter().filter(|s| queue_full(s)).count();
    if full > 0 {
        let threads = servers.last().map_or(0, |s| s.generation_threads);
        let generated = servers
            .iter()
            .map(|s| s.generated_s + s.read_s)
            .sum::<f32>()
            / servers.len() as f32;
        lines.push(format!(
            "The integrated server's generation queue was full in {full} of {} seconds of play: \
             the generation ({threads} threads, {generated:.0} chunks/s on average) did not keep \
             up with the chunks the player needed.",
            servers.len()
        ));
    }
    let made: f32 = servers.iter().map(|s| s.generated_s + s.read_s).sum();
    let dropped: f32 = servers.iter().map(|s| s.dropped_s).sum();
    if dropped > 0. && dropped >= 0.1 * made {
        lines.push(format!(
            "The integrated server dropped {dropped:.0} chunks it had been asked for ({:.0} % of \
             the {made:.0} it made): the player left them behind before they were made or \
             inserted.",
            100. * dropped / made.max(1.)
        ));
    }
    let slow_server = game
        .iter()
        .filter(|s| {
            s.server
                .is_some_and(|s| s.busy > 0.8 || s.slow_ticks_count > 0)
        })
        .count();
    if slow_server > 0 {
        lines.push(format!(
            "The integrated server was overloaded (busy over 80 % or fixed ticks over 50 ms) in \
             {slow_server} seconds: the world lags behind, whatever the FPS."
        ));
    }
    if let (Some(first), Some(last)) = (game.first(), game.last()) {
        let grown = last.rss_mib - first.rss_mib;
        if grown > 200. && grown > 0.1 * first.rss_mib {
            lines.push(format!(
                "Memory grew from {:.0} to {:.0} MiB in {:.0} s.",
                first.rss_mib,
                last.rss_mib,
                last.t - first.t
            ));
        }
    }
    let problems: u32 = rec.log.problems.iter().map(|p| p.count).sum();
    if problems > 0 {
        lines.push(format!(
            "The log has {problems} warnings or errors ({} distinct): see Log.",
            rec.log.problems.len()
        ));
    }
    if lines.is_empty() {
        lines.push("Nothing stands out.".into());
    }
    lines
}

/// A timed zone over the window.
struct ZoneTotal {
    name: String,
    /// Where a system runs (`Place::Elsewhere` for a zone).
    place: Place,
    per_frame: f32,
    per_second: f32,
    calls_per_second: f32,
    longest: f32,
    worst_second: f32,
}

fn zone_totals(rec: &Recording, game_only: bool) -> Vec<ZoneTotal> {
    totals_of(rec, game_only, |s| &s.scopes)
}

/// The systems (and spans of ours) over the window, as the zones.
fn system_totals(rec: &Recording) -> Vec<ZoneTotal> {
    totals_of(rec, true, |s| &s.systems)
}

fn totals_of(
    rec: &Recording,
    game_only: bool,
    pick: fn(&Second) -> &Vec<(u16, f32, u32, f32)>,
) -> Vec<ZoneTotal> {
    let seconds: Vec<&Second> = rec
        .seconds
        .iter()
        .filter(|s| !game_only || in_game(s))
        .collect();
    let frames: u32 = seconds.iter().filter_map(|s| s.frame).map(|f| f.n).sum();
    let mut zones: BTreeMap<u16, (f32, u32, f32, f32)> = BTreeMap::new();
    for second in &seconds {
        for &(id, total, calls, max) in pick(second) {
            let zone = zones.entry(id).or_default();
            zone.0 += total;
            zone.1 += calls;
            zone.2 = zone.2.max(max);
            zone.3 = zone.3.max(total);
        }
    }
    let n = seconds.len().max(1) as f32;
    let mut totals: Vec<ZoneTotal> = zones
        .into_iter()
        .map(|(id, (total, calls, longest, worst))| ZoneTotal {
            name: rec.names[id as usize].clone(),
            place: if is_wrapper(&rec.names[id as usize]) {
                Place::Wrapper
            } else {
                rec.places.get(&id).copied().unwrap_or_default()
            },
            per_frame: total / frames.max(1) as f32,
            per_second: total / n,
            calls_per_second: calls as f32 / n,
            longest,
            worst_second: worst,
        })
        .collect();
    totals.sort_by(|a, b| b.per_second.total_cmp(&a.per_second));
    totals
}

/// Each render pass: its mean GPU and CPU time over the seconds of play.
fn pass_means(rec: &Recording) -> Vec<(String, f32, f32)> {
    let mut passes: BTreeMap<u16, (f32, f32, u32)> = BTreeMap::new();
    for second in rec.seconds.iter().filter(|s| in_game(s)) {
        for &(id, gpu, cpu) in &second.passes {
            let pass = passes.entry(id).or_default();
            pass.0 += gpu;
            pass.1 += cpu;
            pass.2 += 1;
        }
    }
    passes
        .into_iter()
        .map(|(id, (gpu, cpu, n))| {
            (
                rec.names[id as usize].clone(),
                gpu / n as f32,
                cpu / n as f32,
            )
        })
        .collect()
}

/// The parts of a frame outside main: `wait render 1.0, extract 0.5, other 2.0`.
fn outside_text(outside: &[f32; OUTSIDE]) -> String {
    OUTSIDE_NAMES
        .iter()
        .zip(outside)
        .map(|(name, ms)| format!("{name} {ms:.1}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A system's path with the paths in its generic arguments cut to their last segment:
/// `bevy_ecs::event::update<bevy_input::keyboard::KeyboardInput>` → `bevy_ecs::event::update<KeyboardInput>`.
fn short_name(name: &str) -> String {
    let Some(open) = name.find('<') else {
        return name.to_string();
    };
    let (head, rest) = name.split_at(open);
    let mut short = String::from(head);
    let mut word = String::new();
    for c in rest.chars() {
        if c.is_alphanumeric() || c == '_' || c == ':' {
            word.push(c);
        } else {
            short += word.rsplit("::").next().unwrap_or_default();
            word.clear();
            short.push(c);
        }
    }
    short += word.rsplit("::").next().unwrap_or_default();
    short
}

/// The systems of a frame that `keep` takes, by place in the order of `Place`, each place's
/// heaviest first: `post: a 3.0, b 1.0; render world: c 2.0`. None when it takes none.
fn systems_by_place(systems: &[FrameSystem], keep: fn(Place) -> bool) -> Option<String> {
    let mut places: BTreeMap<Place, Vec<String>> = BTreeMap::new();
    for (name, ms, place) in systems {
        if keep(*place) && !is_wrapper(name) {
            places
                .entry(*place)
                .or_default()
                .push(format!("{} {ms:.1}", short_name(name)));
        }
    }
    (!places.is_empty()).then(|| {
        places
            .iter()
            .map(|(place, names)| format!("{}: {}", place.name(), names.join(", ")))
            .collect::<Vec<_>>()
            .join("; ")
    })
}

/// Whether the hitches come at a steady beat: its period (s), how many of the hitches fall on
/// it, and of how many.
fn beat(hitches: &[f32]) -> Option<(f32, usize, usize)> {
    if hitches.len() < 8 {
        return None;
    }
    let mut gaps: Vec<f32> = hitches
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|g| *g > 0.2 && *g < 10.)
        .collect();
    if gaps.len() < 6 {
        return None;
    }
    gaps.sort_by(f32::total_cmp);
    let period = gaps[gaps.len() / 2];
    // a gap of one, two or three beats: a beat may pass without a hitch
    let on_beat = gaps
        .iter()
        .filter(|g| {
            let k = (**g / period).round();
            (1. ..=3.).contains(&k) && (**g - k * period).abs() <= 0.08 * period
        })
        .count();
    (on_beat * 10 >= gaps.len() * 6).then_some((period, on_beat + 1, gaps.len() + 1))
}

fn event_text(rec: &Recording, event: &Event) -> String {
    match &event.kind {
        EventKind::Hitch {
            frame,
            main,
            outside,
            scopes,
            main_scopes,
            systems,
            ..
        } => {
            let zones: Vec<String> = scopes
                .iter()
                .map(|(name, ms)| format!("{name} {ms:.1}"))
                .collect();
            let main_zones: Vec<String> = main_scopes
                .iter()
                .take(2)
                .map(|(name, ms)| format!("{name} {ms:.1}"))
                .collect();
            // the main schedule's: the others run beside it
            let top: Vec<String> = systems
                .iter()
                .filter(|(_, _, place)| place.is_main())
                .take(2)
                .map(|(name, ms, place)| format!("{} {} {ms:.1}", place.name(), short_name(name)))
                .collect();
            let list = |label: &str, items: &[String]| {
                if items.is_empty() {
                    String::new()
                } else {
                    format!(", {label} {}", items.join(", "))
                }
            };
            format!(
                "hitch: frame {frame:.1} ms, main {main:.1}, {}{}{}{}",
                outside_text(outside),
                list("zones", &zones),
                list("main's zones", &main_zones),
                list("main's systems", &top),
            )
        }
        EventKind::Mark => "PLAYER MARK: the player felt a lag here".into(),
        EventKind::State(text) => format!("state: {text}"),
        EventKind::Setting(text) => format!("setting: {text}"),
        EventKind::Window(text) => format!("window: {text}"),
        EventKind::Report(text) => {
            let _ = rec;
            format!("report: {text}")
        }
    }
}

fn minimap_text(work: super::minimap::MinimapWork) -> String {
    format!(
        "chunk events {:.2} ms ({} loads, {} unloads); block changes {:.2} ms ({} events, {} cells rescanned); \
         column selection {:.2} ms, scan {:.2} ms ({} columns); dirty before/after {}/{}",
        work.chunk_events_ms, work.loads, work.unloads, work.block_changes_ms, work.block_changes,
        work.cells_rescanned, work.select_columns_ms, work.scan_columns_ms, work.columns_scanned,
        work.dirty_before, work.dirty_after
    )
}

fn render_trace_text(trace: &super::render_trace::RenderTrace) -> String {
    let calls = super::render_trace::STAGES
        .iter()
        .zip(trace.cpu_calls_ms)
        .filter(|(_, ms)| *ms > 0.005)
        .map(|(name, ms)| format!("{name} {ms:.2}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "#{} CPU {:.2} ms, matched GPU {}, window mode {:?}, mode resolved from capabilities {:?}; CPU calls ms: {}",
        trace.id, trace.cpu_ms, trace.gpu_ms.map_or("unavailable".into(), |ms| format!("{ms:.2} ms")),
        trace.window_mode, trace.resolved_mode, if calls.is_empty() { "none measured" } else { &calls },
    )
}

fn server_diagnostics(out: &mut String, rec: &Recording, game: &[&Second]) {
    let mut ticks: Vec<_> = rec.slow_ticks().collect();
    let mut loops: Vec<_> = rec.slow_loops().collect();
    ticks.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    loops.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    let measured: u32 = game
        .iter()
        .filter_map(|s| s.server?.fixed_ticks)
        .map(|s| s.n)
        .sum();
    let slow: u32 = game
        .iter()
        .filter_map(|s| s.server)
        .map(|s| s.slow_ticks_count)
        .sum();
    if measured == 0 && ticks.is_empty() && loops.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n## Server tick diagnostics\n");
    let _ = writeln!(
        out,
        "{slow} of {measured} fixed ticks exceeded 50 ms in sampled play intervals."
    );
    for s in ticks.into_iter().take(10) {
        let work = shared::perf::server::WORK_NAMES
            .iter()
            .zip(s.work_ms)
            .map(|(name, ms)| format!("{name} {ms:.2}"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "- t={:.2} fixed tick {:.2} ms (receive {:.2}, simulate {:.2}, broadcast {:.2}, save/end {:.2}); \
             tick work ms: {work}; generation queue {} → {}, background chunks {} generated / {} read; \
             {} chunks queued for send, peak reliable chunk channel {} KiB",
            rec.t(s.start), s.total_ms, s.receive_ms, s.simulate_ms, s.broadcast_ms, s.save_ms,
            s.generation_before, s.generation_after, s.generated_in_background, s.read_in_background,
            s.chunks_queued_for_send, s.peak_chunk_channel_bytes / 1024
        );
    }
    for s in loops.into_iter().take(10) {
        let _ = writeln!(
            out,
            "- t={:.2} server loop {:.2} ms, {} fixed ticks ({:.2} ms in fixed ticks), \
             {:.2} ms around transport send",
            rec.t(s.start),
            s.total_ms,
            s.ticks,
            s.fixed_ms,
            s.transport_send_ms
        );
    }
}

/// The report's text.
pub fn render(rec: &Recording) -> String {
    let mut out = String::with_capacity(128 * 1024);
    let from = (rec.now - WINDOW_SECS).max(0.);
    let wall = |t: f32| {
        (rec.started_at + chrono::Duration::milliseconds((t * 1000.) as i64))
            .format("%H:%M:%S")
            .to_string()
    };
    let game: Vec<&Second> = rec.seconds.iter().filter(|s| in_game(s)).collect();
    // the frames of seconds of play: those of the first second sampled after them
    let game_frames: Vec<f32> = rec
        .frames
        .iter()
        .filter(|f| {
            let i = rec.seconds.partition_point(|s| s.t <= f.t);
            rec.seconds.get(i).is_some_and(in_game)
        })
        .map(|f| f.frame)
        .collect();
    let hitches: Vec<&Event> = rec
        .events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Hitch { .. }))
        .collect();
    let marks: Vec<&Event> = rec
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Mark)
        .collect();

    let _ = writeln!(out, "# Rustcraft performance report\n");
    let _ = writeln!(
        out,
        "Written {} ({}). It covers {} to {}: the last {:.0} s of a recording begun at {}.\n",
        rec.written_at.format("%Y-%m-%d %H:%M:%S"),
        rec.reason,
        wall(from),
        wall(rec.now),
        rec.now - from,
        rec.started_at.format("%Y-%m-%d %H:%M:%S"),
    );
    out += HOW_TO_READ;

    let _ = writeln!(out, "\n## Session\n");
    for (key, value) in &rec.header {
        let _ = writeln!(out, "{key:<16} {value}");
    }

    // Verdict
    let _ = writeln!(out, "\n## Verdict\n");
    let mut all_frames: Vec<f32> = game_frames.clone();
    match Stats::of(&mut all_frames) {
        Some(stats) => {
            let _ = writeln!(
                out,
                "In game: {} frames over {} s. Frame {}.",
                stats.n,
                game.len(),
                stats_text(&stats)
            );
        }
        None => {
            let _ = writeln!(out, "No frame of play was recorded: only menus or loading.");
        }
    }
    let worst = worst_hitches(&rec.events, 10);
    let _ = writeln!(
        out,
        "Hitches: {}{}. Player marks: {}.",
        hitches.len(),
        worst
            .first()
            .map(|w| match &w.kind {
                EventKind::Hitch { frame, .. } => format!(" (worst {frame:.1} ms at t={:.1})", w.t),
                _ => String::new(),
            })
            .unwrap_or_default(),
        marks.len()
    );
    let mut bounds: BTreeMap<Bound, u32> = BTreeMap::new();
    for second in &game {
        if let Some(bound) = bound(second, rec.refresh_hz) {
            *bounds.entry(bound).or_default() += 1;
        }
    }
    if !bounds.is_empty() {
        let total: u32 = bounds.values().sum();
        let mut list: Vec<(Bound, u32)> = bounds.into_iter().collect();
        list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let parts: Vec<String> = list
            .iter()
            .map(|(b, n)| format!("{} {:.0} %", b.name(), 100. * *n as f32 / total as f32))
            .collect();
        let _ = writeln!(out, "Held back by (seconds of play): {}.", parts.join(", "));
    }
    if !game.is_empty() {
        let mut phases = [0f32; PHASES];
        for second in &game {
            for (sum, phase) in phases.iter_mut().zip(second.phases_mean) {
                *sum += phase;
            }
        }
        let parts: Vec<String> = PHASE_NAMES
            .iter()
            .zip(phases)
            .map(|(name, sum)| format!("{name} {:.2}", sum / game.len() as f32))
            .collect();
        let _ = writeln!(
            out,
            "Main schedule, mean ms per frame by step: {}.",
            parts.join(", ")
        );
        let mut outside = [0f32; OUTSIDE];
        for second in &game {
            for (sum, part) in outside.iter_mut().zip(second.outside_mean) {
                *sum += part / game.len() as f32;
            }
        }
        let _ = writeln!(
            out,
            "Outside main, mean ms per frame: {}.",
            outside_text(&outside)
        );
    }
    if let Some((busy, own)) = cpu_means(&game) {
        let _ = writeln!(
            out,
            "CPU of the machine, all its cores, mean: busy {busy:.0} %, the game {own:.0} %, \
             other programs {:.0} %.",
            busy - own
        );
    }
    let _ = writeln!(out, "\nSuspects:");
    for line in suspects(rec, &game, &worst) {
        let _ = writeln!(out, "- {line}");
    }

    // Player marks
    let _ = writeln!(out, "\n## Player marks\n");
    if marks.is_empty() {
        let _ = writeln!(out, "None: the player marked no lag.");
    }
    for mark in &marks {
        let _ = write!(out, "- t={:.1} ({})", mark.t, wall(mark.t));
        if let Some(second) = second_at(&rec.seconds, mark.t) {
            let _ = write!(
                out,
                ": frame {}; {}; player {}",
                short_stats(second.frame),
                context_text(second),
                player_text(second)
            );
        }
        let near: Vec<String> = nearest(&rec.events, mark.t, 3., 5, |e| {
            matches!(e.kind, EventKind::Hitch { .. })
        })
        .into_iter()
        .map(|h| format!("{} at {:+.1} s", event_text(rec, h), h.t - mark.t))
        .collect();
        if !near.is_empty() {
            let _ = write!(out, "\n  hitches near it: {}", near.join("; "));
        }
        let _ = writeln!(out);
    }

    // Worst moments
    let _ = writeln!(out, "\n## Worst moments\n");
    if worst.is_empty() {
        let _ = writeln!(out, "No hitch.");
    }
    for (i, hitch) in worst.iter().enumerate() {
        let EventKind::Hitch {
            frame,
            main,
            phases,
            outside,
            render,
            scopes,
            main_scopes,
            systems,
        } = &hitch.kind
        else {
            continue;
        };
        let steps: Vec<String> = PHASE_NAMES
            .iter()
            .zip(phases)
            .map(|(n, ms)| format!("{n} {ms:.1}"))
            .collect();
        let _ = writeln!(
            out,
            "#{} t={:.1} ({})  frame {frame:.1} ms  main {main:.1} [{}]",
            i + 1,
            hitch.t,
            wall(hitch.t),
            steps.join(", ")
        );
        let _ = writeln!(
            out,
            "   outside main: {}; the render thread's last frame {render:.1}",
            outside_text(outside)
        );
        if let Some(sample) = rec.frames.iter().find(|f| f.t == hitch.t) {
            if sample.minimap.frames > 0 {
                let _ = writeln!(out, "   minimap: {}", minimap_text(sample.minimap));
            }
            if let Some(trace) = sample
                .preceding_render_id
                .and_then(|id| rec.render_traces.iter().find(|trace| trace.id == id))
            {
                let _ = writeln!(
                    out,
                    "   preceding render cycle: {}",
                    render_trace_text(trace)
                );
            }
        }
        let by_place = |keep: fn(Place) -> bool| systems_by_place(systems, keep);
        if let Some(main_systems) = by_place(Place::is_main) {
            let _ = writeln!(
                out,
                "   main schedule's systems in that frame, by step (each one's own time): {main_systems}"
            );
        }
        if !main_scopes.is_empty() {
            let zones: Vec<String> = main_scopes
                .iter()
                .map(|(name, ms)| format!("{name} {ms:.1}"))
                .collect();
            let _ = writeln!(
                out,
                "   zones run by the main schedule's systems: {}",
                zones.join(", ")
            );
        }
        if let Some(others) = by_place(|place| !place.is_main()) {
            let _ = writeln!(
                out,
                "   systems beside main (extract, render world, elsewhere: the server): {others}"
            );
        }
        if !scopes.is_empty() {
            let zones: Vec<String> = scopes
                .iter()
                .map(|(name, ms)| format!("{name} {ms:.1}"))
                .collect();
            let _ = writeln!(
                out,
                "   zones in that frame (on all threads): {}",
                zones.join(", ")
            );
        }
        if let Some(second) = second_at(&rec.seconds, hitch.t) {
            let _ = writeln!(
                out,
                "   that second: {} ({}), typical frame {}",
                context_text(second),
                second.state,
                second
                    .frame
                    .map_or("n/a".into(), |f| format!("{:.1}", f.p50))
            );
            let _ = writeln!(out, "   player: {}", player_text(second));
        }
        let near: Vec<String> = nearest(&rec.events, hitch.t, 3., 8, |e| {
            !matches!(e.kind, EventKind::Hitch { .. })
        })
        .into_iter()
        .map(|e| format!("{} at {:+.1} s", event_text(rec, e), e.t - hitch.t))
        .collect();
        if !near.is_empty() {
            let _ = writeln!(out, "   near: {}", near.join("; "));
        }
        let logs: Vec<String> = rec
            .log
            .problems
            .iter()
            .filter(|p| {
                let t = p.last.saturating_duration_since(rec.origin).as_secs_f32();
                (t - hitch.t).abs() <= 1.
            })
            .map(|p| format!("{} {}: {}", p.level, p.target, p.message))
            .collect();
        if !logs.is_empty() {
            let _ = writeln!(out, "   log within 1 s: {}", logs.join(" | "));
        }
    }

    // Where the main thread's time goes
    let mut minimap = super::minimap::MinimapWork::default();
    for second in &game {
        minimap.add(second.minimap);
    }
    if minimap.frames > 0 {
        let _ = writeln!(out, "\n## Minimap diagnostics\n");
        let _ = writeln!(
            out,
            "Totals over {} sampled play frames (dirty counts are maxima): {}",
            minimap.frames,
            minimap_text(minimap)
        );
    }
    let mut render_traces: Vec<_> = rec.render_traces.iter().collect();
    render_traces.sort_by(|a, b| b.cpu_ms.total_cmp(&a.cpu_ms));
    if !render_traces.is_empty() {
        let _ = writeln!(out, "\n## Slow render cycles\n");
        let _ = writeln!(
            out, "CPU wgpu calls include their nested Vulkan calls. GPU results may arrive after the report is written."
        );
        for trace in render_traces.into_iter().take(10) {
            let _ = writeln!(
                out,
                "- t={:.2} {}",
                rec.t(trace.at),
                render_trace_text(trace)
            );
        }
    }
    server_diagnostics(&mut out, rec, &game);

    let _ = writeln!(out, "\n## Timed zones (seconds of play)\n");
    let zones = zone_totals(rec, true);
    if zones.is_empty() {
        let _ = writeln!(out, "No timed zone ran.");
    } else {
        let _ = writeln!(
            out,
            "Zones run on the main thread, in tasks or on the integrated server (server.*), so \
             their sum may exceed a frame.\n"
        );
        let _ = writeln!(
            out,
            "{:<28} {:>9} {:>9} {:>9} {:>9} {:>11}",
            "zone", "ms/frame", "ms/s", "calls/s", "longest", "worst s ms"
        );
        for zone in &zones {
            let _ = writeln!(
                out,
                "{:<28} {:>9.3} {:>9.2} {:>9.1} {:>9.2} {:>11.1}",
                zone.name,
                zone.per_frame,
                zone.per_second,
                zone.calls_per_second,
                zone.longest,
                zone.worst_second
            );
        }
    }

    // Systems
    let _ = writeln!(out, "\n## Systems (seconds of play)\n");
    let systems = system_totals(rec);
    if systems.is_empty() {
        let _ = writeln!(
            out,
            "Not timed: the report was not on when the game started (the systems' spans are \
             made only then), or the log's filter (RUST_LOG) left Bevy's spans out."
        );
    } else {
        let _ = writeln!(
            out,
            "Each Bevy system of the main and render worlds (and of the integrated server), and \
             each span of our crates (`info_span!`), by time. They run in parallel on several \
             threads; a system that runs a schedule ({}) includes the systems it runs. \"where\" \
             is the step of the main schedule that runs it (its systems hold the frame back), \
             extract, the render world (its own thread, beside main) or elsewhere (the integrated \
             server, our spans outside systems). The 60 heaviest:\n",
            WRAPPERS.join(", ")
        );
        let _ = writeln!(
            out,
            "{:>9} {:>9} {:>8} {:>9} {:>11}  {:<12} system",
            "ms/frame", "ms/s", "calls/s", "longest", "worst s ms", "where"
        );
        for system in systems.iter().take(60) {
            let _ = writeln!(
                out,
                "{:>9.3} {:>9.2} {:>8.1} {:>9.2} {:>11.1}  {:<12} {}",
                system.per_frame,
                system.per_second,
                system.calls_per_second,
                system.longest,
                system.worst_second,
                system.place.name(),
                short_name(&system.name)
            );
        }
    }

    // What the GPU is given
    let _ = writeln!(out, "\n## Render load (seconds of play)\n");
    let loads: Vec<RenderLoad> = game.iter().filter_map(|s| s.render_load).collect();
    if loads.is_empty() {
        let _ = writeln!(out, "Not measured: no camera of the player.");
    } else {
        let _ = writeln!(
            out,
            "What the GPU was given to draw, sampled at the end of each second: meshes in the \
             player camera's view (of them chunk meshes, and their triangles), every chunk mesh, \
             the chunk meshes sent to the GPU over the second and their bytes, and the entities of \
             the main world.\n"
        );
        let _ = writeln!(
            out,
            "{:<28} {:>10} {:>10} {:>10}",
            "measure", "mean", "p95", "max"
        );
        let mut row = |name: &str, values: Vec<f32>| {
            let mut values = values;
            if let Some(stats) = Stats::of(&mut values) {
                let _ = writeln!(
                    out,
                    "{name:<28} {:>10.0} {:>10.0} {:>10.0}",
                    stats.mean, stats.p95, stats.max
                );
            }
        };
        row(
            "meshes in view",
            loads.iter().map(|l| l.visible_meshes as f32).collect(),
        );
        row(
            "chunk meshes in view",
            loads.iter().map(|l| l.visible_chunks as f32).collect(),
        );
        row(
            "triangles in view (k)",
            loads
                .iter()
                .map(|l| l.visible_triangles as f32 / 1e3)
                .collect(),
        );
        row(
            "chunk meshes",
            loads.iter().map(|l| l.chunk_meshes as f32).collect(),
        );
        row(
            "meshes sent /s",
            loads.iter().map(|l| l.uploads as f32).collect(),
        );
        row(
            "KiB sent /s",
            loads
                .iter()
                .map(|l| l.upload_bytes as f32 / 1024.)
                .collect(),
        );
        row(
            "entities (main world)",
            game.iter().map(|s| s.entities as f32).collect(),
        );
    }

    // GPU
    let _ = writeln!(out, "\n## GPU\n");
    if rec.gpu_timing {
        let mut gpu: Vec<f32> = game.iter().filter_map(|s| s.gpu.map(|g| g.p50)).collect();
        let _ = writeln!(
            out,
            "GPU time per frame, p50 of each second of play: {}",
            Stats::of(&mut gpu).map_or("n/a".into(), |s| stats_text(&s))
        );
    } else {
        let _ = writeln!(
            out,
            "Not measured: the adapter has no timestamp queries (TIMESTAMP_QUERY)."
        );
    }
    let passes = pass_means(rec);
    if passes.is_empty() {
        let _ = writeln!(
            out,
            "No time per render pass: the report was not on when the game started \
             (Bevy's RenderDiagnosticsPlugin is added only then)."
        );
    } else {
        let _ = writeln!(
            out,
            "\n{:<44} {:>8} {:>8}",
            "pass (mean of seconds of play)", "gpu ms", "cpu ms"
        );
        let mut passes = passes;
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (name, gpu, cpu) in passes {
            let _ = writeln!(out, "{name:<44} {gpu:>8.3} {cpu:>8.3}");
        }
    }

    // Server
    let _ = writeln!(out, "\n## Integrated server\n");
    let servers: Vec<_> = game.iter().filter_map(|s| s.server).collect();
    if servers.is_empty() {
        let _ = writeln!(
            out,
            "Not measured: the world is played on a remote server, or none ran in this process."
        );
    } else {
        let mut tick_p99: Vec<f32> = servers
            .iter()
            .filter_map(|s| s.fixed_ticks.map(|r| r.p99))
            .collect();
        let ticks: u32 = servers.iter().map(|s| s.ticks).sum();
        let busy: f32 = servers.iter().map(|s| s.busy).sum::<f32>() / servers.len() as f32;
        let last = servers.last().unwrap();
        let _ = writeln!(
            out,
            "{:.1} ticks/s (20 expected), busy {:.0} % of the time, fixed tick time p99 by second: {}",
            ticks as f32 / servers.len() as f32,
            busy * 100.,
            short_stats(Stats::of(&mut tick_p99))
        );
        let _ = writeln!(
            out,
            "At the end: {} mobs ({} awake), {} clients, {:.1} KiB/s sent, {} mob messages in the last second.",
            last.mobs, last.awake_mobs, last.clients, last.sent_kib_s, last.mob_messages
        );
        let n = servers.len() as f32;
        let mean = |pick: fn(&ServerSecond) -> f32| servers.iter().map(pick).sum::<f32>() / n;
        let most = |pick: fn(&ServerSecond) -> f32| servers.iter().map(pick).fold(0f32, f32::max);
        let _ = writeln!(
            out,
            "Chunks: {} loaded at the end, {} of them not saved (most {:.0}). Generation: {} \
             threads, queue {:.0} of {} on average, full in {} s; {:.0} generated/s and {:.0} \
             read/s on average (most {:.0}/s), {:.0} dropped/s. Sent {:.0} chunks/s, {:.0} KiB/s \
             on average (most {:.0} chunks/s).",
            last.chunks_loaded,
            last.dirty_chunks,
            most(|s| s.dirty_chunks as f32),
            last.generation_threads,
            mean(|s| s.generation_queue as f32),
            last.generation_queue_limit,
            servers.iter().filter(|s| queue_full(s)).count(),
            mean(|s| s.generated_s),
            mean(|s| s.read_s),
            most(|s| s.generated_s + s.read_s),
            mean(|s| s.dropped_s),
            mean(|s| s.sent_chunks_s),
            mean(|s| s.sent_chunk_kib_s),
            most(|s| s.sent_chunks_s),
        );
    }
    if !game.is_empty() {
        let n = game.len() as f32;
        let applied = game.iter().map(|s| s.chunks_received).sum::<u32>() as f32 / n;
        let most_applied = game.iter().map(|s| s.chunks_received).max().unwrap_or(0);
        let pending = game.iter().map(|s| s.chunks_pending).sum::<u32>() as f32 / n;
        let most_pending = game.iter().map(|s| s.chunks_pending).max().unwrap_or(0);
        let _ = writeln!(
            out,
            "Client: {applied:.0} chunks applied/s on average (most {most_applied}); chunks \
             received and not applied at the end of a second: {pending:.0} on average, most \
             {most_pending}."
        );
    }

    // Network
    let _ = writeln!(out, "\n## Network\n");
    let nets: Vec<_> = game.iter().filter_map(|s| s.net).collect();
    if nets.is_empty() {
        let _ = writeln!(out, "No connection measured.");
    } else {
        let mut rtt: Vec<f32> = nets.iter().map(|n| n.rtt_ms).collect();
        let loss = nets.iter().map(|n| n.loss).fold(0f32, f32::max);
        let recv = nets.iter().map(|n| n.received_kib_s).sum::<f32>() / nets.len() as f32;
        let sent = nets.iter().map(|n| n.sent_kib_s).sum::<f32>() / nets.len() as f32;
        let _ = writeln!(
            out,
            "Ping {}; worst packet loss {:.1} %; mean {:.1} KiB/s received, {:.1} KiB/s sent.",
            short_stats(Stats::of(&mut rtt)),
            loss * 100.,
            recv,
            sent
        );
    }
    let mut messages: BTreeMap<u16, u32> = BTreeMap::new();
    for second in &game {
        for &(id, n) in &second.messages {
            *messages.entry(id).or_default() += n;
        }
    }
    if !messages.is_empty() {
        let mut list: Vec<(u16, u32)> = messages.into_iter().collect();
        list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let parts: Vec<String> = list
            .iter()
            .map(|(id, n)| {
                format!(
                    "{} {:.1}/s",
                    rec.names[*id as usize],
                    *n as f32 / game.len() as f32
                )
            })
            .collect();
        let _ = writeln!(out, "Messages received by kind: {}.", parts.join(", "));
    }

    // Histogram
    let _ = writeln!(out, "\n## Frame times in play\n");
    if !game_frames.is_empty() {
        let bounds = [8.33, 16.67, 33.3, 50., 100., f32::INFINITY];
        let labels = [
            "< 8.3 ms (120+ FPS)",
            "8.3-16.7 (60-120)",
            "16.7-33.3 (30-60)",
            "33.3-50",
            "50-100",
            ">= 100",
        ];
        let mut counts = [0u32; 6];
        for f in &game_frames {
            let i = bounds.iter().position(|b| f < b).unwrap_or(5);
            counts[i] += 1;
        }
        for (label, n) in labels.iter().zip(counts) {
            let share = n as f32 / game_frames.len() as f32;
            let _ = writeln!(
                out,
                "{label:<20} {n:>7} {:>6.2} % {}",
                share * 100.,
                "#".repeat((share * 50.).ceil() as usize)
            );
        }
    }

    // Timeline
    let _ = writeln!(out, "\n## Timeline (one line per second)\n");
    let _ = writeln!(
        out,
        "flags: H<n> hitches, M player mark, S state change, C setting change, W window event, R report\n"
    );
    let _ = writeln!(
        out,
        "{:>7} {:<5} {:>4} {:>6} {:>6} {:>6} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>6} {:>6} {:>6} {:>7} {:>5} {:>5} {:>5} {:>5} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>6} {:>5} {:>6} {:>4} {:>4} {:<20} flags",
        "t", "state", "fps", "f50", "f99", "fmax", "main50", "upd", "post", "wait", "ext", "oth", "gpu50", "rnd50", "rndmx", "srv99", "chunks", "rcv", "pend", "mesh", "backl", "sLoadK", "unsav", "genQ", "gen", "drop", "sent", "sKiB", "view", "triK", "sentMB", "ents", "mobs", "rssMiB", "cpu", "game", "position"
    );
    let mut previous_t = f32::NEG_INFINITY;
    for second in &rec.seconds {
        // a second ends at the first frame past it, so it lasts a little over 1 s
        let since = std::mem::replace(&mut previous_t, second.t);
        let f = |s: Option<Stats>, pick: fn(&Stats) -> f32| {
            s.map_or("-".into(), |s| format!("{:.1}", pick(&s)))
        };
        let mut flags = String::new();
        if second.hitches > 0 {
            let _ = write!(flags, "H{} ", second.hitches);
        }
        for event in rec
            .events
            .iter()
            .filter(|e| e.t <= second.t && e.t > since.max(second.t - 2.))
        {
            let flag = match event.kind {
                EventKind::Mark => "M ",
                EventKind::State(_) => "S ",
                EventKind::Setting(_) => "C ",
                EventKind::Window(_) => "W ",
                EventKind::Report(_) => "R ",
                EventKind::Hitch { .. } => continue,
            };
            if !flags.contains(flag) {
                flags += flag;
            }
        }
        let state = match second.state {
            "Game" if second.ui != "Closed" => "ui",
            "Game" => "game",
            "PreGameLoading" => "load",
            "Menu" => "menu",
            other => other,
        };
        let load =
            |pick: fn(&RenderLoad) -> String| second.render_load.as_ref().map_or("-".into(), pick);
        let srv =
            |pick: fn(&ServerSecond) -> String| second.server.as_ref().map_or("-".into(), pick);
        let _ = writeln!(
            out,
            "{:>7.1} {:<5} {:>4.0} {:>6} {:>6} {:>6} {:>6} {:>5.1} {:>5.1} {:>5.1} {:>5.1} {:>5.1} {:>6} {:>6} {:>6} {:>6} {:>7} {:>5} {:>5} {:>5} {:>5} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>6} {:>5} {:>6.0} {:>4.0} {:>4.0} {:<20} {}",
            second.t,
            state,
            second.frame.map_or(0., |f| fps(f.mean)),
            f(second.frame, |s| s.p50),
            f(second.frame, |s| s.p99),
            f(second.frame, |s| s.max),
            f(second.main, |s| s.p50),
            second.phases_mean[2],
            second.phases_mean[3],
            second.outside_mean[0],
            second.outside_mean[1],
            second.outside_mean[2],
            f(second.gpu, |s| s.p50),
            f(second.render_total, |s| s.p50),
            f(second.render_total, |s| s.max),
            f(second.server.and_then(|s| s.fixed_ticks), |s| s.p99),
            second.chunks,
            second.chunks_received,
            second.chunks_pending,
            second.meshes_shown,
            second.backlog,
            srv(|s| format!("{:.1}", s.chunks_loaded as f32 / 1e3)),
            srv(|s| s.dirty_chunks.to_string()),
            srv(|s| s.generation_queue.to_string()),
            srv(|s| format!("{:.0}", s.generated_s + s.read_s)),
            srv(|s| format!("{:.0}", s.dropped_s)),
            srv(|s| format!("{:.0}", s.sent_chunks_s)),
            srv(|s| format!("{:.0}", s.sent_chunk_kib_s)),
            load(|l| l.visible_chunks.to_string()),
            load(|l| format!("{:.0}", l.visible_triangles as f32 / 1e3)),
            load(|l| format!("{:.1}", l.upload_bytes as f32 / (1024. * 1024.))),
            second.entities,
            second.mobs,
            second.rss_mib,
            second.cpu_busy,
            second.cpu_game,
            second.player.map_or("-".into(), |p| format!(
                "{:.0},{:.0},{:.0}",
                p.position.x, p.position.y, p.position.z
            )),
            flags.trim_end()
        );
    }

    // Events
    let _ = writeln!(out, "\n## Events\n");
    let mut sorted: Vec<&Event> = rec.events.iter().collect();
    // a hitch is dated by the start of its frame, told at its end
    sorted.sort_by(|a, b| a.t.total_cmp(&b.t));
    let listed: Vec<&Event> = sorted.iter().rev().take(400).copied().collect();
    if listed.len() < rec.events.len() {
        let _ = writeln!(out, "(the last 400 of {})", rec.events.len());
    }
    for event in listed.into_iter().rev() {
        let _ = writeln!(out, "t={:>7.1} {}", event.t, event_text(rec, event));
    }
    if rec.events.is_empty() {
        let _ = writeln!(out, "None.");
    }

    // Log
    let _ = writeln!(out, "\n## Log\n");
    if rec.log.problems.is_empty() {
        let _ = writeln!(out, "No warning or error.");
    }
    let mut problems = rec.log.problems.clone();
    problems.sort_by_key(|p| p.first);
    let t_of = |at: Instant| at.saturating_duration_since(rec.origin).as_secs_f32();
    for p in &problems {
        let _ = writeln!(
            out,
            "{} x{} (t={:.1} to {:.1}) {}: {}",
            p.level,
            p.count,
            t_of(p.first),
            t_of(p.last),
            p.target,
            p.message
        );
    }
    let infos: Vec<_> = rec.log.infos.iter().rev().take(60).collect();
    if !infos.is_empty() {
        let _ = writeln!(out, "\nThe last {} info lines:", infos.len());
        for (at, target, message) in infos.into_iter().rev() {
            let _ = writeln!(out, "t={:>7.1} {target}: {message}", t_of(*at));
        }
    }

    out += GLOSSARY;
    out
}

const HOW_TO_READ: &str = "\
How to read this report:
- Times are milliseconds unless marked. t is seconds since the recording began.
- frame: from the start of a frame to the start of the next (FPS = 1000 / frame). main: the main
  schedule inside it (game logic, Bevy's systems). Outside main, in order: \"wait render\" (wait)
  for the render thread to hand its world back, \"extract\" (ext) the copy to the render world,
  \"other\" (oth) the rest: the window's events, the OS, the screen's pacing.
- The steps of main: first (First, PreUpdate, StateTransition), fixed (the fixed-rate loop),
  update (Update, SpawnScene), post (PostUpdate: transforms, visibility, UI layout), last (Last).
- render: the render thread, which works on the previous frame in parallel: prepare (extract to
  before the render graph) and graph (encoding and submitting the GPU's work). gpu: the GPU's own
  time for a frame, from timestamps.
- server: the integrated server of a solo world, which runs in this process at 20 ticks a second
  (a fixed tick over 50 ms can make the world lag behind). The server loop can run no tick,
  one tick, or several catch-up ticks, and also runs the network transport.
- A hitch is a frame over 33.3 ms and over twice the typical (p50) frame of the second before.
- A player mark is a moment the player pressed the key that says \"this lags\": start there.
- Timed zones are spans of code timed by `perf_scope!`; add more where this report points.
  Systems are each Bevy system's own time, from the spans Bevy opens around them; \"[commands]\"
  after a name is the time of applying the commands it queued (spawns, inserts, despawns).
- A worst moment lists the main schedule's systems of that frame by step (they hold the frame
  back: the step's time is about the sum of its systems, as most run one after the other), the
  zones those systems ran (a zone of a task that a system's thread ran while waiting counts
  too), then what ran beside main: extract, the render world, the integrated server.
- Render load: what the GPU was given to draw: meshes in the player camera's view (view: chunk
  meshes in view, triK: their thousands of triangles), the chunk meshes sent to the GPU over
  the second (sentMB), and the main world's entities (ents).
- Chunks in the timeline: chunks (the client's map), rcv (chunks applied to it over the
  second), pend (chunks received and not applied yet at its end: the client's backlog, which
  grows while the server sends more than the frames' budget applies). With an integrated
  server: sLoadK (thousands of chunks it holds), unsav (not saved yet), genQ (chunks asked of
  its generation pool and not made yet; full at the limit the Integrated server section gives),
  gen (chunks generated or read from their files per second), drop (made or asked for, then
  left behind by the player, per second), sent (chunks sent to the clients per second) and sKiB
  (their KiB per second). \"-\": no integrated server.
- The Glossary at the end says where in the code each measure is taken.
";

const GLOSSARY: &str = "
## Glossary: where each measure is taken

- frame, main, steps (first..last): client/src/perf_report/timing.rs (FrameStart, PhaseMark,
  FrameEnd schedules around Bevy's main schedule), recorded by client/src/perf_report/mod.rs.
- wait render / extract / other: client/src/perf_report/timing.rs (FrameStamps::end, and
  stamp_extract around the render app's extract function).
- render prepare / graph / rndmx: client/src/perf_report/timing.rs (systems of the render
  sub-app; rndmx is the longest render frame of the second).
- systems: client/src/perf_report/systems.rs (a layer of the log timing Bevy's system spans);
  where each runs (its step, the render world): read from both worlds' schedules at the extract
  (client/src/perf_report/timing.rs, stamp_extract). Zones run by the main schedule's systems:
  crates/rc_core/src/perf.rs (enter_system, told by that layer).
- render load: client/src/perf_report/mod.rs (render_load: the VisibleEntities of Mesh3d of the
  player's camera, MeshTriangles of the chunk entities); meshes sent: MESH_UPLOADS in
  client/src/world/rendering/render.rs (counted when a chunk mesh is added to Assets<Mesh>, which
  the render world uploads in its next frame); ents: every entity of the main world.
- gpu: client/src/perf_report/timing.rs (GpuRing: timestamp queries around the render graph).
- render passes: Bevy's RenderDiagnosticsPlugin (paths render/<pass>/elapsed_gpu|elapsed_cpu).
- timed zones: crates/rc_core/src/perf.rs (perf_scope!); grep the zone's name to find its code.
  report.*: the recording of this report itself (client/src/perf_report/mod.rs).
- chunks: ClientWorldMap::blocks (client/src/world/data.rs); rcv: chunks of the
  WorldUpdate messages applied (client/src/network/world.rs, perf_report::count_message).
- mesh / meshes shown, started, backlog: client/src/world/rendering/render.rs (MESHES_SHOWN,
  MESHES_STARTED, MeshBacklog).
- mobs: client mob roots (client/src/mob/); server mobs: server/src/perf.rs.
- server loop and busy: server/src/perf.rs. Fixed ticks, stages, work and the send interval:
  server/src/perf/tick.rs. Background chunk counts describe completions during the tick.
- minimap: client/src/ui/hud/minimap/mod.rs (events, counters) and surface.rs (column work).
- render cycle ID: assigned at extract, carried to the GPU query slot, and linked from the
  next client's wait. CPU calls are wgpu profiling spans (client/src/perf_report/render_trace.rs).
- server chunks (sLoadK, unsav, genQ, gen, drop, sent, sKiB): server/src/perf.rs, counted by
  the loader (server/src/world/simulation.rs: ChunkLoader::ask, insert_wanted) and the
  broadcast (server/src/world/broadcast_world.rs); the queue's limit is chunks_in_flight.
- pend: DecodingChunkMessages::backlog in client/src/network/world.rs, at the end of the second.
- threads (Session): Bevy's task pools (client/src/app.rs, task_pool_plugin), the server's
  (server/src/world/pool.rs, writer.rs: server::perf::threads).
- network: renet's NetworkInfo of the client; messages by kind: client/src/network/world.rs.
- rss: the game's resident memory, and its peak as sampled each second (sysinfo;
  client/src/perf_report/info.rs, UsageSampler).
- cpu / game: the machine's CPU busy and the game's share, in percents of all its cores, over
  the second (sysinfo; client/src/perf_report/info.rs, UsageSampler).
- log: client/src/perf_report/log.rs (a layer on Bevy's LogPlugin).
- The bench probe (client/src/perf_probe.rs, RUSTCRAFT_PERF) and the rim bench
  (tools/bench-rim/) measure the same clocks in a reproducible run: use them to compare a fix.
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf_report::recorder::{PlayerSecond, ServerSecond};
    use bevy::math::Vec3;

    fn recording() -> Recording {
        let origin = Instant::now();
        let started = chrono::Local::now();
        let mut seconds = Vec::new();
        let mut frames = Vec::new();
        for t in 1..=20 {
            let mut values = vec![10.; 100];
            if t == 12 {
                values[50] = 120.;
            }
            for (i, v) in values.iter().enumerate() {
                frames.push(Frame {
                    t: t as f32 - 1. + i as f32 / 100.,
                    frame: *v,
                    main: v * 0.4,
                    phases: [0.5, 0.5, 2., 0.8, 0.2],
                    outside: [v * 0.5, 0.3, 0.2],
                    render: v * 0.9,
                    ..Default::default()
                });
            }
            seconds.push(Second {
                t: t as f32,
                state: if t < 3 { "Menu" } else { "Game" },
                ui: "Closed",
                frame: Stats::of(&mut values.clone()),
                main: Stats::of(&mut values.iter().map(|v| v * 0.4).collect::<Vec<_>>()),
                gpu: Stats::of(&mut vec![9.; 100]),
                phases_mean: [0.5, 0.5, 2., 0.8, 0.2],
                hitches: u32::from(t == 12),
                chunks: 1000,
                chunks_received: if t == 12 { 40 } else { 0 },
                chunks_pending: if t == 12 { 1500 } else { 0 },
                cpu_busy: 80.,
                cpu_game: 30.,
                scopes: vec![(0, 50., 100, 3.)],
                systems: vec![(1, 30., 100, 2.), (2, 20., 100, 1.)],
                entities: 5000,
                render_load: Some(RenderLoad {
                    visible_meshes: 1200,
                    visible_chunks: 1000,
                    visible_triangles: 2_500_000,
                    chunk_meshes: 4000,
                    uploads: 50,
                    upload_bytes: 3 * 1024 * 1024,
                }),
                player: Some(PlayerSecond {
                    position: Vec3::new(1., 70., -3.),
                    yaw: 90.,
                    pitch: -10.,
                    speed: 4.3,
                    flying: false,
                }),
                server: Some(ServerSecond {
                    runs: 60,
                    ticks: 20,
                    tick_runs: Stats::of(&mut [3.; 20]),
                    fixed_ticks: Stats::of(&mut [2.; 20]),
                    busy: 0.06,
                    chunks_loaded: 52_300,
                    dirty_chunks: 300,
                    generation_queue: if t == 12 { 250 } else { 10 },
                    generation_threads: 2,
                    generation_queue_limit: 256,
                    generated_s: 900.,
                    dropped_s: 5.,
                    sent_chunks_s: 3000.,
                    sent_chunk_kib_s: 800.,
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        Recording {
            written_at: started,
            started_at: started,
            origin,
            now: 20.,
            reason: "a test".into(),
            header: vec![("build", "client test".into())],
            refresh_hz: Some(60.),
            gpu_timing: true,
            debug_build: false,
            render_traces: Vec::new(),
            pending_ticks: Vec::new(),
            pending_loops: Vec::new(),
            frames,
            seconds,
            events: vec![
                Event {
                    t: 11.5,
                    kind: EventKind::Hitch {
                        frame: 120.,
                        main: 110.,
                        phases: [1., 1., 100., 6., 2.],
                        outside: [4., 1., 5.],
                        render: 9.,
                        scopes: vec![("chunks.receive", 90.)],
                        main_scopes: vec![("chunks.apply", 70.)],
                        systems: vec![
                            (
                                "client::world::receive<bevy_ecs::Foo<shared::Bar>>".into(),
                                80.,
                                Place::Update,
                            ),
                            ("bevy_render::prepare".into(), 30., Place::Render),
                            ("client::world::show".into(), 5., Place::Post),
                            ("server::tick".into(), 3., Place::Elsewhere),
                        ],
                    },
                },
                Event {
                    t: 11.9,
                    kind: EventKind::Mark,
                },
            ],
            names: vec![
                "chunks.receive".into(),
                "client::world::receive".into(),
                "bevy_render::prepare".into(),
            ],
            places: HashMap::from([(1, Place::Update), (2, Place::Render)]),
            log: LogSnapshot::default(),
        }
    }

    #[test]
    fn the_report_leads_with_the_verdict_and_the_worst_moment() {
        let text = render(&recording());
        for section in [
            "## Session",
            "## Verdict",
            "## Player marks",
            "## Worst moments",
            "## Timed zones",
            "## GPU",
            "## Integrated server",
            "## Network",
            "## Timeline",
            "## Events",
            "## Log",
            "## Glossary",
        ] {
            assert!(text.contains(section), "{section} missing:\n{text}");
        }
        assert!(text.contains("In game: 1800 frames over 18 s"), "{text}");
        assert!(text.contains("#1 t=11.5"), "{text}");
        assert!(
            text.contains("zones in that frame (on all threads): chunks.receive 90.0"),
            "{text}"
        );
        assert!(text.contains("PLAYER MARK"), "{text}");
        assert!(
            text.contains("outside main: wait render 4.0, extract 1.0, other 5.0"),
            "{text}"
        );
        assert!(
            text.contains(
                "main schedule's systems in that frame, by step (each one's own time): update: \
                 client::world::receive<Foo<Bar>> 80.0; post: client::world::show 5.0"
            ),
            "{text}"
        );
        assert!(
            text.contains("zones run by the main schedule's systems: chunks.apply 70.0"),
            "{text}"
        );
        assert!(
            text.contains(
                "systems beside main (extract, render world, elsewhere: the server): render \
                 world: bevy_render::prepare 30.0; elsewhere: server::tick 3.0"
            ),
            "{text}"
        );
        assert!(
            text.contains("main's systems update client::world::receive<Foo<Bar>> 80.0"),
            "{text}"
        );
        assert!(
            text.contains(
                "The system client::world::receive<Foo<Bar>> (update) of the main schedule took"
            ),
            "{text}"
        );
        assert!(
            text.contains("In the main schedule's systems, the timed zone chunks.apply took"),
            "{text}"
        );
        assert!(text.contains("## Systems"), "{text}");
        assert!(
            text.contains("busy 80 %, the game 30 %, other programs 50 %"),
            "{text}"
        );
        assert!(
            text.contains("Other programs kept 50 % of the machine's CPU busy"),
            "{text}"
        );
        assert!(
            text.contains("Outside main, mean ms per frame: wait render"),
            "{text}"
        );
        assert!(
            text.contains("held back") || text.contains("Held back by"),
            "{text}"
        );
        assert!(text.contains("1 of the 1 worst hitches came within 2 s of a second where 20 or more chunks arrived"), "{text}");
        assert!(
            text.contains("The timed zone chunks.receive took a quarter or more of 1 of the 1 worst hitches (90.0 ms"),
            "{text}"
        );
        assert!(
            text.contains("longest step of main was update (Update, SpawnScene), 100.0 ms"),
            "{text}"
        );
        // the GPU takes 9 of 10 ms
        assert!(text.contains("GPU 100 %"), "{text}");
        // the chunks of the server and the client's backlog
        assert!(
            text.contains("1 of the 1 worst hitches came within 2 s of a second where the server's generation queue was full"),
            "{text}"
        );
        assert!(
            text.contains("1 of the 1 worst hitches came within 2 s of a second where 1000 or more chunks received waited to be applied"),
            "{text}"
        );
        assert!(
            text.contains("The server sent more chunks than the client applied: 1 seconds of play ended with 1000 or more chunks received and not applied (most 1500)"),
            "{text}"
        );
        assert!(
            text.contains("generation queue was full in 1 of 18 seconds of play: the generation (2 threads, 900 chunks/s"),
            "{text}"
        );
        assert!(
            text.contains("Chunks: 52300 loaded at the end, 300 of them not saved (most 300). Generation: 2 threads, queue 23 of 256 on average, full in 1 s; 900 generated/s"),
            "{text}"
        );
        assert!(
            text.contains(
                "received and not applied at the end of a second: 83 on average, most 1500"
            ),
            "{text}"
        );
        assert!(
            text.contains("40 chunks applied, 1500 waiting to be applied, 0 meshes shown"),
            "{text}"
        );
        assert!(
            text.contains("server: generation queue 250/256, 900 generated/s, 3000 sent/s (800 KiB/s), 5 dropped/s, 300 unsaved"),
            "{text}"
        );
        let second = text
            .lines()
            .find(|l| l.trim_start().starts_with("12.0 game"))
            .expect("the second of the hitch");
        assert!(
            second.contains("   40  1500     0     0   52.3   300   250   900     5  3000   800 "),
            "{second}"
        );
        assert!(text.len() < 100_000);
    }

    #[test]
    fn the_systems_say_where_they_run_and_the_render_load_is_told() {
        let text = render(&recording());
        // the Systems section: where each runs
        let line = |name: &str| {
            text.lines()
                .find(|l| l.ends_with(name) && l.contains("  "))
                .unwrap_or_else(|| panic!("no line of {name}:\n{text}"))
                .to_string()
        };
        assert!(line("client::world::receive").contains("update"), "{text}");
        assert!(
            line("bevy_render::prepare").contains("render world"),
            "{text}"
        );
        assert!(text.contains("## Render load"), "{text}");
        let row = |name: &str| {
            text.lines()
                .find(|l| l.starts_with(name))
                .unwrap_or_else(|| panic!("no row {name}:\n{text}"))
                .split_whitespace()
                .rev()
                .take(3)
                .collect::<Vec<_>>()
        };
        assert_eq!(row("chunk meshes in view"), ["1000"; 3]);
        assert_eq!(row("triangles in view (k)"), ["2500"; 3]);
        assert_eq!(row("KiB sent /s"), ["3072"; 3]);
        assert_eq!(row("entities (main world)"), ["5000"; 3]);
        // the timeline: view, triK, sentMB, ents
        let second = text
            .lines()
            .find(|l| l.trim_start().starts_with("20.0 game"))
            .expect("the last second");
        assert!(second.contains(" 1000  2500    3.0   5000 "), "{second}");
    }

    #[test]
    fn the_systems_of_a_frame_are_told_by_place_in_order() {
        let systems: Vec<FrameSystem> = vec![
            ("render".into(), 9., Place::Render),
            ("late".into(), 8., Place::Post),
            ("early".into(), 2., Place::First),
            (
                "bevy_app::main_schedule::Main::run_main".into(),
                20.,
                Place::Wrapper,
            ),
            ("later".into(), 1., Place::Post),
        ];
        assert_eq!(
            systems_by_place(&systems, Place::is_main).as_deref(),
            Some("first: early 2.0; post: late 8.0, later 1.0")
        );
        assert_eq!(
            systems_by_place(&systems, |p| p == Place::Render).as_deref(),
            Some("render world: render 9.0")
        );
        assert_eq!(systems_by_place(&systems, |p| p == Place::Extract), None);
    }

    #[test]
    fn hitches_on_a_steady_beat_are_found_and_scattered_ones_are_not() {
        // every second, at .8, with a beat now and then without a hitch
        let steady: Vec<f32> = (0..30)
            .filter(|i| i % 7 != 3)
            .map(|i| 200.8 + i as f32 * 1.003)
            .collect();
        let (period, on_beat, of) = beat(&steady).expect("a beat");
        assert!((period - 1.003).abs() < 0.01, "{period}");
        assert_eq!(on_beat, of);
        let scattered = [1., 1.4, 3.9, 4.1, 7.7, 8.0, 11.5, 15.2, 15.3, 19.9];
        assert_eq!(beat(&scattered), None);
    }

    #[test]
    fn a_system_name_keeps_its_path_and_cuts_its_generics() {
        assert_eq!(
            short_name("bevy_ecs::message::update<bevy_input::keyboard::KeyboardInput>"),
            "bevy_ecs::message::update<KeyboardInput>"
        );
        assert_eq!(short_name("client::a::b"), "client::a::b");
        assert_eq!(short_name("x::f<a::B, c::D<e::F>>"), "x::f<B, D<F>>");
    }

    #[test]
    fn a_second_is_held_back_by_what_takes_nearly_all_of_its_frame() {
        let second = |frame: f32, main: f32, gpu: f32| Second {
            frame: Stats::of(&mut [frame]),
            main: Stats::of(&mut [main]),
            gpu: Stats::of(&mut [gpu]),
            ..Default::default()
        };
        assert_eq!(bound(&second(10., 2., 9.5), None), Some(Bound::Gpu));
        assert_eq!(bound(&second(10., 9.5, 3.), None), Some(Bound::Main));
        assert_eq!(bound(&second(16.7, 4., 5.), Some(60.)), Some(Bound::Vsync));
        assert_eq!(bound(&second(10., 4., 5.), Some(60.)), Some(Bound::Mixed));
        // under vsync the render thread waits for the screen in its present
        let waiting = Second {
            render_total: Stats::of(&mut [16.]),
            ..second(16.7, 4., 5.)
        };
        assert_eq!(bound(&waiting, Some(60.)), Some(Bound::Vsync));
        assert_eq!(bound(&waiting, None), Some(Bound::Render));
        assert_eq!(bound(&Second::default(), None), None);
    }

    #[test]
    fn the_data_for_the_viewer_holds_the_recording_as_measured() {
        let rec = recording();
        let data = json(&rec);
        assert_eq!(data["format"], json::FORMAT);
        assert_eq!(data["version"], json::VERSION);
        let frames = data["frames"].as_array().unwrap();
        assert_eq!(frames.len(), rec.frames.len());
        let columns = data["frame_columns"].as_array().unwrap().len();
        assert!(frames
            .iter()
            .all(|f| f.as_array().unwrap().len() == columns));
        // a frame of 120 ms in the twelfth second, its main a 0.4 of it
        assert!(frames.iter().any(|f| f[1] == 120. && f[2] == 48.));
        let seconds = data["seconds"].as_array().unwrap();
        assert_eq!(seconds.len(), 20);
        assert_eq!(seconds[0]["in_game"], false);
        assert_eq!(seconds[11]["chunks_pending"], 1500);
        assert_eq!(
            seconds[11]["zones"][0],
            serde_json::json!([0, 50.0, 100, 3.0])
        );
        assert_eq!(seconds[11]["server"]["generation_queue"], 250);
        let hitch = &data["events"][0];
        assert_eq!(
            (hitch["kind"].as_str(), hitch["frame"].as_f64()),
            (Some("hitch"), Some(120.))
        );
        assert_eq!(
            hitch["systems"][1],
            serde_json::json!(["bevy_render::prepare", 30.0, "render world"])
        );
        assert_eq!(data["events"][1]["kind"], "mark");
        assert_eq!(data["names"][2], "bevy_render::prepare");
        assert_eq!(
            data["places"],
            serde_json::json!([null, "update", "render world"])
        );
        // the suspects are the text's
        let text = render(&rec);
        let suspects = data["suspects"].as_array().unwrap();
        assert!(!suspects.is_empty());
        assert!(suspects.iter().all(|s| text.contains(s.as_str().unwrap())));
    }

    #[test]
    fn diagnostics_link_the_hitch_to_the_render_cycle_and_export_pending_server_ticks() {
        let mut rec = recording();
        let sample = rec.frames.iter_mut().find(|f| f.t == 11.5).unwrap();
        sample.preceding_render_id = Some(42);
        sample.minimap.frames = 1;
        sample.minimap.loads = 100;
        sample.minimap.chunk_events_ms = 80.;
        let start = rec.origin + web_time::Duration::from_secs(11);
        rec.render_traces
            .push(super::super::render_trace::RenderTrace {
                at: start,
                id: 42,
                window_mode: Some(bevy::window::PresentMode::AutoVsync),
                resolved_mode: Some(bevy::window::PresentMode::Fifo),
                cpu_ms: 60.,
                cpu_calls_ms: [55., 0., 1., 0., 50., 0., 0.],
                gpu_ms: Some(4.),
            });
        rec.pending_ticks.push(shared::perf::server::SlowTick {
            start,
            total_ms: 61.,
            receive_ms: 1.,
            simulate_ms: 51.,
            broadcast_ms: 8.,
            save_ms: 1.,
            work_ms: [5., 0., 40., 0., 3., 1.],
            generation_before: 500,
            generation_after: 300,
            generated_in_background: 70,
            read_in_background: 130,
            chunks_queued_for_send: 150,
            peak_chunk_channel_bytes: 4096,
        });
        let data = json(&rec);
        assert_eq!(data["frame_diagnostics"][0]["preceding_render_id"], 42);
        assert_eq!(data["frame_diagnostics"][0]["minimap"]["loads"], 100);
        assert_eq!(data["slow_render_frames"][0]["sample"]["gpu_ms"], 4.);
        assert_eq!(data["slow_server_ticks"][0]["sample"]["work_ms"][2], 40.);
        let text = render(&rec);
        for expected in [
            "100 loads",
            "preceding render cycle: #42",
            "matched GPU 4.00 ms",
            "fixed tick 61.00 ms",
            "sync_read 40.00",
        ] {
            assert!(
                text.contains(expected),
                "{expected:?} missing from the text report"
            );
        }
    }

    #[test]
    fn a_report_is_written_with_its_data_and_both_go_when_it_is_too_old() {
        let dir = tempfile::tempdir().unwrap();
        let path = super::super::write_file(dir.path(), &recording()).unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.with_extension("json")).unwrap()).unwrap();
        assert_eq!(data["format"], json::FORMAT);
        // the oldest beyond those kept go, with their data
        for n in 0..super::super::REPORTS_KEPT {
            let old = dir.path().join(format!("2000-01-01_00-00-{n:02}.txt"));
            std::fs::write(&old, "").unwrap();
            std::fs::write(old.with_extension("json"), "{}").unwrap();
        }
        super::super::prune(dir.path());
        assert!(!dir.path().join("2000-01-01_00-00-00.json").exists());
        assert!(dir.path().join("2000-01-01_00-00-01.json").exists());
        assert!(path.with_extension("json").exists());
    }
}
