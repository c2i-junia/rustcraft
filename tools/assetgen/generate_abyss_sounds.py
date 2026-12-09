#!/usr/bin/env python3
"""Synthesises the voices of the creatures of the precipice of the Abyss pack
(`generate_abyss_creatures.py`) into assets/sounds/mob/<name>/cry1.ogg, cry2.ogg and hurt.ogg, with
the primitives of `generate_sounds.py` (a glottal buzz through vowel formants, banks of damped
modes, filtered noise, its loudness normalisation): the Strata Wyvern's low rasping call, la
Vieille's, lower and longer, the Rock Swift's high chirp and the Parasol's soft glassy chime; under
the Veil, the Garden Tortoise's slow grunts and hollow knocks of its shell, the Weaver's dry
clicking chitter and soft hiss, the Veil Serpent's long deep whale-like call with a breath
through it; in the Green Deep's roots, the Root Prowler's low throaty rattle and snarl; in the
Veil at night, the Mist Snatcher's breathy hollow whisper-moan and wet airy inhale. Every sound has a fixed seed of its own; all are our own designs (MIT).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_abyss_sounds.py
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


# The Garden Tortoise


def grunt(rng, d, low, high, formant_scale=0.7):
    """'Hrrmm': a slow buzz deep in a big chest, through a dark 'o' closing to an 'u'."""
    f0 = curve(d, (0, low), (d * 0.3, high), (d, low * 0.85)) * vibrato(d, 3, 0.02, rng)
    x = glottal(rng, f0, 0.15, 0.02)
    scale = lambda spec: [(f * formant_scale, a) for f, a in spec]  # noqa: E731
    x = vowel(x, scale(VOWEL_O), scale(g.VOWEL_U), curve(d, (0, 0), (d, 1)))
    chest = band(colored(rng, d, 2), 40, 220) * 0.3
    return ends((x + chest) * env(d, d * 0.25, d * 0.5), d * 0.3)


def knock(rng, f):
    """A hollow wooden knock: the shell, struck from inside."""
    d = 0.45
    body = modes(rng, d, [(f, 0.11, 1.0), (f * 2.31, 0.06, 0.55), (f * 3.9, 0.03, 0.3), (f * 6.1, 0.015, 0.15)], 0.01)
    tap = band(white(rng, d), 800, 3000) * env(d, 0.0005, 0.004) * 0.3
    return ends((body + tap) * env(d, 0.001, 10.0), 0.1)


def build_tortoise_cry1(rng):
    """A long slow grunt, low and patient."""
    return finish(g.outdoors(rng, grunt(rng, 1.4, 52, 66), 0.2), -18)


def build_tortoise_cry2(rng):
    """Two hollow knocks of the shell, then a short grunt."""
    d = 1.5
    x = mix(place_at(d, knock(rng, 190), 0), place_at(d, knock(rng, 165) * 0.8, 0.28),
            place_at(d, grunt(rng, 0.8, 58, 70) * 0.9, 0.62))
    return finish(g.outdoors(rng, x, 0.2), -18)


def build_tortoise_hurt(rng):
    """A dull knock on the shell and a low groan that breaks off."""
    d = 0.6
    groan = grunt(rng, d, 78, 92, formant_scale=0.8) * 1.2
    return hurt_of(rng, ends(mix(knock(rng, 150) * 0.7, groan), 0.1), -16, f0=70)


# The Weaver


def click(rng):
    """One dry tick of chitin."""
    d = 0.02
    f = rng.uniform(2600, 3600)
    x = modes(rng, d, [(f, 0.0035, 1.0), (f * 1.62, 0.0025, 0.6), (f * 2.45, 0.0015, 0.3)], 0.05)
    return x + band(white(rng, d), 3000, 9000) * env(d, 0.0002, 0.0015) * 0.5


def chitter(rng, d, rate0, rate1):
    """A train of clicks whose rate glides from `rate0` to `rate1` a second."""
    x = np.zeros(n_of(d))
    t = 0.0
    while t < d - 0.02:
        x += place_at(d, click(rng) * rng.uniform(0.5, 1.0), t)
        rate = rate0 + (rate1 - rate0) * t / d
        t += rng.uniform(0.7, 1.3) / rate
    return x


def hiss(rng, d, attack, tau):
    """A soft hiss of air through a narrow mouth."""
    return band(colored(rng, d, 0.6), 2800, 9500) * env(d, attack, tau)


def build_weaver_cry1(rng):
    """A dry chitter that quickens and stops."""
    d = 0.9
    x = chitter(rng, d, 14, 42) * curve(d, (0, 0.5), (0.6, 1.0), (d, 0.7))
    return finish(g.outdoors(rng, ends(x, 0.05)), -22)


def build_weaver_cry2(rng):
    """A few slow clicks and a long soft hiss."""
    d = 1.3
    x = mix(chitter(rng, 0.35, 10, 18), place_at(d, hiss(rng, 1.0, 0.25, 0.35) * 0.35, 0.25))
    return finish(g.outdoors(rng, ends(x, 0.2)), -24)


def build_weaver_hurt(rng):
    """A burst of clicks and a sharp hiss."""
    d = 0.35
    x = mix(chitter(rng, 0.2, 60, 60), hiss(rng, d, 0.005, 0.08) * 0.6)
    return finish(mix(g.punch(rng, d, 260, 0.3), place_at(d, ends(x, 0.05), 0.01)), -19)


# The Veil Serpent


def in_the_clouds(rng, x, tail=1.8, wet=0.35):
    """`x` in the sea of clouds: a long soft diffuse tail, dark and slow to die, as fog swallows
    a call."""
    ir = band(white(rng, tail), 120, 1600) * env(tail, 0.06, tail * 0.3)
    ir /= np.sqrt(np.sum(ir**2))
    wide = g.fftconvolve(np.concatenate([x, np.zeros(n_of(tail))]), ir)[: len(x) + n_of(tail)]
    return mix(x, wide * wet)


def whale(rng, d, f0, amps=(1.0, 0.6, 0.38, 0.22, 0.14, 0.08), breath=0.22):
    """A whale's call: a smooth tone at `f0` (an array) rich in soft harmonics, through a deep
    resonant throat, with an airy breath that follows its swell."""
    phase = 2 * np.pi * np.cumsum(f0) / g.SR
    tone = sum(a * np.sin((k + 1) * phase + rng.uniform(0, 2 * np.pi)) for k, a in enumerate(amps))
    tone = formants(tone, [(180, 1.0), (420, 0.7), (900, 0.3)], 0.35) + band(tone, high=260) * 0.5
    air = band(colored(rng, d, 1), 350, 3000) * breath
    return tone, air


def build_serpent_cry1(rng):
    """A long deep call that swells, rises and sinks again, with breath through it: 'hoooOOOooum'."""
    d = 3.4
    f0 = curve(d, (0, 92), (0.9, 142), (1.9, 158), (2.7, 118), (d, 84)) * vibrato(d, 2.2, 0.012, rng)
    tone, air = whale(rng, d, f0)
    swell = curve(d, (0, 0), (1.0, 0.9), (1.9, 1.0), (2.8, 0.6), (d, 0))
    return finish(in_the_clouds(rng, ends((tone + air * curve(d, (0, 1.4), (1.2, 0.7), (d, 1.0))) * swell, 0.3)), -18)


def build_serpent_cry2(rng):
    """A lower moan from far off in the fog: duller, softer, longer in the clouds."""
    d = 2.8
    f0 = curve(d, (0, 64), (1.1, 76), (2.0, 70), (d, 52)) * vibrato(d, 1.6, 0.015, rng)
    tone, air = whale(rng, d, f0, amps=(1.0, 0.45, 0.22, 0.1), breath=0.3)
    swell = curve(d, (0, 0), (1.2, 1.0), (2.0, 0.75), (d, 0))
    far = band(ends((tone + air) * swell, 0.3), high=700)
    return finish(in_the_clouds(rng, far, tail=2.4, wet=0.55), -21)


def build_serpent_hurt(rng):
    """A short high cry that cracks and drops, the breath torn out of it."""
    d = 0.8
    f0 = curve(d, (0, 210), (0.1, 270), (0.35, 230), (d, 120)) * vibrato(d, 9, 0.03, rng)
    tone, air = whale(rng, d, f0, breath=0.45)
    shudder = 0.7 + 0.3 * np.abs(np.sin(np.pi * 14 * t_axis(d)))
    return hurt_of(rng, ends(in_the_clouds(rng, (tone * shudder + air) * env(d, 0.03, 0.3), 0.6, 0.25), 0.1), -16, f0=70)


# The Root Prowler


def growl(rng, d, f0, rattle, formant_spec, noise=0.45):
    """A throaty growl at `f0` (an array), chopped into a rattle of `rattle` pulses a second, as
    a big cat's: its loudness in hard little beats."""
    x = glottal(rng, f0, noise, 0.04)
    phase = np.cumsum(rattle * vibrato(d, 3, 0.15, rng)) / g.SR
    beats = (0.5 + 0.5 * np.sin(2 * np.pi * phase)) ** 3
    return formants(x * (0.25 + 0.75 * beats), formant_spec, 0.16)


