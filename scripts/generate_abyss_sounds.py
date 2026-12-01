#!/usr/bin/env python3
"""Synthesises the voices of the creatures of the precipice of the Abyss pack
(`generate_abyss_creatures.py`) into data/sounds/mob/<name>/cry1.ogg, cry2.ogg and hurt.ogg, with
the primitives of `generate_sounds.py` (a glottal buzz through vowel formants, banks of damped
modes, filtered noise, its loudness normalisation): the Strata Wyvern's low rasping call, la
Vieille's, lower and longer, the Rock Swift's high chirp and the Parasol's soft glassy chime. Every
sound has a fixed seed of its own; all are our own designs (MIT).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 scripts/generate_abyss_sounds.py
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate_sounds as g  # noqa: E402
from generate_sounds import (  # noqa: E402
    VOWEL_A, VOWEL_O, band, colored, curve, env, finish, formants, glottal, hurt_of, mix,
    modes, n_of, place_at, sweep, t_axis, vibrato, vowel, white,
)


def over_the_void(rng, x, delay=0.38, wet=0.22):
    """The call comes back faintly from the far wall of the shaft, darker."""
    d = len(x) / g.SR + delay + 0.6
    echo = band(np.concatenate([x, np.zeros(n_of(0.6))]), 200, 2500) * wet
    return g.outdoors(rng, mix(place_at(d, x, 0), place_at(d, echo, delay)), 0.2)


def ends(x, fade=0.15):
    """`x` faded out over its last `fade` seconds, so that a voice never stops on a click."""
    n = min(n_of(fade), len(x))
    x = x.copy()
    x[-n:] *= np.linspace(1, 0, n) ** 2
    return x


# The wyverns


def rasp(rng, d, f0, roughness, noise):
    """A buzz at `f0` (an array), torn by a flutter of `roughness` Hz: the rasp of a big throat."""
    x = glottal(rng, f0, noise, 0.03)
    flutter = 0.55 + 0.45 * np.abs(np.sin(np.pi * roughness * t_axis(d) + rng.uniform(0, np.pi)))
    return x * flutter


def wyvern_call(rng, d, low, high, roughness, formant_scale=1.0):
    """'Krraaah': a rasping call that rises, holds and falls away, through an 'a' that darkens
    to an 'o'."""
    f0 = curve(d, (0, low), (d * 0.2, high), (d * 0.6, high * 0.92), (d, low * 0.8)) * vibrato(d, 5, 0.02, rng)
    x = rasp(rng, d, f0, roughness, 0.35)
    scale = lambda spec: [(f * formant_scale, a) for f, a in spec]  # noqa: E731
    x = vowel(x, scale(VOWEL_A), scale(VOWEL_O), curve(d, (0, 0), (d * 0.5, 0.3), (d, 1)))
    breath = band(colored(rng, d, 1), 400, 2400) * 0.12
    return ends((x + breath) * env(d, 0.06, d * 0.42))


def build_wyvern_cry1(rng):
    return finish(over_the_void(rng, wyvern_call(rng, 1.1, 120, 175, 34)), -18)


def build_wyvern_cry2(rng):
    """Two short barks, the second higher: 'krak-kraah'."""
    d = 1.2
    first = wyvern_call(rng, 0.35, 130, 165, 40)
    second = wyvern_call(rng, 0.7, 140, 200, 36)
    return finish(over_the_void(rng, mix(place_at(d, first, 0), place_at(d, second, 0.42))), -18)


def build_wyvern_hurt(rng):
    d = 0.45
    f0 = curve(d, (0, 260), (0.08, 300), (d, 160))
    squawk = formants(rasp(rng, d, f0, 48, 0.5), [(900, 1.0), (1500, 0.6), (2600, 0.3)], 0.18) * env(d, 0.01, 0.13)
    return hurt_of(rng, ends(squawk, 0.08), -16, f0=120)


def build_matriarch_cry1(rng):
    """La Vieille: deeper, slower, longer, with a groan under it."""
    d = 2.0
    call = wyvern_call(rng, d, 72, 108, 22, formant_scale=0.78)
    groan = formants(glottal(rng, curve(d, (0, 48), (d * 0.4, 58), (d, 40)), 0.2), [(260, 1.0), (520, 0.5)], 0.2)
    return finish(over_the_void(rng, ends(call + groan * env(d, 0.2, d * 0.5) * 0.4), delay=0.55, wet=0.28), -17)


def build_matriarch_cry2(rng):
    """A long call falling in two steps."""
    d = 1.9
    f0 = curve(d, (0, 80), (0.25, 112), (0.8, 104), (1.05, 86), (d, 60)) * vibrato(d, 4, 0.025, rng)
    x = vowel(rasp(rng, d, f0, 20, 0.35), [(620, 1.0), (940, 0.6), (2000, 0.2)], [(390, 1.0), (660, 0.6), (1900, 0.1)],
              curve(d, (0, 0), (d, 1)))
    return finish(over_the_void(rng, ends(x * env(d, 0.12, d * 0.45)), delay=0.55, wet=0.28), -17)


def build_matriarch_hurt(rng):
    d = 0.7
    f0 = curve(d, (0, 170), (0.1, 205), (d, 95))
    roar = formants(rasp(rng, d, f0, 30, 0.5), [(620, 1.0), (1100, 0.6), (2000, 0.3)], 0.18) * env(d, 0.02, 0.22)
    return hurt_of(rng, ends(roar, 0.1), -15, f0=90)


# The swift


def chirp(d, f0, f1, tau=0.02):
    """One shrill chirp gliding from `f0` to `f1`, with a hint of its octave."""
    return ends((sweep(d, f0, f1, tau) + 0.25 * sweep(d, f0 * 2, f1 * 2, tau)) * env(d, 0.006, d / 3), d / 4)


def build_swift_cry1(rng):
    """A quick trill of high chirps, as it flashes past."""
    d = 0.6
    x = np.zeros(n_of(d))
    t = 0.0
    while t < d - 0.07:
        f = rng.uniform(5200, 6400)
        x += place_at(d, chirp(0.05, f, f * 0.78) * rng.uniform(0.6, 1.0), t)
        t += rng.uniform(0.055, 0.075)
    return finish(g.outdoors(rng, x * curve(d, (0, 0.6), (0.2, 1), (d, 0.5))), -21)


def build_swift_cry2(rng):
    """A thin scream: 'srriiii', its pitch shaking fast."""
    d = 0.45
    f = curve(d, (0, 4600), (0.08, 5600), (d, 4900)) * vibrato(d, 38, 0.05, rng)
    x = np.sin(2 * np.pi * np.cumsum(f) / g.SR) + band(white(rng, d), 4000, 9000) * 0.25
    return finish(g.outdoors(rng, ends(x * env(d, 0.02, 0.16), 0.08)), -21)


def build_swift_hurt(rng):
    """A squeak and a puff of feathers: a light bird, a light blow."""
    d = 0.16
    x = chirp(d, 4200, 2800, 0.03) + ends(band(white(rng, d), 2500, 8000) * env(d, 0.002, 0.02), 0.03) * 0.4
    return finish(mix(g.punch(rng, d, 300, 0.25), place_at(d, x, 0.01)), -18)


# The parasol


def glass(rng, d, f, tau=0.8):
    """A small glass bell, touched softly: inharmonic modes, the high ones dying first."""
    spec = [(f, tau, 1.0), (f * 2.76, tau * 0.5, 0.45), (f * 5.40, tau * 0.3, 0.2), (f * 8.93, tau * 0.18, 0.08)]
    return ends(env(d, 0.012, 100.0) * modes(rng, d, spec, detune=0.004), 0.3)


def soft(rng, d, x, attack=0.03):
    """A chime struck softly: its onset rounded off, a breath of air around it."""
    air = band(colored(rng, d, 1), 3000, 9000) * env(d, 0.2, d * 0.4) * 0.03
    return x * env(d, attack, 10.0) + air


def build_parasol_cry1(rng):
    """Two soft notes, a fifth apart, ringing into each other."""
    d = 2.0
    x = place_at(d, glass(rng, 1.6, 1320), 0) + place_at(d, glass(rng, 1.4, 1980) * 0.7, 0.32)
    return finish(g.outdoors(rng, soft(rng, d, x), 0.3), -22)


def build_parasol_cry2(rng):
    """Three notes falling slowly, as it sinks."""
    d = 2.4
    x = np.zeros(n_of(d))
    for k, (f, start) in enumerate(((1760, 0.0), (1480, 0.4), (1175, 0.85))):
        x += place_at(d, glass(rng, 1.5, f) * (1.0 - 0.15 * k), start)
    return finish(g.outdoors(rng, soft(rng, d, x), 0.3), -22)


def build_parasol_hurt(rng):
    """A dull tick of glass, and a note that shudders."""
    d = 0.5
    tick = band(white(rng, d), 2000, 7000) * env(d, 0.001, 0.008)
    note = glass(rng, d, 1240, 0.25) * (1 + 0.3 * np.sin(2 * np.pi * 18 * t_axis(d)))
    return finish(ends(mix(tick * 0.6, note * 0.8), 0.1), -20)


VOICES = {
    "abyss_wyvern": (build_wyvern_cry1, build_wyvern_cry2, build_wyvern_hurt),
    "abyss_matriarch": (build_matriarch_cry1, build_matriarch_cry2, build_matriarch_hurt),
    "abyss_swift": (build_swift_cry1, build_swift_cry2, build_swift_hurt),
    "abyss_parasol": (build_parasol_cry1, build_parasol_cry2, build_parasol_hurt),
}


def main():
    for name, (cry1, cry2, hurt) in VOICES.items():
        g.write_ogg(f"mob/{name}/cry1", cry1)
        g.write_ogg(f"mob/{name}/cry2", cry2)
        g.write_ogg(f"mob/{name}/hurt", hurt)


if __name__ == "__main__":
    main()
