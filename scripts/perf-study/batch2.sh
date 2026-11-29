#!/usr/bin/env bash
# The owner's world as saved (8004 mobs), rim view; then a chrome trace of the mob-free RD 64.
S=/tmp/claude-1000/-home-user-Code-rustcraft/f206f136-9297-4ab1-8331-984e52d05edd/scratchpad/perf
export MEASURE=15 EXTRA_ENV="RUSTCRAFT_PERF_STABLE=10"
r() { name=$1; shift; env "$@" $S/run.sh $name 300 > /dev/null 2>&1; echo "done $name"; }
r mob_rd16 RD=16
r mob_rd32 RD=32
r mob_rd48 RD=48
r mob_rd64_raise RD=64 JOIN_RD=12
r mob_rd32_raise RD=32 JOIN_RD=12
cd /home/user/Code/rustcraft/study-perf
r trace_nm64 BASE=base_nomobs RD=64 BIN=$S/bin/client-trace
mv /home/user/Code/rustcraft/study-perf/trace-*.json /home/user/Code/rustcraft/study-perf-traces/trace_nm64.json
r trace_mob16 RD=16 BIN=$S/bin/client-trace
mv /home/user/Code/rustcraft/study-perf/trace-*.json /home/user/Code/rustcraft/study-perf-traces/trace_mob16.json