def build_prowler_cry1(rng):
    """A low throaty rattle from the roots, rising a little and dying."""
    d = 1.4
    f0 = curve(d, (0, 62), (0.4, 78), (1.0, 72), (d, 55))
    x = growl(rng, d, f0, curve(d, (0, 18), (0.5, 24), (d, 14)), [(380, 1.0), (720, 0.5), (2100, 0.12)])
    breath = band(colored(rng, d, 1), 300, 1800) * 0.1
    return finish(g.outdoors(rng, ends((x + breath) * env(d, 0.15, d * 0.5)), 0.18), -19)


def build_prowler_cry2(rng):
    """A short snarl: lips drawn back, a hiss over a rasping 'rraah'."""
    d = 0.55
    f0 = curve(d, (0, 105), (0.08, 150), (0.3, 135), (d, 95))
    x = growl(rng, d, f0, 42, VOWEL_A, 0.6)
    hiss = band(white(rng, d), 2500, 7000) * env(d, 0.01, 0.12) * 0.35
    return finish(g.outdoors(rng, ends((x + hiss) * env(d, 0.02, 0.2), 0.08)), -17)


def build_prowler_hurt(rng):
    """A yowl cut short, snarling."""
    d = 0.4
    f0 = curve(d, (0, 240), (0.06, 330), (d, 150))
    x = growl(rng, d, f0, 55, [(900, 1.0), (1400, 0.6), (2600, 0.25)], 0.5) * env(d, 0.01, 0.14)
    return hurt_of(rng, ends(x, 0.08), -16, f0=110)


