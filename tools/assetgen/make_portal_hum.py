#!/usr/bin/env python3
"""Synthesises the hum of the portal films into assets/sounds/portal/hum.ogg: the low drone heard
near a film of light of a mod (`scenery`, client/src/scenery/films.rs).

A seamless 6 s loop: a deep drone of a fundamental and its fifth, each doubled a little off so
that they beat slowly, a soft choir of higher partials swelling in and out, and a breath of
band-passed air. Every partial has a whole number of cycles in the loop, so the tones wrap at the
seam by themselves; the air is crossfaded there with equal power.

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output),
entirely original (MIT, like the code).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/make_portal_hum.py [output_dir]
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import band, colored, loop_swell, loudness, seam, t_axis, write_ogg  # noqa: E402


def build_portal_hum(rng):
    """Seamless 6 s loop of a portal humming softly."""
    d, xf = 6.0, 1.5
    t = t_axis(d)

    def tone(cycles, gain):
        # a whole number of cycles in the loop: it wraps at the seam
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    # 55 Hz and its fifth, each with a twin a third or half a hertz off: a slow beat
    drone = tone(330, 1.0) + tone(333, 0.7) + tone(495, 0.55) + tone(497, 0.4) + tone(660, 0.35)
    choir = sum(
        tone(cycles, 0.08) * loop_swell(rng, d, d, 0.8, (1, 2, 3))
        for cycles in (1320, 1983, 2640, 3963)
    )
    air = band(colored(rng, d + xf, 1), 250, 1400, order=2)
    air = seam(air * loop_swell(rng, d + xf, d, 0.4, (1, 2, 3)), d, xf)
    y = drone * loop_swell(rng, d, d, 0.15, (1, 2)) + choir + air * 0.12
    return y * 10 ** ((-26 - loudness(y)) / 20)


if __name__ == "__main__":
    write_ogg("portal/hum", build_portal_hum)
