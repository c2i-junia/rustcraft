#!/bin/sh
# Cargo, through cargo-gc when it is installed (`cargo install cargo-gc --locked`,
# https://github.com/leostera/cargo-gc): after each command, it removes from `target/` the builds
# no recent command used (an older Cargo.lock, toolchain, features or flags), which plain Cargo
# keeps for good. On 2026-12-07, 207 GiB of a 237 GiB `target/` were such builds. Without it,
# plain Cargo. The Justfile and the scripts build, test and lint through this; `cargo run` stays
# plain, so that a game run keeps its terminal.
#
#   tools/dev/cargo.sh test -p server --lib
if command -v cargo-gc >/dev/null 2>&1; then
    exec cargo gc "$@"
fi
exec cargo "$@"
