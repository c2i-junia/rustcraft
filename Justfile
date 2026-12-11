# Lists the recipes (bare `just` must never do anything destructive).
default:
    @just --list

remove-game-folders:
    rm -rf .run

create-game-folders:
    # The run folders were in appdata/ before: keep their worlds
    if [ -d appdata ] && [ ! -e .run ]; then mv appdata .run; fi
    mkdir -p .run

    # client 1
    mkdir -p .run/client-1 .run/client-1/saves
    touch .run/client-1/servers.ron

    # client 2
    mkdir -p .run/client-2 .run/client-2/saves
    touch .run/client-2/servers.ron

    # server
    mkdir -p .run/server .run/server/saves

debug: create-game-folders (build-mods "--play")
    tools/dev/cargo.sh build

release: create-game-folders build-mods
    tools/dev/cargo.sh build --release --no-default-features

# Runs the client at release speed with a fast rebuild (the `play` profile), the mods built
# without their LTO (`mod-play`): an edit of a mod or of the SDK rebuilds in seconds. Built
# through tools/dev/cargo.sh first, so that cargo-gc drops the stale `play` builds; `cargo run`
# then only starts it. Extra arguments go to the client.
play *args: create-game-folders (build-mods "--play")
    tools/dev/cargo.sh build --profile play --package rustcraft-game --bin client
    cargo run --profile play --package rustcraft-game --bin client -- \
        --game-folder-path {{justfile_directory()}}/.run/client-1 \
        --assets-folder-path {{justfile_directory()}}/assets {{args}}

# The `release` profile, Bevy linked statically, no file watchers, the mods with their LTO. Slow
# to rebuild (1 to 3 min after an edit): iterate with `just play`. Extra arguments go to the client.
# Runs the client as the players get it, for the best frame rate.
play-release *args: create-game-folders build-mods
    cargo run --release --no-default-features --package rustcraft-game --bin client -- \
        --game-folder-path {{justfile_directory()}}/.run/client-1 \
        --assets-folder-path {{justfile_directory()}}/assets {{args}}

# The cargo profile of `just client` and `just server`: `dev`, `play` (release speed, quick to
# rebuild) or `release`, set before the recipe: `just profile=play client 2`.
profile := "dev"

# Runs client N, with its own game folder (.run/client-N) and its own name (PlayerOne,
# PlayerTwo, then PlayerN): two clients and `just server` test multiplayer on one machine. Extra
# arguments go to the client. RUST_LOG replaces the debug logs of our crates.
client n="1" *args="": create-game-folders (build-mods "--play")
    mkdir -p {{justfile_directory()}}/.run/client-{{n}}/saves
    RUST_LOG="${RUST_LOG:-client=debug,server=debug,shared=debug,rc_audio=debug,rc_core=debug,rc_perf=debug,warn}" \
    cargo run --profile {{profile}} --package rustcraft-game --bin client -- \
        --game-folder-path {{justfile_directory()}}/.run/client-{{n}} \
        --assets-folder-path {{justfile_directory()}}/assets \
        --player-name {{ if n == "1" { "PlayerOne" } else if n == "2" { "PlayerTwo" } else { "Player" + n } }} {{args}}

# Runs a dedicated server on port 8000, with its game folder in .run/server. Extra arguments
# go to the server. RUST_LOG replaces the debug logs of our crates.
server *args: create-game-folders (build-mods "--play")
    RUST_LOG="${RUST_LOG:-server=debug,shared=debug,rc_core=debug,warn}" \
    cargo run --profile {{profile}} --package server --bin server -- \
        --port 8000 --game-folder-path {{justfile_directory()}}/.run/server {{args}}

