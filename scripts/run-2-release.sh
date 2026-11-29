#!/usr/bin/env sh

just create-game-folders build-mods || exit 1

RUST_LOG=client=info \
cargo run \
--release \
--bin client \
-- \
--game-folder-path $PWD/appdata/client-2 \
--assets-folder-path $PWD/data \
--player-name PlayerTwo
