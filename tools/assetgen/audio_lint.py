#!/usr/bin/env python3
"""Checks every sound and piece of music in assets/ against the families of `sound_master.py`.

A file fails when its true peak is above its family's ceiling, or when more than -8 dB of its
energy (about 16 %) is in 2-5 kHz, where the ear is the most sensitive, unless it is set under
its family's target by `sound_master.harshness_drop` of the excess: a tone that is itself in
that band (a chitter, a chime) cannot be filtered out of it, only played softer. The files are
decoded by ffmpeg.

Requirements: numpy, scipy, ffmpeg.
Usage: python3 tools/assetgen/audio_lint.py [--tsv FILE] [PREFIX ...]
  PREFIX   only the files under assets/ whose path starts with it (`sounds/mob/`)
  --tsv    also writes every measure: path, family, loudest 100 ms, integrated (LUFS), true
           peak (dBTP), share of 2-5 kHz and above 6 kHz (dB)
"""

import subprocess
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sound_master import PRESENCE_LIMIT, SR, band_share, family_of, harshness_drop, high_share, integrated, level, momentary_max, true_peak  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "assets"
# The encoder moves the loudness of a file by a few tenths of a dB
LOUDNESS_TOLERANCE = 0.5


def decode(path):
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-nostdin", "-i", str(path), "-f", "f32le", "-ar", str(SR), "-"],
        capture_output=True,
        check=True,
    ).stdout
    channels = int(
        subprocess.run(
            ["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries", "stream=channels", "-of", "csv=p=0", str(path)],
            capture_output=True,
            check=True,
            text=True,
        ).stdout.strip()
    )
    x = np.frombuffer(raw, dtype=np.float32).astype(np.float64)
    return x.reshape(-1, channels).T


def master_name(rel):
    """The name `sound_master` knows a file by: `mob/gnawer/cry1`, `music/day1`."""
    stem = rel.with_suffix("").as_posix()
    return stem.removeprefix("sounds/")


def main():
    args = sys.argv[1:]
    tsv = None
    if "--tsv" in args:
        i = args.index("--tsv")
        tsv = Path(args[i + 1])
        del args[i : i + 2]
    prefixes = args or [""]
    files = sorted(p for p in DATA.glob("**/*.ogg") if "target" not in p.parts)
    files = [p for p in files if p.relative_to(DATA).as_posix().startswith(tuple(prefixes))]
    rows, failures = [], []
    for path in files:
        rel = path.relative_to(DATA)
        name = master_name(rel)
        family = family_of(name)
        x = decode(path)
        tp = true_peak(x)
        share = band_share(x)
        row = (rel.as_posix(), family.name, momentary_max(x), integrated(x), tp, share, high_share(x))
        rows.append(row)
        if tp > family.ceiling:
            failures.append(f"{rel}: true peak {tp:.1f} dBTP above the {family.ceiling:.0f} dBTP of the {family.name}")
        if share > PRESENCE_LIMIT:
            highest = family.target - harshness_drop(share) + LOUDNESS_TOLERANCE
            loud = level(x, family)
            if not family.presence or loud > highest:
                failures.append(
                    f"{rel}: {share:.1f} dB of its energy in 2-5 kHz (limit {PRESENCE_LIMIT:.0f} dB),"
                    f" and {loud:.1f} LUFS, above the {highest:.1f} it would be allowed at"
                )
    if tsv:
        with open(tsv, "w") as out:
            out.write("path\tfamily\tmomentary_max\tintegrated\ttrue_peak\tshare_2k5k\tshare_6k\n")
            for row in rows:
                out.write("\t".join([row[0], row[1]] + [f"{v:.2f}" for v in row[2:]]) + "\n")
    for line in failures:
        print(line)
    print(f"{len(files)} files, {len(failures)} problems")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
