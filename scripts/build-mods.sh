#!/bin/sh
# Builds the mods of the packs to wasm, run by `just build-mods`.
#
#   scripts/build-mods.sh [--dev | --play] [pack]
#
# For each pack folder of `data/content/`, `data/network/` (the packs of the official network,
# which a server runs only with `--network-pack`) and `server/tests/fixtures/packs/` that has a
# `mod/Cargo.toml` (or only the one named `pack`), builds that workspace for `wasm32-wasip2`, in
# `target/mods/<pack>/` (`target/mods/network-<pack>/` for a network pack), and puts each of its components beside the pack's files as
# `<pack folder>/<crate>.wasm`, through a temporary name so that a server watching the folder
# never reads half a file, and only when it changed, so that such a server reloads only the mods
# that did. `--dev` builds with the profile `mod-dev` (quick to rebuild) instead of `release`,
# `--play` with `mod-play` (the release's code without its LTO, for `just play`); a workspace
# without that profile (the server's fixtures) builds in `release`. A pack's target folder is its
# own, so that its folder of components holds its crates only. The packs build in parallel: each
# release build ends in a single-threaded LTO, so one after the other they left most cores idle
# (cold, 345 s against 54 s on 2026-12-06).
# Each build writes to `<target>/build.log`, printed when it fails.
set -eu

# the folder above this script, not git's: the Docker builder has no `.git`
cd "$(dirname "$0")/.."

profile=release
case "${1:-}" in
    --dev) profile=mod-dev; shift ;;
    --play) profile=mod-play; shift ;;
esac
only="${1:-}"

# Builds the workspace `$1` of the pack folder `$2` in the target folder `$3`, and copies its
# components beside the pack's files.
build() {
    mkdir -p "$3"
    used="$profile"
    if ! grep -q "^\[profile\.$used\]" "$1"; then
        used=release
    fi
    CARGO_TARGET_DIR="$3" scripts/cargo.sh build --manifest-path "$1" \
        --target wasm32-wasip2 --profile "$used" >"$3/build.log" 2>&1
    for wasm in "$3/wasm32-wasip2/$used"/*.wasm; do
        [ -f "$wasm" ] || continue
        name="${wasm##*/}"
        if ! cmp -s "$wasm" "$2/$name"; then
            cp "$wasm" "$2/$name.tmp"
            mv "$2/$name.tmp" "$2/$name"
        fi
    done
}

found=
jobs=
for manifest in data/content/*/mod/Cargo.toml data/network/*/mod/Cargo.toml \
    server/tests/fixtures/packs/*/mod/Cargo.toml; do
    [ -f "$manifest" ] || continue
    folder="${manifest%/mod/Cargo.toml}"
    pack="${folder##*/}"
    if [ -n "$only" ] && [ "$pack" != "$only" ]; then
        continue
    fi
    found=1
    case "$folder" in
        data/network/*) target="target/mods/network-$pack" ;;
        *) target="target/mods/$pack" ;;
    esac
    build "$manifest" "$folder" "$target" &
    jobs="$jobs $!:$target"
done

if [ -n "$only" ] && [ -z "$found" ]; then
    echo "build-mods: no pack named $only has a mod/Cargo.toml" >&2
    exit 1
fi

failed=
for job in $jobs; do
    if ! wait "${job%%:*}"; then
        echo "build-mods: the build in ${job#*:} failed:" >&2
        cat "${job#*:}/build.log" >&2
        failed=1
    fi
done
[ -z "$failed" ]
