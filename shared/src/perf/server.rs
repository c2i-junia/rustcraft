//! What an integrated server measures for the client it runs in (`server/src/perf.rs` measures
//! it): in `shared`, so that the client reads it without depending on the server
//! (`client/src/local_server.rs`).

use std::time::Instant;

use serde::Serialize;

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
    /// Each part of the ticks (`PART_NAMES`), summed: for telemetry.
    pub tick_work: [WorkSum; PART_NAMES.len()],
}

impl ServerPerf {
    pub const fn new() -> Self {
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
            tick_work: [WorkSum::ZERO; PART_NAMES.len()],
        }
    }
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

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SlowTick {
    #[serde(skip)]
    pub start: Instant,
    pub total_ms: f32,
    pub receive_ms: f32,
    pub simulate_ms: f32,
    pub broadcast_ms: f32,
    pub save_ms: f32,
    pub work_ms: [f32; WORK_NAMES.len()],
    pub generation_before: u64,
    pub generation_after: u64,
    pub generated_in_background: u64,
    pub read_in_background: u64,
    pub chunks_queued_for_send: u64,
    pub peak_chunk_channel_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SlowLoop {
    #[serde(skip)]
    pub start: Instant,
    pub total_ms: f32,
    pub ticks: u32,
    pub fixed_ms: f32,
    pub transport_send_ms: f32,
}

pub const WORK_NAMES: [&str; 6] = [
    "collect_ready",
    "request_generation",
    "sync_read",
    "sync_generate",
    "encode",
    "enqueue",
];

/// The parts of a tick that telemetry sums over a minute (`ServerPerf::tick_work`): its steps,
/// then the work timed in them (`WORK_NAMES`).
pub const PART_NAMES: [&str; 10] = [
    "receive",
    "simulate",
    "broadcast",
    "save",
    "collect_ready",
    "request_generation",
    "sync_read",
    "sync_generate",
    "encode",
    "enqueue",
];

/// A part of the ticks summed since the last `take`: its time, the ticks it took time in, and
/// its longest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkSum {
    pub total_ms: f32,
    pub runs: u32,
    pub max_ms: f32,
}

impl WorkSum {
    pub const ZERO: Self = Self {
        total_ms: 0.,
        runs: 0,
        max_ms: 0.,
    };

    pub fn add(&mut self, ms: f32) {
        if ms > 0. {
            self.total_ms += ms;
            self.runs += 1;
            self.max_ms = self.max_ms.max(ms);
        }
    }
}
