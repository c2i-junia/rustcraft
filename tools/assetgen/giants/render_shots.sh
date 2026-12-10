#!/usr/bin/env bash
# Renders the named shots and a contact sheet of them:
#   tools/assetgen/giants/render_shots.sh OUTDIR W H SAMPLES NAME...
set -uo pipefail
out=$1 w=$2 h=$3 samples=$4; shift 4
mkdir -p "$out"
for n in "$@"; do
    taskset -c 6-7 blender -b --factory-startup -t 2 -P "$(dirname "$0")/shots.py" -- shot "$n" "$out/$n.png" "$w" "$h" "$samples" \
        > "$out/$n.log" 2>&1
    grep -E "Error|Traceback|wrote" "$out/$n.log" | head -3
done
montage $(printf "$out/%s.png " "$@") -tile 3x -geometry 640x360+3+3 "$out/contact_shots.png"
