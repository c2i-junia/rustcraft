#!/usr/bin/env python3
"""Makes the voices of the hostiles of the biomes (`generate_bestiary.py`) in assets/sounds/mob/,
as variations of the voices of the earlier creatures (themselves synthesised by
`generate_sounds.py` and `generate_feature_sounds.py`): each is pitched and sped by a factor,
and coloured by a filter, so that it sounds of a piece with the others and is still its own.
Then it is mastered as every generated sound is (`sound_master.py`).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_bestiary_sounds.py
"""

import subprocess
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sound_master import master  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
MOB = ROOT / "assets" / "sounds" / "mob"
RATE = 44100

# creature: (the voice it is made from, its pitch factor, its filter)
VOICES = {
    # a dry rasp of sand
    "dunelurker": ("slagcrawler", 1.15, "highpass=f=300,lowpass=f=7000"),
    # a quick chitter
    "snatchling": ("gnawer", 1.35, "highpass=f=400"),
    # a low, cold huff
    "rimeback": ("drowner", 0.8, "lowpass=f=5000,aecho=0.6:0.4:60:0.25,volume=10dB"),
    # wet, quick, hissing
    "brinefang": ("drowner", 1.25, "highpass=f=200"),
    # a deep grinding
    "gloomborer": ("roller", 0.75, "lowpass=f=3500"),
    # a hollow, far-away keen
    "hushstalker": ("gust_owl", 0.7, "aecho=0.7:0.6:120:0.35,lowpass=f=4500,volume=8dB"),
}
CALLS = ("cry1", "cry2", "approach", "attack", "hurt")


def vary(source: Path, out: Path, factor: float, colour: str) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    # a voice slowed down or echoing would outlast 3 s: it fades out and stops at 2.9 s
    chain = (f"asetrate={round(RATE * factor)},aresample={RATE},{colour},"
             "afade=t=out:st=2.6:d=0.3,atrim=end=2.9")
    raw = subprocess.run(
        ["ffmpeg", "-loglevel", "error", "-nostdin", "-i", str(source), "-af", chain,
         "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"],
        capture_output=True, check=True,
    ).stdout
    x = master(out.relative_to(MOB.parent).with_suffix("").as_posix(), np.frombuffer(raw, dtype=np.float32))
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "f32le", "-ar", str(RATE), "-ac", "1", "-i", "-",
         "-c:a", "libvorbis", "-q:a", "4", str(out)],
        input=np.clip(x, -1, 1).astype(np.float32).tobytes(), check=True,
    )
    print(f"wrote {out.relative_to(ROOT)}")


def main() -> None:
    for creature, (voice, factor, colour) in VOICES.items():
        for call in CALLS:
            vary(MOB / voice / f"{call}.ogg", MOB / creature / f"{call}.ogg", factor, colour)
    # the frost shard whistles as it flies: a crystal chime pitched up
    vary(MOB / "shardling" / "cry1.ogg", MOB / "frost_shard" / "cry1.ogg", 1.3, "highpass=f=800")


if __name__ == "__main__":
    main()
