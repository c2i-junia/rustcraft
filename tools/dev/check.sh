#!/usr/bin/env bash
# The checks of the repository, run by `just check` and `just test-fast`.
#
#   tools/dev/check.sh [--force]   fmt check, clippy -D warnings (of the root workspace, of the
#                                SDK of the mods and of the packs' mods), the native tests
#                                of the Abyss's shaft and the whole test suite (`just test`).
#   tools/dev/check.sh test-fast   the test suite without the e2e tests.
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
    tools/dev/build-mods.sh
    # the server's integration tests through their own runner (`test-server-it.sh`)
    run_tests bash -c 'status=0
        tools/dev/cargo.sh test --workspace --exclude server -- --skip e2e:: || status=1
        tools/dev/cargo.sh test -p server --lib --bins || status=1
        tools/dev/test-server-it.sh || status=1
        exit $status'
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
tools/dev/build-mods.sh
for manifest in crates/modapi/Cargo.toml crates/minigame-kit/Cargo.toml \
    crates/habitants/Cargo.toml assets/content/*/mod/Cargo.toml games/*/mod/Cargo.toml \
    server/tests/fixtures/packs/*/mod/Cargo.toml; do
    [ -f "$manifest" ] || continue
    echo "check: fmt and clippy of $manifest"
    case "$manifest" in
        crates/modapi/*) target=target/mods/modapi ;;
        crates/minigame-kit/*) target=target/mods/minigame-kit ;;
        crates/habitants/*) target=target/mods/habitants ;;
        games/*) target="target/mods/network-$(basename "$(dirname "$(dirname "$manifest")")")" ;;
        *) target="target/mods/$(basename "$(dirname "$(dirname "$manifest")")")" ;;
    esac
    CARGO_TARGET_DIR="$target" cargo fmt --manifest-path "$manifest" --all -- --check
    CARGO_TARGET_DIR="$target" tools/dev/cargo.sh clippy --manifest-path "$manifest" \
        --target wasm32-wasip2 --release -- -D warnings
done
# The plain libraries of the mods and the kit of the network's mini-games, tested natively (never
# in `dev`, which the guests cannot build in), each in the target of its workspace, all at once:
# with the profile `mod-test` (no LTO) of their workspace, in `release` for one without it. Each
# run writes to `<target>/native-test.log`, printed when it fails. Each entry: the target, the
# manifest and the arguments.
native=(
    # The shaft of the shaft pack
    "target/mods/shaft server/tests/fixtures/packs/shaft/mod/Cargo.toml -p common"
    # The shape of the Abyss
    "target/mods/abyss assets/content/abyss/mod/Cargo.toml -p common"
    # The map, the hazards, the modifiers and the scoring of Collapse
    "target/mods/network-floor games/floor/mod/Cargo.toml -p common"
    # The layouts of The Maze, their jumps checked against the player's physics
    "target/mods/network-course games/course/mod/Cargo.toml -p common"
    # The chambers of The Chambers, each move flown with the player's physics
    "target/mods/network-chambers games/chambers/mod/Cargo.toml -p common"
    # The circuits of La Ligne Rouge, their gaps and chains flown with the player's physics
    "target/mods/network-redline games/redline/mod/Cargo.toml -p common"
    # The map of the network's lobby
    "target/mods/network-lobby games/lobby/mod/Cargo.toml -p common"
    # The map, the kits, the knock back and the rules of play of The Cage
    "target/mods/network-arena games/arena/mod/Cargo.toml -p common"
    # The plots, the models and the scoring of Replica
    "target/mods/network-replica games/replica/mod/Cargo.toml -p common"
    # The platform, the walls and their holes, the waves and the scoring of The Wall
    "target/mods/network-wall games/wall/mod/Cargo.toml -p common"
    # The shaft, its strata, the slam and the combo, the ceiling and the scoring of The Pit
    "target/mods/network-pit games/pit/mod/Cargo.toml -p common"
    # The map, the goals, the corridor and its zones, the starts and the scoring of The Pass
    "target/mods/network-pass games/pass/mod/Cargo.toml -p common"
    # The course of The Skyway, its modules and their saved files, the kit of each checkpoint
    "target/mods/network-skyway games/skyway/mod/Cargo.toml -p common"
    # The stadium, the kick-offs, the goals, the touches and the scoring of The Orb
    "target/mods/network-orb games/orb/mod/Cargo.toml -p common"
    # The arena, the crystals and their spots, the clock, the overload, the scoring and the medals
    # of Overload
    "target/mods/network-overload games/overload/mod/Cargo.toml -p common"
    # The room of The Room Without Up, its weightless zone, its starts and the scoring
    "target/mods/network-weightless games/weightless/mod/Cargo.toml -p common"
    # The cube of Vertigo, its crystals and the ways between its faces, the combo and the medals
    "target/mods/network-vertigo games/vertigo/mod/Cargo.toml -p common"
    # The camp and the five levels of The Descent, their pickups and pads, the ember, the loot and
    # the revives
    "target/mods/network-descent games/descent/mod/Cargo.toml -p common"
    # The map and its saved file, the bases, their beds, forges and stalls, the modes, the
    # timeline, the shop, the throws and the scoring of Bed Wars
    "target/mods/network-bedwars games/bedwars/mod/Cargo.toml -p common"
    # The map of Skyblock and its saved file, the islands, their generators, zones and stalls,
    # the forge's table of ores, the shop and the island level
    "target/mods/network-skyblock games/skyblock/mod/Cargo.toml -p common"
    # The arena of Bombercraft, its blasts and chains, its power-ups, its sudden death, the waves of
    # its arcade and the scoring
    "target/mods/network-bombercraft games/bombercraft/mod/Cargo.toml -p common"
    # The kit of the network's mini-games, its rounds played against a fake host
    "target/mods/minigame-kit crates/minigame-kit/Cargo.toml"
    # The habitants: their personas, presence, mood and speech, and the guardrails of their lines
    "target/mods/habitants crates/habitants/Cargo.toml"
)
# Runs the native tests of the workspace `$2` in the target folder `$1`, with the arguments after.
native_test() {
    local target="$1" manifest="$2"
    shift 2
    local profile=(--release)
    if grep -q '^\[profile\.mod-test\]' "$manifest"; then
        profile=(--profile mod-test)
    fi
    CARGO_TARGET_DIR="$target" tools/dev/cargo.sh test --manifest-path "$manifest" "$@" \
        --target x86_64-unknown-linux-gnu "${profile[@]}" >"$target/native-test.log" 2>&1
}
# Cap concurrent native workspace builds so 13 cargo trees don't spike RAM/CPU on a shared box.
native_jobs="${NATIVE_TEST_JOBS:-4}"
echo "check: the native tests of ${#native[@]} workspaces (up to $native_jobs at once)"
jobs=()
running=0
for entry in "${native[@]}"; do
    while [ "$running" -ge "$native_jobs" ]; do
        wait -n 2>/dev/null || true
        running=$((running - 1))
    done
    read -r target manifest args <<<"$entry"
    native_test "$target" "$manifest" $args &
    jobs+=("$!:$target")
    running=$((running + 1))
done
failed=
for job in "${jobs[@]}"; do
    if ! wait "${job%%:*}"; then
        echo "check: the native tests in ${job#*:} failed:" >&2
        cat "${job#*:}/native-test.log" >&2
        failed=1
    fi
done
[ -z "$failed" ]
tools/dev/cargo.sh clippy --workspace --all-targets -- -D warnings
# The sums of the perf viewer (tools/perf-viewer/), under node
node --test tools/perf-viewer/

run_tests just test

mkdir -p "$(dirname "$memo")"
echo "$tree" >"$memo"