generate-release-folder: build-mods
    tools/dev/cargo.sh build --release --no-default-features

    # create folder
    mkdir -p release
    mkdir -p release release/saves release/data release/bin

    # the assets, with the built mods of the packs but not their sources, and the packs of the
    # network in data/network (with their sources), as the game reads them from its data folder
    cp -r assets/. release/data/
    rm -rf release/data/content/*/mod
    mkdir -p release/data/network
    cp -r games/. release/data/network/

    # add config files 
    touch release/servers.ron

    # add other files 
    cp CHANGELOG.md release/
    cp LICENSE.txt release/
    cp docs/ASSETS.md release/

    # copy paste binaries 
    cp target/release/client release/bin/rustcraft
    cp target/release/server release/bin/rustcraft-server

    # the launcher of the desktop, which names the icon in assets/icons/hicolor
    if [ "$(uname -s)" = Linux ]; then cp deploy/linux/rustcraft.desktop release/; fi

generate-release-folder-server: build-mods
    RUSTCRAFT_COMMIT="${RUSTCRAFT_COMMIT:-$(git rev-parse --short HEAD 2>/dev/null || echo unknown)}" \
    RUSTCRAFT_BRANCH="${RUSTCRAFT_BRANCH:-$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)}" \
    tools/dev/cargo.sh build --release --no-default-features --bin server

    # create folder
    mkdir -p release
    mkdir -p release release/bin

    # the content files, which define the blocks and items: run the server with
    # `--assets-folder-path data` from the release folder
    mkdir -p release/data
    cp -r assets/content release/data/
    # the built mods of the packs stay, their sources go
    rm -rf release/data/content/*/mod

    # add other files 
    cp CHANGELOG.md release/
    cp LICENSE.txt release/

    # copy paste binaries 
    cp target/release/server release/bin/rustcraft-server

# The tasks of the repository written in Rust (tools/xtask), also `cargo xtask <task>`:
#   just xtask changelog          checks the fragments of changelog.d/ and prints the next version
#   just xtask release 0.27.0     assembles them into docs/releases/, CHANGELOG.md and the version
#                                 of the crates; no commit, no tag, no pull request
#   just xtask protocol [--check] regenerates docs/reference/protocol.md from crates/protocol/changes/
#                                 (a release does it too)
#   just xtask docs [--check]     writes the generated pages of docs/reference/ (also `just docs`)
#   just xtask layers             checks that each crate depends only on lower layers
#   just xtask size               lists the source files over 1500 lines
xtask *args:
    cargo run --quiet --package xtask -- {{args}}

# Writes the generated pages of docs/reference/ (cli.md, commands.md, modapi.md) from the code;
# `just docs --check` only tells which differ. See `cargo xtask help`.
docs *args:
    cargo run --quiet --package xtask -- docs {{args}}

# Installs the icon and the launcher of the game for this user: on Wayland, GNOME and KDE show
# the icon of a window only through the desktop file named after its app id (`rustcraft`). The
# launcher runs `just play` in this checkout; EXEC replaces that command.
desktop-entry exec=("just --justfile " + justfile() + " play"):
    #!/usr/bin/env sh
    set -e
    share="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$share/icons" "$share/applications"
    cp -r assets/icons/hicolor "$share/icons/"
    sed 's|^Exec=.*|Exec={{exec}}|' deploy/linux/rustcraft.desktop > "$share/applications/rustcraft.desktop"
    gtk-update-icon-cache -q -t "$share/icons/hicolor" 2>/dev/null || true
    update-desktop-database -q "$share/applications" 2>/dev/null || true
    echo "Installed the icon and the launcher in $share"

# Runs the client headless under gamescope for SECONDS with the Bevy Remote Protocol on
# http://127.0.0.1:15702 (the `brp` feature), for an agent to drive it and take screenshots of it.
# Run it in the background; docs/how-to/brp.md lists the calls. Extra arguments go to the client.
brp seconds="240" *args="": create-game-folders (build-mods "--play")
    tools/dev/headless.sh {{seconds}} cargo run --package rustcraft-game --bin client --features brp -- \
        --game-folder-path {{justfile_directory()}}/.run/client-1 \
        --assets-folder-path {{justfile_directory()}}/assets --player-name PlayerOne {{args}}

