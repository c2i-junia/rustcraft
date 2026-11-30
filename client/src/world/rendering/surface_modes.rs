//! The present modes the surface of the window supports, among which the adaptive vertical sync
//! chooses (`adaptive_present_mode`). wgpu tells them only for a surface, and the one Bevy draws
//! on is private to it (bevy_render `view/window/mod.rs`, `WindowSurfaces`). So once per primary
//! window, during the extraction, the render world makes a surface of its own on that window,
//! asks it, drops it, and leaves the list in the main world. A new primary window is asked again;
//! a lost surface keeps its window, and so its list.

use bevy::prelude::*;
use bevy::render::renderer::{RenderAdapter, RenderInstance};
use bevy::render::{ExtractSchedule, MainWorld, RenderApp};
use bevy::window::{PresentMode, PrimaryWindow, RawHandleWrapper};

use super::adaptive_present_mode;

/// The present modes of the primary window's surface, empty while they are not known (or
/// without a renderer or a window, as in the tests).
#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub struct SupportedPresentModes(pub Vec<PresentMode>);

pub fn surface_modes_plugin(app: &mut App) {
    app.init_resource::<SupportedPresentModes>();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(ExtractSchedule, read_supported_present_modes);
    }
}

type PrimaryWindowHandle = QueryState<(Entity, &'static RawHandleWrapper), With<PrimaryWindow>>;

/// Asks the surface of a new primary window for its present modes, and logs them with the one the
/// adaptive vertical sync takes.
fn read_supported_present_modes(
    mut main_world: ResMut<MainWorld>,
    renderer: Option<(Res<RenderInstance>, Res<RenderAdapter>)>,
    mut primary: Local<Option<PrimaryWindowHandle>>,
    mut asked: Local<Option<Entity>>,
) {
    let Some((instance, adapter)) = renderer else {
        return;
    };
    let query = primary.get_or_insert_with(|| main_world.query_filtered());
    let Ok((window, handle)) = query.single(&main_world) else {
        return;
    };
    if *asked == Some(window) {
        return;
    }
    *asked = Some(window);
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(handle.get_display_handle()),
        raw_window_handle: handle.get_window_handle(),
    };
    // SAFETY: the handles of a window that has a `RawHandleWrapper` stay valid while it has it,
    // which Bevy's `create_surfaces` relies on too; the surface is dropped before returning.
    // Only its capabilities are read: no swapchain is made on it.
    let surface = match unsafe { instance.create_surface_unsafe(target) } {
        Ok(surface) => surface,
        Err(error) => {
            warn!("vertical sync: no surface to read the present modes from: {error}");
            return;
        }
    };
    let modes: Vec<PresentMode> = surface
        .get_capabilities(&adapter)
        .present_modes
        .into_iter()
        .filter_map(from_wgpu)
        .collect();
    drop(surface);
    info!(
        "vertical sync: the surface supports {modes:?}; Adaptive presents with {:?}",
        adaptive_present_mode(&modes)
    );
    main_world.insert_resource(SupportedPresentModes(modes));
}

/// The present mode of a surface's list (never an `Auto` one, which are choices, not modes).
fn from_wgpu(mode: wgpu::PresentMode) -> Option<PresentMode> {
    match mode {
        wgpu::PresentMode::Fifo => Some(PresentMode::Fifo),
        wgpu::PresentMode::FifoRelaxed => Some(PresentMode::FifoRelaxed),
        wgpu::PresentMode::Immediate => Some(PresentMode::Immediate),
        wgpu::PresentMode::Mailbox => Some(PresentMode::Mailbox),
        wgpu::PresentMode::AutoVsync | wgpu::PresentMode::AutoNoVsync => None,
    }
}
