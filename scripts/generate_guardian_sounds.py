#!/usr/bin/env python3
"""Makes the voices of the guardians of the dungeons (`generate_guardians.py`) in
data/sounds/mob/, as variations of the voices of the earlier creatures, as
`generate_bestiary_sounds.py` does: each is pitched and sped by a factor, and coloured by a
filter.

Requirements: ffmpeg built with libvorbis.
Usage: python3 scripts/generate_guardian_sounds.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_bestiary_sounds import CALLS, MOB, vary  # noqa: E402

# guardian: (the voice it is made from, its pitch factor, its filter)
VOICES = {
    # a creak of old stone and wood, deep and slow
    "thornwarden": ("stumpling", 0.7, "lowpass=f=4000,aecho=0.6:0.4:50:0.2"),
    # a dry whisper from a tomb, echoing
    "hollow_king": ("hushstalker", 0.85, "highpass=f=250,aecho=0.8:0.7:180:0.4"),
    # a rumble of rock and fire
    "obsidian_sentinel": ("ember_mother", 0.75, "lowpass=f=3000"),
}


def main() -> None:
    for creature, (voice, factor, colour) in VOICES.items():
        for call in CALLS:
            vary(MOB / voice / f"{call}.ogg", MOB / creature / f"{call}.ogg", factor, colour)


if __name__ == "__main__":
    main()
