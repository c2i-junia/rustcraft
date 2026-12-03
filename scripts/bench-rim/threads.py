#!/usr/bin/env python3
"""threads.py MATCH OUT: samples, every second, the CPU time of each thread of the process whose
command line holds MATCH, into OUT (one JSON line per second: {"t": seconds since the process was
found, "threads": {tid: [name, cpu ms over the second]}}). Ends when the process does.
Study of the parallelism (study/parallelism): which threads work, and how much."""

import json
import os
import sys
import time

match, out = sys.argv[1], sys.argv[2]
tick = os.sysconf("SC_CLK_TCK")


def find():
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                cmd = f.read().replace(b"\0", b" ").decode(errors="replace")
        except OSError:
            continue
        if match in cmd and "threads.py" not in cmd and "gamescope" not in cmd and "taskset" not in cmd.split()[0]:
            return pid
    return None


def sample(pid):
    threads = {}
    for tid in os.listdir(f"/proc/{pid}/task"):
        try:
            with open(f"/proc/{pid}/task/{tid}/stat") as f:
                stat = f.read()
        except OSError:
            continue
        name = stat[stat.index("(") + 1 : stat.rindex(")")]
        fields = stat[stat.rindex(")") + 2 :].split()
        threads[tid] = (name, int(fields[11]) + int(fields[12]))
    return threads


deadline = time.time() + 60
pid = None
while pid is None and time.time() < deadline:
    pid = find()
    time.sleep(0.2)
if pid is None:
    sys.exit("no process matches")
start = time.time()
before = sample(pid)
with open(out, "w") as f:
    while os.path.exists(f"/proc/{pid}"):
        time.sleep(1.0)
        try:
            now = sample(pid)
        except OSError:
            break
        line = {
            tid: [name, (ticks - before.get(tid, (name, 0))[1]) * 1000 / tick]
            for tid, (name, ticks) in now.items()
        }
        f.write(json.dumps({"t": round(time.time() - start, 2), "threads": line}) + "\n")
        f.flush()
        before = now
