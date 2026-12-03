//! The server's side of the client's perf probe (`client/src/perf_probe.rs`) and performance
//! report (`client/src/perf_report`), on while `shared::perf` is (`RUSTCRAFT_PERF` turns it on
//! at the start): the time of each run of the server's loop and the ticks it ran, the mobs held,
//! and the mob messages sent. The client the server runs in drains them with `take` once a
//! second. Off, the counters are never touched.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::app::MainScheduleOrder;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;

use crate::world::data::ServerWorldMap;

pub mod telemetry;
mod tick;
pub(crate) use tick::{note_chunk_channel, work as tick_work, Work as TickWork};
pub use tick::{
    SlowLoop, SlowTick, WorkSum, PART_NAMES as TICK_PART_NAMES, WORK_NAMES as TICK_WORK_NAMES,
};

/// A counter which can be read across a tick even if the client samples it mid-tick.
struct ChunkCounter {
    total: AtomicU64,
    sampled: AtomicU64,
}

impl ChunkCounter {
    const fn new() -> Self {
        Self {
            total: AtomicU64::new(0),
            sampled: AtomicU64::new(0),
        }
    }

    fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    fn take(&self) -> u64 {
        let total = self.total();
        total.wrapping_sub(self.sampled.swap(total, Ordering::Relaxed))
    }

    fn add(&self, n: u64) {
        self.total.fetch_add(n, Ordering::Relaxed);
    }
}

static MOB_MESSAGES: AtomicU64 = AtomicU64::new(0);
static MOB_BYTES: AtomicU64 = AtomicU64::new(0);
static MOTION_MESSAGES: AtomicU64 = AtomicU64::new(0);
static MOTION_BYTES: AtomicU64 = AtomicU64::new(0);
static CHUNKS_GENERATED: ChunkCounter = ChunkCounter::new();
static CHUNKS_READ: ChunkCounter = ChunkCounter::new();
static CHUNKS_DROPPED: AtomicU64 = AtomicU64::new(0);
static CHUNKS_SENT: ChunkCounter = ChunkCounter::new();
static CHUNK_BYTES_SENT: AtomicU64 = AtomicU64::new(0);
/// The chunks asked of the generation pool and not inserted yet, as the loader last counted.
static GENERATION_IN_FLIGHT: AtomicU64 = AtomicU64::new(0);
static STATS: Mutex<ServerPerf> = Mutex::new(ServerPerf::new());

/// Beyond this many loop runs not taken (no probe drains them), the oldest are dropped.
const MAX_RUNS: usize = 10_000;

/// What the server measured since the last `take`.
#[derive(Debug, Default, Clone)]
pub struct ServerPerf {
    /// Each run of the loop: its time (ms) and the ticks (`FixedUpdate` runs) it ran.
    pub runs: Vec<(f64, u32)>,
    pub fixed_ticks_ms: Vec<f32>,
    pub slow_ticks_count: u32,
    pub slow_ticks: Vec<SlowTick>,
    pub slow_loops: Vec<SlowLoop>,
    /// The mobs the server holds at the last run, and those of them awake (`mob::sleep`).
    pub mobs: usize,
    pub awake_mobs: usize,
    pub clients: usize,
    /// Renet's estimate of the bytes sent a second, summed over the clients.
    pub bytes_sent_per_second: f64,
    /// The mob messages sent on both channels (`MobUpdate`, `MobStates`, `MobRemoved`,
    /// `MobOutOfView`, and `MobMotions`), and their bytes.
    pub mob_messages: u64,
    pub mob_bytes: u64,
    /// Those of them on the unreliable channel (`MobMotions`), and their bytes.
    pub motion_messages: u64,
    pub motion_bytes: u64,
    /// Gauges, at the last run: the chunks the server holds, those of them not saved yet
    /// (`dirty_chunks`), the chunks asked of the generation pool and not inserted yet, and the
    /// threads of that pool.
    pub chunks_loaded: usize,
    pub dirty_chunks: usize,
    pub generation_in_flight: u64,
    pub generation_threads: usize,
    /// The most chunks the generation pool is given at once: a queue this long is full.
    pub generation_queue_limit: usize,
    /// Counters since the last `take`: the chunks generated and read from their files, those
    /// asked for and no longer within reach once made, or dropped from the queue before they
    /// were made (`chunks_dropped`), and the chunks sent to the clients in `WorldUpdate`s, with
    /// the bytes of those messages.
    pub chunks_generated: u64,
    pub chunks_read: u64,
    pub chunks_dropped: u64,
    pub chunks_sent: u64,
    pub chunk_bytes_sent: u64,
    /// Each part of the ticks (`TICK_PART_NAMES`), summed: for telemetry.
    pub tick_work: [WorkSum; TICK_PART_NAMES.len()],
}

