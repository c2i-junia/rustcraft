//! The game on Android (`android/README.md`). `#[bevy_main]` makes `android_main`, which the
//! activity of `android/` (a GameActivity) calls on a thread of its own; it runs `main` below, as
//! the desktop's binary (`crates/game`) runs its own: the client, with the server it embeds for
//! solo worlds.
//!
//! The game reads its data folder with `std::fs`, as on the desktop. An APK's assets are no files:
//! the app carries the asset pack of the game (`tools/dev/web-pack.py --with-mods`, the web's pack
//! and the built mods), which `data::unpack` writes out once per version into the app's files
//! (`<files>/data`). `HOME` points the game at those files (saves under `.local/share/rustcraft`,
//! settings under `.config/rustcraft`), `BEVY_ASSET_ROOT` at `<files>/bin`, whose `../data` the
//! game reads as in a release, and the compiled mods go to the app's cache, which Android may
//! empty.

#[cfg(target_os = "android")]
mod data;

#[cfg(target_os = "android")]
#[bevy::prelude::bevy_main]
fn main() {
    let app = bevy::android::ANDROID_APP
        .get()
        .expect("bevy_main hands the app over before main");
    let files = app
        .internal_data_path()
        .expect("an activity has its internal files folder");
    let base = files.join("bin");
    let _ = std::fs::create_dir_all(&base);
    let cache = files
        .parent()
        .map_or_else(|| files.join("cache"), |folder| folder.join("cache"));
    // at the start, before the game makes any thread
    std::env::set_var("HOME", &files);
    std::env::set_var("XDG_CACHE_HOME", &cache);
    std::env::set_var("BEVY_ASSET_ROOT", &base);
    // the arguments of a development launch (`MainActivity.writeLaunchArguments`), which the
    // client reads in place of a command line
    match std::fs::read_to_string(files.join("launch-args.txt")) {
        Ok(args) => std::env::set_var("RUSTCRAFT_ARGS", args.trim()),
        Err(_) => std::env::remove_var("RUSTCRAFT_ARGS"),
    }
    if let Err(err) = data::unpack(&app, &files) {
        panic!(
            "the game's data could not be written to {}: {err}",
            files.display()
        );
    }
    // the game folder (`files/.local/share/rustcraft`), which the game writes its files into
    // without making it: on the desktop the installation does
    let game_folder = shared::paths::default_game_folder_paths().game_folder_path;
    if let Err(err) = std::fs::create_dir_all(&game_folder) {
        panic!(
            "the game folder {} could not be made: {err}",
            game_folder.display()
        );
    }

    // the commit the app was built from (`tools/dev/android.sh`)
    let commit = option_env!("RUSTCRAFT_COMMIT").unwrap_or("unknown");
    let dirty = option_env!("RUSTCRAFT_DIRTY") == Some("1");
    client::set_build(
        commit,
        option_env!("RUSTCRAFT_BRANCH").unwrap_or("unknown"),
        dirty,
    );
    server::set_build(
        option_env!("RUSTCRAFT_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
        commit,
        dirty,
    );
    client::local_server::install(client::local_server::LocalServer {
        run: server::init,
        run_parked: server::init_parked,
        run_bench: server::bench::run,
        take_perf: server::perf::take,
        pending_slow_samples: server::perf::pending_slow_samples,
        threads: server::perf::threads,
    });
    client::run();
    // the game has ended (Quit, or the activity destroyed): the process ends with it. Android
    // keeps an app's process for its next launch, which would call this again in it, and Bevy
    // cannot start twice in one process (its statics, the old activity's app): it crashes.
    // `_exit`, not `exit`: the C++ destructors `exit` runs free Java references from this
    // thread, which Android's checks of JNI abort on.
    // SAFETY: ends the process; nothing runs after it
    unsafe { libc::_exit(0) }
}
