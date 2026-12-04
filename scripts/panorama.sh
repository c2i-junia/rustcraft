#!/usr/bin/env bash
# Takes the panorama of the main menu again from the game (#209): the six blurred faces of
# `data/graphics/panorama/`, seen from above the lake of lava of the lair of a deep world of seed 1
# (#217), by the e2e test `e2e::panorama` (where the place, the falls of lava, the point, the glow
# and the blur are set; `PANORAMA_EYE=x,y,z` tries another point without a build). Like every e2e
# test it opens no window. It draws on the GPU (`BENCH_GPU=1`), with the shaders the players
# have at first: lavapipe takes too long to enter the world with them. The sharp pictures are
# left in `target/ui-snapshots/panorama/` to look at. Look at the faces before committing them.
#
#   scripts/panorama.sh                                  # on the GPU, the default shaders
#   BENCH_GPU= PANORAMA_SHADERS=off scripts/panorama.sh  # on lavapipe, without the shaders
set -eu
cd "$(dirname "$0")/.."
if [ -n "${BENCH_GPU-1}" ]; then gpu=(BENCH_GPU=1); else gpu=(-u BENCH_GPU); fi
exec env "${gpu[@]}" cargo test -p client --bins -- e2e::panorama::render_the_panorama --ignored "$@"
