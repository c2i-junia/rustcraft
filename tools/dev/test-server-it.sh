#!/usr/bin/env bash
# The integration tests of the server: one binary, `server/tests/it.rs`, whose tests must not
# share a process with those of another file. cargo-nextest runs each in a process of its own,
# many at once; without it, `cargo test` runs the binary once per file, one after the other
# (about 110 s instead of 45). Install it with `cargo install cargo-nextest --locked`.
#
# Tests at once under nextest: 16 by default (one per core of the machine's share), fewer when
# other suites run beside them (`just test`: 8), as each starts servers and its waits time out
# under too much load.
set -u
export NEXTEST_TEST_THREADS="${NEXTEST_TEST_THREADS:-16}"
if cargo nextest --version >/dev/null 2>&1; then
    exec "$(dirname "$0")/cargo.sh" nextest run -p server --test it --no-fail-fast --cargo-quiet
fi
echo "test-server-it: cargo-nextest is not installed, the files run one after the other" >&2
exec "$(dirname "$0")/cargo.sh" test -p server --test it
