#!/usr/bin/env bash
# bench.sh [-n RUNS] [-s "SCENARIOS"] [-e LABEL:VAR=VALUE ...] NAME LABEL=BIN [LABEL=BIN ...]
#
# The rim bench (`just bench-rim`): RUNS rounds (3 by default) of every scenario (run.sh; by
# default "M64r M48 M32 J64 N64 H64r") with every binary, the scenarios interleaved and the order
# of the binaries swapped from one round to the next, to spread the machine's noise. Writes each
# run into $BENCH_DIR/runs/NAME/<scenario>_<label>_<round>/ and the summary of all of them into
# $BENCH_DIR/runs/NAME/summary.{json,md} (summarize.py; rerun it on the folder at any time).
#
# A binary is a release client built with the probe: `just bench-build PATH`. For example:
#   just bench-build $BENCH_DIR/bin/client-lot1
#   just bench-rim -n 3 -s "M64r J64 N64" lot1 A=$BENCH_DIR/bin/client-baseline B=$BENCH_DIR/bin/client-lot1
# -e LABEL:VAR=VALUE sets VAR in the game's environment for LABEL's runs (run.sh's RUN_ENV), so
# one binary can be measured with and without a switch:
#   bench.sh -s "N64" -e pad:RUSTCRAFT_PERF_PAD=16 pad nopad=$BIN pad=$BIN
set -u
here=$(cd "$(dirname "$0")" && pwd)
runs=3; scenarios="M64r M48 M32 J64 N64 H64r"
declare -A label_env=()
while getopts n:s:e: opt; do
  case $opt in
    n) runs=$OPTARG ;;
    s) scenarios=$OPTARG ;;
    e) label_env[${OPTARG%%:*}]="${label_env[${OPTARG%%:*}]:-} ${OPTARG#*:}" ;;
    *) exit 2 ;;
  esac
done
shift $((OPTIND - 1))
: "${BENCH_DIR:?set BENCH_DIR to the folder holding base/game and base_nomobs/game}"
name=$1; shift
labels=(); bins=()
for arg in "$@"; do labels+=("${arg%%=*}"); bins+=("${arg#*=}"); done
[ ${#bins[@]} -gt 0 ] || { echo "no binary given" >&2; exit 2; }
for bin in "${bins[@]}"; do [ -x "$bin" ] || { echo "not a binary: $bin" >&2; exit 2; }; done

dir=$BENCH_DIR/runs/$name
mkdir -p "$dir"
for round in $(seq 1 "$runs"); do
  for scenario in $scenarios; do
    count=${#bins[@]}
    for k in $(seq 0 $((count - 1))); do
      # round 1: A B, round 2: B A, ...
      i=$(( round % 2 == 1 ? k : count - 1 - k ))
      RUN_ENV="${label_env[${labels[$i]}]:-}" "$here/run.sh" "$scenario" "${bins[$i]}" "$dir/${scenario}_${labels[$i]}_$round"
    done
  done
done
python3 "$here/summarize.py" "$dir"