impl ServerPerf {
    const fn new() -> Self {
        Self {
            runs: Vec::new(),
            fixed_ticks_ms: Vec::new(),
            slow_ticks_count: 0,
            slow_ticks: Vec::new(),
            slow_loops: Vec::new(),
            mobs: 0,
            awake_mobs: 0,
            clients: 0,
            bytes_sent_per_second: 0.,
            mob_messages: 0,
            mob_bytes: 0,
            motion_messages: 0,
            motion_bytes: 0,
            chunks_loaded: 0,
            dirty_chunks: 0,
            generation_in_flight: 0,
            generation_threads: 0,
            generation_queue_limit: 0,
            chunks_generated: 0,
            chunks_read: 0,
            chunks_dropped: 0,
            chunks_sent: 0,
            chunk_bytes_sent: 0,
            tick_work: [WorkSum::ZERO; TICK_PART_NAMES.len()],
        }
    }
}

/// Whether the measures are on (`shared::perf::enabled`).
pub fn enabled() -> bool {
    shared::perf::enabled()
}

/// What was measured since the last call.
pub fn take() -> ServerPerf {
    let mut kept = STATS.lock().unwrap();
    let mut stats = std::mem::take(&mut *kept);
    stats.mob_messages = MOB_MESSAGES.swap(0, Ordering::Relaxed);
    stats.mob_bytes = MOB_BYTES.swap(0, Ordering::Relaxed);
    stats.motion_messages = MOTION_MESSAGES.swap(0, Ordering::Relaxed);
    stats.motion_bytes = MOTION_BYTES.swap(0, Ordering::Relaxed);
    stats.chunks_generated = CHUNKS_GENERATED.take();
    stats.chunks_read = CHUNKS_READ.take();
    stats.chunks_dropped = CHUNKS_DROPPED.swap(0, Ordering::Relaxed);
    stats.chunks_sent = CHUNKS_SENT.take();
    stats.chunk_bytes_sent = CHUNK_BYTES_SENT.swap(0, Ordering::Relaxed);
    stats.generation_in_flight = GENERATION_IN_FLIGHT.load(Ordering::Relaxed);
    stats.generation_threads = crate::world::pool::generation_threads();
    stats.generation_queue_limit = crate::world::simulation::chunks_in_flight();
    // the gauges stay until the next run sets them
    kept.mobs = stats.mobs;
    kept.awake_mobs = stats.awake_mobs;
    kept.clients = stats.clients;
    kept.bytes_sent_per_second = stats.bytes_sent_per_second;
    kept.chunks_loaded = stats.chunks_loaded;
    kept.dirty_chunks = stats.dirty_chunks;
    stats
}

pub fn pending_slow_samples() -> (Vec<SlowTick>, Vec<SlowLoop>) {
    let stats = STATS.lock().unwrap();
    (stats.slow_ticks.clone(), stats.slow_loops.clone())
}

