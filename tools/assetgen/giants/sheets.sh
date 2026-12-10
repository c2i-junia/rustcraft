#!/usr/bin/env bash
# Renders the model sheet of each named giant and a contact sheet of them:
#   tools/assetgen/giants/sheets.sh OUTDIR NAME...
set -euo pipefail
out=$1; shift
mkdir -p "$out"
for n in "$@"; do
    taskset -c 6-7 blender -b --factory-startup -t 2 -P "$(dirname "$0")/shots.py" -- sheet "$n" "$out/sheet_$n.png" 640 640 24 2>&1 | grep -E "Error|Traceback|wrote" || true
done
montage $(printf "$out/sheet_%s.png " "$@") -tile x1 -geometry 480x480+4+4 "$out/contact.png"
