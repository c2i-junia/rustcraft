#!/usr/bin/env python3
"""Masters the few sounds no generator makes, as every generated one is (`sound_master.py`).

Their source is the file as it was committed before the sounds were first mastered
(`SOURCE`), read from git: running this again gives the same sound, never one mastered twice.
A new sound without a generator gets a line in `UNSOURCED` and a run of this script.

Requirements: numpy, scipy, git, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/master_unsourced.py
"""

import subprocess
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sound_master import SR, master  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SOURCE = "fcd233cf"
UNSOURCED = [
    "abyss/seal_open",
    "mob/glass_moth/cry1",
    "mob/glass_moth/cry2",
    "mob/glass_moth/hurt",
    "tnt/explode",
    "tnt/fuse",
]


def main():
    for name in UNSOURCED:
        rel = f"assets/sounds/{name}.ogg"
        source = subprocess.run(["git", "-C", str(ROOT), "show", f"{SOURCE}:{rel}"], capture_output=True, check=True).stdout
        probe = subprocess.run(
            ["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries", "stream=channels", "-of", "csv=p=0", "-"],
            input=source, capture_output=True, check=True,
        )
        channels = int(probe.stdout.decode().strip())
        raw = subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-nostdin", "-i", "-", "-ar", str(SR), "-f", "f32le", "-"],
            input=source, capture_output=True, check=True,
        ).stdout
        x = np.frombuffer(raw, dtype=np.float32).reshape(-1, channels).T
        y = master(name, x if channels > 1 else x[0])
        y = np.atleast_2d(np.clip(y, -1, 1)).T.astype(np.float32)
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-f", "f32le", "-ar", str(SR), "-ac", str(channels), "-i", "-",
             "-c:a", "libvorbis", "-q:a", "5", str(ROOT / rel)],
            input=y.tobytes(), check=True,
        )
        print(rel)


if __name__ == "__main__":
    main()
