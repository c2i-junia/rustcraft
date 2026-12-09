//! The game on Android (study/android probe). `#[bevy_main]` makes `android_main`, which the
//! NativeActivity calls; it runs `main` below, as the desktop binary's (`crates/game`).
//!
//! The game reads its `data` folder with `std::fs`, which cannot see the APK's assets: for the
//! probe the folder is copied by adb (`run-as`) into the app's internal files folder, and `HOME` and
//! `BEVY_ASSET_ROOT` point the game at it (saves under `.local/share/rustcraft`, settings under
//! `.config/rustcraft`, the assets under `data`, read as `bin/../data`, as in a release).

use bevy::prelude::bevy_main;

#[bevy_main]
fn main() {
    #[cfg(target_os = "android")]
    if let Some(app) = bevy::android::ANDROID_APP.get() {
        if let Some(folder) = app.internal_data_path() {
            // Bevy's base path: the game reads `../data` from it, so `<folder>/data`
            let base = folder.join("bin");
            let _ = std::fs::create_dir_all(&base);
            // at the start, before the game makes any thread
            std::env::set_var("HOME", &folder);
            std::env::set_var("BEVY_ASSET_ROOT", &base);
            // (probe) more of the log, to see what the arrival in a world waits for
            if let Ok(filter) = std::fs::read_to_string(folder.join("rust_log.txt")) {
                std::env::set_var("RUST_LOG", filter.trim());
            }
        }
    }
    client::set_build("android", "study/android-v2", true);
    server::set_build(env!("CARGO_PKG_VERSION"), "android", true);
    client::local_server::install(client::local_server::LocalServer {
        run: server::init,
        run_parked: server::init_parked,
        run_bench: server::bench::run,
        take_perf: server::perf::take,
        pending_slow_samples: server::perf::pending_slow_samples,
        threads: server::perf::threads,
    });
    client::run();
}
