#!/usr/bin/env bash
# The plain libraries of the mods and the kit of the network's mini-games, tested natively (never
# in `dev`, which the guests cannot build in), each in the target of its workspace, all at once:
# with the profile `mod-test` (no LTO) of their workspace, in `release` for one without it. Each
# run writes to `<target>/native-test.log`, printed when it fails. `tools/dev/check.sh` and the
# CI's job `native-mods` run it. NATIVE_TEST_JOBS caps the workspaces built at once (4).
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

# Each entry: the target, the manifest and the arguments.
native=(
    # The shaft of the shaft pack
    "target/mods/shaft server/tests/fixtures/packs/shaft/mod/Cargo.toml -p common"
    # The shape of the Abyss
    "target/mods/abyss assets/content/abyss/mod/Cargo.toml -p common"
    # The Pâle and the asteroids of Space
    "target/mods/space assets/content/space/mod/Cargo.toml -p common"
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
    # the target exists once `build-mods.sh` ran; the CI's job `native-mods` does not run it
    mkdir -p "$target"
    CARGO_TARGET_DIR="$target" tools/dev/cargo.sh test --manifest-path "$manifest" "$@" \
        --target x86_64-unknown-linux-gnu "${profile[@]}" >"$target/native-test.log" 2>&1
}
# Cap concurrent native workspace builds so 13 cargo trees don't spike RAM/CPU on a shared box.
native_jobs="${NATIVE_TEST_JOBS:-4}"
echo "test-native-mods: the native tests of ${#native[@]} workspaces (up to $native_jobs at once)"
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
        echo "test-native-mods: the native tests in ${job#*:} failed:" >&2
        cat "${job#*:}/native-test.log" >&2
        failed=1
    fi
done
[ -z "$failed" ]
