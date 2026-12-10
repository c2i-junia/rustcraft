# The Android app

The game on phones and tablets: the same client and embedded server as the desktop's, built as
the shared library `crates/android` and run by a GameActivity (this Gradle project). Solo worlds,
the Abyss and its mods, and the servers of the network all work there; the fingers play it
(`client/src/input/touch/`) and the phone's keyboard types in its text fields.

## Build and run

```sh
just android                       # build, install on the device adb sees, start, follow the log
just android -- --bench abyss      # the same, with the client's options (a debuggable APK only)
just android --abi x86_64          # for the emulator
just android-build --release       # a release APK, printed at the end
just android-check                 # cargo check for arm64, as `just prepush` and the CI run it
```

`tools/dev/android.sh` does it all; its header lists its options. It needs:

- the Android SDK (`ANDROID_HOME`, else `~/Android/Sdk`) with platform 36, build-tools 37 and an
  NDK (`ndk;30.0.16248370`; `ANDROID_NDK_HOME` names another);
- a JDK 17 or later and Gradle 9 (`gradle`); Gradle fetches the Android plugin and the libraries;
- the Rust targets `aarch64-linux-android` (phones) or `x86_64-linux-android` (the emulator),
  which the script adds.

A build makes, in order: the mods of the packs of `assets/content/` (`tools/dev/build-mods.sh`),
the library in the `play` profile (`release` with `--release`) with the NDK's clang for
Android 10 (API 29), the asset pack (`tools/dev/web-pack.py --with-mods`, the web's pack with the
built mods), both under `app/rust/` (ignored by git), then the APK. The library is built with
`CARGO_RESOLVER_FEATURE_UNIFICATION=selected`: unified over the workspace, the desktop's features
(Bevy linked dynamically, the file watcher) would come along. Its dependencies are Android's
alone, so the desktop's build of Bevy never sees its features.

A release APK is signed with the key `RUSTCRAFT_ANDROID_KEYSTORE` names
(`RUSTCRAFT_ANDROID_KEYSTORE_PASSWORD`, `RUSTCRAFT_ANDROID_KEY_ALIAS`,
`RUSTCRAFT_ANDROID_KEY_PASSWORD`), else with the debug key of the machine.

## How the game runs there

- **The activity** (`app/src/main/java/dev/rustcraft/game/MainActivity.java`): GameActivity
  2.0.2, the version whose C sources android-activity 0.6 builds into the library. It hides the
  system bars, keeps the game's surface clear of a notch (black margins) and moves the touches
  into the surface's coordinates, turns Back into Escape (pause, close a menu) instead of
  leaving the game, sets up the soft keyboard, and writes the
  arguments of a development launch (`--es args "..."`, debuggable APKs only) to
  `files/launch-args.txt`.
- **The data** (`crates/android/src/data.rs`): the APK carries the asset pack as
  `assets/assets-<hash>.pack`. At the first start of each version it is written out into the
  app's files as `files/data`, which the game reads with `std::fs` as on the desktop (`bin/../data`,
  `BEVY_ASSET_ROOT` being `files/bin`). Saves and settings are under `files` (`HOME`), the mods
  compiled by Cranelift in the app's cache (`XDG_CACHE_HOME`), which Android may empty.
- **The GPU**: Vulkan 1.1, required by the manifest. Wireframes (`POLYGON_MODE_LINE`) are not
  asked for: many phone GPUs lack them.
- **The screen**: the window's scale factor is lowered so that its logical height is at least
  600 px (`ui/widgets/scale.rs`), the height the game's screens are laid out for; Android's own
  would leave a phone in landscape about 410.
- **Text**: Bevy opens the soft keyboard when a text field takes the focus, but winit drops the
  text typed on it; `ui/widgets/soft_keyboard.rs` mirrors GameActivity's text state and the
  focused field into one another, and shows the text typed at the top of the screen, above the
  keyboard.
- **First settings**: `VideoSettings::mobile()`: distance 6, no shadows, low shaders, flat
  clouds, no MSAA, 75 % render scale, 30 frames a second held by the adaptive quality.
- **The background** (`client/src/lifecycle.rs`): when Android suspends the app, a solo world is
  saved and the sound stops until it comes back.
- **Quitting**: when the game ends, its process ends too (`crates/android/src/lib.rs`): Android
  would keep it for the next launch, and Bevy cannot start twice in one process.

## The emulator

An AVD with an x86_64 image of Android 16 runs the x86_64 build (`--abi x86_64`) on the host's
GPU:

```sh
emulator -avd <name> -memory 4096 -no-window -no-audio -gpu host &
adb exec-out screencap -p > screen.png
adb shell input tap X Y; adb shell input swipe X1 Y1 X2 Y2 MS
```

`input tap` presses for a few milliseconds, less than a frame of the emulator, and the menus
miss such a touch; press with `input swipe X Y X Y 300`.

It says nothing of the speed of a phone's GPU: measure on a phone.
