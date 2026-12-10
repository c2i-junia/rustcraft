#!/usr/bin/env bash
# Takes the panoramas of the main menu again from the game (#209, #231), the six blurred faces of
# each place in `assets/graphics/panorama/<place>/`, by the e2e tests of `e2e::panorama` (where the
# eyes, the hours and the blur are set; `PANORAMA_EYE=x,y,z` tries another eye without a build):
#
# - `abyss`: the Abyss of seed 42, its eye given from the centre of the Abyss;
# - `lobby`: Le Brasier, the lobby of the official network, in its golden morning, from the air
#   over the south edge of the Heart, opened from the bench as a player would.
#
# The mods of the place must be built first (`just build-mods abyss lobby`). Like every e2e test
# it opens no window. It draws on the GPU (`BENCH_GPU=1`), with the shaders the players have at
# first: lavapipe takes too long to enter the world with them. The sharp pictures are left in
# `target/ui-snapshots/panorama/<place>/` to look at. Look at the faces before committing them.
#
#   tools/dev/panorama.sh [abyss|lobby]                          # on the GPU; both without a place
#   BENCH_GPU= PANORAMA_SHADERS=off tools/dev/panorama.sh lobby  # on lavapipe, without the shaders
set -eu
cd "$(dirname "$0")/../.."
case "${1-}" in
abyss | lobby) test="e2e::panorama::render_the_$1_panorama"; shift ;;
*) test="e2e::panorama::render_the_" ;;
esac
if [ -n "${BENCH_GPU-1}" ]; then gpu=(BENCH_GPU=1); else gpu=(-u BENCH_GPU); fi
exec env "${gpu[@]}" tools/dev/cargo.sh test -p client --lib -- "$test" --ignored --test-threads=1 "$@"
