#!/usr/bin/env bash
# The game on Android (android/README.md): builds the APK, installs it, starts it, shows its log.
#
#   tools/dev/android.sh build [--abi ABI] [--release] [--profile PROFILE]
#   tools/dev/android.sh run [--abi ABI] [--release] [--profile PROFILE] [-- GAME ARGS...]
#   tools/dev/android.sh install [--abi ABI] [--release]
#   tools/dev/android.sh start [-- GAME ARGS...]
#   tools/dev/android.sh log
#   tools/dev/android.sh check [--quiet] [--optional]
#
# build: the mods of the packs of assets/content (tools/dev/build-mods.sh), the game's library
# (`crates/android`) for ABI, the asset pack with the mods (tools/dev/web-pack.py --with-mods),
# then the APK by Gradle (`android/`), printed at the end. ABI is `arm64-v8a` (phones, the
# default) or `x86_64` (the emulator); without --abi, that of the device adb sees, if any. The
# library is built in the `play` profile, `release` with --release, which also makes a release
# APK (signed with the key of `RUSTCRAFT_ANDROID_KEYSTORE`, else the debug key) in place of a
# debuggable one. --profile names another Cargo profile.
# run: build, install on the device adb sees, start, then follow the game's log. GAME ARGS are the
# client's command-line options (`--bench abyss`), which a debuggable APK takes at its start
# (`MainActivity.writeLaunchArguments`).
# check: `cargo check` of the library for arm64, as `just prepush` and the CI run it; with
# --optional, a machine without the NDK passes it with a note.
#
# Needs the Android SDK (ANDROID_HOME, else ~/Android/Sdk) with its NDK (ANDROID_NDK_HOME, else
# the newest under the SDK), build-tools and platform 36, a JDK 17 or later, and Gradle
# (`gradle`, 9 or later). The Rust targets are added with rustup when missing.
set -euo pipefail

cd "$(dirname "$0")/../.."

PACKAGE=dev.rustcraft.game
ACTIVITY="$PACKAGE/.MainActivity"
# the lowest Android the app runs on (android/app/build.gradle.kts), whose libc the library links
MIN_SDK=29

die() {
    echo "android: $*" >&2
    exit 1
}

command=${1:-}
[ -n "$command" ] || die "usage: tools/dev/android.sh build|run|install|start|log|check [options]"
shift

abi=
release=0
profile=
quiet=0
optional=0
game_args=()
while [ $# -gt 0 ]; do
    case "$1" in
        --abi) abi=${2:?--abi needs arm64-v8a or x86_64}; shift 2 ;;
        --release) release=1; shift ;;
        --profile) profile=${2:?--profile needs a Cargo profile}; shift 2 ;;
        --quiet) quiet=1; shift ;;
        --optional) optional=1; shift ;;
        --) shift; game_args=("$@"); break ;;
        *) die "unknown option $1" ;;
    esac
done
if [ -z "$profile" ]; then
    if [ "$release" = 1 ]; then profile=release; else profile=play; fi
fi

# The first SDK with the platform the app is built against: a system one is often partial
find_sdk() {
    local candidate
    for candidate in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Android/Sdk"; do
        if [ -n "$candidate" ] && [ -d "$candidate/platforms/android-36" ]; then
            export ANDROID_HOME=$candidate ANDROID_SDK_ROOT=$candidate
            return
        fi
    done
    die "no Android SDK with platforms/android-36: set ANDROID_HOME"
}

adb=
for candidate in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Android/Sdk"; do
    if [ -n "$candidate" ] && [ -x "$candidate/platform-tools/adb" ]; then
        adb=$candidate/platform-tools/adb
        break
    fi
done
[ -n "$adb" ] || adb=$(command -v adb || true)

