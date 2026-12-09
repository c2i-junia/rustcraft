#!/usr/bin/env python3
"""Procedurally generates the sounds of the wizard spells into assets/sounds/spells/: the staff raised
to trace, a glyph that fizzles, an empty ether pool, a glyph learnt from a tablet, the sting of
each school's glyph flaring (fire, wall, frost, storm, blink, bloom, lift, gust), the spark bolt,
the firebolt, the meteor (call, fall, impact), the stone wall, the frost, the storm's charge, the
blink, the bloom, the updraft, the gust and the rune circle.

Each school has its own timbre, so that a spell is known by ear: fire is warm and brassy (major),
the wall a low stony gong, frost glassy high bells, the storm electric, the blink dark and
violet (minor), the bloom harp and flute, the lift airy, the gust breath.

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output); every
sound is synthesised here, entirely original (MIT, like the code).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_spell_sounds.py [output_dir] [--only PREFIX]
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import (
    SR,
    band,
    colored,
    crackle,
    curve,
    env,
    finish,
    grains,
    mix,
    modes,
    n_of,
    outdoors,
    place_at,
    rubble,
    t_axis,
    thump,
    vibrato,
    white,
    whoosh,
    write_ogg,
)
from scipy.signal import fftconvolve

# --- shared voices ----------------------------------------------------------


def osc(d, f, harmonics=(1.0,), vib=None):
    """A tone at the pitch `f` (Hz or an array), a sum of harmonics, harmonics[k] the gain of k+1."""
    f = np.broadcast_to(np.asarray(f, dtype=float), (n_of(d),))
    if vib is not None:
        f = f * vib
    phase = 2 * np.pi * np.cumsum(f) / SR
    return sum(g * np.sin(phase * (k + 1)) for k, g in enumerate(harmonics))


def swell(d, rise, hold, fall):
    """A smooth envelope: up over `rise`, flat to `hold`, down over `fall` (ending at d)."""
    return curve(d, (0, 0), (rise, 1), (hold, 1), (min(hold + fall, d), 0), (d, 0))


def tail(rng, x, d, seconds=0.5, wet=0.3, high=6000):
    """A short airy reverberation: the sound of a big, bare space."""
    ir = band(white(rng, seconds), high=high) * env(seconds, 0.005, seconds / 4)
    ir /= np.sqrt(np.sum(ir**2))
    out = x + wet * fftconvolve(x, ir)[: len(x)]
    return out


def pluck(rng, d, f, tau=0.5, bright=0.6):
    """A harp or lute string: harmonics dying faster the higher they are."""
    spec = [(f * k, tau / k**0.7, bright ** (k - 1) / k**0.3) for k in range(1, 9)]
    return modes(rng, d, spec, 0.001)


def horn(d, f, attack=0.03, tau=0.5, bright=3):
    """A warm brassy note: a saw-like tone opening up as it sounds, a touch of vibrato."""
    t = t_axis(d)
    x = osc(d, f, [1 / k**1.1 for k in range(1, 12)], vibrato(d, 5.5, 0.004))
    opened = band(x, high=900 * bright)
    return (x * 0.4 + opened) * env(d, attack, tau) * np.clip(t / 0.05, 0, 1)


def arpeggio(d, seq, voice):
    """Notes one after the other, seq = [(time, freq, gain), ...], `voice(rng-free) -> part`."""
    return mix(np.zeros(n_of(d)), *(place_at(d, voice(d - t, f) * g, t) for t, f, g in seq))


def hz(base, *semitones):
    return [base * 2 ** (s / 12) for s in semitones]


# --- the staff --------------------------------------------------------------


def build_trace(rng):
    """The staff raised: a soft shimmer rising, a hum that climbs under it."""
    d = 0.6
    t = t_axis(d)
    hum = osc(d, np.interp(t, [0, d], [330, 495]), [1, 0.3], vibrato(d, 6, 0.006)) * swell(d, 0.25, 0.4, 0.2)
    shimmer = band(colored(rng, d, 0.5), 3000 + 0, 9000) * swell(d, 0.4, 0.45, 0.15)
    bells = grains(rng, d, np.full(n_of(d), 40.0) * (t / d), 3500, 9000, (0.001, 0.004), 0.5, bands=4)
    return finish(outdoors(rng, hum * 0.5 + shimmer * 0.15 + bells * 0.5), -26)


def build_fizzle(rng):
    """A failed glyph: a sputter, a wet puff, a comic little slide down."""
    d = 0.5
    t = t_axis(d)
    puffs = np.zeros(n_of(d))
    for at, s in [(0.0, 1.0), (0.08, 0.8), (0.15, 0.7), (0.25, 0.5), (0.33, 0.3)]:
        part = band(white(rng, 0.1), 600, 5000) * env(0.1, 0.004, 0.03)
        puffs += place_at(d, part * s, at + rng.uniform(0, 0.02))
    slide = osc(d, np.interp(t, [0, 0.12, 0.45], [900, 600, 160]), [1, 0.5, 0.3]) * env(d, 0.01, 0.12)
    wobble = slide * (0.6 + 0.4 * np.sin(2 * np.pi * 28 * t))
    sparks = crackle(rng, d, 160, 2000, 8000) * env(d, 0.002, 0.15)
    return finish(puffs * 0.6 + wobble * 0.25 + sparks * 0.5, -22)


def build_no_ether(rng):
    """Empty: a dull hollow thunk, a dry click, a brief empty ring."""
    d = 0.3
    thunk = thump(rng, d, 190, 85, 0.05)
    hollow = modes(rng, d, [(310, 0.05, 0.5), (487, 0.035, 0.35), (702, 0.025, 0.2)], 0.01)
    click = band(white(rng, d), 1500, 6000) * env(d, 0.0003, 0.004)
    return finish(thunk * 0.8 + hollow * 0.5 + click * 0.35, -22)


def build_learn(rng):
    """A glyph learnt: a luminous cascade of chimes climbing a pentatonic ladder, a warm pad under."""
    d = 1.5
    t = t_axis(d)
    base = 523.25
    steps = [0, 4, 7, 9, 12, 16, 19, 24]
    seq = [(0.08 * i, base * 2 ** (s / 12), 0.55 + 0.05 * i) for i, s in enumerate(steps)]
    chimes = mix(np.zeros(n_of(d)), *(place_at(d, notes_bell(rng, d - tt, f) * g, tt) for tt, f, g in seq))
    pad = sum(osc(d, f, [1, 0.2]) for f in hz(261.63, 0, 7, 12, 16)) * swell(d, 0.3, 0.6, 0.8)
    glitter = grains(rng, d, 80 * env(d, 0.3, 0.6), 4000, 10000, (0.001, 0.005), 0.5, bands=4)
    return finish(tail(rng, chimes * 0.5 + pad * 0.05 + glitter * 0.4, d, 0.6, 0.35), -20)


def notes_bell(rng, d, f, tau=0.5):
    """A bright bell: partials over `f`, the higher dying sooner."""
    spec = [(f * r, tau / r**0.6, 0.5**i) for i, r in enumerate((1.0, 2.0, 2.99, 4.15))]
    return modes(rng, d, spec, 0.003)


# --- the glyph stings --------------------------------------------------------


def sting(rng, d, seq, voice, under=None, spark=0.2):
    """Three notes and a flourish: `voice(rng, length, freq)` for each, `under` a sustained bed."""
    parts = [place_at(d, voice(rng, d - t, f) * g, t) for t, f, g in seq]
    out = mix(np.zeros(n_of(d)), *parts)
    if under is not None:
        out = out + under
    flare = band(white(rng, d), 4000, 12000) * env(d, 0.002, 0.04) * spark
    return out + flare


def build_glyph_fire(rng):
    """Fire: a major triad of brass, rising, with an ember crackle and a bright top."""
    d = 0.9
    f = hz(220, 0, 4, 7, 12)
    seq = [(0.0, f[0], 1.0), (0.09, f[1], 0.9), (0.18, f[2], 0.9), (0.3, f[3], 1.0)]
    voice = lambda r, length, fr: horn(length, fr, 0.02, 0.5)
    x = sting(rng, d, seq, voice)
    x += crackle(rng, d, 220, 2500, 9000) * env(d, 0.02, 0.3) * 0.7
    return finish(tail(rng, x, d, 0.4, 0.2), -17)


def build_glyph_wall(rng):
    """Wall: a low stony gong, a fifth stacked on it, a grain of grit."""
    d = 1.0
    gong = modes(rng, d, [(f * r, 0.9 / r**0.4, 0.6**i) for i, (f, r) in enumerate(
        [(110, 1.0), (110, 1.51), (110, 2.0), (110, 2.76), (110, 3.4), (110, 5.4)])], 0.01)
    gong2 = place_at(d, modes(rng, d - 0.12, [(165 * r, 0.7 / r**0.4, 0.6**i) for i, r in enumerate((1.0, 1.5, 2.0, 2.7))], 0.01), 0.12)
    gong3 = place_at(d, modes(rng, d - 0.24, [(220 * r, 0.6 / r**0.4, 0.6**i) for i, r in enumerate((1.0, 1.5, 2.0, 2.7))], 0.01), 0.24)
    knock = thump(rng, d, 120, 50, 0.08)
    grit = rubble(rng, 0.3, 6, 300, 2500)
    x = gong * 0.6 + gong2 * 0.5 + gong3 * 0.4 + knock * 0.8 + place_at(d, grit * 0.3, 0.0)
    return finish(tail(rng, x, d, 0.5, 0.25, 3000), -17)


def build_glyph_frost(rng):
    """Frost: three glassy high bells, a rime of very high sparkle, a thin cold shimmer."""
    d = 1.0
    seq = [(0.0, 1568, 0.8), (0.1, 2093, 0.7), (0.2, 2637, 0.7), (0.3, 3136, 0.5)]
    glass = lambda r, length, f: modes(r, length, [(f, 0.5, 1.0), (f * 2.76, 0.3, 0.5), (f * 5.4, 0.15, 0.3), (f * 8.9, 0.08, 0.15)], 0.004)
    x = sting(rng, d, seq, lambda r, length, f: glass(r, length, f), spark=0.1)
    x += grains(rng, d, 120 * env(d, 0.02, 0.4), 6000, 14000, (0.001, 0.004), 0.5, bands=4) * 0.5
    return finish(tail(rng, x, d, 0.6, 0.35, 9000), -20)


def build_glyph_storm(rng):
    """Storm: a buzzing electric chord, crackle and a zap that jumps."""
    d = 0.8
    t = t_axis(d)
    f = hz(196, 0, 3, 7, 10)
    buzz = sum(osc(d, fr, [1, 0.8, 0.6, 0.5, 0.4], vibrato(d, 31, 0.01)) for fr in f) * env(d, 0.005, 0.25)
    buzz = band(buzz, 150, 5000)
    zap = osc(d, np.interp(t, [0, 0.04, 0.12], [6000, 1200, 400]), [1, 0.5]) * env(d, 0.001, 0.04)
    spits = crackle(rng, d, 400, 1500, 10000) * env(d, 0.003, 0.3)
    gate = 0.6 + 0.4 * np.sign(np.sin(2 * np.pi * 47 * t))
    return finish(tail(rng, buzz * 0.18 * gate + zap * 0.5 + spits * 0.9, d, 0.3, 0.2), -17)


def build_glyph_blink(rng):
    """Blink: a dark violet minor swell, a pad that opens and a low pull."""
    d = 0.9
    t = t_axis(d)
    f = hz(174.6, 0, 3, 7, 12)
    pad = sum(osc(d, fr, [1, 0.4, 0.2], vibrato(d, 5, 0.006)) for fr in f) * swell(d, 0.35, 0.45, 0.4)
    pad = band(pad, high=2500)
    pull = osc(d, np.interp(t, [0, 0.5], [90, 60]), [1]) * swell(d, 0.2, 0.4, 0.4)
    air = band(colored(rng, d, 1), 400, 3000) * swell(d, 0.3, 0.4, 0.4)
    ping = place_at(d, notes_bell(rng, d - 0.4, 698.5, 0.4) * 0.5, 0.38)
    return finish(tail(rng, pad * 0.3 + pull * 0.6 + air * 0.2 + ping * 0.4, d, 0.5, 0.3, 4000), -19)


def build_glyph_bloom(rng):
    """Bloom: a harp arpeggio in a warm major, a breathy flute on the last note."""
    d = 1.0
    t = t_axis(d)
    seq = [(0.0, 392, 0.8), (0.09, 523.25, 0.8), (0.18, 659.25, 0.8), (0.27, 784, 0.9)]
    x = sting(rng, d, seq, lambda r, length, f: pluck(r, length, f, 0.6), spark=0.0)
    flute = osc(d, 1046.5, [1, 0.12], vibrato(d, 5.5, 0.008)) * curve(d, (0, 0), (0.28, 0), (0.4, 1), (0.6, 0.6), (d, 0))
    flute += band(colored(rng, d, 0.8), 2500, 7000) * 0.25 * curve(d, (0, 0), (0.28, 0), (0.4, 1), (0.6, 0.3), (d, 0))
    return finish(tail(rng, x * 0.6 + flute * 0.25, d, 0.5, 0.3), -19)


def build_glyph_lift(rng):
    """Lift: airy, a rising wash of wind and a whistling triad that climbs."""
    d = 0.8
    t = t_axis(d)
    wind = band(colored(rng, d, 1), 500, 5000) * swell(d, 0.4, 0.45, 0.3) * np.interp(t, [0, d], [0.4, 1])
    whistle = sum(osc(d, np.interp(t, [0, d], [fr, fr * 1.5]), [1, 0.1]) * g for fr, g in zip((660, 830, 990), (1, 0.8, 0.6)))
    whistle *= swell(d, 0.3, 0.4, 0.35) * vibrato(d, 7, 0.1, rng)
    bells = np.zeros(n_of(d))
    for at, fr in zip((0.15, 0.27, 0.4), (1319, 1661, 1976)):
        bells += place_at(d, notes_bell(rng, d - at, fr, 0.3) * 0.5, at)
    return finish(tail(rng, wind * 0.5 + whistle * 0.12 + bells * 0.5, d, 0.4, 0.3), -20)


def build_glyph_gust(rng):
    """Gust: a breathy whoosh with a sighing chord riding it."""
    d = 0.8
    t = t_axis(d)
    w = band(colored(rng, d, 1), 300, 4500) * curve(d, (0, 0), (0.15, 1), (0.35, 0.7), (d, 0))
    w2 = band(colored(rng, d, 1), 1500, 7000) * curve(d, (0, 0), (0.1, 0.8), (0.5, 0), (d, 0))
    chord = sum(band(white(rng, d), fr * 0.97, fr * 1.03, 2) * 14 * g for fr, g in zip((392, 494, 587), (1, 0.8, 0.7)))
    chord *= curve(d, (0, 0), (0.15, 1), (0.5, 0.5), (d, 0))
    return finish(tail(rng, w * 0.6 + w2 * 0.25 + chord * 0.35, d, 0.4, 0.25), -19)


# --- bolts and fire ----------------------------------------------------------


def build_spark(rng):
    """The spark bolt: a crisp zap, a pitch falling fast, a crackle, a glint."""
    d = 0.25
    t = t_axis(d)
    zap = osc(d, np.interp(t, [0, 0.03, 0.2], [5200, 2200, 900]), [1, 0.4, 0.2]) * env(d, 0.001, 0.06)
    snap = band(white(rng, d), 2500, 12000) * env(d, 0.0005, 0.012)
    glint = notes_bell(rng, d, 3520, 0.12) * 0.3
    return finish(zap * 0.4 + snap * 0.5 + glint + crackle(rng, d, 300, 3000, 10000) * env(d, 0.001, 0.08) * 0.5, -17)


def build_spark_hit(rng):
    """A small sparkly impact: a pop and a spray of glints."""
    d = 0.3
    pop = thump(rng, d, 400, 120, 0.03) * 0.7 + band(white(rng, d), 1200, 9000) * env(d, 0.0005, 0.01)
    glints = grains(rng, d, 600 * env(d, 0.001, 0.08), 3000, 11000, (0.0005, 0.003), 0.5, bands=5)
    pings = notes_bell(rng, d, 2637, 0.1) * 0.25 + place_at(d, notes_bell(rng, d - 0.04, 3951, 0.1) * 0.2, 0.04)
    return finish(pop * 0.6 + glints * 0.6 + pings, -19)


def build_firebolt_launch(rng):
    """A fireball thrown: a whooshing roar that swells and flies off, a flare of crackle."""
    d = 0.6
    t = t_axis(d)
    roar = band(colored(rng, d, 1.2), 100, 2500) * curve(d, (0, 0), (0.05, 1), (0.25, 0.8), (d, 0))
    hiss = band(white(rng, d), 2000, 9000) * curve(d, (0, 0), (0.03, 1), (0.2, 0.3), (d, 0))
    boom = thump(rng, d, 150, 55, 0.1)
    fire = crackle(rng, d, 300, 1500, 8000) * env(d, 0.01, 0.3)
    flutter = 0.75 + 0.25 * np.sin(2 * np.pi * 55 * t)
    return finish(tail(rng, roar * 0.8 * flutter + hiss * 0.3 + boom * 0.7 + fire * 0.7, d, 0.3, 0.2), -16)


def build_firebolt_impact(rng):
    """A fiery explosion: a sub boom, a bright blast, then a long crackle of embers."""
    d = 1.5
    boom = thump(rng, d, 120, 40, 0.25) + thump(rng, d, 70, 35, 0.4) * 0.5
    blast = band(colored(rng, d, 0.8), 80, 5000) * env(d, 0.002, 0.14)
    crack = band(white(rng, d), 2000, 12000) * env(d, 0.0003, 0.02)
    embers = crackle(rng, d, 500, 1000, 9000) * env(d, 0.02, 0.5)
    rumble = band(colored(rng, d, 2), 30, 250) * env(d, 0.01, 0.4)
    x = boom * 0.9 + blast * 0.7 + crack * 0.6 + embers * 0.8 + rumble * 0.6
    return finish(tail(rng, x, d, 0.6, 0.3, 4000), -14)


# --- the meteor ---------------------------------------------------------------


def build_meteor_call(rng):
    """The sky reddening: a deep ominous drone swelling, detuned, a rumble under and a hiss above."""
    d = 2.5
    t = t_axis(d)
    rise = np.interp(t, [0, d], [0.6, 1.0])
    f = np.interp(t, [0, d], [49, 73])
    drone = (osc(d, f, [1, 0.6, 0.4, 0.3]) + osc(d, f * 1.007, [1, 0.5, 0.3]) + osc(d, f * 1.5, [0.4, 0.2])) * rise
    drone = band(drone, high=1200)
    rumble = band(colored(rng, d, 2), 25, 160) * curve(d, (0, 0), (2.2, 1), (d, 0.6))
    choir = sum(osc(d, fr * np.interp(t, [0, d], [0.9, 1.0]), [1, 0.5, 0.3], vibrato(d, 5, 0.01)) for fr in (146.8, 174.6, 220)) * 0.3
    choir = band(choir, high=1500)
    hiss = band(colored(rng, d, 1), 2000, 8000) * curve(d, (0, 0), (2.0, 0.6), (d, 1)) * 0.3
    env_ = swell(d, 1.8, 2.2, 0.3)
    return finish(tail(rng, (drone * 0.5 + rumble * 0.9 + choir * 0.3 + hiss) * env_, d, 0.8, 0.3, 3000), -18)


def build_meteor_fall(rng):
    """The meteor screaming down: a roar that gets louder and lower as it passes, a whistle falling."""
    d = 1.6
    t = t_axis(d)
    amp = curve(d, (0, 0), (0.3, 0.3), (1.35, 1), (d, 0.85))
    # a Doppler-ish glide: a narrow filter on noise sliding down, and a whistling tone
    whistle = osc(d, np.interp(t, [0, 1.0, d], [3200, 1500, 500]), [1, 0.3]) * amp * 0.15
    roar = band(colored(rng, d, 1), 120, 3000) * amp
    top = band(white(rng, d), 3000, 11000) * curve(d, (0, 0), (0.4, 0.5), (1.1, 1), (d, 0)) * 0.3
    rumble = band(colored(rng, d, 2), 30, 200) * amp
    fire = crackle(rng, d, 400, 1500, 8000) * amp * 0.8
    shaped = (roar * 0.9 + top + rumble * 0.8 + whistle + fire) * np.interp(t, [0, 1.5, d], [1, 1, 0.8])
    return finish(shaped, -15)


def build_meteor_impact(rng):
    """A huge impact: a sub boom, a crack, a shockwave roar and debris raining for seconds."""
    d = 4.0
    t = t_axis(d)
    sub = thump(rng, d, 90, 28, 1.0) + thump(rng, d, 55, 24, 1.6) * 0.8
    crack = (band(white(rng, d), 1500, 14000) * env(d, 0.0002, 0.03) + band(white(rng, d), 300, 3000) * env(d, 0.0002, 0.12)) * 1.0
    blast = band(colored(rng, d, 1), 40, 4000) * env(d, 0.002, 0.35)
    roll = band(colored(rng, d, 2), 25, 180) * env(d, 0.05, 1.2)
    fireball = crackle(rng, d, 600, 800, 9000) * env(d, 0.05, 0.8) * 0.6
    debris = np.zeros(n_of(d))
    count = 70
    times = 0.25 + rng.exponential(0.9, count)
    for at in times[times < d - 0.4]:
        size = rng.uniform(0.04, 0.2)
        hit = modes(rng, 0.25, [(rng.uniform(120, 900), size, 1.0), (rng.uniform(900, 3000), size * 0.5, 0.5)], 0.05)
        hit += band(white(rng, 0.25), 400, 6000) * env(0.25, 0.0003, 0.02)
        debris += place_at(d, hit * rng.uniform(0.1, 0.6) * np.exp(-at / 1.5), at)
    dust = band(colored(rng, d, 1), 200, 2500) * env(d, 0.1, 1.0) * 0.25
    x = sub * 1.0 + crack * 0.7 + blast * 0.9 + roll * 0.9 + fireball + debris * 0.7 + dust
    x = np.tanh(x * 0.8) * 1.2
    return finish(tail(rng, x, d, 1.0, 0.25, 3500), -11)


# --- the wall ------------------------------------------------------------------


def build_wall_rise(rng):
    """Stone columns grinding up: a heavy rumble, a grinding scrape, knocks as each one locks."""
    d = 1.2
    t = t_axis(d)
    rumble = band(colored(rng, d, 2), 25, 200) * curve(d, (0, 0), (0.1, 1), (0.9, 1), (d, 0.2))
    grind = band(colored(rng, d, 1), 150, 1800) * curve(d, (0, 0), (0.1, 0.8), (0.85, 0.7), (d, 0))
    grind *= 0.6 + 0.4 * np.sin(2 * np.pi * 17 * t + 2 * np.sin(2 * np.pi * 3 * t))
    gr = grains(rng, d, np.full(n_of(d), 140.0) * (t < 0.95), 200, 3000, (0.002, 0.008), 0.9, bands=4)
    knocks = np.zeros(n_of(d))
    for at in (0.35, 0.6, 0.85, 1.0):
        knocks += place_at(d, (thump(rng, 0.3, 110, 45, 0.07) + band(white(rng, 0.3), 200, 2500) * env(0.3, 0.0005, 0.03)) * 0.9, at)
    return finish(tail(rng, rumble * 0.9 + grind * 0.5 + gr * 0.5 + knocks, d, 0.4, 0.2, 3000), -14)


def build_wall_crumble(rng):
    """Stones collapsing: a crack, a rumble, then rubble tumbling and settling."""
    d = 1.2
    crack = band(white(rng, d), 400, 6000) * env(d, 0.0005, 0.03)
    rumble = band(colored(rng, d, 2), 25, 180) * env(d, 0.02, 0.35)
    debris = rubble(rng, d, 40, 150, 2500, 0.12)
    stones = np.zeros(n_of(d))
    for at in np.sort(rng.uniform(0.05, 1.0, 14)):
        stones += place_at(d, (thump(rng, 0.2, rng.uniform(90, 200), 50, 0.04) + band(white(rng, 0.2), 300, 3500) * env(0.2, 0.0004, 0.015)) * rng.uniform(0.2, 0.8) * (1.1 - at), at)
    return finish(tail(rng, crack * 0.4 + rumble * 0.9 + debris * 0.8 + stones * 0.8, d, 0.3, 0.2, 3000), -15)


# --- frost -------------------------------------------------------------------


def build_frost_cast(rng):
    """A crystalline freezing whoosh: icy air sweeping up with glassy chimes frosting over."""
    d = 0.8
    t = t_axis(d)
    air = band(colored(rng, d, 0.8), 1500, 11000) * swell(d, 0.25, 0.4, 0.35)
    whistle = osc(d, np.interp(t, [0, 0.5], [1800, 4200]), [1, 0.2]) * swell(d, 0.25, 0.35, 0.3) * 0.12
    chimes = np.zeros(n_of(d))
    for at, fr in zip((0.12, 0.22, 0.32, 0.42, 0.52), (2093, 2637, 3136, 3951, 5274)):
        chimes += place_at(d, modes(rng, d - at, [(fr, 0.3, 1), (fr * 2.76, 0.15, 0.4), (fr * 5.4, 0.08, 0.2)], 0.004) * 0.4, at)
    rime = grains(rng, d, 160 * swell(d, 0.3, 0.5, 0.25), 5000, 14000, (0.0005, 0.003), 0.5, bands=4)
    return finish(tail(rng, air * 0.5 + whistle + chimes + rime * 0.4, d, 0.5, 0.3, 9000), -18)


def build_frost_burst(rng):
    """Ice cracking and shattering: sharp cracks, a glassy shatter spray, spikes erupting."""
    d = 1.2
    t = t_axis(d)
    cracks = np.zeros(n_of(d))
    for at in (0.0, 0.03, 0.09, 0.17):
        cracks += place_at(d, band(white(rng, 0.1), 2500, 12000) * env(0.1, 0.0002, 0.006 + 0.004 * rng.random()) * 1.3, at)
    shards = np.zeros(n_of(d))
    for at in np.sort(0.04 + rng.exponential(0.25, 40)):
        if at < d - 0.3:
            fr = rng.uniform(2500, 8000)
            shards += place_at(d, modes(rng, 0.3, [(fr, 0.06, 1), (fr * 1.62, 0.04, 0.5), (fr * 2.4, 0.025, 0.3)], 0.05) * rng.uniform(0.1, 0.6) * np.exp(-at / 0.5), at)
    eruption = band(colored(rng, d, 1), 200, 4000) * env(d, 0.01, 0.12)
    thud = thump(rng, d, 170, 60, 0.08)
    whistle = osc(d, np.interp(t, [0, 0.2], [3000, 1400]), [1]) * env(d, 0.001, 0.06) * 0.1
    return finish(tail(rng, cracks * 0.6 + shards * 0.8 + eruption * 0.5 + thud * 0.7 + whistle, d, 0.5, 0.3, 9000), -15)


def build_thaw(rng):
    """A gentle melt: slow drips, a soft crackle of ice letting go."""
    d = 1.0
    t = t_axis(d)
    drips = np.zeros(n_of(d))
    for at in (0.05, 0.22, 0.31, 0.5, 0.62, 0.8):
        fr = rng.uniform(900, 1700)
        length = 0.12
        tt = t_axis(length)
        drop = np.sin(2 * np.pi * np.cumsum(fr * (1 + 2.5 * tt)) / SR) * np.exp(-tt / 0.03)
        drips += place_at(d, drop * rng.uniform(0.3, 0.7), at)
    ticks = crackle(rng, d, 70, 2500, 9000) * env(d, 0.01, 0.4) * 0.6
    trickle = band(colored(rng, d, 0.8), 1500, 7000) * swell(d, 0.2, 0.5, 0.4) * 0.12
    return finish(tail(rng, drips * 0.6 + ticks + trickle, d, 0.4, 0.25, 8000), -21)


# --- the storm -----------------------------------------------------------------


def build_storm_charge(rng):
    """Electricity building up: a hum climbing, sizzling crackle that thickens and sharpens."""
    d = 1.0
    t = t_axis(d)
    hum = osc(d, np.interp(t, [0, d], [90, 220]), [1, 0.7, 0.5, 0.4, 0.3]) * (0.6 + 0.4 * np.sin(2 * np.pi * 50 * t))
    hum = band(hum, 80, 4000) * np.interp(t, [0, d], [0.2, 1.0])
    sizzle = crackle(rng, d, 1, 1500, 11000)
    rate = np.interp(t, [0, d], [30, 700])
    sizzle = grains(rng, d, rate, 1500, 11000, (0.0002, 0.0012), 1.0, bands=6)
    whine = osc(d, np.interp(t, [0, d], [800, 3600]), [1, 0.2]) * np.interp(t, [0, d], [0.0, 1.0]) * 0.08
    final = curve(d, (0, 1), (0.9, 1), (d, 0.4))
    return finish(tail(rng, (hum * 0.4 + sizzle * 0.9 + whine) * final, d, 0.3, 0.15), -18)


# --- blink ---------------------------------------------------------------------


def build_blink_out(rng):
    """A dark sucking whoomp: air pulled into a point, a low pitch dive, a snap shut."""
    d = 0.4
    t = t_axis(d)
    suck = band(colored(rng, d, 1), 200, 3500) * curve(d, (0, 0.2), (0.22, 1), (0.28, 0.1), (d, 0))
    dive = osc(d, np.interp(t, [0, 0.3], [260, 45]), [1, 0.3]) * curve(d, (0, 0), (0.03, 1), (0.28, 0.8), (0.33, 0), (d, 0))
    snap = band(white(rng, d), 1000, 6000) * env(d, 0.0003, 0.01)
    snap = place_at(d, snap[: n_of(0.1)], 0.26)
    return finish(tail(rng, suck * 0.5 + dive * 0.7 + snap * 0.5, d, 0.3, 0.2, 3500), -16)


def build_blink_in(rng):
    """An arrival: a reverse-like swell into a whoomp, a violet shimmer blooming after."""
    d = 0.5
    t = t_axis(d)
    swell_in = band(colored(rng, d, 1), 300, 5000) * curve(d, (0, 0), (0.12, 0.8), (0.15, 0), (d, 0))
    whoomp = osc(d, np.interp(t, [0.1, 0.45], [150, 55], left=150), [1, 0.3]) * curve(d, (0, 0), (0.13, 0), (0.15, 1), (0.4, 0.3), (d, 0))
    shimmer = np.zeros(n_of(d))
    for at, fr in zip((0.14, 0.2, 0.26, 0.32), (1397, 1661, 2093, 2794)):
        shimmer += place_at(d, notes_bell(rng, d - at, fr, 0.25) * 0.4, at)
    return finish(tail(rng, swell_in * 0.5 + whoomp * 0.8 + shimmer * 0.6, d, 0.4, 0.25, 5000), -17)


# --- bloom -------------------------------------------------------------------


def build_bloom(rng):
    """A life wave: a rising harp glissando, leaves rustling, birdlike sparkle."""
    d = 1.5
    t = t_axis(d)
    scale = [0, 2, 4, 7, 9, 12, 14, 16, 19, 21, 24]
    harp = np.zeros(n_of(d))
    for i, s in enumerate(scale):
        at = 0.06 * i
        harp += place_at(d, pluck(rng, d - at, 261.63 * 2 ** (s / 12), 0.7) * (0.6 + 0.04 * i), at)
    leaves = band(colored(rng, d, 0.8), 1500, 7000) * swell(d, 0.3, 0.7, 0.6)
    birds = np.zeros(n_of(d))
    for at in (0.5, 0.78, 1.0):
        length = 0.14
        tt = t_axis(length)
        f = 2600 + 1400 * np.sin(2 * np.pi * (3 + 6 * rng.random()) * tt) + 1200 * tt / length
        birds += place_at(d, np.sin(2 * np.pi * np.cumsum(f) / SR) * np.sin(np.pi * tt / length) ** 2 * 0.2, at)
    return finish(tail(rng, harp * 0.6 + leaves * 0.18 + birds, d, 0.6, 0.3), -19)


def build_bloom_grand(rng):
    """A bigger bloom: a choir-like pad swelling under a longer glissando, birds and leaves."""
    d = 3.0
    t = t_axis(d)
    scale = [0, 2, 4, 7, 9, 12, 14, 16, 19, 21, 24, 26, 28, 31]
    harp = np.zeros(n_of(d))
    for i, s in enumerate(scale):
        at = 0.07 * i
        harp += place_at(d, pluck(rng, d - at, 196 * 2 ** (s / 12), 0.9) * (0.6 + 0.03 * i), at)
    pad = np.zeros(n_of(d))
    for fr in hz(130.8, 0, 7, 12, 16, 19):
        voice = osc(d, fr, [1, 0.6, 0.45, 0.3, 0.2, 0.1], vibrato(d, 5.3, 0.007, rng))
        voice += osc(d, fr * 1.004, [1, 0.5, 0.3], vibrato(d, 4.7, 0.007, rng))
        pad += voice
    open_ = band(pad, 300, 1100) * 0.6 + band(pad, 1500, 3200) * 0.25
    pad = open_ * curve(d, (0, 0), (1.4, 0.7), (2.0, 1.0), (2.5, 0.6), (d, 0))
    pad += band(white(rng, d), 3000, 9000) * 0.02 * curve(d, (0, 0), (1.8, 1), (d, 0))
    leaves = band(colored(rng, d, 0.8), 1500, 7000) * swell(d, 0.5, 1.6, 1.2)
    birds = np.zeros(n_of(d))
    for at in (0.7, 1.0, 1.4, 1.75, 2.1):
        length = 0.16
        tt = t_axis(length)
        f = 2400 + 1600 * np.sin(2 * np.pi * (3 + 6 * rng.random()) * tt) + 1500 * tt / length
        birds += place_at(d, np.sin(2 * np.pi * np.cumsum(f) / SR) * np.sin(np.pi * tt / length) ** 2 * 0.2, at)
    sparkle = grains(rng, d, 90 * swell(d, 0.8, 1.8, 1.0), 4000, 11000, (0.001, 0.005), 0.5, bands=4)
    final = place_at(d, notes_bell(rng, d - 0.95, 1568, 0.9) * 0.5, 0.95)
    x = harp * 0.55 + pad * 0.12 + leaves * 0.15 + birds + sparkle * 0.3 + final
    return finish(tail(rng, x, d, 1.0, 0.35), -17)


# --- air -----------------------------------------------------------------------


def build_lift(rng):
    """A rushing updraft: wind swelling and climbing in pitch, a thin whistle riding it."""
    d = 1.2
    t = t_axis(d)
    cen = np.interp(t, [0, d], [300, 2500])
    base = colored(rng, d, 1)
    wind = np.zeros(n_of(d))
    chunk = n_of(0.1)
    for i in range(0, len(t), chunk):
        c = cen[min(i + chunk // 2, len(t) - 1)]
        seg = band(base, c * 0.55, min(c * 1.8, 18000), order=2)[i : i + chunk]
        wind[i : i + len(seg)] = seg
    wind = band(wind, 150, 9000) * swell(d, 0.35, 0.8, 0.35)
    low = band(colored(rng, d, 2), 40, 300) * swell(d, 0.3, 0.7, 0.4)
    whistle = osc(d, np.interp(t, [0, d], [500, 1500]), [1, 0.1]) * swell(d, 0.4, 0.8, 0.35) * vibrato(d, 6, 0.05, rng)
    return finish(tail(rng, wind * 0.9 + low * 0.5 + whistle * 0.06, d, 0.4, 0.2), -17)


def build_gust(rng):
    """A powerful gust blasting forward: a sharp blast of wind and a body of roar falling away."""
    d = 0.9
    t = t_axis(d)
    blast = band(colored(rng, d, 0.8), 300, 9000) * curve(d, (0, 0), (0.04, 1), (0.2, 0.9), (0.5, 0.35), (d, 0))
    body = band(colored(rng, d, 1.5), 60, 600) * curve(d, (0, 0), (0.05, 1), (0.35, 0.7), (d, 0))
    hiss = band(white(rng, d), 3000, 12000) * curve(d, (0, 0), (0.03, 1), (0.25, 0.2), (d, 0))
    swirl = 0.8 + 0.2 * np.sin(2 * np.pi * 9 * t)
    return finish(tail(rng, (blast * 0.7 + body * 0.9 + hiss * 0.25) * swirl, d, 0.4, 0.2), -15)


def build_rune_circle(rng):
    """A rune circle opening: a resonant gong, a deep hum, harmonics ringing around a circle."""
    d = 1.5
    t = t_axis(d)
    f = 146.8
    gong = modes(rng, d, [(f * r, 1.2 / r**0.5, 0.65**i) for i, r in enumerate((1.0, 1.5, 2.0, 2.4, 3.0, 4.02, 5.43))], 0.004)
    hum = osc(d, f, [1, 0.5, 0.3, 0.2], vibrato(d, 4, 0.004)) + osc(d, f * 1.5, [0.6, 0.2])
    hum = band(hum, high=2000) * swell(d, 0.25, 0.7, 0.55)
    ring = np.zeros(n_of(d))
    for k, at in enumerate(np.linspace(0.05, 0.65, 8)):
        ring += place_at(d, notes_bell(rng, d - at, 587.3 * 2 ** (((0, 4, 7, 12, 16, 19, 24, 28)[k]) / 12), 0.6) * 0.3, at)
    sub = thump(rng, d, 90, 55, 0.3)
    return finish(tail(rng, gong * 0.7 + hum * 0.35 + ring + sub * 0.6, d, 0.7, 0.3, 5000), -16)


def main():
    write_ogg("spells/trace", build_trace)
    write_ogg("spells/fizzle", build_fizzle)
    write_ogg("spells/no_ether", build_no_ether)
    write_ogg("spells/learn", build_learn)
    write_ogg("spells/glyph_fire", build_glyph_fire)
    write_ogg("spells/glyph_wall", build_glyph_wall)
    write_ogg("spells/glyph_frost", build_glyph_frost)
    write_ogg("spells/glyph_storm", build_glyph_storm)
    write_ogg("spells/glyph_blink", build_glyph_blink)
    write_ogg("spells/glyph_bloom", build_glyph_bloom)
    write_ogg("spells/glyph_lift", build_glyph_lift)
    write_ogg("spells/glyph_gust", build_glyph_gust)
    write_ogg("spells/spark", build_spark)
    write_ogg("spells/spark_hit", build_spark_hit)
    write_ogg("spells/firebolt_launch", build_firebolt_launch)
    write_ogg("spells/firebolt_impact", build_firebolt_impact)
    write_ogg("spells/meteor_call", build_meteor_call)
    write_ogg("spells/meteor_fall", build_meteor_fall)
    write_ogg("spells/meteor_impact", build_meteor_impact)
    write_ogg("spells/wall_rise", build_wall_rise)
    write_ogg("spells/wall_crumble", build_wall_crumble)
    write_ogg("spells/frost_cast", build_frost_cast)
    write_ogg("spells/frost_burst", build_frost_burst)
    write_ogg("spells/thaw", build_thaw)
    write_ogg("spells/storm_charge", build_storm_charge)
    write_ogg("spells/blink_out", build_blink_out)
    write_ogg("spells/blink_in", build_blink_in)
    write_ogg("spells/bloom", build_bloom)
    write_ogg("spells/bloom_grand", build_bloom_grand)
    write_ogg("spells/lift", build_lift)
    write_ogg("spells/gust", build_gust)
    write_ogg("spells/rune_circle", build_rune_circle)


if __name__ == "__main__":
    main()
