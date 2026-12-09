#!/usr/bin/env python3
"""threads_summary.py RUN_DIR [FROM TO]: from RUN_DIR/threads.jsonl (threads.py), the CPU of
each group of threads in cores (1.0 = one core busy all the time), mean over the seconds FROM..TO
(default all), the busiest thread of each group, and the whole process. Study/parallelism."""

import collections
import json
import re
import sys

run = sys.argv[1]
lo = float(sys.argv[2]) if len(sys.argv) > 2 else 0
hi = float(sys.argv[3]) if len(sys.argv) > 3 else 1e9


def group(name):
    name = re.sub(r"\s*\(?\d+\)?$", "", name)
    name = re.sub(r"[-_ ]?\d+$", "", name)
    return name or "?"


lines = [json.loads(l) for l in open(f"{run}/threads.jsonl")]
lines = [l for l in lines if lo <= l["t"] <= hi]
n = len(lines)
groups = collections.defaultdict(float)
members = collections.defaultdict(set)
per_thread = collections.defaultdict(float)
names = {}
peak = collections.defaultdict(float)
total = []
for l in lines:
    s = 0
    for tid, (name, ms) in l["threads"].items():
        g = group(name)
        groups[g] += ms
        members[g].add(tid)
        per_thread[tid] += ms
        names[tid] = name
        peak[tid] = max(peak[tid], ms)
        s += ms
    total.append(s / 1000)
print(f"{run}: {n} s, process {sum(total)/max(n,1):.2f} cores mean, {max(total, default=0):.2f} max")
for g, ms in sorted(groups.items(), key=lambda kv: -kv[1]):
    if ms / max(n, 1) < 5:
        continue
    tids = members[g]
    busiest = max(tids, key=lambda t: per_thread[t])
    print(
        f"  {ms/max(n,1)/1000:5.2f} cores  {g:34s} {len(tids):3d} thr  busiest {names[busiest]!r} "
        f"{per_thread[busiest]/max(n,1)/10:5.1f} % (peak {peak[busiest]/10:5.1f} %)"
    )
