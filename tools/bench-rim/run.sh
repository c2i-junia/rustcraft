#!/usr/bin/env bash
# run.sh SCENARIO BIN OUT: one run of the rim bench. Plays BIN (a release client built with the
# probe, `just bench-build`) headless on the real GPU in a fresh copy of a base game folder and
# writes into OUT: probe.jsonl (client/src/perf_probe.rs), log.txt, gpu.csv (nvidia-smi each
# second), load.txt (uptime and memory before the run) and the probe's screenshot.
#
# BENCH_DIR holds the base game folders: base/game (the owner's world "Abyss test", with its mobs)
# and base_nomobs/game (the same with `mobs: {}` in its world.ron). The assets are this
# worktree's assets/ (build the abyss pack first: `just build-mods abyss`).
#
# Scenarios: all at 1280x720, shaders High, minimap on, vsync off (gamescope -r 1000, present
# mode Immediate), camera pinned on the rim looking into the hole.
#   M64r  owner's world, joined at RD 12, raised to 64 2 s in; measured 30 s after joining
#   H64r  M64r at 2000x1045, the owner's window (the headline)
#   M48   owner's world joined directly at RD 48
#   M32   owner's world joined directly at RD 32
#   J64   owner's world joined directly at RD 64: does the join get in, how fast, disconnects
#   N64   the world without mobs at RD 64 (the control)
#   F64   J64 with the mob view raised to 64 chunks (RUSTCRAFT_BENCH_MOB_VIEW, which a binary
#         from before lot 4 ignores): thousands of mobs in view, sent in batches
#   F64u  F64 with one message for each mob, as before the batches (RUSTCRAFT_BENCH_MOB_BATCH=0)
#   W64   a new world (base_new/game: the owner's seed and world type, no chunk yet, the abyss
#         pack of assets/) joined directly at RD 64; measured 90 s after joining, while it is made
#   W64w  W64 with the player taken 16 blocks east every 2 s, 20 times, from 5 s in (320 blocks)
# The terrain views, all in the world without mobs at RD 64 (base_nomobs), like N64:
#   G64r  N64 at 2000x1045: the rim, the GPU headline
#   G64w  facing away from the hole, a wall in front (look 44.3,0): what occlusion culling saves
#   G64s  looking up at the sky (look -135.7,-60): the cost of the draws that show nothing
#   G64d  looking down the shaft (look -135.7,50): the Abyss walls
# The fast flight, in base_fly/game (a copy of the owner's world "BBB", where they fly fast):
#   FL32  joined at RD 32, flown with the keys (RUSTCRAFT_PERF_FLY): creative, up to 150 high,
#         then forward sprinting at 40 blocks a second for 45 s, mostly over land not made yet;
#         measured from 12 s in for 40 s, with the performance report on (its .txt and .json
#         kept in perf-reports/)
#   DV32  BBB at RD 32, taken over the centre of its Abyss (/locate abyss: -6 80 -1094, open
#         down to its lake at -253) and dived straight down to -235 and up to 150 for 55 s,
#         looking down: the owner's dive of the report 2026-12-03_18-15-26
#   FL32z FL32 diving and climbing between 100 and 200 high all the while (56 blocks a second):
#         the layers of chunks under the player come and go, the heaviest stream of chunks
# RUN_ENV="VAR=VALUE ..." adds variables to the game's environment (bench.sh -e).
# Each run also writes save.txt: the size of world.ron, of the whole save and the mobs it holds,
# after the game quit (and saved).
set -u
here=$(cd "$(dirname "$0")" && pwd)
WT=$(cd "$here/../.." && pwd)
scenario=$1; bin=$(realpath "$2"); out=$3
: "${BENCH_DIR:?set BENCH_DIR to the folder holding base/game and base_nomobs/game}"