# The newest NDK of the SDKs this knows, unless ANDROID_NDK_HOME names one
find_ndk() {
    if [ -z "${ANDROID_NDK_HOME:-}" ]; then
        ANDROID_NDK_HOME=$(
            for candidate in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Android/Sdk"; do
                [ -n "$candidate" ] && ls -d "$candidate"/ndk/*/ 2>/dev/null || true
            done | sort -V | tail -n 1
        )
        ANDROID_NDK_HOME=${ANDROID_NDK_HOME%/}
    fi
    [ -d "${ANDROID_NDK_HOME:-}" ]
}

# The NDK's clang links the library and builds its C parts (GameActivity's glue, lz4, ring)
setup_ndk() {
    find_ndk || die "no NDK: install one with sdkmanager \"ndk;30.0.16248370\", or set ANDROID_NDK_HOME"
    export ANDROID_NDK_HOME ANDROID_NDK_ROOT=$ANDROID_NDK_HOME
    toolchain=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin
    for t in aarch64-linux-android x86_64-linux-android; do
        var=$(echo "$t" | tr 'a-z-' 'A-Z_')
        export "CC_${t//-/_}=$toolchain/$t$MIN_SDK-clang"
        export "CXX_${t//-/_}=$toolchain/$t$MIN_SDK-clang++"
        export "AR_${t//-/_}=$toolchain/llvm-ar"
        export "CARGO_TARGET_${var}_LINKER=$toolchain/$t$MIN_SDK-clang"
    done
    # The features of this package only: unified over the workspace, those of the desktop's
    # (Bevy linked dynamically, the file watcher) would come along
    export CARGO_RESOLVER_FEATURE_UNIFICATION=selected
}

triple_of() {
    case "$1" in
        arm64-v8a) echo aarch64-linux-android ;;
        x86_64) echo x86_64-linux-android ;;
        *) die "unknown ABI $1: arm64-v8a or x86_64" ;;
    esac
}

add_target() {
    rustup target list --installed | grep -qx "$1" || rustup target add "$1"
}

# The ABI of the device adb sees, else arm64-v8a
pick_abi() {
    if [ -z "$abi" ]; then
        if [ -n "$adb" ] && "$adb" get-state >/dev/null 2>&1; then
            abi=$("$adb" shell getprop ro.product.cpu.abi | tr -d '\r')
        fi
        abi=${abi:-arm64-v8a}
    fi
}

# The commit the app shows and reports (`client::set_build`), as tools/dev/web-build.sh
name_the_build() {
    export RUSTCRAFT_COMMIT="${RUSTCRAFT_COMMIT:-$(git rev-parse --short=7 HEAD 2>/dev/null || echo unknown)}"
    export RUSTCRAFT_BRANCH="${RUSTCRAFT_BRANCH:-$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)}"
    if [ -z "${RUSTCRAFT_DIRTY:-}" ]; then
        RUSTCRAFT_DIRTY=0
        git diff --quiet HEAD 2>/dev/null || RUSTCRAFT_DIRTY=1
        export RUSTCRAFT_DIRTY
    fi
}

apk_path() {
    if [ "$release" = 1 ]; then
        echo android/app/build/outputs/apk/release/app-release.apk
    else
        echo android/app/build/outputs/apk/debug/app-debug.apk
    fi
}

build() {
    find_sdk
    pick_abi
    setup_ndk
    name_the_build
    local triple
    triple=$(triple_of "$abi")
    add_target "$triple"

    # the mods of the packs the app carries; the pack refuses none, so a missing one would
    # leave its worlds without their mod
    local packs=()
    for manifest in assets/content/*/mod/Cargo.toml; do
        [ -f "$manifest" ] && packs+=("$(basename "$(dirname "$(dirname "$manifest")")")")
    done
    if [ ${#packs[@]} -gt 0 ]; then
        if [ "$release" = 1 ]; then
            tools/dev/build-mods.sh "${packs[@]}"
        else
            tools/dev/build-mods.sh --play "${packs[@]}"
        fi
    fi

    tools/dev/cargo.sh build --target "$triple" -p rustcraft-android --profile "$profile"
    local built=target/$triple/$profile/librustcraft_android.so
    [ -f "$built" ] || die "no $built"

    local jni=android/app/rust/jniLibs assets=android/app/rust/assets
    rm -rf "$jni" "$assets"
    mkdir -p "$jni/$abi" "$assets"
    # without its debug info and its table of symbols, which Android never reads: the `play`
    # build of x86_64 goes from 316 MB to 181 MB (a panic still says its message and place)
    "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip" --strip-all \
        -o "$jni/$abi/librustcraft_android.so" "$built"
    python3 tools/dev/web-pack.py --with-mods assets "$assets" >/dev/null

    local version
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
    local task=assembleDebug
    [ "$release" = 1 ] && task=assembleRelease
    # packaged anew each time: Gradle's incremental packaging leaves the old library's bytes in
    # the APK when it replaces it, which grows it by half
    rm -f "$(apk_path)"
    gradle --project-dir android --quiet "$task" \
        "-Prustcraft.versionName=$version ($RUSTCRAFT_COMMIT)" \
        "-Prustcraft.versionCode=$(git rev-list --count HEAD 2>/dev/null || echo 1)"
    local apk
    apk=$(apk_path)
    echo "android: $apk ($abi, $profile, $(du -h "$apk" | cut -f1))" >&2
}

need_device() {
    [ -n "$adb" ] || die "no adb: install the SDK's platform-tools"
    "$adb" get-state >/dev/null 2>&1 || die "no device or emulator: adb devices lists none"
}

install() {
    need_device
    "$adb" install -r "$(apk_path)" >/dev/null
    echo "android: installed $(apk_path)" >&2
}

start() {
    need_device
    "$adb" shell am force-stop "$PACKAGE"
    if [ ${#game_args[@]} -gt 0 ]; then
        # one argument for adb's shell, quoted for it
        "$adb" shell am start -W -n "$ACTIVITY" --es args "'${game_args[*]}'" >/dev/null
    else
        "$adb" shell am start -W -n "$ACTIVITY" >/dev/null
    fi
    echo "android: started $ACTIVITY ${game_args[*]:-}" >&2
}

log() {
    need_device
    # `start` waits for the activity (`am start -W`)
    local pid
    pid=$("$adb" shell pidof "$PACKAGE" | tr -d '\r' || true)
    [ -n "$pid" ] || die "$PACKAGE is not running"
    exec "$adb" logcat --pid="$pid"
}

check() {
    if [ "$optional" = 1 ] && ! find_ndk; then
        echo "android: no NDK, the Android build is not checked (ANDROID_NDK_HOME)" >&2
        return
    fi
    setup_ndk
    add_target aarch64-linux-android
    local flags=()
    [ "$quiet" = 1 ] && flags+=(--quiet)
    tools/dev/cargo.sh check "${flags[@]}" --target aarch64-linux-android -p rustcraft-android
}

case "$command" in
    build) build ;;
    install) install ;;
    start) start ;;
    run) build; install; start; log ;;
    log) log ;;
    check) check ;;
    *) die "unknown command $command: build, run, install, start, log or check" ;;
esac
