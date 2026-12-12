#!/usr/bin/env python3
"""Synthesises the beds of the biomes into assets/sounds/ambient/: the loops heard all around in a
biome whose look names them (`ambience: Some("ambient/birds|ambient/crickets")`,
docs/reference/content-format.md). The wind over the bare lands is `ambient/wind`
(`generate_sounds.py`).

- `ambient/birds`, 30 s: a wood by day. Four birds, each with a song of its own (a fluted phrase, a
  falling cascade, two notes see-sawing, a low coo), call now and then from near and far over a
  faint stir of leaves.
- `ambient/crickets`, 12 s: a meadow at night. Crickets chirp in short trains, each at its own pitch
  and pace, over the thin trill of those far off and a little night air.

Every call is laid on a circle as long as the loop, its echo with it, and every pace has a whole
number of chirps per loop: the loops close without a seam.

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output),
entirely original (MIT, like the code).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/make_biome_beds.py [output_dir]
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import SR, band, colored, loop_swell, loudness, n_of, outdoors, seam, t_axis, write_ogg  # noqa: E402


def lay(loop, part, at):
    """Adds `part` to `loop` from `at` seconds on, around its end."""
    np.add.at(loop, (np.arange(len(part)) + n_of(at)) % len(loop), part)


def note(d, f0, f1, bend=0.0, breath=0.08):
    """A whistled note gliding from `f0` to `f1` Hz in `d` seconds, arched by `bend` of its
    pitch, with a little of its octave."""
    t = np.linspace(0, 1, n_of(d))
    f = (f0 + (f1 - f0) * t) * (1 + bend * np.sin(np.pi * t))
    phase = 2 * np.pi * np.cumsum(f) / SR
    return (np.sin(phase) + breath * np.sin(2 * phase)) * np.sin(np.pi * t) ** 0.7


def phrase(notes):
    """The notes `(start, gain, samples)` one after the other."""
    out = np.zeros(max(n_of(at) + len(x) for at, _, x in notes))
    for at, gain, x in notes:
        out[n_of(at) : n_of(at) + len(x)] += gain * x
    return out


def fluted(rng):
    """A slow fluted phrase of four to six notes, as a blackbird's."""
    notes, at = [], 0.0
    for _ in range(rng.integers(4, 7)):
        d, f = rng.uniform(0.14, 0.34), rng.uniform(1500, 2400)
        notes.append((at, rng.uniform(0.7, 1.0), note(d, f, f * rng.uniform(0.85, 1.2), rng.uniform(-0.05, 0.08))))
        at += d + rng.uniform(0.03, 0.12)
    return phrase(notes)


def cascade(rng):
    """Quick notes falling, slower and slower, as a willow warbler's."""
    notes, at, f, d = [], 0.0, rng.uniform(3300, 3700), 0.07
    for i in range(rng.integers(10, 14)):
        notes.append((at, min(0.4 + 0.1 * i, 1.0), note(d, f * 1.12, f * 0.94)))
        at += d + 0.035
        f, d = f * rng.uniform(0.94, 0.975), d * 1.05
    return phrase(notes)


def see_saw(rng):
    """Two notes see-sawing, as a great tit's."""
    high, low = rng.uniform(2900, 3300), rng.uniform(2200, 2500)
    return phrase([(i * 0.15, 1.0 if i % 2 else 0.8, note(0.12, *((low, low) if i % 2 else (high, high * 0.97)))) for i in range(2 * rng.integers(3, 6))])


def coo(rng):
    """Five low soft coos, as a wood pigeon's."""
    f, notes, at = rng.uniform(430, 480), [], 0.0
    for d, gain in ((0.22, 0.6), (0.5, 1.0), (0.4, 0.9), (0.2, 0.6), (0.26, 0.7)):
        notes.append((at, gain, note(d, f * 0.96, f, 0.06, 0.15)))
        at += d + 0.09
    return phrase(notes)


def build_birds(rng):
    """Seamless 30 s loop of birds calling in a wood."""
    d, xf = 30.0, 2.0
    loop = np.zeros(n_of(d))
    # (song, how many times a loop, how loud)
    for song, times, gain in ((fluted, 4, 1.0), (cascade, 3, 0.55), (see_saw, 4, 0.5), (coo, 3, 0.9)):
        for i in range(times):
            near = rng.uniform(0.25, 1.0)
            # farther off, softer, duller and deeper in the wood
            x = band(song(rng), high=2500 + 5000 * near)
            x = outdoors(rng, np.concatenate([x, np.zeros(n_of(1.0))]), 0.2 + 0.5 * (1 - near))
            lay(loop, x * gain * near, (i + rng.uniform(0.1, 0.9)) * d / times)
    length = d + xf
    leaves = band(colored(rng, length, 1), 500, 3200) * loop_swell(rng, length, d, 0.6, (1, 2, 3, 5))
    loop += seam(leaves, d, xf) * 0.1
    return loop * 10 ** ((-27 - loudness(loop)) / 20)


def build_crickets(rng):
    """Seamless 12 s loop of crickets in the grass at night."""
    d, xf = 12.0, 1.5
    loop = np.zeros(n_of(d))
    for _ in range(7):
        f, near = rng.uniform(2300, 3600), rng.uniform(0.15, 1.0) ** 1.5
        pulses, beat = rng.integers(3, 6), rng.uniform(0.022, 0.03)
        chirps, start = rng.integers(14, 27), rng.uniform(0, d)
        for i in range(chirps):
            if rng.random() < 0.15:
                continue
            x = phrase([(k * beat, 0.6 + 0.4 * k / pulses, note(beat * 0.8, f, f * 0.985, 0, 0.04)) for k in range(pulses)])
            lay(loop, x * near * rng.uniform(0.8, 1.0), start + i * d / chirps)
    # Those far off, trilling without a stop: whole numbers of cycles and of beats a loop
    t = t_axis(d)
    for f in (2710, 2985, 3140):
        trill = 0.5 + 0.5 * np.sin(2 * np.pi * round(rng.uniform(30, 40) * d) * t / d)
        loop += 0.05 * np.sin(2 * np.pi * round(f * d) * t / d) * trill * loop_swell(rng, d, d, 0.5, (1, 2, 3))
    length = d + xf
    air = band(colored(rng, length, 1), 120, 900) * loop_swell(rng, length, d, 0.4)
    loop += seam(air, d, xf) * 0.12
    return loop * 10 ** ((-28 - loudness(loop)) / 20)


if __name__ == "__main__":
    write_ogg("ambient/birds", build_birds)
    write_ogg("ambient/crickets", build_crickets)
