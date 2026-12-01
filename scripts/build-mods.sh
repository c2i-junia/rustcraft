#!/bin/sh
# Builds the mods of the packs to wasm, run by `just build-mods`.
#
#   scripts/build-mods.sh [--dev] [pack]
#
# For each pack folder of `data/content/`, `data/network/` (the packs of the official network,
# which a server runs only with `--network-pack`) and `server/tests/fixtures/packs/` that has a
# `mod/Cargo.toml` (or only the one named `pack`), builds that workspace for `wasm32-wasip2`, in
# `target/mods/<pack>/` (`target/mods/network-<pack>/` for a network pack), and puts each of its components beside the pack's files as
# `<pack folder>/<crate>.wasm`, through a temporary name so that a server watching the folder
# never reads half a file. `--dev` builds with the profile `mod-dev` (quick to rebuild) instead
# of `release`. A pack's target folder is its own, so that its folder of components holds its
# crates only.
set -eu

# the folder above this script, not git's: the Docker builder has no `.git`
cd "$(dirname "$0")/.."

profile=release
if [ "${1:-}" = "--dev" ]; then
    profile=mod-dev
    shift
fi
only="${1:-}"

found=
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
    CARGO_TARGET_DIR="$target" cargo build --manifest-path "$manifest" \
        --target wasm32-wasip2 --profile "$profile"
    for wasm in "$target/wasm32-wasip2/$profile"/*.wasm; do
        [ -f "$wasm" ] || continue
        name="${wasm##*/}"
        cp "$wasm" "$folder/$name.tmp"
        mv "$folder/$name.tmp" "$folder/$name"
    done
done

if [ -n "$only" ] && [ -z "$found" ]; then
    echo "build-mods: no pack named $only has a mod/Cargo.toml" >&2
    exit 1
fi
