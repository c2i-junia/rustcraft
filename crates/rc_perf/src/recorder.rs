//! What the performance report keeps of the last minutes: a ring of frames, one of seconds and
//! one of events, each forgetting what is older than `WINDOW_SECS`. Plain data, filled by the
//! systems of the client's `perf_report` and read by `report` when a report is written.

use std::collections::{HashMap, VecDeque};
use web_time::Instant;

use bevy::prelude::*;

pub use super::systems::{FrameSystem, Place};

/// How far back the report sees.
pub const WINDOW_SECS: f32 = 300.;
/// The frames kept at most: 5 minutes at 333 FPS.
const MAX_FRAMES: usize = 100_000;
/// The seconds kept at most, should the clock stall.
const MAX_SECONDS: usize = 400;
/// The events kept at most.
const MAX_EVENTS: usize = 2_000;

/// The steps of a frame of the main schedule, in order (`timing::Phase`).
pub const PHASES: usize = 5;
pub const PHASE_NAMES: [&str; PHASES] = ["first", "fixed", "update", "post", "last"];

/// The parts of a frame outside the main schedule, in order: waiting for the render thread to
/// hand its world back, the extract to the render world, the rest (the window's events, the
/// OS, the pacing of the screen).
pub const OUTSIDE: usize = 3;
pub const OUTSIDE_NAMES: [&str; OUTSIDE] = ["wait render", "extract", "other"];

/// A frame: when it started (s since the recording began), its time from start to start, the
/// time of the main schedule in it, of each step of that schedule, of the parts outside it, and
/// the render thread's last frame (ms).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub t: f32,
    pub frame: f32,
    pub main: f32,
    pub phases: [f32; PHASES],
    pub outside: [f32; OUTSIDE],
    pub render: f32,
    pub minimap: super::minimap::MinimapWork,
    pub preceding_render_id: Option<u64>,
}

/// Percentiles of some times (ms).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub n: u32,
    pub mean: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub max: f32,
}

impl Stats {
    /// The stats of `values`, none when there are none. Sorts them.
    pub fn of(values: &mut [f32]) -> Option<Stats> {
        if values.is_empty() {
            return None;
        }
        values.sort_by(f32::total_cmp);
        let at = |q: f32| values[((values.len() - 1) as f32 * q).round() as usize];
        Some(Stats {
            n: values.len() as u32,
            mean: values.iter().sum::<f32>() / values.len() as f32,
            p50: at(0.5),
            p95: at(0.95),
            p99: at(0.99),
            max: at(1.),
        })
    }
}

/// The player during a second, at its end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerSecond {
    pub position: Vec3,
    /// Degrees, 0 north and clockwise; pitch > 0 looks up.
    pub yaw: f32,
    pub pitch: f32,
    /// Blocks a second, over the second.
    pub speed: f32,
    pub flying: bool,
}

/// The integrated server during a second (`server::perf`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ServerSecond {
    /// The runs of its loop, and the times of those that ticked.
    pub runs: u32,
    pub ticks: u32,
    pub tick_runs: Option<Stats>,
    pub fixed_ticks: Option<Stats>,
    pub slow_ticks_count: u32,
    /// The share of the second its loop worked.
    pub busy: f32,
    pub mobs: u32,
    pub awake_mobs: u32,
    pub clients: u32,
    pub sent_kib_s: f32,
    pub mob_messages: u32,
    /// At the end of the second: the chunks it holds, those of them not saved yet, the chunks
    /// asked of the generation pool and not inserted yet (its queue), and that pool's threads.
    pub chunks_loaded: u32,
    pub dirty_chunks: u32,
    pub generation_queue: u32,
    pub generation_threads: u32,
    /// The longest the queue may be (`generation_queue`): at it, the queue is full.
    pub generation_queue_limit: u32,
    /// Over the second, a second: the chunks generated, read from their files, dropped (asked
    /// for, then out of reach), and sent to the clients, and the KiB of those chunk messages.
    pub generated_s: f32,
    pub read_s: f32,
    pub dropped_s: f32,
    pub sent_chunks_s: f32,
    pub sent_chunk_kib_s: f32,
}

