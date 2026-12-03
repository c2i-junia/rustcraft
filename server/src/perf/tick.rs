//! Detail for an integrated server's slow fixed ticks, separate from the loop around them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use bevy::prelude::*;
use serde::Serialize;

use super::{enabled, CHUNKS_GENERATED, CHUNKS_READ, CHUNKS_SENT, GENERATION_IN_FLIGHT, STATS};
use crate::network::dispatcher::ServerSet;

const SLOW_MS: f32 = 50.;
const MAX_SLOW_TICKS: usize = 64;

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
    pub(super) const ZERO: Self = Self {
        total_ms: 0.,
        runs: 0,
        max_ms: 0.,
    };

    pub(crate) fn add(&mut self, ms: f32) {
        if ms > 0. {
            self.total_ms += ms;
            self.runs += 1;
            self.max_ms = self.max_ms.max(ms);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Work {
    CollectReady,
    RequestGeneration,
    SyncRead,
    SyncGenerate,
    Encode,
    Enqueue,
}

static WORK_NS: [AtomicU64; WORK_NAMES.len()] = [const { AtomicU64::new(0) }; WORK_NAMES.len()];
static PEAK_CHUNK_CHANNEL_BYTES: AtomicU64 = AtomicU64::new(0);

pub(crate) struct WorkSpan(Work, Option<Instant>);

/// Only time the work on the tick's critical path. In particular, never add read and
/// generation time from the background pool to this clock.
pub(crate) fn work(kind: Work, on_tick: bool) -> WorkSpan {
    WorkSpan(kind, (on_tick && enabled()).then(Instant::now))
}

impl Drop for WorkSpan {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            WORK_NS[self.0 as usize]
                .fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
    }
}

pub(crate) fn note_chunk_channel(bytes: usize) {
    PEAK_CHUNK_CHANNEL_BYTES.fetch_max(bytes as u64, Ordering::Relaxed);
}

#[derive(Default, Resource)]
struct Tick {
    start: Option<Instant>,
    marks: [Option<Instant>; 3],
    generation_before: u64,
    counters: [u64; 3],
}

fn chunk_counters() -> [u64; 3] {
    [
        CHUNKS_GENERATED.total(),
        CHUNKS_READ.total(),
        CHUNKS_SENT.total(),
    ]
}

fn begin(mut tick: ResMut<Tick>, mut run: ResMut<super::Run>) {
    run.ticks += 1;
    tick.start = enabled().then(Instant::now);
    if tick.start.is_some() {
        tick.marks = [None; 3];
        tick.generation_before = GENERATION_IN_FLIGHT.load(Ordering::Relaxed);
        tick.counters = chunk_counters();
        PEAK_CHUNK_CHANNEL_BYTES.store(0, Ordering::Relaxed);
        for ns in &WORK_NS {
            ns.store(0, Ordering::Relaxed);
        }
    }
}

fn end(mut tick: ResMut<Tick>, mut run: ResMut<super::Run>) {
    let Some(start) = tick.start.take() else {
        return;
    };
    let end = Instant::now();
    let ms = |a: Instant, b: Instant| b.saturating_duration_since(a).as_secs_f32() * 1e3;
    let total_ms = ms(start, end);
    run.fixed_ms += total_ms;
    let mut stats = STATS.lock().unwrap();
    if stats.fixed_ticks_ms.len() >= super::MAX_RUNS {
        stats.fixed_ticks_ms.clear();
    }
    stats.fixed_ticks_ms.push(total_ms);
    let [receive, simulate, broadcast] = tick.marks;
    let receive = receive.unwrap_or(start);
    let simulate = simulate.unwrap_or(receive);
    let broadcast = broadcast.unwrap_or(simulate);
    let steps = [
        ms(start, receive),
        ms(receive, simulate),
        ms(simulate, broadcast),
        ms(broadcast, end),
    ];
    let work_ms = WORK_NS
        .each_ref()
        .map(|ns| ns.load(Ordering::Relaxed) as f32 / 1e6);
    for (sum, ms) in stats
        .tick_work
        .iter_mut()
        .zip(steps.into_iter().chain(work_ms))
    {
        sum.add(ms);
    }
    if total_ms <= SLOW_MS {
        return;
    }
    let after = chunk_counters();
    let [generated_in_background, read_in_background, chunks_queued_for_send] =
        std::array::from_fn(|i| after[i].wrapping_sub(tick.counters[i]));
    stats.slow_ticks_count += 1;
    keep_slowest(
        &mut stats.slow_ticks,
        SlowTick {
            start,
            total_ms,
            receive_ms: steps[0],
            simulate_ms: steps[1],
            broadcast_ms: steps[2],
            save_ms: steps[3],
            work_ms,
            generation_before: tick.generation_before,
            generation_after: GENERATION_IN_FLIGHT.load(Ordering::Relaxed),
            generated_in_background,
            read_in_background,
            chunks_queued_for_send,
            peak_chunk_channel_bytes: PEAK_CHUNK_CHANNEL_BYTES.load(Ordering::Relaxed),
        },
        |tick| tick.total_ms,
    );
}

pub(super) fn note_slow_loop(stats: &mut super::ServerPerf, run: &super::Run, total_ms: f32) {
    if total_ms > SLOW_MS {
        keep_slowest(
            &mut stats.slow_loops,
            SlowLoop {
                start: run.start,
                total_ms,
                ticks: run.ticks,
                fixed_ms: run.fixed_ms,
                transport_send_ms: run.transport_send_ms,
            },
            |sample| sample.total_ms,
        );
    }
}

fn keep_slowest<T>(samples: &mut Vec<T>, sample: T, ms: impl Fn(&T) -> f32) {
    if samples.len() < MAX_SLOW_TICKS {
        samples.push(sample);
    } else if let Some(smallest) = samples.iter_mut().min_by(|a, b| ms(a).total_cmp(&ms(b))) {
        if ms(&sample) > ms(smallest) {
            *smallest = sample;
        }
    }
}

pub(super) fn register(app: &mut App) {
    use bevy_renet::RenetSend;

    app.init_resource::<Tick>()
        .add_systems(FixedFirst, begin)
        .add_systems(FixedLast, end)
        .add_systems(
            FixedUpdate,
            (
                (|mut tick: ResMut<Tick>| tick.marks[0] = Some(Instant::now()))
                    .after(ServerSet::Receive)
                    .before(ServerSet::Simulate),
                (|mut tick: ResMut<Tick>| tick.marks[1] = Some(Instant::now()))
                    .after(ServerSet::Simulate)
                    .before(ServerSet::Broadcast),
                (|mut tick: ResMut<Tick>| tick.marks[2] = Some(Instant::now()))
                    .after(ServerSet::Broadcast)
                    .before(ServerSet::Save),
            )
                .run_if(enabled),
        )
        .add_systems(
            PostUpdate,
            (
                (|mut run: ResMut<super::Run>| run.send_start = Some(Instant::now()))
                    .before(RenetSend),
                (|mut run: ResMut<super::Run>| {
                    if let Some(start) = run.send_start.take() {
                        run.transport_send_ms = start.elapsed().as_secs_f32() * 1e3;
                    }
                })
                .after(RenetSend),
            )
                .run_if(enabled),
        );
}
