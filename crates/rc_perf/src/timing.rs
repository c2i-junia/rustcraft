//! The clocks of a frame, shared by the performance report and the bench probe
//! (`perf_probe.rs`), all idle while `rc_core::perf` is off:
//!
//! - the steps of the main schedule, stamped by schedules of one system put between Bevy's;
//! - the end of the main schedule and the extract to the render world, which waits for the
//!   render thread to hand its world back first (`FrameStamps::end`, `FrameStamps::extract`);
//! - the render thread: its start, before the render graph, after it (`RENDER_TIMES`,
//!   `LAST_RENDER_MS`);
//! - the GPU: a timestamp before the first work of the frame on the GPU, and one after the
//!   submission of the render graph, read back a few frames later without waiting, from a ring
//!   of slots (`GPU_FRAMES`). The first work comes before the graph: Bevy filters the
//!   environment map of the sky into its light (`bevy_pbr`'s `downsampling_system` and
//!   `filtering_system`) in the `Render` schedule, queued ahead of the graph's, and a stamp at
//!   the start of the graph left it out. It needs the adapter's `TIMESTAMP_QUERY`; without it
//!   `gpu_timing` is false and nothing is measured.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use web_time::Instant;

use bevy::app::{MainScheduleOrder, RunFixedMainLoop};
use bevy::ecs::schedule::{InternedScheduleLabel, ScheduleLabel};
use bevy::prelude::*;
use bevy::render::renderer::{
    PendingCommandBuffers, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue,
};
use bevy::render::{Render, RenderApp, RenderSystems};

use super::recorder::PHASES;
use super::render_trace::{self, RenderFrame};

/// The render thread's time stamps of each frame: its start to before the render graph, the
/// graph, and the whole (ms), until drained.
pub static RENDER_TIMES: Mutex<Vec<[f64; 3]>> = Mutex::new(Vec::new());
static RENDER_START: Mutex<Option<Instant>> = Mutex::new(None);
static RENDER_GRAPH: Mutex<Option<Instant>> = Mutex::new(None);
/// The whole of the render thread's last frame (ms, as `f32` bits).
static LAST_RENDER_MS: AtomicU32 = AtomicU32::new(0);

/// The time of the render thread's last frame (ms).
pub fn last_render_ms() -> f32 {
    f32::from_bits(LAST_RENDER_MS.load(Ordering::Relaxed))
}

/// The GPU time of whole frames (ms), shadows and passes with no span of their own included,
/// until drained.
pub static GPU_FRAMES: Mutex<Vec<f64>> = Mutex::new(Vec::new());
/// The ring's progress, for the probe: frames begun, slots still mapping, ends, maps done.
pub static RING_COUNTS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static GPU_TIMING: AtomicBool = AtomicBool::new(false);

/// Beyond this many times not drained, the oldest go.
const MAX_KEPT: usize = 4_096;

/// Whether the GPU's time can be measured (the adapter has timestamp queries).
pub fn gpu_timing() -> bool {
    GPU_TIMING.load(Ordering::Relaxed)
}

fn measuring() -> bool {
    rc_core::perf::enabled()
}

/// The schedules that stamp the steps of a frame: `FrameStart` before `First`, one mark before
/// each of `RunFixedMainLoop`, `Update`, `PostUpdate` and `Last`, and `FrameEnd` after `Last`.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameStart;
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameEnd;
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct PhaseMark(usize);

/// When the frame began, when each of its steps after the first began, when its main schedule
/// ended, and when the extract after it began and ended.
#[derive(Resource, Default)]
pub struct FrameStamps {
    pub start: Option<Instant>,
    pub marks: [Option<Instant>; PHASES - 1],
    pub end: Option<Instant>,
    pub extract: Option<(Instant, Instant)>,
    pub preceding_render_id: Option<u64>,
}

impl FrameStamps {
    /// The time of the main schedule and of each of its steps, ending `end` (ms).
    pub fn phases(&self, end: Instant) -> Option<(f32, [f32; PHASES])> {
        let start = self.start?;
        let mut bounds = [start; PHASES + 1];
        for i in 1..PHASES {
            bounds[i] = self.marks[i - 1].unwrap_or(bounds[i - 1]);
        }
        bounds[PHASES] = end;
        let ms = |a: Instant, b: Instant| b.saturating_duration_since(a).as_secs_f32() * 1e3;
        let mut phases = [0.; PHASES];
        for (i, phase) in phases.iter_mut().enumerate() {
            *phase = ms(bounds[i], bounds[i + 1]);
        }
        Some((ms(start, end), phases))
    }
}

