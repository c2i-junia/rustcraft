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
# The plain libraries of the mods and the kit of the network's mini-games, tested natively
# (tools/dev/test-native-mods.sh, which the CI's job `native-mods` runs too).
tools/dev/test-native-mods.sh
tools/dev/cargo.sh clippy --workspace --all-targets -- -D warnings
# The sums of the perf viewer (tools/perf-viewer/), under node
node --test tools/perf-viewer/

run_tests just test

mkdir -p "$(dirname "$memo")"
echo "$tree" >"$memo"
