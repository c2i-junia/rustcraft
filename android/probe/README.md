# Android probe (study/android)

A throwaway proof that the game builds and runs on Android, made for the Android study
(2026-12-09, replayed on main 1fe811ae7 on 2026-12-10 as `study/android-v2`). Not the port: no
Gradle, no GameActivity, no touch controls, and the assets are copied by hand.

What it changes in the game:

- `client/Cargo.toml`: Bevy's `android-native-activity` on Android; `system_clipboard` off there
  (arboard has no Android backend).
- `crates/android`: the game as a `cdylib` behind `#[bevy_main]` (`android_main`), pointing
  `HOME` and `BEVY_ASSET_ROOT` at the app's internal files folder.
- `client/src/lib.rs`: on Android, the default asset source reads the assets from disk (`data/`
  beside `bin/`, as in a release),
  the arguments come from `<files>/args.txt`, and `POLYGON_MODE_LINE` is not required.

Build and run on the emulator (Android SDK in `~/Android/Sdk`, NDK r30, AVD `rustcraft-probe`):

```sh
. android/probe/env.sh
CARGO_RESOLVER_FEATURE_UNIFICATION=selected cargo build --target x86_64-linux-android \
    -p rustcraft-android --profile play
$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip --strip-all \
    -o /tmp/lib.so target/x86_64-linux-android/play/librustcraft_android.so
android/probe/build-apk.sh x86_64 /tmp/lib.so /tmp/rustcraft-probe.apk
emulator -avd rustcraft-probe -memory 4096 -no-window -no-audio -gpu host &
adb install -r /tmp/rustcraft-probe.apk
just build-mods abyss   # the mods' .wasm are built beside their sources, not kept by git
adb push assets /data/local/tmp/rcdata
adb shell run-as dev.rustcraft.probe sh -c "'mkdir -p files; cp -r /data/local/tmp/rcdata files/data'"
echo '--bench abyss' > /tmp/args.txt && adb push /tmp/args.txt /data/local/tmp/ &&
    adb shell run-as dev.rustcraft.probe cp /data/local/tmp/args.txt files/
adb shell am start -n dev.rustcraft.probe/android.app.NativeActivity
adb logcat -s RustStdoutStderr
```

`<files>/rust_log.txt`, copied the same way, sets `RUST_LOG` (for example `info,client=debug`).

For a phone, the same with `aarch64-linux-android` and `arm64-v8a`.