/// Adds the schedules of the steps, the render thread's stamps and the GPU ring.
pub fn plugin(app: &mut App) {
    app.init_resource::<FrameStamps>();
    // Apps of the tests may lack some of Bevy's schedules: a step not found is not stamped,
    // and its time goes to the step before
    let Some(order) = app.world().get_resource::<MainScheduleOrder>() else {
        return;
    };
    let has = |label: InternedScheduleLabel| order.labels.contains(&label);
    let steps: Vec<(usize, InternedScheduleLabel)> = [
        RunFixedMainLoop.intern(),
        Update.intern(),
        PostUpdate.intern(),
        Last.intern(),
    ]
    .into_iter()
    .enumerate()
    .filter(|(_, label)| has(*label))
    .collect();
    let ends = has(First.intern()) && has(Last.intern());
    for (i, before) in steps {
        app.init_schedule(PhaseMark(i));
        // `insert_before` takes the label's own type: an interned one is never found
        let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
        if let Some(index) = order.labels.iter().position(|label| *label == before) {
            order.labels.insert(index, PhaseMark(i).intern());
        }
        app.add_systems(
            PhaseMark(i),
            (move |mut stamps: ResMut<FrameStamps>| stamps.marks[i] = Some(Instant::now()))
                .run_if(measuring),
        );
    }
    app.init_schedule(FrameStart).init_schedule(FrameEnd);
    if ends {
        let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
        order.insert_before(First, FrameStart);
        order.insert_after(Last, FrameEnd);
    }

    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.init_resource::<RenderFrame>().add_systems(
            Render,
            (
                (|| *RENDER_START.lock().unwrap() = Some(Instant::now()))
                    .run_if(measuring)
                    .in_set(RenderSystems::ExtractCommands),
                (|| *RENDER_GRAPH.lock().unwrap() = Some(Instant::now()))
                    .run_if(measuring)
                    .after(RenderSystems::PrepareBindGroups)
                    .before(RenderSystems::Render),
                stamp_render_end
                    .run_if(measuring)
                    .after(RenderSystems::Render)
                    .before(RenderSystems::Cleanup),
            ),
        );
    }
    app.add_plugins(GpuRingPlugin);
}

fn stamp_render_end(frame: Res<RenderFrame>) {
    let now = Instant::now();
    let start = RENDER_START.lock().unwrap().take();
    let graph = RENDER_GRAPH.lock().unwrap().take();
    if let (Some(start), Some(graph)) = (start, graph) {
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1e3;
        let mut times = RENDER_TIMES.lock().unwrap();
        if times.len() >= MAX_KEPT {
            times.clear();
        }
        times.push([ms(start, graph), ms(graph, now), ms(start, now)]);
        let total = ms(start, now) as f32;
        LAST_RENDER_MS.store(total.to_bits(), Ordering::Relaxed);
        drop(times);
        render_trace::end(*frame, start, total);
    }
}

const SLOTS: usize = 8;

struct Slot {
    readback: wgpu::Buffer,
    render_id: u64,
    /// Mapped and ready to read, once the map asked for completes.
    ready: Option<Arc<AtomicBool>>,
}

#[derive(Resource)]
struct GpuRing {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    slots: Vec<Slot>,
    frame: usize,
    /// Whether the current frame stamped its start.
    stamped: bool,
    period_ns: f32,
}

struct GpuRingPlugin;

impl Plugin for GpuRingPlugin {
    fn build(&self, _app: &mut App) {}
    fn finish(&self, app: &mut App) {
        gpu_ring(app);
        stamp_extract(app);
    }
}

/// Stamps the start and the end of the extract into the main world's `FrameStamps`. Done at
/// `finish`, before the pipelined rendering takes the render app to its thread (`cleanup`).
fn stamp_extract(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let Some(mut extract) = render_app.take_extract() else {
        return;
    };
    // the systems of both worlds, when their places were last read (`systems::learn_places`)
    let mut known_systems = None;
    let mut frames = 0u64;
    let mut preceding_render_id = None;
    let mut primary_window = None;
    render_app.set_extract(move |main, render| {
        let start = Instant::now();
        extract(main, render);
        if measuring() {
            frames += 1;
            let frame = if main.contains_resource::<super::recorder::Recorder>() {
                render_trace::begin(main, &mut primary_window, frames)
            } else {
                RenderFrame::default()
            };
            *render.resource_mut::<RenderFrame>() = frame;
            if let Some(mut stamps) = main.get_resource_mut::<FrameStamps>() {
                stamps.extract = Some((start, Instant::now()));
                // Waiting before this extract was for the render of the previous extraction.
                stamps.preceding_render_id = preceding_render_id;
            }
            preceding_render_id = (frame.id != 0).then_some(frame.id);
            // Both worlds are at rest here: their schedules are all in place
            if frames % 60 == 1 {
                let count =
                    super::systems::systems_count(main) + super::systems::systems_count(render);
                if known_systems != Some(count) {
                    known_systems = Some(count);
                    let mut places = std::collections::HashMap::new();
                    super::systems::places_of(main, false, &mut places);
                    super::systems::places_of(render, true, &mut places);
                    super::systems::learn_places(places);
                }
            }
        } else {
            preceding_render_id = None;
        }
    });
}

