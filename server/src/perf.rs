//! The server's side of the client's perf probe (`client/src/perf_probe.rs`) and performance
//! report (`client/src/perf_report`), on while `shared::perf` is (`RUSTCRAFT_PERF` turns it on
//! at the start): the time of each run of the server's loop and the ticks it ran, the mobs held,
//! and the mob messages sent. The client the server runs in drains them with `take` once a
//! second. Off, the counters are never touched.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use bevy::app::MainScheduleOrder;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;

use crate::world::data::ServerWorldMap;

static MOB_MESSAGES: AtomicU64 = AtomicU64::new(0);
static MOB_BYTES: AtomicU64 = AtomicU64::new(0);
static MOTION_MESSAGES: AtomicU64 = AtomicU64::new(0);
static MOTION_BYTES: AtomicU64 = AtomicU64::new(0);
static STATS: Mutex<ServerPerf> = Mutex::new(ServerPerf::new());

/// Beyond this many loop runs not taken (no probe drains them), the oldest are dropped.
const MAX_RUNS: usize = 10_000;

/// What the server measured since the last `take`.
#[derive(Debug, Default, Clone)]
pub struct ServerPerf {
    /// Each run of the loop: its time (ms) and the ticks (`FixedUpdate` runs) it ran.
    pub runs: Vec<(f64, u32)>,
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
}

impl ServerPerf {
    const fn new() -> Self {
        Self {
            runs: Vec::new(),
            mobs: 0,
            awake_mobs: 0,
            clients: 0,
            bytes_sent_per_second: 0.,
            mob_messages: 0,
            mob_bytes: 0,
            motion_messages: 0,
            motion_bytes: 0,
        }
    }
}

/// Whether the measures are on (`shared::perf::enabled`).
pub fn enabled() -> bool {
    shared::perf::enabled()
}

/// What was measured since the last call.
pub fn take() -> ServerPerf {
    let mut stats = std::mem::take(&mut *STATS.lock().unwrap());
    stats.mob_messages = MOB_MESSAGES.swap(0, Ordering::Relaxed);
    stats.mob_bytes = MOB_BYTES.swap(0, Ordering::Relaxed);
    stats.motion_messages = MOTION_MESSAGES.swap(0, Ordering::Relaxed);
    stats.motion_bytes = MOTION_BYTES.swap(0, Ordering::Relaxed);
    // the gauges stay until the next run sets them
    let mut kept = STATS.lock().unwrap();
    kept.mobs = stats.mobs;
    kept.awake_mobs = stats.awake_mobs;
    kept.clients = stats.clients;
    kept.bytes_sent_per_second = stats.bytes_sent_per_second;
    stats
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
}

/// Times each run of the main schedule, from before `First` to after `Last`, while the measures
/// are on: from the start when `RUSTCRAFT_PERF` is set.
pub(crate) fn plugin(app: &mut App) {
    if std::env::var_os("RUSTCRAFT_PERF").is_some() {
        shared::perf::set_enabled(true);
    }
    app.insert_resource(Run {
        start: Instant::now(),
        ticks: 0,
    });
    app.init_schedule(RunStart).init_schedule(RunEnd);
    let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
    order.insert_before(First, RunStart);
    order.insert_after(Last, RunEnd);
    // always, so that a run measured right after the measures are turned on starts with it
    app.add_systems(RunStart, |mut run: ResMut<Run>| {
        run.start = Instant::now();
        run.ticks = 0;
    });
    app.add_systems(FixedFirst, |mut run: ResMut<Run>| run.ticks += 1);
    app.add_systems(
        RunEnd,
        (|run: Res<Run>, map: Res<ServerWorldMap>, server: Option<Res<RenetServer>>| {
            let ms = run.start.elapsed().as_secs_f64() * 1e3;
            let mut stats = STATS.lock().unwrap();
            if stats.runs.len() >= MAX_RUNS {
                stats.runs.clear();
            }
            stats.runs.push((ms, run.ticks));
            stats.mobs = map.mobs.len();
            stats.awake_mobs = map.awake_mobs.count(&map.mobs);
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
