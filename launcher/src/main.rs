//! The Rustcraft Launcher: installs the builds the CI publishes (stable releases and nightlies),
//! keeps several side by side, each installation on its own folder of worlds, and runs them.
//! What it reads: `index.json` of the release `nightly-builds` (`tools/dev/launcher_index.py`).

// No console window behind the launcher on Windows
#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod desktop;
// Read by the home screen's friends' panel, which the new UI wires in
#[allow(dead_code)]
mod friends;
mod i18n;
mod index;
mod install;
mod launch;
mod net;
mod notes;
mod official;
mod paths;
mod selfupdate;
mod ui;
mod worlds;

fn main() -> eframe::Result {
    let layout = paths::Layout::new(paths::launcher_home());
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rustcraft Launcher")
        .with_app_id("rustcraft-launcher")
        .with_inner_size([1120.0, 700.0])
        .with_min_inner_size([960.0, 600.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ui::assets::ICON) {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        "Rustcraft Launcher",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(ui::App::new(cc, layout)))),
    )
}
