#!/usr/bin/env bash
# Builds the mods of a pack at each save of their sources, run by `just mod-dev PACK`: a server
# that watches its content folder loads each new `.wasm` with the state of the one it replaces.
#
#   scripts/mod-dev.sh PACK
#
# Builds `PACK` once with `scripts/build-mods.sh --dev`, then again at each change under the
# pack's `mod/` or under `crates/modapi/`. Changes saved during a build make one more build.
set -u

cd "$(git rev-parse --show-toplevel)"

pack="${1:?usage: scripts/mod-dev.sh PACK}"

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

build() {
    if scripts/build-mods.sh --dev "$pack"; then
        echo "mod-dev: $pack built, waiting for a change under $sources or crates/modapi"
    else
        echo "mod-dev: the build of $pack failed, waiting for a change"
    fi
}

build
# One line per change; those that come while a build runs wait in the pipe, and are taken
# together after it.
inotifywait -m -r -q -e close_write,move,create,delete --exclude '/target/' \
    "$sources" crates/modapi |
    while read -r _; do
        while read -r -t 0.2 _; do :; done
        build
    done
