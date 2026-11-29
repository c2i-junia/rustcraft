#!/usr/bin/env bash
# Terrain-only matrix (mobs removed from the world), rim view looking into the abyss.
S=/tmp/claude-1000/-home-user-Code-rustcraft/f206f136-9297-4ab1-8331-984e52d05edd/scratchpad/perf
export BASE=base_nomobs MEASURE=15 EXTRA_ENV="RUSTCRAFT_PERF_STABLE=10"
r() { name=$1; shift; env "$@" $S/run.sh $name 420 > /dev/null 2>&1; echo "done $name"; }
r nm_rd16 RD=16
r nm_rd32 RD=32
r nm_rd48 RD=48
r nm_rd64 RD=64
r nm_rd64_noshadow RD=64 SHADOWS=false
r nm_rd64_shOff RD=64 SHADERS=Off
r nm_rd64_b RD=64
r nm_rd64_shLow RD=64 SHADERS=Low
r nm_rd64_shMed RD=64 SHADERS=Medium
r nm_rd64_noclouds RD=64 CLOUDS=Off
r nm_rd64_c RD=64
r nm_rd64_noliquid RD=64 EXTRA_ENV="RUSTCRAFT_PERF_STABLE=10 RUSTCRAFT_PERF_HIDE=liquid"
r nm_rd64_nosolid RD=64 EXTRA_ENV="RUSTCRAFT_PERF_STABLE=10 RUSTCRAFT_PERF_HIDE=solid"
r nm_rd64_640 RD=64 W=640 H=360
r nm_rd64_2000 RD=64 W=2000 H=1045
r nm_rd64_noeffects RD=64 EFFECTS=false
r nm_rd64_ref RD=64 LOOK=44.3,13
r nm_rd64_up RD=64 LOOK=-135.7,-60
r nm_rd64_d RD=64