# Validates the content files (`assets/content/rustcraft/*.ron`) as the game reads them, without a
# world, a window or a network: the errors name the file and the key. Pass a folder of `*.ron`
# files to check that one instead. Builds the server only. See docs/reference/content-format.md.
check-content *args:
    cargo run --quiet --package server --bin server -- \
        --assets-folder-path {{justfile_directory()}}/assets --check-content {{args}}

# A review map of the biomes (docs/rfcs/biome-atlas.md): the climate of SEED over 16384 blocks
# around the origin, a point every 32 blocks, drawn to target/biome-map/<set>-<seed>-<type>.png with
# the share of each biome. SET is atlas (a new world) or classic (a world saved before the Atlas).
biome-map seed="42" set="atlas" type="default":
    mkdir -p target/biome-map
    WORLDGEN_BIOMES={{set}} cargo run --quiet --release --package server --example worldgen_dump -- \
        climate {{seed}} -8192 -8192 16384 32 target/biome-map/{{set}}-{{seed}}-{{type}}.bin {{type}}
    python3 tools/dev/worldgen_preview.py atlas target/biome-map/{{set}}-{{seed}}-{{type}}.bin \
        target/biome-map/{{set}}-{{seed}}-{{type}}.png
    @echo target/biome-map/{{set}}-{{seed}}-{{type}}.png

# The generators of the assets (`tools/assetgen/`, a uv project): `just assetgen list`, `just assetgen
# run <target>...`, `just assetgen check` (what assets/ and tools/assetgen/assetgen/manifest.toml
# disagree on, without running anything), `audio-lint`, `sound-master`. Needs uv; uv fetches the
# pinned numpy, scipy, Pillow and fontTools (uv.lock) on the first run.
assetgen *args:
    nice -n 19 uv run --quiet --project tools/assetgen assetgen {{args}}

# Checks the sounds and the music of assets/ (`tools/assetgen/audio_lint.py`): each true peak under its
# family's ceiling, and no harsh 2-5 kHz band. Needs ffmpeg, and a Python with numpy and scipy
# (`PYTHON=... just audio-lint`, or `just assetgen audio-lint`, which brings its own). Extra
# arguments: `--tsv FILE` (every measure), path prefixes.
audio-lint *args:
    nice -n 19 "${PYTHON:-python3}" tools/assetgen/audio_lint.py {{args}}

# Builds the mods of the packs to wasm: `<pack>/<crate>.wasm` from each `<pack>/mod/`. `--dev`
# builds them quicker to rebuild, `--play` without the release's LTO; packs named build those
# only (`just build-mods lobby skyblock`), and an unknown name fails with the list of the packs.
build-mods *args:
    tools/dev/build-mods.sh {{args}}

# Builds the mods of PACK at each save of their sources (`tools/dev/mod-dev.sh`), quick to
# rebuild: a server watching its content folder, or a game of the bench, loads each new `.wasm`
# with the mod's state. PACK may be a network pack (`games/<game>`).
mod-dev PACK:
    tools/dev/mod-dev.sh {{PACK}}

# Plays GAME, a game of the official network (`games/GAME`), on the bench: no hub, no
# official server, its mod swapped in at each build of `just mod-dev GAME` (docs/MINIGAMES.md,
# "The bench"). With N above 1, a dedicated bench server on port 8000 and N clients that join it
# (.run/client-1 to N), killed together on Ctrl+C. GAME may be a pack of the content
# (`just bench abyss`): a new world of it, in Creative at the edge of its shaft (N is then 1).
bench GAME N="1": create-game-folders
    #!/usr/bin/env bash
    set -euo pipefail
    tools/dev/build-mods.sh --dev {{GAME}}
    if [ "{{N}}" = 1 ]; then
        exec cargo run --profile play --package rustcraft-game --bin client -- \
            --game-folder-path {{justfile_directory()}}/.run/client-1 \
            --assets-folder-path {{justfile_directory()}}/assets --bench {{GAME}}
    fi
    # built first, so that the runs below only start them (the `play` profile links Bevy
    # dynamically: its binaries run through cargo)
    tools/dev/cargo.sh build --profile play --package server --bin server --package rustcraft-game --bin client
    trap 'kill 0' EXIT
    cargo run --profile play --package server --bin server -- --port 8000 --game-folder-path {{justfile_directory()}}/.run/server \
        --assets-folder-path {{justfile_directory()}}/assets --network-pack {{GAME}} --bench &
    for i in $(seq 1 {{N}}); do
        mkdir -p {{justfile_directory()}}/.run/client-$i
        cargo run --profile play --package rustcraft-game --bin client -- --game-folder-path {{justfile_directory()}}/.run/client-$i \
            --assets-folder-path {{justfile_directory()}}/assets --player-name Bench$i \
            --join 127.0.0.1:8000 &
    done
    wait -n