base=base; rd=64; join_rd=; w=1280; h=720; settle=30; measure=20; deadline=; secs=150
mob_view=; mob_batch=; walk=; world=; look=-135.7,13; report=; fly=; tp=
case $scenario in
  M64r) join_rd=12 ;;
  H64r) join_rd=12; w=2000; h=1045 ;;
  M48) rd=48 ;;
  M32) rd=32 ;;
  J64) deadline=150; secs=170 ;;
  N64) base=base_nomobs ;;
  F64) deadline=150; secs=170; mob_view=64 ;;
  F64u) deadline=150; secs=170; mob_view=64; mob_batch=0 ;;
  W64) base=base_new; world=W64; settle=90; deadline=200; secs=230 ;;
  W64w) base=base_new; world=W64; settle=90; deadline=200; secs=230; walk=20,16,2 ;;
  G64r) base=base_nomobs; w=2000; h=1045 ;;
  G64w) base=base_nomobs; look=44.3,0 ;;
  G64s) base=base_nomobs; look=-135.7,-60 ;;
  G64d) base=base_nomobs; look=-135.7,50 ;;
  FL32) base=base_fly; world=BBB; rd=32; settle=12; measure=40; secs=120; fly=45; look=90,10
    report=1 ;;
  FL32z) base=base_fly; world=BBB; rd=32; settle=12; measure=40; secs=120; fly=45,100,200
    look=90,10; report=1 ;;
  # perf/main-offload: the owner's world BBB, still or loading, and dives into its Abyss
  ST32) base=base_fly; world=BBB; rd=32; settle=40; measure=20; secs=110; look=90,10; report=1 ;;
  LD32) base=base_new; world=BBB; rd=32; settle=60; measure=10; secs=110; look=90,10; report=1 ;;
  DV32) base=base_fly; world=BBB; rd=32; settle=12; measure=50; secs=120; fly=55,-235,150,0
    tp=-5.5,150,-1093.5; look=0,60; report=1 ;;
  *) echo "unknown scenario $scenario" >&2; exit 2 ;;
esac

rm -rf "$out"; mkdir -p "$out"
cp -a --reflink=auto "$BENCH_DIR/$base/game" "$out/game"
cat > "$out/game/video.ron" <<V
(render_distance: ${join_rd:-$rd}, clouds: Fancy, biome_blend: 2, smooth_lighting: true, brightness: 0.5, shadows: true, effects: true, shaders: High)
V
sed -i "s/minimap: Off/minimap: On/" "$out/game/interface.ron"
{ LC_ALL=C uptime; free -g | grep -E 'Mem|Swap'; } > "$out/load.txt"

nvidia-smi --query-gpu=timestamp,utilization.gpu,memory.used,clocks.gr --format=csv,noheader -lms 1000 > "$out/gpu.csv" &
smi=$!
cd "$WT"
# The binary finds the assets through CARGO_MANIFEST_DIR when it is not run by cargo: without
# it, it logs a missing font 60 times a second, which costs about 5 ms a frame.
setsid gamescope --backend headless -W $w -H $h -w $w -h $h -r 1000 -- env -u WAYLAND_DISPLAY \
  RUSTCRAFT_SILENT=1 CARGO_MANIFEST_DIR="$WT/client" \
  RUSTCRAFT_PERF="$out/probe.jsonl" RUSTCRAFT_WINDOW=${w}x${h} RUSTCRAFT_PERF_LOOK=$look \
  RUSTCRAFT_PERF_RD=$rd RUSTCRAFT_PERF_SETTLE=$settle RUSTCRAFT_PERF_MEASURE=$measure \
  ${deadline:+RUSTCRAFT_PERF_DEADLINE=$deadline} \
  ${walk:+RUSTCRAFT_PERF_WALK=$walk} ${world:+RUSTCRAFT_PERF_WORLD=$world} \
  ${report:+RUSTCRAFT_PERF_REPORT=1} ${fly:+RUSTCRAFT_PERF_FLY=$fly} ${tp:+RUSTCRAFT_PERF_TP=$tp} ${mob_view:+RUSTCRAFT_BENCH_MOB_VIEW=$mob_view} ${mob_batch:+RUSTCRAFT_BENCH_MOB_BATCH=$mob_batch} \
  ${RUN_ENV:-} \
  taskset -c "${CPUSET:-0-15}" "$bin" --game-folder-path "$out/game" --assets-folder-path "$WT/assets" \
  > "$out/log.txt" 2>&1 &
leader=$!
python3 "$here/threads.py" "$out/game" "$out/threads.jsonl" 2>/dev/null &
# killed by group, as tools/dev/headless.sh does: a bare timeout leaves the game running
( sleep "$secs"; kill -TERM -- "-$leader" 2>/dev/null; sleep 5; kill -KILL -- "-$leader" 2>/dev/null ) &
reaper=$!
wait $leader; status=$?
kill $reaper 2>/dev/null; kill -KILL -- "-$leader" 2>/dev/null; kill $smi 2>/dev/null
for save in "$out/game/saves"/*/; do
  echo "$(basename "$save") world_ron=$(stat -c %s "$save/world.ron") save=$(du -sb "$save" | cut -f1) mobs=$(grep -c '^            kind:' "$save/world.ron")"
done > "$out/save.txt"
[ -d "$out/game/perf-reports" ] && mv "$out/game/perf-reports" "$out/perf-reports"
rm -rf "$out/game"
echo "$scenario $(basename "$out"): exit $status"
