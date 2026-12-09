#!/usr/bin/env python3
"""offload.py RUNS_DIR [FROM TO]: the before/after table of perf/main-offload. Each run folder of
RUNS_DIR is named <scenario>_<label>_<round> (bench-rim/run.sh) and holds the performance report
of the run (perf-reports/*.json). Its frames are read from FROM to TO seconds after the game
began (default 8 to 58: the flight or the dive), and for each scenario and label it prints the
median over the rounds of:

- the frames: p50, p95, p99, the longest, and how many took over 33.3 and 50 ms (hitches);
- the main thread: its mean per frame, and its longest;
- the systems of the main thread this work moves or splits, ms per frame and their longest frame
  (the most any second saw in one call);
- the timed zones of the meshing on the main thread.

With --runs it prints each run too."""

import collections
import glob
import json
import os
import statistics
import sys

SYSTEMS = {
    "world_render": "client::world::rendering::render::world_render_system",
    "poll_net": "client::network::setup::poll_network_messages",
    "clouds": "client::world::clouds::rebuild_clouds_system",
    "minimap_chunks": "client::ui::hud::minimap::follow_the_world",
    "held_areas": "client::portal::held::track_held_areas",
    "minimap_draw": "client::ui::hud::minimap::draw_minimap",
}
ZONES = [
    "client.meshing.requests",
    "client.meshing.requests.loads",
    "client.meshing.requests.ready",
    "client.meshing.reshade",
    "client.meshing.start",
    "client.meshing.show",
    "client.chunks.unload",
    "client.chunks.insert",
]


def percentile(values, p):
    if not values:
        return float("nan")
    values = sorted(values)
    k = (len(values) - 1) * p / 100
    lo = int(k)
    hi = min(lo + 1, len(values) - 1)
    return values[lo] + (values[hi] - values[lo]) * (k - lo)


def read_run(path, lo, hi):
    reports = sorted(glob.glob(os.path.join(path, "perf-reports", "*.json")))
    if not reports:
        return None
    d = json.load(open(reports[-1]))
    names = d["names"]
    index = {name: i for i, name in enumerate(names)}
    seconds = [s for s in d["seconds"] if s.get("in_game")]
    if not seconds:
        return None
    start = seconds[0]["t"]
    window = [s for s in seconds if lo <= s["t"] - start < hi]
    cols = d["frame_columns"]
    t_col, frame_col, main_col = cols.index("t"), cols.index("frame"), cols.index("main")
    frames = [f for f in d["frames"] if lo <= f[t_col] - start < hi]
    durations = [f[frame_col] for f in frames]
    mains = [f[main_col] for f in frames]
    n = len(frames)
    row = {
        "frames": n,
        "p50": percentile(durations, 50),
        "p95": percentile(durations, 95),
        "p99": percentile(durations, 99),
        "max": max(durations, default=float("nan")),
        "over33": sum(x > 1000 / 30 for x in durations),
        "over50": sum(x > 50 for x in durations),
        "main_mean": statistics.mean(mains) if mains else float("nan"),
        "main_max": max(mains, default=float("nan")),
        "chunks_s": statistics.mean(s.get("chunks_received", 0) for s in window) if window else 0,
    }
    # each second: [name index, total ms, calls, longest call ms]
    def summed(key, wanted):
        total, longest = 0.0, 0.0
        for s in window:
            for i, ms, _calls, top in s.get(key, []):
                if i == wanted:
                    total += ms
                    longest = max(longest, top)
        return total / max(n, 1), longest

    for short, name in SYSTEMS.items():
        mean, longest = summed("systems", index.get(name, -1))
        row[f"{short}_ms"] = mean
        row[f"{short}_max"] = longest
    for zone in ZONES:
        mean, longest = summed("zones", index.get(zone, -1))
        row[f"{zone}_ms"] = mean
        row[f"{zone}_max"] = longest
    return row


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    each = "--runs" in sys.argv
    runs_dir = args[0]
    lo = float(args[1]) if len(args) > 1 else 8
    hi = float(args[2]) if len(args) > 2 else 58
    groups = collections.defaultdict(list)
    for path in sorted(glob.glob(os.path.join(runs_dir, "*_*_*"))):
        if not os.path.isdir(path):
            continue
        scenario, label, _round = os.path.basename(path).rsplit("_", 2)
        row = read_run(path, lo, hi)
        if row is None:
            print(f"{os.path.basename(path)}: no report", file=sys.stderr)
            continue
        groups[(scenario, label)].append((os.path.basename(path), row))
    keys = ["frames", "p50", "p95", "p99", "max", "over33", "over50", "main_mean", "main_max",
            "chunks_s"]
    keys += [f"{s}_{m}" for s in SYSTEMS for m in ("ms", "max")]
    keys += [f"{z}_{m}" for z in ZONES for m in ("ms", "max")]
    labels = sorted({label for _, label in groups})
    for scenario in sorted({s for s, _ in groups}):
        print(f"\n## {scenario} (median of the rounds; frames {lo:g}-{hi:g} s after the game began)\n")
        present = [l for l in labels if (scenario, l) in groups]
        print("| measure | " + " | ".join(f"{l} (n={len(groups[(scenario, l)])})" for l in present) + " |")
        print("|---|" + "---|" * len(present))
        for key in keys:
            cells = []
            for label in present:
                values = [row[key] for _, row in groups[(scenario, label)]]
                cells.append(f"{statistics.median(values):.2f}")
            print(f"| {key} | " + " | ".join(cells) + " |")
        if each:
            for label in present:
                for name, row in groups[(scenario, label)]:
                    print(name, " ".join(f"{k}={row[k]:.2f}" for k in keys[:10]),
                          f"world_render={row['world_render_ms']:.2f}/{row['world_render_max']:.1f}",
                          f"poll_net={row['poll_net_ms']:.2f}/{row['poll_net_max']:.1f}")


if __name__ == "__main__":
    main()