# The client the rim bench plays (tools/bench-rim/): release, without the default features,
# with the abyss pack built, copied to OUT. The probe in it is off unless RUSTCRAFT_PERF is set.
bench-build OUT:
    tools/dev/build-mods.sh abyss
    tools/dev/cargo.sh build --release --no-default-features -p rustcraft-game
    mkdir -p "$(dirname {{OUT}})" && cp target/release/client {{OUT}}

# The rim bench: `just bench-rim [-n RUNS] [-s "M64r J64 N64"] NAME A=BIN B=BIN`, with
# BENCH_DIR set (tools/bench-rim/bench.sh).
bench-rim *args:
    tools/bench-rim/bench.sh {{args}}

# The game in a browser page (web/play/README.md): builds the site into target/web-site (the
# `play` profile; `--release` for a release, `--dist` for the build of rustcraft.dev), then serves
# it on a free port of 127.0.0.1 until Ctrl+C. Open the address it prints in Chrome (WebGPU).
web *args:
    tools/dev/web-build.sh {{args}}
    python3 tools/dev/web-serve.py

# `cargo check` of the page's crates for wasm32-unknown-unknown, as `just prepush` and the CI run it.
web-check:
    tools/dev/web-build.sh --check

# The game on Android (android/README.md): builds the APK, installs it on the phone or the
# emulator adb sees, starts it and follows its log. The client's options after `--`:
# `just android -- --bench abyss`; `--abi x86_64` for the emulator, `--release` for a release APK.
android *args:
    tools/dev/android.sh run {{args}}

# The APK alone, printed at the end (tools/dev/android.sh build): same options as `just android`.
android-build *args:
    tools/dev/android.sh build {{args}}

# `cargo check` of the Android app's library for arm64, as `just prepush` and the CI run it.
android-check:
    tools/dev/android.sh check

# Opens the site `just web` built in Chrome on the real GPU, headless (gamescope), for SECONDS:
# screenshots and the console in target/web-chrome/, and a summary of the problems found
# (tools/dev/web-chrome.py --help for the clicks, the keys and the rest).
web-chrome seconds="40" *args="":
    tools/dev/headless.sh $(( {{seconds}} + 30 )) python3 tools/dev/web-chrome.py --seconds {{seconds}} {{args}}

# The perf viewer (tools/perf-viewer/): the performance reports of .run/*/perf-reports, and of
# the FOLDERS given (game folders or their perf-reports), drawn in the browser from the .json the
# game writes beside each report. Served on http://127.0.0.1:8765 until Ctrl+C.
perf-viewer *folders:
    python3 tools/perf-viewer/serve.py {{folders}}

