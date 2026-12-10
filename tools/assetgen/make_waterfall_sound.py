#!/usr/bin/env python3
"""Synthesises the waterfall loop into assets/sounds/waterfall.ogg: the sound the blocks that
declare `ambience: "waterfall"` are heard by (docs/reference/content-format.md).

A seamless 8 s loop of falling water: a deep brown rumble where the water lands, a pink roar
of the falling sheet, low-passed so that it does not hiss, and a little spray on top, each
swelling slowly in whole numbers of cycles per loop so that the swell wraps at the seam, where
the noise is crossfaded with equal power.

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output),
entirely original (MIT, like the code).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/make_waterfall_sound.py [output_dir]
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import band, colored, loop_swell, loudness, seam, write_ogg  # noqa: E402


def build_waterfall(rng):
    """Seamless 8 s loop of a waterfall heard from a little way off."""
    d, xf = 8.0, 1.5
    length = d + xf
    rumble = band(colored(rng, length, 2), 35, 260, order=2)
    roar = band(colored(rng, length, 1), 220, 2600, order=2)
    spray = band(colored(rng, length, 1), 2400, 6000, order=2)
    y = (
        rumble * 0.9 * loop_swell(rng, length, d, 0.18, (1, 2, 3))
        + roar * 0.55 * loop_swell(rng, length, d, 0.25, (1, 2, 3, 5))
        + spray * 0.08 * loop_swell(rng, length, d, 0.35, (2, 3, 5))
    )
    y = band(y, high=4500, order=2)
    y = seam(y, d, xf)
    return y * 10 ** ((-22 - loudness(y)) / 20)


if __name__ == "__main__":
    write_ogg("waterfall", build_waterfall)
