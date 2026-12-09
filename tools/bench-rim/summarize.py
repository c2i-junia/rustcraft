"""summarize.py DIR: the summary of the bench runs in DIR (bench.sh), into DIR/summary.json (each
run, and the mean, min and max of each scenario and binary) and DIR/summary.md (the table).
A run folder is named <scenario>_<label>_<round>."""

import json
import re
import os
import statistics
import sys

# (key, column title, digits)
COLUMNS = [
    ("completed", "got in", 2),
    ("in_game_s", "in game (s)", 1),
    ("frame_mean", "frame mean", 2),
    ("frame_p50", "p50", 2),
    ("frame_p95", "p95", 2),
    ("frame_p99", "p99", 2),
    ("fps", "FPS", 1),
    ("main_mean", "main thread", 2),
    ("render_mean", "render thread", 2),
    ("gpu_frame", "GPU frame", 2),
    ("prepass_gpu", "prepass (early+late)", 2),
    ("opaque_gpu", "opaque pass", 2),
    ("prepass_mprims", "prepass Mprims", 2),
    ("opaque_mprims", "opaque Mprims", 2),
    ("prepass_mverts", "prepass Mvert inv", 2),
    ("opaque_mverts", "opaque Mvert inv", 2),
    ("other_gpu", "GPU outside the listed passes (shadows...)", 2),
    ("vram_mib", "VRAM MiB (GPU max)", 0),
    ("terrain_entities", "terrain entities", 0),
    ("terrain_entities_in_frustum", "of which in frustum", 0),
    ("terrain_entities_away_in_frustum", "of which seen from behind", 0),
    ("meshed_s", "last mesh shown (s)", 1),
    ("server_ms_per_tick", "server ms/tick", 1),
    ("server_tick_p95", "tick run p95", 1),
    ("server_ticks_per_s", "ticks/s", 1),
    ("mob_msgs_per_tick", "mob msgs/tick", 1),
    ("mob_kib_per_tick", "mob KiB/tick", 1),
    ("motion_msgs_per_tick", "of which motion msgs", 1),
    ("motion_kib_per_tick", "motion KiB", 1),
    ("client_mobs", "mobs client", 0),
    ("server_mobs", "mobs server", 0),
    ("server_awake_mobs", "mobs awake", 0),
    ("chunks", "chunks", 0),
    ("reconnects", "reconnects", 1),
    ("channel_exhausted", "channel exhausted", 1),
    ("rss_mib", "RSS MiB", 0),
    ("saved_mobs", "mobs saved", 0),
    ("world_ron_kib", "world.ron KiB", 0),
    ("save_mib", "save MiB", 1),
    ("load1", "load", 1),
]


