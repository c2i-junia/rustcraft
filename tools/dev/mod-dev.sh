#!/usr/bin/env bash
# Builds the mods of a pack at each save of their sources, run by `just mod-dev PACK`: a server
# that watches its content folder loads each new `.wasm` with the state of the one it replaces.
#
#   tools/dev/mod-dev.sh PACK
#
# Builds `PACK` once with `tools/dev/build-mods.sh --dev`, then again at each change under the
# pack's `mod/`, `crates/modapi/` or `crates/minigame-kit/`. Changes saved during a build make one
# more build. Each build writes how it went to `<pack folder>/build-status.txt`: `ok`, or
# `failed` and the first error of the compiler, which a game on the bench shows
# (`docs/MINIGAMES.md`, "The bench").
set -u

cd "$(git rev-parse --show-toplevel)"

pack="${1:?usage: tools/dev/mod-dev.sh PACK}"

if ! command -v inotifywait >/dev/null; then
    echo "mod-dev: inotifywait is missing: install inotify-tools (pacman -S inotify-tools, apt install inotify-tools)" >&2
    exit 1
fi

sources=
for manifest in data/content/*/mod/Cargo.toml data/network/*/mod/Cargo.toml \
    server/tests/fixtures/packs/*/mod/Cargo.toml; do
    folder="${manifest%/mod/Cargo.toml}"
    if [ -f "$manifest" ] && [ "${folder##*/}" = "$pack" ]; then
        sources="$folder/mod"
    fi
done
if [ -z "$sources" ]; then
    echo "mod-dev: no pack named $pack has a mod/Cargo.toml" >&2
    exit 1
fi

folder="${sources%/mod}"
status="$folder/build-status.txt"
log="$(mktemp)"
trap 'rm -f "$log"' EXIT

# Writes `status` whole at once, through a temporary name, as the `.wasm` are.
write_status() {
    printf '%s\n' "$@" >"$status.tmp" && mv "$status.tmp" "$status"
}

build() {
    started=$(date +%s%N)
    if tools/dev/build-mods.sh --dev "$pack" 2>&1 | tee "$log"; [ "${PIPESTATUS[0]}" -eq 0 ]; then
        took=$((($(date +%s%N) - started) / 1000000))
        write_status ok "$took ms"
        echo "mod-dev: $pack built in $took ms, waiting for a change under $sources, crates/modapi or crates/minigame-kit"
    else
        # the first error of the compiler, and the place it names
        write_status failed "$(grep -m1 -A4 -E '^error(\[|:)' "$log" | grep -v '^ *|$' | head -4)"
        echo "mod-dev: the build of $pack failed, waiting for a change"
    fi
}

build
# One line per change; those that come while a build runs wait in the pipe, and are taken
# together after it.
inotifywait -m -r -q -e close_write,move,create,delete --exclude '/target/' \
    "$sources" crates/modapi crates/minigame-kit |
    while read -r _; do
        while read -r -t 0.2 _; do :; done
        build
    done
