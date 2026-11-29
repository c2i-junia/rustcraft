#!/usr/bin/env bash
# run.sh NAME SECONDS  — env: RD, SHADOWS, SHADERS, CLOUDS, EFFECTS, W, H, plus RUSTCRAFT_* passthrough
set -u
S=/tmp/claude-1000/-home-user-Code-rustcraft/f206f136-9297-4ab1-8331-984e52d05edd/scratchpad/perf
WT=/home/user/Code/rustcraft/study-perf
name=$1; secs=$2
dir=$S/runs/$name; rm -rf "$dir"; mkdir -p "$dir"
cp -a --reflink=auto $S/${BASE:-base}/game "$dir/game"
[ -n "${MINIMAP:-}" ] && sed -i "s/minimap: On/minimap: $MINIMAP/" "$dir/game/interface.ron"
cat > "$dir/game/video.ron" <<V
(render_distance: ${JOIN_RD:-${RD:-64}}, clouds: ${CLOUDS:-Fancy}, biome_blend: 2, smooth_lighting: true, brightness: 0.5, shadows: ${SHADOWS:-true}, effects: ${EFFECTS:-true}, shaders: ${SHADERS:-High})
V
GS_OPTS=${GS_OPTS:--r 1000}
W=${W:-1280}; H=${H:-720}
nvidia-smi --query-gpu=timestamp,utilization.gpu,memory.used,clocks.gr --format=csv,noheader -lms 1000 > "$dir/gpu.csv" &
smi=$!
cd $WT
setsid gamescope --backend headless -W $W -H $H -w $W -h $H ${GS_OPTS:-} -- env -u WAYLAND_DISPLAY RUSTCRAFT_SILENT=1 CARGO_MANIFEST_DIR=$WT/client \
  RUSTCRAFT_PERF="$dir/probe.jsonl" RUSTCRAFT_WINDOW=${W}x${H} RUSTCRAFT_PERF_LOOK=${LOOK:--135.7,13} RUSTCRAFT_PERF_MEASURE=${MEASURE:-20} RUSTCRAFT_PERF_RD=${RD:-64} ${EXTRA_ENV:-} \
  taskset -c 0-15 ${BIN:-$S/bin/client-probe} --game-folder-path "$dir/game" --assets-folder-path $WT/data > "$dir/log.txt" 2>&1 &
leader=$!
( sleep "$secs"; kill -TERM -- "-$leader" 2>/dev/null; sleep 5; kill -KILL -- "-$leader" 2>/dev/null ) &
reaper=$!
wait $leader; st=$?
kill $reaper 2>/dev/null; kill -KILL -- "-$leader" 2>/dev/null; kill $smi
rm -rf "$dir/game/saves"
echo "exit $st"; grep -c . "$dir/probe.jsonl"; grep summary "$dir/probe.jsonl" | head -c 3000
