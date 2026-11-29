#!/usr/bin/env bash
S=/tmp/claude-1000/-home-user-Code-rustcraft/f206f136-9297-4ab1-8331-984e52d05edd/scratchpad/perf
export MEASURE=15 EXTRA_ENV="RUSTCRAFT_PERF_STABLE=10"
r() { name=$1; shift; env "$@" $S/run.sh $name 300 > /dev/null 2>&1; echo "done $name"; }
r mob_rd32_2 RD=32
r mob_rd32_raise_2 RD=32 JOIN_RD=12
r mob_rd32_3 RD=32
r mob_rd32_raise_3 RD=32 JOIN_RD=12
r mob_rd16_2 RD=16
r mob_rd48_2 RD=48
r mob_rd64_raise_2 RD=64 JOIN_RD=12
r mob_rd64_raise_nominimap RD=64 JOIN_RD=12 MINIMAP=Off