# The digest of the players' performance telemetry for an agent (hub/README.md, "Performance
# telemetry"): everything since DAY (YYYY-MM-DD, UTC), or the last 24 hours. Reads a token of the
# web admin's Performance page from RUSTCRAFT_TELEMETRY_TOKEN, from the hub RUSTCRAFT_HUB.
telemetry-digest day="":
    #!/usr/bin/env bash
    set -euo pipefail
    : "${RUSTCRAFT_TELEMETRY_TOKEN:?set RUSTCRAFT_TELEMETRY_TOKEN to a token made in the web admin}"
    hub="${RUSTCRAFT_HUB:-https://hub.rustcraft.dev}"
    since=""
    if [ -n "{{day}}" ]; then since="?since={{day}}T00:00:00Z"; fi
    curl -sS --fail-with-body -H "Authorization: Bearer $RUSTCRAFT_TELEMETRY_TOKEN" \
        "$hub/v1/admin/telemetry/digest$since"

# Fmt, clippy and the whole suite; returns at once when the tree already passed.
# `just check --force` runs it anyway.
check *args:
    tools/dev/check.sh {{args}}

# Every test. The client's, end-to-end for the most part, take the longest: the other crates' run
# beside them rather than after. Each client draws with lavapipe, whose threads default to one
# per core: with 16 clients at once, 8 each spend less CPU on keeping them busy (the suite took
# 255 s instead of 330), and 4 slow the tests of the shaders past their waits. The client's tests
# and the server's integration tests (tools/dev/test-server-it.sh) run through cargo-nextest when it
# is installed: the longest scenes start first, and an end-to-end test takes two places
# (.config/nextest.toml).
test:
    #!/usr/bin/env bash
    set -u
    tools/dev/build-mods.sh || exit 1
    tools/dev/cargo.sh test --workspace --no-run --quiet || exit 1
    others() {
        local status=0
        tools/dev/cargo.sh test --workspace --exclude client --exclude server || status=1
        tools/dev/cargo.sh test -p server --lib --bins || status=1
        # beside the client's suite: fewer at once (test-server-it.sh)
        NEXTEST_TEST_THREADS="${NEXTEST_TEST_THREADS:-8}" tools/dev/test-server-it.sh || status=1
        return $status
    }
    others & others=$!
    export LP_NUM_THREADS="${LP_NUM_THREADS:-8}"
    if cargo nextest --version >/dev/null 2>&1; then
        tools/dev/cargo.sh nextest run -p client --no-fail-fast --cargo-quiet; client=$?
    else
        echo "test: cargo-nextest is not installed, the client's tests run with cargo test" >&2
        tools/dev/cargo.sh test -p client; client=$?
    fi
    wait $others; others=$?
    exit $(( client || others ))

test-fast:
    tools/dev/check.sh test-fast

# Profile `smoke` of .config/nextest.toml; with `just test-fast`, what the CI holds a push on
# (every end-to-end test runs each night). Needs cargo-nextest (`cargo install cargo-nextest
# --locked`). Extra arguments go to nextest.
# The client's smoke tests: ~100 end-to-end tests, one per screen and mode, as the CI at each push
test-smoke *args:
    #!/usr/bin/env bash
    set -eu
    tools/dev/build-mods.sh
    LP_NUM_THREADS="${LP_NUM_THREADS:-8}" tools/dev/cargo.sh nextest run -p client --lib --profile smoke {{args}}

# What the CI refuses first, in a minute or two: the tests a diff adds that freeze the content
# (tools/dev/test-hygiene.sh), the formatting of the root and of the hub, and clippy on what changed
# since origin/main (tools/dev/prepush.sh).
prepush:
    tools/dev/prepush.sh

# Refuses a diff that adds a fragile test: a golden, a screenshot assertion, a literal count of
# ten or more, a literal text locator in e2e/ ("Writing tests" in AGENTS.md). Argument: the base
# of the diff, `git merge-base HEAD origin/main` by default. Its own test:
# tools/dev/test-hygiene-selftest.sh.
test-hygiene *args:
    tools/dev/test-hygiene.sh {{args}}

