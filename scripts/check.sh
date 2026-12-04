#!/usr/bin/env bash
# The checks of the repository, run by `just check` and `just test-fast`.
#
#   scripts/check.sh [--force]   fmt check, clippy -D warnings (of the root workspace, of the
#                                SDK of the mods and of the packs' mods), the native tests
#                                of the Abyss's shaft and the whole test suite (`just test`).
#   scripts/check.sh test-fast   the test suite without the e2e tests.
#
# `check` remembers the tree it last passed on: the tree of the working directory, untracked
# files included and ignored ones left out, is stored in `target/.check-passed` after a
# successful run. When the tree has not changed, the next run returns at once. `--force` (or
# FORCE=1) skips that memo. A failing run stores nothing.
#
# The test suite runs under a lock shared by every worktree of the machine, so that two
# suites never compete for the CPU.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

lock="${XDG_RUNTIME_DIR:-/tmp}/rustcraft-tests.lock"

# Runs a command once no other test suite is running.
run_tests() {
    (
        if ! flock -n 9; then
            echo "check: waiting for another test run to finish (lock $lock)"
            flock 9
        fi
        "$@"
    ) 9>"$lock"
}

if [ "${1:-}" = "test-fast" ]; then
    scripts/build-mods.sh
    run_tests cargo test --workspace -- --skip e2e::
    exit 0
fi

force="${FORCE:-}"
if [ "${1:-}" = "--force" ]; then
    force=1
fi

# The tree of the working directory, computed in a temporary index so that the real one is
# left alone.
index="$(mktemp -u)"
trap 'rm -f "$index"' EXIT
tree="$(GIT_INDEX_FILE="$index" git add -A && GIT_INDEX_FILE="$index" git write-tree)"

memo="${CARGO_TARGET_DIR:-target}/.check-passed"
if [ -z "$force" ] && [ -f "$memo" ] && [ "$(cat "$memo")" = "$tree" ]; then
    echo "check: already passed for tree $tree"
    exit 0
fi

cargo fmt --all -- --check
# The SDK and the mods of the packs, which the root workspace leaves out: built for wasm only,
# each in the target of its pack, as `build-mods.sh` does: the packs' crates of the same name and
# path in their workspaces (`common`) have the same hash, and one would link against the other's.
scripts/build-mods.sh
for manifest in crates/modapi/Cargo.toml crates/minigame-kit/Cargo.toml \
    data/content/*/mod/Cargo.toml data/network/*/mod/Cargo.toml \
    server/tests/fixtures/packs/*/mod/Cargo.toml; do
    [ -f "$manifest" ] || continue
    echo "check: fmt and clippy of $manifest"
    case "$manifest" in
        crates/modapi/*) target=target/mods/modapi ;;
        crates/minigame-kit/*) target=target/mods/minigame-kit ;;
        data/network/*) target="target/mods/network-$(basename "$(dirname "$(dirname "$manifest")")")" ;;
        *) target="target/mods/$(basename "$(dirname "$(dirname "$manifest")")")" ;;
    esac
    CARGO_TARGET_DIR="$target" cargo fmt --manifest-path "$manifest" --all -- --check
    CARGO_TARGET_DIR="$target" cargo clippy --manifest-path "$manifest" \
        --target wasm32-wasip2 --release -- -D warnings
done
# The shaft of the shaft pack, a plain library of its mods, tested natively (never in `dev`, which the
# guests cannot build in)
CARGO_TARGET_DIR=target/mods/shaft cargo test --manifest-path server/tests/fixtures/packs/shaft/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The shape of the Abyss, the plain library of its mods, tested natively in the same way
CARGO_TARGET_DIR=target/mods/abyss cargo test --manifest-path data/content/abyss/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The map, the hazards, the modifiers and the scoring of Collapse, the plain library of its mods,
# likewise
CARGO_TARGET_DIR=target/mods/network-floor cargo test --manifest-path data/network/floor/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The layouts of The Maze, their jumps checked against the player's physics, likewise
CARGO_TARGET_DIR=target/mods/network-course cargo test --manifest-path data/network/course/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The map of the network's lobby, the plain library of its mods, tested natively in the same way
CARGO_TARGET_DIR=target/mods/network-lobby cargo test --manifest-path data/network/lobby/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The map, the kits, the knock back and the rules of play of The Cage, likewise
CARGO_TARGET_DIR=target/mods/network-arena cargo test --manifest-path data/network/arena/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The plots, the models and the scoring of Replica, likewise
CARGO_TARGET_DIR=target/mods/network-replica cargo test --manifest-path data/network/replica/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The platform, the walls and their holes, the waves and the scoring of The Wall, likewise
CARGO_TARGET_DIR=target/mods/network-wall cargo test --manifest-path data/network/wall/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The field, its line and its border, the arrows and the scoring of Firebrand, likewise
CARGO_TARGET_DIR=target/mods/network-firebrand cargo test --manifest-path data/network/firebrand/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The map, the ground and its count, the balls and their splashes and the scoring of The Front,
# likewise
CARGO_TARGET_DIR=target/mods/network-front cargo test --manifest-path data/network/front/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The map, the goals, the corridor and its zones, the starts and the scoring of The Pass, likewise
CARGO_TARGET_DIR=target/mods/network-pass cargo test --manifest-path data/network/pass/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The circuits, their forks, gaps and boosters, the stands, the look and the scoring of Rail
# Rush, likewise
CARGO_TARGET_DIR=target/mods/network-rail cargo test --manifest-path data/network/rail/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The corridor, its traps and their cycles, the gallery, the roles and the scoring of Trapline,
# likewise
CARGO_TARGET_DIR=target/mods/network-trapline cargo test --manifest-path data/network/trapline/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The camp and the five levels of The Descent, their pickups and pads, the ember, the loot and
# the revives, likewise
CARGO_TARGET_DIR=target/mods/network-descent cargo test --manifest-path data/network/descent/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The map and its saved file, the bases, their beds, forges and stalls, the modes, the timeline,
# the shop, the throws and the scoring of Bed Wars, likewise
CARGO_TARGET_DIR=target/mods/network-bedwars cargo test --manifest-path data/network/bedwars/mod/Cargo.toml \
    -p common --target x86_64-unknown-linux-gnu --release
# The kit of the network's mini-games, its rounds played natively against a fake host
CARGO_TARGET_DIR=target/mods/minigame-kit cargo test --manifest-path crates/minigame-kit/Cargo.toml \
    --target x86_64-unknown-linux-gnu --release
cargo clippy --workspace --all-targets -- -D warnings
# The sums of the perf viewer (tools/perf-viewer/), under node
node --test tools/perf-viewer/

run_tests just test

mkdir -p "$(dirname "$memo")"
echo "$tree" >"$memo"
