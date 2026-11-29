#!/usr/bin/env sh

just create-game-folders build-mods || exit 1

# RUST_BACKTRACE=1 \
RUST_LOG=server=debug,server=debug,shared=debug,warn \
cargo run \
--package server \
--bin server \
-- \
--port 8000 \
--game-folder-path $PWD/appdata/server