fn gpu_ring(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let world = render_app.world_mut();
    let device = world.resource::<RenderDevice>().wgpu_device().clone();
    if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        return;
    }
    GPU_TIMING.store(true, Ordering::Relaxed);
    let period_ns = world.resource::<RenderQueue>().get_timestamp_period();
    let ring = GpuRing {
        queries: device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("perf_ring"),
            ty: wgpu::QueryType::Timestamp,
            count: 2 * SLOTS as u32,
        }),
        resolved: device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("perf_ring_resolved"),
            size: 256 * SLOTS as u64,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        }),
        slots: (0..SLOTS)
            .map(|_| Slot {
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("perf_ring_readback"),
                    size: 16,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                ready: None,
                render_id: 0,
            })
            .collect(),
        frame: 0,
        stamped: false,
        period_ns,
    };
    world.insert_resource(ring);
    render_app
        .add_systems(
            Render,
            // Once the bind groups are made, before the first system that queues work for the
            // GPU: the stamp goes in the queue of command buffers ahead of its
            ring_begin
                .run_if(measuring)
                .after(RenderSystems::PrepareBindGroups)
                .before(bevy::pbr::generate::downsampling_system)
                .before(RenderSystems::Render),
        )
        .add_systems(
            RenderGraph,
            ring_end.run_if(measuring).after(RenderGraphSystems::Submit),
        );
}

fn stamp(queries: &wgpu::QuerySet, encoder: &mut wgpu::CommandEncoder, index: u32) {
    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("perf_ring"),
        timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
            query_set: queries,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: None,
        }),
    });
}

fn ring_begin(
    mut ring: ResMut<GpuRing>,
    device: Res<RenderDevice>,
    mut pending: ResMut<PendingCommandBuffers>,
    frame: Res<RenderFrame>,
) {
    RING_COUNTS[0].fetch_add(1, Ordering::Relaxed);
    // No `poll` of the device: each submission of the queue polls it and calls the callbacks
    // of the maps done (`Queue::submit` in wgpu-core), several times a frame, and a slot is read
    // `SLOTS` frames after its map was asked for
    ring.frame += 1;
    let i = ring.frame % SLOTS;
    let period = ring.period_ns as f64;
    let slot = &mut ring.slots[i];
    if let Some(ready) = &slot.ready {
        if !ready.load(Ordering::Acquire) {
            ring.stamped = false;
            RING_COUNTS[1].fetch_add(1, Ordering::Relaxed);
            return;
        }
        {
            let range = slot.readback.slice(..).get_mapped_range();
            let a = u64::from_le_bytes(range[0..8].try_into().unwrap());
            let b = u64::from_le_bytes(range[8..16].try_into().unwrap());
            let mut frames = GPU_FRAMES.lock().unwrap();
            if frames.len() >= MAX_KEPT {
                frames.clear();
            }
            let ms = b.saturating_sub(a) as f64 * period / 1e6;
            frames.push(ms);
            drop(frames);
            if slot.render_id != 0 {
                render_trace::finish_gpu(slot.render_id, ms as f32);
            }
        }
        slot.readback.unmap();
        slot.ready = None;
    }
    slot.render_id = frame.id;
    let mut encoder = device.wgpu_device().create_command_encoder(&default());
    stamp(&ring.queries, &mut encoder, 2 * i as u32);
    pending.push([encoder.finish()]);
    ring.stamped = true;
}

fn ring_end(mut ring: ResMut<GpuRing>, device: Res<RenderDevice>, queue: Res<RenderQueue>) {
    if !ring.stamped {
        return;
    }
    let i = ring.frame % SLOTS;
    let mut encoder = device.wgpu_device().create_command_encoder(&default());
    stamp(&ring.queries, &mut encoder, 2 * i as u32 + 1);
    let at = 2 * i as u32;
    encoder.resolve_query_set(&ring.queries, at..at + 2, &ring.resolved, 256 * i as u64);
    encoder.copy_buffer_to_buffer(
        &ring.resolved,
        256 * i as u64,
        &ring.slots[i].readback,
        0,
        16,
    );
    queue.submit([encoder.finish()]);
    RING_COUNTS[2].fetch_add(1, Ordering::Relaxed);
    let ready = Arc::new(AtomicBool::new(false));
    let flag = ready.clone();
    ring.slots[i]
        .readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |r| {
            RING_COUNTS[3].fetch_add(1, Ordering::Relaxed);
            if r.is_ok() {
                flag.store(true, Ordering::Release);
            }
        });
    ring.slots[i].ready = Some(ready);
}
