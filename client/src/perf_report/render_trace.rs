//! CPU calls to wgpu in a render cycle, and GPU results that arrive later for that same cycle.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use bevy::prelude::*;
use bevy::window::{PresentMode, PrimaryWindow};
use serde::Serialize;

use crate::world::rendering::surface_modes::SupportedPresentModes;

const MAX_SLOW_FRAMES: usize = 8192;
const SLOW_RENDER_MS: f32 = 1000. / 60.;

pub(super) const STAGES: [&str; 7] = [
    "acquire",
    "configure",
    "submit",
    "present",
    "vk_acquire",
    "vk_submit",
    "vk_present",
];

static CPU_NS: [AtomicU64; STAGES.len()] = [const { AtomicU64::new(0) }; STAGES.len()];
static SLOW_FRAMES: Mutex<BTreeMap<u64, RenderTrace>> = Mutex::new(BTreeMap::new());

#[derive(Resource, Clone, Copy, Default)]
pub(super) struct RenderFrame {
    pub id: u64,
    pub window_mode: Option<PresentMode>,
    pub resolved_mode: Option<PresentMode>,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct RenderTrace {
    #[serde(skip)]
    pub at: Instant,
    pub id: u64,
    pub window_mode: Option<PresentMode>,
    pub resolved_mode: Option<PresentMode>,
    pub cpu_ms: f32,
    pub cpu_calls_ms: [f32; STAGES.len()],
    pub gpu_ms: Option<f32>,
}

/// Only admit these callsites from wgpu's profiling backend. The Vulkan calls are nested
/// inside the wgpu calls and show how much of their time was spent in the driver.
pub(super) fn stage(target: &str, name: &str) -> Option<usize> {
    Some(match (target, name) {
        ("wgpu_core::present", "Surface::get_current_texture") => 0,
        ("wgpu_core::device::resource", "surface_configure") => 1,
        ("wgpu_core::device::queue", "Queue::submit") => 2,
        ("wgpu_core::present", "Surface::present") => 3,
        ("wgpu_hal::vulkan::swapchain::native", "vkAcquireNextImageKHR") => 4,
        ("wgpu_hal::vulkan", "vkQueueSubmit") => 5,
        ("wgpu_hal::vulkan::swapchain::native", "vkQueuePresentKHR") => 6,
        _ => return None,
    })
}

pub(super) fn add_call(stage: usize, ns: u64) {
    CPU_NS[stage].fetch_add(ns, Ordering::Relaxed);
}

type PrimaryWindowQuery = QueryState<&'static Window, With<PrimaryWindow>>;

pub(super) fn begin(
    main: &mut World,
    primary_window: &mut Option<PrimaryWindowQuery>,
    id: u64,
) -> RenderFrame {
    for ns in &CPU_NS {
        ns.store(0, Ordering::Relaxed);
    }
    let windows = primary_window.get_or_insert_with(|| main.query_filtered());
    let window_mode = windows.single(main).ok().map(|w| w.present_mode);
    let supported = main.get_resource::<SupportedPresentModes>();
    RenderFrame {
        id,
        window_mode,
        resolved_mode: window_mode
            .zip(supported)
            .and_then(|(mode, caps)| resolve(mode, &caps.0)),
    }
}

/// Bevy's configuration is private. Resolve its pinned renderer's fallback order using the
/// capabilities the application already reads for this window; unknown if it has no answer.
fn resolve(mode: PresentMode, supported: &[PresentMode]) -> Option<PresentMode> {
    use PresentMode::*;
    let candidates: &[_] = match mode {
        AutoVsync => &[FifoRelaxed, Fifo],
        AutoNoVsync => &[Immediate, Mailbox, Fifo],
        Mailbox => &[Mailbox, Immediate, Fifo],
        Fifo => &[Fifo],
        mode => &[mode, Fifo],
    };
    candidates
        .iter()
        .copied()
        .find(|mode| supported.contains(mode))
}

pub(super) fn end(frame: RenderFrame, at: Instant, cpu_ms: f32) {
    if frame.id == 0 || cpu_ms < SLOW_RENDER_MS {
        return;
    }
    let sample = RenderTrace {
        at,
        id: frame.id,
        window_mode: frame.window_mode,
        resolved_mode: frame.resolved_mode,
        cpu_ms,
        cpu_calls_ms: CPU_NS
            .each_ref()
            .map(|ns| ns.load(Ordering::Relaxed) as f32 / 1e6),
        gpu_ms: None,
    };
    let mut traces = SLOW_FRAMES.lock().unwrap();
    traces.insert(frame.id, sample);
    if traces.len() > MAX_SLOW_FRAMES {
        traces.pop_first();
    }
}

pub(super) fn finish_gpu(id: u64, ms: f32) {
    if let Some(sample) = SLOW_FRAMES.lock().unwrap().get_mut(&id) {
        sample.gpu_ms = Some(ms);
    }
}

pub(super) fn snapshot(origin: Instant, from: Instant) -> Vec<RenderTrace> {
    SLOW_FRAMES
        .lock()
        .unwrap()
        .values()
        .filter(|s| s.at >= origin.max(from))
        .cloned()
        .collect()
}
