#!/usr/bin/env python3
"""Procedurally generates the sounds of the photo camera into assets/sounds/camera/:
the shutter (a mirror slap then the curtain, two close clicks over a faint spring ring), the film
advance lever (a ratchet of small clicks that speeds up, then a soft spring return), the camera
raised to the eye (leather and cloth rustling, a faint plastic tick at the end) and lowered again
(softer, no tick), one detent of the lens ring (a tiny dull tick, played for every focal step), the
click of the film selector dial (a little brighter), a print coming out of an instant camera (a
short motor whirr, paper sliding out, a soft flap), and the refused shot (a muted clunk and a tiny
rattle of a locked shutter).

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output), so
that they sound of a piece with the others; every sound is synthesised here, entirely original
(MIT, like the code). Clicks are short noise transients over damped inharmonic modes, cloth and
leather filtered noise, the motor a buzzing tone with a few harmonics.

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_camera_sounds.py [output_dir] [--only PREFIX]
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import (
    band,
    colored,
    env,
    finish,
    grains,
    mix,
    modes,
    SR,
    n_of,
    place_at,
    t_axis,
    thump,
    white,
    write_ogg,
)

# --- shared voices ----------------------------------------------------------


def click(rng, d, f0, tau, bright=0.4, body=0.0, low=2500, high=9000):
    """A small mechanical click: a noise transient over a few damped inharmonic modes."""
    spec = [(f0 * r, tau / r**0.5, a) for r, a in ((1.0, 1.0), (1.83, 0.5), (2.9, 0.3))]
    ring = modes(rng, d, spec, 0.03)
    tick = band(white(rng, d), low, high) * env(d, 0.0002, 0.0007)
    out = ring * 0.6 + tick * bright
    if body:
        out = out + thump(rng, d, 220, 100, 0.01) * body
    return out


def ratchet_clicks(rng, d, times, f_low, f_high):
    """A row of small clicks at `times`, each one a little different."""
    parts = [place_at(d, click(rng, 0.05, rng.uniform(f_low, f_high), 0.004, 0.3) * rng.uniform(0.6, 1.0), t) for t in times]
    return mix(np.zeros(n_of(d)), *parts)


def cloth(rng, d, swells, low, high):
    """Leather or cloth moving: filtered noise in swells, swells = [(time, length, gain), ...]."""
    out = np.zeros(n_of(d))
    for t, length, gain in swells:
        x = band(colored(rng, length, 1), low, high) * np.sin(np.pi * t_axis(length) / length) ** 2
        out += place_at(d, x * gain, t)
    return out


# --- builds -----------------------------------------------------------------


def build_shutter(rng):
    """The mirror slaps up, then the curtain runs: two clicks 50 ms apart over a spring ring."""
    d = 0.28
    slap = click(rng, d, 1500, 0.006, 0.35, body=0.9)
    spring = modes(rng, d, [(1180, 0.07, 0.35), (2650, 0.04, 0.2), (4300, 0.02, 0.08)], 0.02)
    curtain = click(rng, d, 2300, 0.004, 0.5, body=0.15)
    curtain_whisk = band(colored(rng, 0.03, 1), 2500, 7000) * env(0.03, 0.002, 0.008) * 0.25
    x = mix(
        slap,
        place_at(d, spring, 0.004) * 0.5,
        place_at(d, curtain * 0.75, 0.052),
        place_at(d, curtain_whisk, 0.034),
        place_at(d, spring * 0.5, 0.054),
    )
    return finish(band(x, high=9500), -22)


def build_advance(rng):
    """A ratchet of eight clicks that speed up, then a soft spring return."""
    d = 0.37
    # Gaps shrink from 48 ms to 20 ms
    times = np.cumsum([0.0] + list(np.linspace(0.048, 0.02, 7)))
    ratchet = ratchet_clicks(rng, d, times, 1700, 2600)
    drag = band(colored(rng, d, 1), 900, 3500) * env(d, 0.004, 0.09) * 0.05
    back = 0.27
    spring = modes(rng, d, [(900, 0.05, 0.3), (1950, 0.03, 0.15)], 0.02)
    stop = click(rng, d, 1200, 0.008, 0.2, body=0.5)
    x = mix(ratchet, drag, place_at(d, spring, back) * 0.5, place_at(d, stop, back) * 0.6)
    return finish(band(x, high=9000), -25)


def build_raise(rng):
    """Leather and cloth lifted, with a faint plastic tick at the end."""
    d = 0.34
    x = cloth(rng, d, [(0.0, 0.2, 1.0), (0.12, 0.18, 0.8)], 500, 3200)
    tick = click(rng, 0.05, 2100, 0.003, 0.4) * 0.25
    return finish(mix(x, place_at(d, tick, 0.27)), -30)


def build_lower(rng):
    """The same, softer, with no tick."""
    d = 0.27
    x = cloth(rng, d, [(0.0, 0.26, 0.8)], 400, 2600)
    return finish(x, -32)


def build_zoom(rng):
    """One detent of the lens ring: a tiny dull tick."""
    d = 0.06
    tock = modes(rng, d, [(780, 0.011, 1.0), (1500, 0.006, 0.3)], 0.0)
    tick = band(white(rng, d), 1500, 5000) * env(d, 0.0002, 0.0007)
    return finish(band(tock + tick * 0.12, high=5500), -30)


def build_film(rng):
    """A selector dial clicking into place, a little brighter than the lens ring."""
    d = 0.1
    tock = modes(rng, d, [(1450, 0.016, 1.0), (2900, 0.008, 0.35), (620, 0.02, 0.4)], 0.0)
    tick = band(white(rng, d), 2200, 8000) * env(d, 0.0002, 0.0012)
    return finish(band(tock + tick * 0.2, high=8000), -28)


def build_print(rng):
    """A motor whirrs, the print slides out, and a soft flap ends it."""
    d = 0.9
    t = t_axis(d)
    run = 0.62
    # The motor spins up, holds, and winds down
    swell = np.clip(t / 0.06, 0, 1) * np.clip((run - t) / 0.12, 0, 1) * (t < run)
    f = 150 + 40 * swell
    phase = 2 * np.pi * np.cumsum(f) / SR
    motor = sum(np.sin(h * phase) / h**0.8 for h in (1, 2, 3, 5)) * swell
    motor *= 1 + 0.25 * np.sin(2 * np.pi * 38 * t)
    gears = grains(rng, d, swell * 700.0, 1500, 5000, (0.0002, 0.0008), 0.4) * 0.05
    paper = band(colored(rng, d, 1), 1200, 5000) * swell * (0.7 + 0.3 * np.sin(2 * np.pi * 9 * t)) * np.clip((t - 0.1) / 0.1, 0, 1)
    flap = band(colored(rng, 0.2, 1), 600, 3500) * env(0.2, 0.004, 0.035)
    thud = thump(rng, 0.1, 140, 80, 0.015, 0.3)
    x = band(motor, 80, 2500) * 0.45 + gears + paper * 0.25
    x = mix(x, place_at(d, flap * 0.5 + place_at(0.2, thud, 0.0), 0.66))
    return finish(x, -27)


def build_refused(rng):
    """A muted clunk of a locked shutter with a tiny rattle."""
    d = 0.2
    thud = thump(rng, d, 170, 75, 0.03, 1.0)
    dull = band(colored(rng, d, 2), high=900) * env(d, 0.001, 0.02) * 0.6
    rattle = grains(rng, d, env(d, 0.01, 0.05) * 350.0, 800, 3200, (0.0004, 0.0015), 0.5, bands=3) * 0.05
    knock = modes(rng, d, [(520, 0.02, 0.4), (1150, 0.012, 0.2)], 0.02)
    x = mix(thud, dull, knock * 0.5, place_at(d, rattle, 0.0))
    return finish(band(x, high=2500), -26)


def main():
    write_ogg("camera/shutter", build_shutter)
    write_ogg("camera/advance", build_advance)
    write_ogg("camera/raise", build_raise)
    write_ogg("camera/lower", build_lower)
    write_ogg("camera/zoom", build_zoom)
    write_ogg("camera/film", build_film)
    write_ogg("camera/print", build_print)
    write_ogg("camera/refused", build_refused)


if __name__ == "__main__":
    main()