def run_row(path):
    name = os.path.basename(path)
    scenario, label, round_ = name.rsplit("_", 2)
    row = {"run": name, "scenario": scenario, "label": label, "round": int(round_)}
    with open(os.path.join(path, "load.txt")) as f:
        load = f.read()
    row["load"] = load.strip()
    # the 1, 5 and 15 minute load averages, written "8.38, 9.13" or "8,38, 9,13" by the locale
    loads = re.findall(r"(\d+)[.,](\d+)", load.split("load average:")[1])
    row["load1"], row["load5"], row["load15"] = (float(f"{a}.{b}") for a, b in loads[:3])
    probe = os.path.join(path, "probe.jsonl")
    lines = [json.loads(line) for line in open(probe)] if os.path.exists(probe) else []
    summary = next((line for line in lines if line.get("summary")), None)
    log = open(os.path.join(path, "log.txt"), errors="replace").read()
    # the probe cannot see a drop: the session replaces the client in the same frame
    row["reconnects"] = log.count("connecting to it again")
    row["channel_exhausted"] = log.count("reliable channel memory usage was exhausted")
    # the world played, as it was saved once the game quit (run.sh)
    save = os.path.join(path, "save.txt")
    if os.path.exists(save):
        for line in open(save):
            fields = dict(re.findall(r"(\w+)=(\d+)", line))
            if fields:
                row["saved_mobs"] = int(fields["mobs"])
                row["world_ron_kib"] = int(fields["world_ron"]) / 1024
                row["save_mib"] = int(fields["save"]) / 2**20
    # the whole GPU's memory, every second of the run (nvidia-smi): its peak
    gpu = os.path.join(path, "gpu.csv")
    if os.path.exists(gpu):
        used = [int(m) for m in re.findall(r",\s*(\d+) MiB,", open(gpu).read())]
        if used:
            row["vram_mib"] = max(used)
    if summary is None:
        row["completed"] = 0
        return row
    row["completed"] = int(summary["completed"])
    row["in_game_s"] = summary.get("in_game_at")
    row["join_started_s"] = next((l["join_started_at"] for l in lines if "join_started_at" in l), None)
    if row["in_game_s"] is not None and row["join_started_s"] is not None:
        row["in_game_s"] -= row["join_started_s"]
    for key in ("client_mobs", "server_mobs", "server_awake_mobs", "rss_mib"):
        row[key] = summary.get(key)
    row["chunks"] = summary.get("chunks")
    row["chunks_at_start"] = summary.get("chunks_at_start")
    if not summary["completed"]:
        return row
    frame = summary["frame_ms"]
    row.update(
        frame_mean=frame["mean"], frame_p50=frame["p50"], frame_p95=frame["p95"],
        frame_p99=frame["p99"], frames=frame["n"], fps=1000 / frame["mean"],
        main_mean=summary["main_ms"]["mean"], main_p95=summary["main_ms"]["p95"],
        gpu_frame=(summary.get("gpu_frame_ms") or {}).get("mean"),
    )
    row["render_mean"] = (summary.get("render_total_ms") or {}).get("mean")
    scene = summary.get("scene") or {}
    if scene.get("entities_solid_liquid"):
        row["terrain_entities"] = sum(scene["entities_solid_liquid"])
        row["terrain_entities_in_frustum"] = sum(scene["entities_in_frustum"])
        if scene.get("entities_turned_away"):
            row["terrain_entities_away_in_frustum"] = scene["entities_turned_away"][1]
    # when the last mesh of the join was shown, from the join (1 s lines)
    seconds = [l for l in lines if "meshes_shown" in l and "t" in l]
    if seconds and row["join_started_s"] is not None:
        last = seconds[-1]["meshes_shown"]
        row["meshed_s"] = next(l["t"] for l in seconds if l["meshes_shown"] == last) - row["join_started_s"]
    # the geometry passes (RenderDiagnosticsPlugin): GPU time, primitives out of the clipper and
    # vertex shader invocations, per frame; the late prepass runs only with occlusion culling
    passes = summary.get("passes") or {}

    def pass_sum(names, stat):
        values = [passes.get(f"render/{n}/{stat}") for n in names]
        values = [v for v in values if v is not None]
        return sum(values) if values else None

    prepass, opaque = ["early prepass", "late prepass"], ["main_opaque_pass_3d"]
    listed = [v for k, v in passes.items() if k.endswith("/elapsed_gpu")]
    if row["gpu_frame"] is not None and listed:
        row["other_gpu"] = row["gpu_frame"] - sum(listed)
    row["prepass_gpu"] = pass_sum(prepass, "elapsed_gpu")
    row["opaque_gpu"] = pass_sum(opaque, "elapsed_gpu")
    for key, names in (("prepass", prepass), ("opaque", opaque)):
        prims = pass_sum(names, "clipper_primitives_out")
        verts = pass_sum(names, "vertex_shader_invocations")
        row[f"{key}_mprims"] = prims / 1e6 if prims is not None else None
        row[f"{key}_mverts"] = verts / 1e6 if verts is not None else None
    server = summary.get("server")
    if server:
        row.update(
            server_ms_per_tick=server["work_ms_per_tick"],
            server_tick_mean=server["tick_run_ms"]["mean"],
            server_tick_p95=server["tick_run_ms"]["p95"],
            server_busy=server["busy_fraction"],
            server_ticks_per_s=server["ticks_per_s"],
            mob_msgs_per_tick=server["mob_messages_per_tick"],
            mob_kib_per_tick=server["mob_bytes_per_tick"] / 1024,
            motion_msgs_per_tick=server.get("mob_motion_messages_per_tick", 0),
            motion_kib_per_tick=server.get("mob_motion_bytes_per_tick", 0) / 1024,
        )
    return row


def aggregate(rows):
    groups = {}
    for row in rows:
        groups.setdefault((row["scenario"], row["label"]), []).append(row)
    out = []
    for (scenario, label), group in groups.items():
        agg = {"scenario": scenario, "label": label, "runs": len(group)}
        for key, _, _ in COLUMNS:
            values = [r[key] for r in group if isinstance(r.get(key), (int, float))]
            if values:
                agg[key] = {"mean": statistics.mean(values), "min": min(values), "max": max(values), "n": len(values)}
        out.append(agg)
    return out


def cell(stat, digits):
    if stat is None:
        return "—"
    mean, lo, hi = stat["mean"], stat["min"], stat["max"]
    if stat["n"] == 1 or round(lo, digits) == round(hi, digits):
        return f"{mean:.{digits}f}"
    return f"{mean:.{digits}f} ({lo:.{digits}f}–{hi:.{digits}f})"


def main():
    folder = sys.argv[1]
    runs = sorted(
        os.path.join(folder, d) for d in os.listdir(folder)
        if os.path.isdir(os.path.join(folder, d)) and d.count("_") >= 2
    )
    rows = [run_row(r) for r in runs]
    groups = aggregate(rows)
    order = ["W64", "W64w", "H64r", "M64r", "M48", "M32", "J64", "N64", "G64r", "G64w", "G64s", "G64d"]
    groups.sort(key=lambda g: (order.index(g["scenario"]) if g["scenario"] in order else 99, g["label"]))
    with open(os.path.join(folder, "summary.json"), "w") as f:
        json.dump({"runs": rows, "aggregates": groups}, f, indent=1)
    lines = [
        "Mean of the runs (min–max). Times in ms; \"got in\" is the share of runs whose join got in"
        " and measured; \"in game\" counts from the click on the world.",
        "",
        "| scenario | bin | runs | " + " | ".join(title for _, title, _ in COLUMNS) + " |",
        "|---|---|---|" + "---|" * len(COLUMNS),
    ]
    for g in groups:
        cells = [cell(g.get(key), digits) for key, _, digits in COLUMNS]
        lines.append(f"| {g['scenario']} | {g['label']} | {g['runs']} | " + " | ".join(cells) + " |")
    with open(os.path.join(folder, "summary.md"), "w") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