/// The connection to the server during a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetSecond {
    pub rtt_ms: f32,
    pub loss: f32,
    pub sent_kib_s: f32,
    pub received_kib_s: f32,
}

/// What the GPU was given to draw, sampled at the end of a second: the meshes in the player
/// camera's view, those of the chunks and their triangles, every chunk mesh, and the meshes sent
/// to the GPU over the second (`world::rendering::render::MESH_UPLOADS`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderLoad {
    /// Mesh entities in the player camera's view (Bevy's `VisibleEntities` of `Mesh3d`).
    pub visible_meshes: u32,
    /// Of them, chunk meshes, and their triangles.
    pub visible_chunks: u32,
    pub visible_triangles: u64,
    /// Every chunk mesh entity, in view or not.
    pub chunk_meshes: u32,
    /// The meshes of chunks given to the GPU over the second, and their bytes (vertices and
    /// indices).
    pub uploads: u32,
    pub upload_bytes: u64,
}

/// What happened during a second, sampled at its end. Names (passes, zones, messages) are
/// indices into `Recorder::names`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Second {
    /// The end of the second, since the recording began.
    pub t: f32,
    pub state: &'static str,
    pub ui: &'static str,
    pub frame: Option<Stats>,
    pub main: Option<Stats>,
    pub phases_mean: [f32; PHASES],
    pub outside_mean: [f32; OUTSIDE],
    pub render_prepare: Option<Stats>,
    pub render_graph: Option<Stats>,
    pub render_total: Option<Stats>,
    pub gpu: Option<Stats>,
    /// Each render pass: its mean GPU and CPU time.
    pub passes: Vec<(u16, f32, f32)>,
    /// Each timed zone: its total time, runs and longest run.
    pub scopes: Vec<(u16, f32, u32, f32)>,
    /// Each system (and span of ours): its total time, runs and longest run. Where each runs
    /// is in `Recorder::places`.
    pub systems: Vec<(u16, f32, u32, f32)>,
    pub hitches: u32,
    pub minimap: super::minimap::MinimapWork,
    pub chunks: u32,
    pub groups: u32,
    pub backlog: u32,
    pub meshes_started: u32,
    pub meshes_shown: u32,
    pub chunks_received: u32,
    /// At the end of the second, what the client received and has not applied yet, waiting
    /// for the budget of the frames (`network::world::DecodingChunkMessages`): the chunks of
    /// the messages decoded, and the messages still being decoded (up to 32 chunks each).
    pub chunks_pending: u32,
    pub messages_decoding: u32,
    pub entities: u32,
    pub render_load: Option<RenderLoad>,
    pub mobs: u32,
    pub rss_mib: f32,
    pub peak_mib: f32,
    /// The machine's CPU busy over the second, and the game's share of it, in percents of all
    /// its cores (`info::UsageSampler`).
    pub cpu_busy: f32,
    pub cpu_game: f32,
    pub player: Option<PlayerSecond>,
    pub day_tick: Option<u64>,
    pub weather: Option<&'static str>,
    pub render_distance: u32,
    pub server: Option<ServerSecond>,
    pub slow_ticks: Vec<rc_core::perf::server::SlowTick>,
    pub slow_loops: Vec<rc_core::perf::server::SlowLoop>,
    pub net: Option<NetSecond>,
    /// The messages received from the server, by kind.
    pub messages: Vec<(u16, u32)>,
}

