#!/usr/bin/env bash
# Takes the panorama of the main menu again from the game (#209, #231): the six blurred faces of
# `assets/graphics/panorama/`, seen from the air over the south edge of Le Brasier, the lobby of the
# official network, in its golden morning (the Heart and its monument, the ring of islets, the
# sea of clouds), by the e2e test `e2e::panorama` (where the point and the blur are set;
# `PANORAMA_EYE=x,y,z` tries another point, in the coordinates of the lobby, without a build). The
# test opens the lobby from the bench, so its mods must be built first (`just build-mods`). Like
# every e2e test it opens no window. It draws on the GPU (`BENCH_GPU=1`), with the shaders the
# players have at first: lavapipe takes too long to enter the world with them. The sharp pictures
# are left in `target/ui-snapshots/panorama/` to look at. Look at the faces before committing them.
#
#   tools/dev/panorama.sh                                  # on the GPU, the default shaders
#   BENCH_GPU= PANORAMA_SHADERS=off tools/dev/panorama.sh  # on lavapipe, without the shaders
set -eu
cd "$(dirname "$0")/../.."
if [ -n "${BENCH_GPU-1}" ]; then gpu=(BENCH_GPU=1); else gpu=(-u BENCH_GPU); fi
exec env "${gpu[@]}" tools/dev/cargo.sh test -p client --lib -- e2e::panorama::render_the_panorama --ignored "$@"