# The Mist Snatcher


def hollow(x, delay=0.011, feedback=0.6):
    """`x` through a short echo fed back on itself: the ring of an empty tube, a hollow voice."""
    from scipy.signal import lfilter
    a = np.zeros(n_of(delay) + 1)
    a[0], a[-1] = 1.0, -feedback
    return lfilter([1.0], a, x) * (1 - feedback)


def build_snatcher_cry1(rng):
    """A breathy hollow whisper-moan out of the fog: air shaped into a slow 'ooo-uuh', a faint
    voice wavering under it."""
    d = 2.4
    air = colored(rng, d, 0.5)
    whisper = vowel(air, [(450, 1.0), (800, 0.7), (2400, 0.25)], [(330, 1.0), (680, 0.5), (2200, 0.1)],
                    curve(d, (0, 0), (d, 1)))
    f0 = curve(d, (0, 190), (0.8, 230), (1.6, 205), (d, 160)) * vibrato(d, 4.5, 0.03, rng)
    moan = formants(glottal(rng, f0, 0.6, 0.02), [(420, 1.0), (800, 0.4)], 0.1) * 0.18
    x = hollow(whisper + moan, 0.009, 0.55)
    return finish(over_the_void(rng, ends(x * env(d, 0.5, d * 0.45), 0.4), delay=0.5, wet=0.3), -22)


def build_snatcher_cry2(rng):
    """A wet airy inhale: breath drawn in, rising, with little wet clicks in it, then cut."""
    d = 1.1
    t = t_axis(d)
    breath = np.zeros(n_of(d))
    for lo, hi, gain in ((500, 1400, 1.0), (1400, 3200, 0.6), (3200, 7000, 0.25)):
        breath += band(white(rng, d), lo, hi) * gain
    breath *= curve(d, (0, 0), (0.85, 1.0), (0.95, 0.6), (d, 0)) ** 1.5
    breath = formants(breath, [(700, 1.0), (1300, 0.8), (2600, 0.4)], 0.3) + breath * 0.3
    clicks = np.zeros(n_of(d))
    for _ in range(14):
        at = rng.uniform(0.15, 0.95)
        c = band(white(rng, 0.012), 1500, 5000) * env(0.012, 0.0005, 0.002)
        clicks += place_at(d, c * rng.uniform(0.3, 1.0) * (0.4 + at), at)
    x = hollow(breath + clicks * 0.6, 0.007, 0.4) * (0.6 + 0.4 * t / d)
    return finish(g.outdoors(rng, ends(x, 0.05), 0.25), -21)


def build_snatcher_hurt(rng):
    """A torn gasp, and a thin wail that falls away."""
    d = 0.6
    gasp = formants(white(rng, d), VOWEL_A, 0.25) * env(d, 0.005, 0.07)
    wail = sweep(d, 900, 480, 0.25) * env(d, 0.03, 0.18) * 0.35
    return hurt_of(rng, ends(hollow(gasp + wail, 0.008, 0.5), 0.1), -18, f0=200)


VOICES = {
    "abyss_wyvern": (build_wyvern_cry1, build_wyvern_cry2, build_wyvern_hurt),
    "abyss_matriarch": (build_matriarch_cry1, build_matriarch_cry2, build_matriarch_hurt),
    "abyss_swift": (build_swift_cry1, build_swift_cry2, build_swift_hurt),
    "abyss_parasol": (build_parasol_cry1, build_parasol_cry2, build_parasol_hurt),
    "abyss_prowler": (build_prowler_cry1, build_prowler_cry2, build_prowler_hurt),
    "abyss_snatcher": (build_snatcher_cry1, build_snatcher_cry2, build_snatcher_hurt),
    "abyss_tortoise": (build_tortoise_cry1, build_tortoise_cry2, build_tortoise_hurt),
    "abyss_weaver": (build_weaver_cry1, build_weaver_cry2, build_weaver_hurt),
    "abyss_serpent": (build_serpent_cry1, build_serpent_cry2, build_serpent_hurt),
}


def main():
    for name, (cry1, cry2, hurt) in VOICES.items():
        g.write_ogg(f"mob/{name}/cry1", cry1)
        g.write_ogg(f"mob/{name}/cry2", cry2)
        g.write_ogg(f"mob/{name}/hurt", hurt)


if __name__ == "__main__":
    main()
