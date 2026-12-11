#!/usr/bin/env bash
# What the CI would refuse first, checked before a push in a minute or two: the tests the diff
# adds that freeze the content (tools/dev/test-hygiene.sh, "Writing tests" in AGENTS.md), the
# formatting of the root workspace and of the hub (under a second each), then clippy on what
# changed since origin/main. `just prepush` runs it; `just install-hooks` makes git run it before each push
# (skipped by `git push --no-verify`).
#
# Clippy runs on the root workspace when a crate of it changed (shared, server, client, crates/,
# Cargo.*, .cargo/), with `cargo check` of the browser's build (`tools/dev/web-build.sh --check`,
# web/play/README.md; not for a change of server/ alone, which it does not build) and of
# Android's where the NDK is (`tools/dev/android.sh check`,
# android/README.md), and on the hub's when hub/ changed; a change of assets/, games/ or docs/
# only needs the formatting. PREPUSH_RUNNER, when set, prefixes the cargo commands (a wrapper
# that queues or limits the builds of a machine, for instance).
set -euo pipefail
cd "$(dirname "$0")/../.."

runner=()
[ -n "${PREPUSH_RUNNER:-}" ] && read -r -a runner <<< "$PREPUSH_RUNNER"

base=$(git merge-base HEAD origin/main 2>/dev/null || git rev-parse HEAD)
changed=$( { git diff --name-only "$base"; git diff --name-only --cached; git ls-files --others --exclude-standard; } | sort -u)

failed=0
step() { echo "prepush: $1" >&2; }

step "test hygiene"
tools/dev/test-hygiene.sh "$base" || failed=1

step "cargo fmt --check (root)"
cargo fmt --all -- --check || { failed=1; echo "prepush: run cargo fmt --all" >&2; }
if [ -d hub ]; then
    step "cargo fmt --check (hub)"
    (cd hub && cargo fmt --check) || { failed=1; echo "prepush: run cargo fmt in hub/" >&2; }
fi

if grep -qE '^(shared|server|client|crates)/|^Cargo\.(toml|lock)$|^\.cargo/|^rust-toolchain\.toml$' <<< "$changed"; then
    step "cargo clippy (root workspace)"
    "${runner[@]}" tools/dev/cargo.sh clippy --workspace --all-targets --quiet -- -D warnings || failed=1
    # the browser's build is the client alone: a change of server/ only leaves it as it was
    if grep -qE '^(shared|client|crates)/|^Cargo\.(toml|lock)$|^\.cargo/|^rust-toolchain\.toml$' <<< "$changed"; then
        step "cargo check for the browser (wasm32)"
        if rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown; then
            "${runner[@]}" tools/dev/web-build.sh --check --quiet || failed=1
        else
            echo "prepush: rustup target add wasm32-unknown-unknown, for the browser's build" >&2
            failed=1
        fi
    fi
    step "cargo check for Android (arm64)"
    "${runner[@]}" tools/dev/android.sh check --quiet --optional || failed=1
fi
if grep -qE '^hub/.*\.(rs|toml)$|^hub/Cargo\.lock$' <<< "$changed"; then
    step "cargo clippy (hub)"
    (cd hub && "${runner[@]}" ../tools/dev/cargo.sh clippy --workspace --all-targets --quiet -- -D warnings) || failed=1
fi

if [ "$failed" -ne 0 ]; then
    echo "prepush: refused; fix the above, or push with --no-verify" >&2
    exit 1
fi
step "ok"