/// Something that happened at a moment.
#[derive(Clone, Debug, PartialEq)]
pub enum EventKind {
    /// A frame much longer than those around it: its time, its main schedule's, its steps',
    /// the parts outside main, the render thread's last frame, the timed zones that took the
    /// most of it on all threads and in the main schedule's systems, and the systems that took
    /// the most of it, by place.
    Hitch {
        frame: f32,
        main: f32,
        phases: [f32; PHASES],
        outside: [f32; OUTSIDE],
        render: f32,
        scopes: Vec<(&'static str, f32)>,
        main_scopes: Vec<(&'static str, f32)>,
        systems: Vec<FrameSystem>,
    },
    /// The player pressed the key that marks a lag.
    Mark,
    /// The game changed state, entered or left a world, opened a menu.
    State(String),
    /// A setting changed: `name: before -> after`.
    Setting(String),
    /// The window was resized, lost or got the focus.
    Window(String),
    /// A report was written (it may cost a frame).
    Report(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub t: f32,
    pub kind: EventKind,
}

/// The names of the passes, zones and messages, each stored once.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub list: Vec<String>,
    index: HashMap<String, u16>,
}

impl Names {
    pub fn id(&mut self, name: &str) -> u16 {
        if let Some(id) = self.index.get(name) {
            return *id;
        }
        let id = self.list.len() as u16;
        self.list.push(name.to_string());
        self.index.insert(name.to_string(), id);
        id
    }
}

/// The recording, present while the report or telemetry is on.
#[derive(Resource)]
pub struct Recorder {
    pub origin: Instant,
    pub started_at: chrono::DateTime<chrono::Local>,
    pub frames: VecDeque<Frame>,
    pub seconds: VecDeque<Second>,
    pub events: VecDeque<Event>,
    /// Every event pushed since the recording began: telemetry takes those it has not seen yet.
    pub events_pushed: u64,
    pub names: Names,
    /// Where each system of `Second::systems` runs, by its name's id.
    pub places: HashMap<u16, Place>,
    /// Whether frames of the game were recorded since the last report.
    pub dirty: bool,
    /// The p50 of the frames of the last second, which a hitch is measured against.
    pub typical_frame: f32,
    /// The frames of the current second, and their main schedule's times.
    pub second_frames: Vec<f32>,
    pub second_mains: Vec<f32>,
    pub second_phases: [f32; PHASES],
    pub second_outside: [f32; OUTSIDE],
    pub second_hitches: u32,
    pub second_minimap: super::minimap::MinimapWork,
    pub second_started: Instant,
    /// The frame under way: when it began, and once its main schedule ended, that schedule's
    /// time and its steps'.
    pub frame_start: Option<Instant>,
    pub frame_main: Option<(f32, [f32; PHASES])>,
}

impl Recorder {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            origin: now,
            started_at: chrono::Local::now(),
            frames: VecDeque::new(),
            seconds: VecDeque::new(),
            events: VecDeque::new(),
            events_pushed: 0,
            names: Names::default(),
            places: HashMap::new(),
            dirty: false,
            typical_frame: 0.,
            second_frames: Vec::new(),
            second_mains: Vec::new(),
            second_phases: [0.; PHASES],
            second_outside: [0.; OUTSIDE],
            second_hitches: 0,
            second_minimap: Default::default(),
            second_started: now,
            frame_start: None,
            frame_main: None,
        }
    }

    /// `at`, in seconds since the recording began.
    pub fn t(&self, at: Instant) -> f32 {
        at.saturating_duration_since(self.origin).as_secs_f32()
    }

    /// Adds a frame, and tells whether it is a hitch: longer than twice the typical frame of the
    /// last second, and than 33 ms (two frames at 60 Hz).
    pub fn push_frame(&mut self, frame: Frame) -> bool {
        self.second_minimap.add(frame.minimap);
        self.second_frames.push(frame.frame);
        self.second_mains.push(frame.main);
        for (sum, phase) in self.second_phases.iter_mut().zip(frame.phases) {
            *sum += phase;
        }
        for (sum, part) in self.second_outside.iter_mut().zip(frame.outside) {
            *sum += part;
        }
        let hitch = is_hitch(frame.frame, self.typical_frame);
        self.second_hitches += u32::from(hitch);
        self.keep_frame(frame);
        hitch
    }

