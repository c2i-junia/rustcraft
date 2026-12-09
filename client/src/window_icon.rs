//! The identity of the game's window on the desktop: its application id, and its icon.
//!
//! X11 and Windows take the icon from the window itself, which this sets. Wayland has no such
//! request in winit: GNOME and KDE show the icon of the `rustcraft.desktop` file named after
//! the application id (`deploy/linux/`, installed by `just desktop-entry`).

use bevy::{ecs::system::NonSendMarker, prelude::*, window::PrimaryWindow, winit::WINIT_WINDOWS};

/// The application id on Wayland, `WM_CLASS` on X11: the name of the desktop file and of the
/// icon. Without it Bevy takes the name of the binary, `client` in a build of the repository.
pub const APP_ID: &str = "rustcraft";

/// Drawn by `tools/assetgen/generate_app_icon.py`.
const ICON_PNG: &[u8] = include_bytes!("../../assets/icons/hicolor/256x256/apps/rustcraft.png");

pub fn plugin(app: &mut App) {
    app.add_systems(Update, set_window_icon);
}

/// Gives the primary window its icon, once it exists. It runs on the main thread, where winit
/// wants its windows to be touched.
fn set_window_icon(
    _main_thread: NonSendMarker,
    window: Query<Entity, With<PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Ok(entity) = window.single() else {
        return;
    };
    WINIT_WINDOWS.with_borrow(|windows| {
        let Some(winit_window) = windows.get_window(entity) else {
            return;
        };
        *done = true;
        match icon() {
            Ok(icon) => winit_window.set_window_icon(Some(icon)),
            Err(err) => warn!("The window icon cannot be read: {err}"),
        }
    });
}

fn icon() -> Result<winit::window::Icon, String> {
    let image = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png)
        .map_err(|err| err.to_string())?
        .into_rgba8();
    let (width, height) = image.dimensions();
    winit::window::Icon::from_rgba(image.into_raw(), width, height).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_read() {
        super::icon().unwrap();
    }
}