/// The threads of the server's own pools as an integrated server or a dedicated one makes them
/// (`world::pool`, `world::writer`): those that generate the chunks, those that encode the
/// chunks sent, and those a save writes the files of the regions with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerThreads {
    pub generation: usize,
    pub encode: usize,
    pub save_writer: usize,
}

/// `ServerThreads` of the server last started in this process (a pool keeps what it was made
/// with, at the first use).
pub fn threads() -> ServerThreads {
    ServerThreads {
        generation: crate::world::pool::generation_threads(),
        encode: crate::world::pool::pool_threads(),
        save_writer: crate::world::writer::writer_threads(),
    }
}

/// The time of each hook of each mod (its pack, the hook) since the last `take_mod_times`.
static MOD_TIMES: Mutex<Vec<(String, &'static str, WorkSum)>> = Mutex::new(Vec::new());

/// Notes a call of the hook `hook` of the mod of `pack` that took `elapsed`. Off, nothing.
pub(crate) fn note_mod_call(pack: &str, hook: &'static str, elapsed: Duration) {
    if !enabled() {
        return;
    }
    add_mod_time(
        &mut MOD_TIMES.lock().unwrap(),
        pack,
        hook,
        elapsed.as_secs_f32() * 1e3,
    );
}

type ModTimes = Vec<(String, &'static str, WorkSum)>;

fn add_mod_time(times: &mut ModTimes, pack: &str, hook: &'static str, ms: f32) {
    match times.iter_mut().find(|(p, h, _)| p == pack && *h == hook) {
        Some((_, _, sum)) => sum.add(ms),
        None => {
            let mut sum = WorkSum::ZERO;
            sum.add(ms);
            times.push((pack.to_string(), hook, sum));
        }
    }
}

/// The time of each hook of each mod since the last call, as `<pack>.<hook>`.
pub fn take_mod_times() -> Vec<(String, WorkSum)> {
    take_from(&mut MOD_TIMES.lock().unwrap())
}

fn take_from(times: &mut ModTimes) -> Vec<(String, WorkSum)> {
    times
        .iter_mut()
        .filter(|(_, _, sum)| sum.runs > 0)
        .map(|(pack, hook, sum)| (format!("{pack}.{hook}"), std::mem::take(sum)))
        .collect()
}

/// Counts a chunk made by the loader: read from its file, else generated. Off, nothing.
pub(crate) fn count_chunk_made(read: bool) {
    if enabled() {
        let counter = if read {
            &CHUNKS_READ
        } else {
            &CHUNKS_GENERATED
        };
        counter.add(1);
    }
}

/// Counts `count` chunks asked for and dropped: out of reach once made, or before.
pub(crate) fn count_chunks_dropped(count: usize) {
    if enabled() && count > 0 {
        CHUNKS_DROPPED.fetch_add(count as u64, Ordering::Relaxed);
    }
}

/// Counts `chunks` chunks sent in `WorldUpdate`s of `bytes` bytes in all.
pub(crate) fn count_chunks_sent(chunks: usize, bytes: usize) {
    if enabled() {
        CHUNKS_SENT.add(chunks as u64);
        CHUNK_BYTES_SENT.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

/// Notes how many chunks the generation pool has to make.
pub(crate) fn set_generation_in_flight(count: usize) {
    GENERATION_IN_FLIGHT.store(count as u64, Ordering::Relaxed);
}

/// Whether `message` is one `count_mob_message` counts: always false with the measures off.
pub(crate) fn is_mob_message(message: &ServerToClientMessage) -> bool {
    enabled()
        && matches!(
            message,
            ServerToClientMessage::MobUpdate(_)
                | ServerToClientMessage::MobStates(_)
                | ServerToClientMessage::MobMotions(_)
                | ServerToClientMessage::MobRemoved(_)
                | ServerToClientMessage::MobSlain(_)
                | ServerToClientMessage::MobOutOfView(_)
        )
}

/// Counts a mob message sent, of `size` bytes, a `MobMotions` when `motion`.
pub(crate) fn count_mob_message(size: u64, motion: bool) {
    MOB_MESSAGES.fetch_add(1, Ordering::Relaxed);
    MOB_BYTES.fetch_add(size, Ordering::Relaxed);
    if motion {
        MOTION_MESSAGES.fetch_add(1, Ordering::Relaxed);
        MOTION_BYTES.fetch_add(size, Ordering::Relaxed);
    }
}

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct RunStart;

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct RunEnd;

#[derive(Resource)]
struct Run {
    start: Instant,
    ticks: u32,
    fixed_ms: f32,
    send_start: Option<Instant>,
    transport_send_ms: f32,
}

/// Times each run of the main schedule, from before `First` to after `Last`, while the measures
/// are on: from the start when `RUSTCRAFT_PERF` is set.
pub(crate) fn plugin(app: &mut App) {
    if std::env::var_os("RUSTCRAFT_PERF").is_some() {
        shared::perf::set_enabled(true);
    }
    GENERATION_IN_FLIGHT.store(0, Ordering::Relaxed);
    app.insert_resource(Run {
        start: Instant::now(),
        ticks: 0,
        fixed_ms: 0.,
        send_start: None,
        transport_send_ms: 0.,
    });
    app.init_schedule(RunStart).init_schedule(RunEnd);
    let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
    order.insert_before(First, RunStart);
    order.insert_after(Last, RunEnd);
    // always, so that a run measured right after the measures are turned on starts with it
    app.add_systems(RunStart, |mut run: ResMut<Run>| {
        run.start = Instant::now();
        run.ticks = 0;
        run.fixed_ms = 0.;
        run.send_start = None;
        run.transport_send_ms = 0.;
    });
    tick::register(app);
    app.add_systems(
        RunEnd,
        (|run: Res<Run>, map: Res<ServerWorldMap>, server: Option<Res<RenetServer>>| {
            let ms = run.start.elapsed().as_secs_f64() * 1e3;
            let mut stats = STATS.lock().unwrap();
            if stats.runs.len() >= MAX_RUNS {
                stats.runs.clear();
            }
            stats.runs.push((ms, run.ticks));
            tick::note_slow_loop(&mut stats, &run, ms as f32);
            stats.mobs = map.mobs.len();
            stats.awake_mobs = map.awake_mobs.count(&map.mobs);
            stats.chunks_loaded = map.chunks.chunk_count();
            stats.dirty_chunks = map.dirty_chunks.len();
            if let Some(server) = server {
                let clients = server.clients_id();
                stats.clients = clients.len();
                stats.bytes_sent_per_second = clients
                    .iter()
                    .filter_map(|c| server.network_info(*c).ok())
                    .map(|info| info.bytes_sent_per_second)
                    .sum();
            }
        })
        .run_if(enabled),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hooks_of_the_mods_are_timed_by_pack_and_hook() {
        let mut times = ModTimes::new();
        add_mod_time(&mut times, "abyss", "tick", 2.);
        add_mod_time(&mut times, "abyss", "tick", 3.);
        add_mod_time(&mut times, "abyss", "think", 1.);
        add_mod_time(&mut times, "arena", "tick", 0.5);
        let mut taken = take_from(&mut times);
        taken.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            taken,
            vec![
                (
                    "abyss.think".to_string(),
                    WorkSum {
                        total_ms: 1.,
                        runs: 1,
                        max_ms: 1.
                    }
                ),
                (
                    "abyss.tick".to_string(),
                    WorkSum {
                        total_ms: 5.,
                        runs: 2,
                        max_ms: 3.
                    }
                ),
                (
                    "arena.tick".to_string(),
                    WorkSum {
                        total_ms: 0.5,
                        runs: 1,
                        max_ms: 0.5
                    }
                ),
            ]
        );
        // taken: the next minute begins at zero
        assert!(take_from(&mut times).is_empty());
    }
}