# Makes git run `just prepush` before each push, in every worktree of this clone (they share
# .git/hooks). `git push --no-verify` skips it. Leaves another pre-push hook alone.
install-hooks:
    #!/usr/bin/env bash
    set -eu
    hook="$(git rev-parse --path-format=absolute --git-common-dir)/hooks/pre-push"
    marker="# rustcraft: tools/dev/prepush.sh"
    # The hook installed before tools/ was named after scripts/prepush.sh: ours too
    if [ -e "$hook" ] && ! grep -qF "$marker" "$hook" \
        && ! grep -qF "# rustcraft: scripts/prepush.sh" "$hook"; then
        echo "install-hooks: $hook exists and is not ours; left alone" >&2
        exit 1
    fi
    mkdir -p "$(dirname "$hook")"
    printf '#!/bin/sh\n%s\nexec "$(git rev-parse --show-toplevel)/tools/dev/prepush.sh"\n' "$marker" > "$hook"
    chmod +x "$hook"
    echo "install-hooks: $hook runs tools/dev/prepush.sh before each push"

# Runs the client under the Dioxus CLI with hot patching: a saved change to a system's body is
# patched into the running game, and the screen shown is rebuilt (the menu screen, or the HUD and
# the pause menu). Needs dioxus-cli 0.7.10 (`cargo install dioxus-cli --version 0.7.10 --locked`).
# Extra arguments go to dx: `--interactive=false` prints a plain log. A tool for the owner, who
# runs it on the desktop; agents run it headless only, as
# `tools/dev/headless.sh 240 just hot --interactive=false`. See docs/how-to/hot-reload.md.
hot *dx_args: create-game-folders
    # dx needs the linker arguments of a fresh build of the client: without this, a client left
    # unchanged since the last `just hot` fails to start ("Missing linker args for fat link")
    touch crates/game/src/main.rs
    BEVY_ASSET_ROOT="{{justfile_directory()}}/client" \
    RUST_LOG="${RUST_LOG:-info,bevy_ecs::system=debug,wgpu=error,naga=warn}" \
    dx serve --hot-patch {{dx_args}} \
        -p rustcraft-game --bin client --no-default-features --features hot \
        "--args=--game-folder-path {{justfile_directory()}}/.run/client-1 --assets-folder-path {{justfile_directory()}}/assets --player-name PlayerOne"

# --- Hygiene tools, local only: none of them runs in the CI. Each says how to install its tool.

# Spelling of the code and of the docs (typos.toml). `just typos -w` writes the corrections.
typos *args:
    #!/usr/bin/env bash
    set -eu
    command -v typos >/dev/null || { echo "typos: not installed; cargo install typos-cli --locked (or a release of https://github.com/crate-ci/typos)" >&2; exit 127; }
    typos {{args}}

# Formatting of the root workspace's manifests and of the tools' configurations (taplo.toml).
# `just toml-fmt --fix` rewrites them.
toml-fmt *args:
    #!/usr/bin/env bash
    set -eu
    command -v taplo >/dev/null || { echo "toml-fmt: taplo is not installed; cargo install taplo-cli --locked (or a release of https://github.com/tamasfe/taplo)" >&2; exit 127; }
    if [ "{{args}}" = "--fix" ]; then taplo fmt; else taplo fmt --check --diff {{args}}; fi

# Advisories, licenses and sources of the dependencies (deny.toml). Compiles nothing, reads the
# advisory database from the network. The hub: `just deny --manifest-path hub/Cargo.toml`.
deny *args:
    #!/usr/bin/env bash
    set -eu
    cargo deny --version >/dev/null 2>&1 || { echo "deny: cargo-deny is not installed; cargo install cargo-deny --locked (or a release of https://github.com/EmbarkStudios/cargo-deny)" >&2; exit 127; }
    cargo deny --locked {{args}} check

# Dependencies a crate declares and never uses. Reads the sources, compiles nothing.
machete *args:
    #!/usr/bin/env bash
    set -eu
    cargo machete --version >/dev/null 2>&1 || { echo "machete: cargo-machete is not installed; cargo install cargo-machete --locked" >&2; exit 127; }
    cargo machete {{args}}

# The three that need no build, one after the other; the first missing tool stops it.
hygiene: typos toml-fmt deny
