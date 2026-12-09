#!/usr/bin/env python3
"""Makes the voices of the guardians of the dungeons (`generate_guardians.py`) and of the great
structures (`generate_structure_guardians.py`) in
assets/sounds/mob/, as variations of the voices of the earlier creatures, as
`generate_bestiary_sounds.py` does: each is pitched and sped by a factor, and coloured by a
filter.

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_guardian_sounds.py [guardian ...]  (all of them by default)
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_bestiary_sounds import CALLS, MOB, vary  # noqa: E402

# guardian: (the voice it is made from, its pitch factor, its filter)
VOICES = {
    # a creak of old stone and wood, deep and slow
    "thornwarden": ("stumpling", 0.7, "lowpass=f=4000,aecho=0.6:0.4:50:0.2,volume=8dB"),
    # a dry whisper from a tomb, echoing
    "hollow_king": ("hushstalker", 0.85, "highpass=f=250,aecho=0.8:0.7:180:0.4,volume=8dB"),
    # a rumble of rock and fire
    "obsidian_sentinel": ("ember_mother", 0.75, "lowpass=f=3000"),
    # a slow rasp of sand, whispered in a stone hall
    "dunecaller": ("dunelurker", 0.8, "highpass=f=200,aecho=0.8:0.6:140:0.35,volume=6dB"),
    # a grinding of iron, deep and heavy
    "iron_castellan": ("gloomborer", 0.65, "lowpass=f=2500,aecho=0.6:0.3:40:0.2,volume=10dB"),
    # a wet call rolling through water, echoing
    "tidecaller": ("drowner", 0.9, "lowpass=f=5000,aecho=0.8:0.7:220:0.4"),
}


def main() -> None:
    chosen = sys.argv[1:] or list(VOICES)
    for creature in chosen:
        voice, factor, colour = VOICES[creature]
        for call in CALLS:
            vary(MOB / voice / f"{call}.ogg", MOB / creature / f"{call}.ogg", factor, colour)


if __name__ == "__main__":
    main()