    /// Keeps `frame` in the ring of frames, the oldest going.
    pub fn keep_frame(&mut self, frame: Frame) {
        self.frames.push_back(frame);
        if self.frames.len() > MAX_FRAMES {
            self.frames.pop_front();
        }
        forget_before(&mut self.frames, frame.t - WINDOW_SECS, |f| f.t);
    }

    pub fn push_event(&mut self, t: f32, kind: EventKind) {
        self.events.push_back(Event { t, kind });
        self.events_pushed += 1;
        if self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
        forget_before(&mut self.events, t - WINDOW_SECS, |e| e.t);
    }

    pub fn push_second(&mut self, second: Second) {
        if let Some(frame) = second.frame {
            self.typical_frame = frame.p50;
        }
        let t = second.t;
        self.seconds.push_back(second);
        if self.seconds.len() > MAX_SECONDS {
            self.seconds.pop_front();
        }
        forget_before(&mut self.seconds, t - WINDOW_SECS, |s| s.t);
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a frame of `frame` ms is a hitch among frames of `typical` ms: at 60 FPS, a frame
/// that misses two refreshes of the screen or more, as the 40-50 ms frame of an entry into a
/// world, which three times the typical frame (50 ms) let pass.
pub fn is_hitch(frame: f32, typical: f32) -> bool {
    frame > 33.3 && frame > 2. * typical
}

fn forget_before<T>(ring: &mut VecDeque<T>, before: f32, t: impl Fn(&T) -> f32) {
    while ring.front().is_some_and(|item| t(item) < before) {
        ring.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(t: f32, ms: f32) -> Frame {
        Frame {
            t,
            frame: ms,
            main: ms / 2.,
            ..Default::default()
        }
    }

    #[test]
    fn the_rings_forget_what_is_older_than_five_minutes() {
        let mut recorder = Recorder::new();
        for i in 0..400 {
            recorder.push_frame(frame(i as f32, 10.));
            recorder.push_event(i as f32, EventKind::Mark);
            recorder.push_second(Second {
                t: i as f32,
                ..default()
            });
        }
        assert_eq!(recorder.frames.front().unwrap().t, 99.);
        assert_eq!(recorder.events.front().unwrap().t, 99.);
        assert_eq!(recorder.seconds.front().unwrap().t, 99.);
        assert_eq!(recorder.seconds.len(), 301);
    }

    #[test]
    fn a_hitch_is_a_frame_much_longer_than_the_last_second_s() {
        let mut recorder = Recorder::new();
        recorder.push_second(Second {
            t: 1.,
            frame: Stats::of(&mut [8., 9., 10.]),
            ..default()
        });
        assert!(!recorder.push_frame(frame(1.1, 25.)), "under 33 ms");
        assert!(recorder.push_frame(frame(1.2, 40.)));
        recorder.push_second(Second {
            t: 2.,
            frame: Stats::of(&mut [16.7; 3]),
            ..default()
        });
        assert!(
            recorder.push_frame(frame(2.1, 40.)),
            "two refreshes missed at 60 Hz"
        );
        recorder.push_second(Second {
            t: 3.,
            frame: Stats::of(&mut [33.3; 3]),
            ..default()
        });
        assert!(!recorder.push_frame(frame(3.1, 50.)), "not twice 33.3 ms");
    }

    #[test]
    fn the_stats_are_percentiles_of_the_values() {
        let mut values: Vec<f32> = (1..=100).map(|v| v as f32).collect();
        let stats = Stats::of(&mut values).unwrap();
        assert_eq!(
            (stats.n, stats.p50, stats.p99, stats.max),
            (100, 51., 99., 100.)
        );
        assert_eq!(stats.mean, 50.5);
        assert_eq!(Stats::of(&mut []), None);
    }
}
