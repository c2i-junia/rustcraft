#!/usr/bin/env python3
"""Procedurally generates the sounds of the natural disasters into assets/sounds/disaster/:
the tornado (a freight-train roar and the debris tumbling in its wind), the volcanic eruption
(a sub-bass rumble, two huge blasts, the hiss of a lava fountain) and the tsunami (the roar of a
wave coming, the wave crashing on land, the torrent running over it), and three smashes of wood
and stone. They are played in space, mono, from far away to right beside the player.

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output), so
that they sound of a piece with the others; every sound is synthesised here, entirely original
(MIT, like the code). Roars are filtered noise under slow swells, a train's chugging is noise
amplitude-modulated by low-passed noise, a howl is a few wavering partials smeared by noise,
crackles and knocks are granular clusters, size comes from convolution with a synthetic tail.
The loops are `d` seconds of noise crossfaded over their own seam, under swells of whole
numbers of cycles, so that they wrap without a click (and `sound_master.LOOPS` filters them
circularly).

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_disaster_sounds.py [output_dir] [--only PREFIX]
"""

import sys
from pathlib import Path

import numpy as np
from scipy.signal import fftconvolve

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import (
    SR,
    band,
    colored,
    drops,
    env,
    finish,
    grains,
    loop_swell,
    loudness,
    mix,
    modes,
    n_of,
    place_at,
    plinks,
    seam,
    t_axis,
    thump,
    white,
    write_ogg,
)

# --- shared voices ----------------------------------------------------------


def unit(x):
    return x / (np.std(x) or 1.0)


def flutter(rng, length, rate, depth):
    """A fast irregular modulation around 1: noise low-passed at `rate` Hz."""
    m = unit(band(white(rng, length), high=rate, order=2))
    return np.clip(1 + depth * m, 0.05, None)


def irregular(rng, length, d, depth, cycles=(1, 2, 3, 4, 7, 11)):
    """Swells of whole numbers of cycles per `d` s, never below zero: surges that wrap."""
    return np.clip(loop_swell(rng, length, d, depth, cycles), 0.05, None)


def tail(rng, d, decay, high, low=None):
    """A synthetic reverb tail: noise decaying with `decay` s, dull (`high` Hz), a little pre-delay."""
    ir = band(white(rng, d), low, high) * env(d, 0.02, decay)
    ir = place_at(d, ir, 0.012)
    return ir / np.sqrt(np.sum(ir**2))


def verb(x, ir, wet, extra=0.0):
    """`x` with its tail `ir` mixed in at `wet`, `extra` seconds longer."""
    y = fftconvolve(x, ir)[: len(x) + n_of(extra)]
    return mix(x, y * wet)


def howl(rng, length, d, freqs, wander, depth):
    """A whistle: partials whose pitch wavers over whole numbers of cycles every `d` s, each one
    smeared by noise and swelling on its own, so that it is wind over an edge, not a tone."""
    t = t_axis(length)
    out = np.zeros(len(t))
    for i, f0 in enumerate(freqs):
        pitch = f0 * (1 + wander * sum(np.sin(2 * np.pi * k * t / d + rng.uniform(0, 6.28)) / k for k in (1, 2, 3)) / 1.8)
        pitch = pitch * (1 + 0.004 * unit(band(white(rng, length), high=6)))
        tone = np.sin(2 * np.pi * np.cumsum(pitch) / SR + rng.uniform(0, 6.28))
        smear = flutter(rng, length, 25, 0.5)
        sw = irregular(rng, length, d, depth, (1, 2, 3)) ** 2
        out += tone * smear * sw / (1 + i * 0.6)
    return out + band(colored(rng, length, 0.5), freqs[0] * 0.8, freqs[-1] * 1.3, order=3) * 0.25


def wood_knock(rng, f0, tau, loud=1.0):
    """One knock of wood: a few damped inharmonic modes, a dull tick on top."""
    d = tau * 8 + 0.03
    ring = modes(rng, d, [(f0, tau, 1.0), (f0 * 2.34, tau * 0.55, 0.45), (f0 * 3.9, tau * 0.3, 0.2)], 0.03)
    tick = band(white(rng, d), 600, 4500) * env(d, 0.0002, 0.0015)
    return (ring + tick * 0.5) * loud


def stone_hit(rng, f0, tau, loud=1.0):
    """A stone on stone: a higher, drier ring and a gritty burst."""
    d = tau * 8 + 0.03
    ring = modes(rng, d, [(f0, tau, 1.0), (f0 * 1.59, tau * 0.7, 0.5), (f0 * 2.76, tau * 0.4, 0.3)], 0.04)
    grit = band(white(rng, d), 1000, 8000) * env(d, 0.0002, 0.004)
    return (ring * 0.7 + grit * 0.6) * loud


def scatter(rng, length, d, events):
    """Lays `events` = [(time, sound), ...] into `length` s, wrapping past the end onto the start."""
    n = n_of(length)
    out = np.zeros(n)
    for t, s in events:
        start = n_of(t) % n
        for i in range(0, len(s), n):
            seg = s[i : i + n]
            at = (start + i) % n
            first = min(len(seg), n - at)
            out[at : at + first] += seg[:first]
            out[: len(seg) - first] += seg[first:]
    return out


def loop_end(y, d, xf, db=-22):
    """Seam the `d + xf` s `y` into a `d` s loop and set its loudness."""
    y = seam(y, d, xf)
    return y * 10 ** ((db - loudness(y)) / 20)


def poisson_times(rng, length, rate, shape=None):
    count = rng.poisson(rate * length)
    t = rng.uniform(0, length, count)
    if shape is not None:
        keep = rng.uniform(0, 1, count) < shape(t)
        t = t[keep]
    return t


# --- tornado ----------------------------------------------------------------


def build_tornado_roar(rng):
    """Seamless 12 s freight-train roar: dense low-mid noise chugging, a deep rumble, a wavering howl."""
    d, xf = 12.0, 2.0
    length = d + xf
    swell = irregular(rng, length, d, 0.22, (1, 2, 3, 5))
    chug = flutter(rng, length, 14, 0.45) * flutter(rng, length, 3, 0.25)
    dense = band(white(rng, length), 120, 1400, order=3) * chug
    mid = band(colored(rng, length, 0.8), 400, 3200, order=2) * flutter(rng, length, 9, 0.5)
    rumble = band(colored(rng, length, 2), 22, 130, order=3)
    body = band(colored(rng, length, 1.4), 70, 420, order=2) * flutter(rng, length, 6, 0.4)
    whistle = howl(rng, length, d, [520, 790, 1180, 1710], 0.05, 0.45)
    y = (dense * 0.8 + mid * 0.3 + body * 0.7 + rumble * 1.4) * swell + whistle * 0.06 * swell**2
    y = band(y, high=7500, order=2)
    return loop_end(y, d, xf, -21)


def build_tornado_debris(rng):
    """Seamless 9 s loop: knocks, crackles and snaps of debris tumbling in a gusty bed."""
    d, xf = 9.0, 1.5
    length = d + xf
    gust = irregular(rng, length, d, 0.45, (1, 2, 3, 5, 8))
    bed = band(colored(rng, length, 1.1), 90, 2200, order=2) * gust * flutter(rng, length, 8, 0.3)
    bed += band(colored(rng, length, 2), 25, 110) * gust * 1.2
    whistle = howl(rng, length, d, [610, 930], 0.07, 0.6)
    events = []
    # Knocks come in tumbling clusters, harder in the gusts
    for t in poisson_times(rng, length, 5.0):
        for k in range(int(rng.integers(1, 6))):
            f0 = rng.choice([rng.uniform(110, 260), rng.uniform(300, 900)])
            events.append((t + k * rng.uniform(0.03, 0.12), wood_knock(rng, f0, rng.uniform(0.008, 0.04), rng.uniform(0.4, 1.2))))
    for t in poisson_times(rng, length, 2.0):
        events.append((t, stone_hit(rng, rng.uniform(900, 2400), rng.uniform(0.004, 0.012), rng.uniform(0.2, 0.6))))
    knocks = scatter(rng, length, d, events)
    crackle = grains(rng, length, gust**2 * 160.0, 700, 6500, (0.0002, 0.0012), 0.9)
    snaps = grains(rng, length, gust**3 * 6.0, 1200, 5500, (0.0006, 0.003), 0.5, bands=3)
    y = bed * 1.0 + whistle * 0.04 * gust + knocks * 0.45 + crackle * 0.16 + snaps * 0.5
    y = band(y, high=9000)
    return loop_end(y, d, xf, -23)


# --- eruption ---------------------------------------------------------------


def build_eruption_rumble(rng):
    """Seamless 14 s loop: sub-bass with irregular surges, the earth shaking, rock cracking far off."""
    d, xf = 14.0, 2.0
    length = d + xf
    surge = irregular(rng, length, d, 0.55, (1, 2, 3, 4, 7, 11, 17))
    sub = band(colored(rng, length, 2), 18, 80, order=3) * surge
    shake = band(colored(rng, length, 1.5), 50, 260, order=2) * flutter(rng, length, 7, 0.6) * surge**1.5
    grind = band(colored(rng, length, 1), 200, 1100, order=2) * flutter(rng, length, 5, 0.7) * surge**2.5
    cracks = grains(rng, length, 40.0 * surge**2, 300, 3500, (0.0008, 0.006), 1.0, bands=4)
    thuds = np.zeros(n_of(length))
    for t in poisson_times(rng, length, 0.5):
        thuds += place_at(length, thump(rng, 0.6, rng.uniform(55, 90), 32, 0.15, rng.uniform(0.3, 1.0)), t % (length - 0.6))
    y = sub * 1.6 + shake * 0.8 + grind * 0.25 + cracks * 0.07 + thuds * 0.5
    y = band(y, high=3500)
    return loop_end(y, d, xf, -21)


def blast(rng, d, boom_f, debris_decay, crack_gain, tail_decay, tail_wet, seed_shift=0.0):
    """A volcanic explosion: a sharp low boom, a crack, a roar of debris, rock falling, and a long
    rolling tail whose brightness dies away."""
    n = n_of(d)
    t = t_axis(d)
    boom = thump(rng, d, boom_f * 1.8, boom_f * 0.45, 0.45) * 1.2
    sub = band(colored(rng, d, 2), 15, 90, order=3) * env(d, 0.01, 1.1)
    crack = band(white(rng, d), 150, 4500) * env(d, 0.0008, 0.035) * crack_gain
    punch = band(white(rng, d), 50, 400) * env(d, 0.002, 0.2)
    roar = band(colored(rng, d, 1.1), 60, 1800, order=2) * env(d, 0.06, debris_decay) * flutter(rng, d, 10, 0.4)
    # The roar dulls as it goes: darker and darker copies
    dull = band(colored(rng, d, 1.5), 40, 300) * env(d, 0.1, debris_decay * 1.8) * 0.9
    rocks = grains(rng, d, env(d, 0.05, debris_decay * 0.8) * 500.0, 250, 5000, (0.001, 0.008), 1.0, bands=5)
    falls = np.zeros(n)
    for _ in range(int(rng.integers(5, 10))):
        at = rng.uniform(0.4, d * 0.65)
        hit = thump(rng, 0.5, rng.uniform(60, 120), 40, 0.08, rng.uniform(0.15, 0.5))
        falls += place_at(d, hit, at)
    x = boom * 1.0 + sub * 1.1 + crack * 0.7 + punch * 0.8 + roar * 0.9 + dull * 0.8 + rocks * 0.12 + falls * 0.6
    x = band(x, high=9000)
    x = verb(x, tail(rng, 3.5, tail_decay, 1800, 30), tail_wet)
    return x[:n]


def build_eruption_blast1(rng):
    """6 s: a deep boom, a long roar and a rolling tail."""
    return finish(blast(rng, 6.0, 60, 1.2, 1.0, 1.6, 2.6), -20)


def build_eruption_blast2(rng):
    """5.5 s: a sharper, higher blast with a shorter, rockier roar."""
    return finish(blast(rng, 5.5, 85, 0.8, 1.6, 1.1, 2.0), -20)


def build_lava_hiss(rng):
    """Seamless 7 s lava fountain: a steady hiss, thick bubbling, spatter popping."""
    d, xf = 7.0, 1.5
    length = d + xf
    swell = irregular(rng, length, d, 0.2, (1, 2, 3, 5))
    hiss = band(colored(rng, length, 0.4), 1800, 9500, order=2) * flutter(rng, length, 30, 0.35) * swell
    roar = band(colored(rng, length, 1.3), 80, 700, order=2) * swell
    bubbles = plinks(rng, length, 28, 90, 420)
    bubbles = band(bubbles, 70, 1200)
    spatter = drops(rng, length, 55, 900, 7000, (0.0004, 0.004), 1.0, kernels=30)
    pops = grains(rng, length, 14 * swell, 400, 3500, (0.002, 0.01), 0.8, bands=4)
    y = hiss * 0.45 + roar * 0.7 + bubbles * 0.7 + spatter * 0.28 + pops * 0.25
    return loop_end(y, d, xf, -23)


# --- tsunami ----------------------------------------------------------------


def build_tsunami_roar(rng):
    """Seamless 12 s: the far roar of a huge wave, low and enormous, with foam hissing on top."""
    d, xf = 12.0, 2.0
    length = d + xf
    surge = irregular(rng, length, d, 0.3, (1, 2, 3, 5))
    ocean = band(colored(rng, length, 1.5), 35, 500, order=3) * surge * flutter(rng, length, 4, 0.3)
    sub = band(colored(rng, length, 2), 20, 90, order=3) * surge
    mid = band(colored(rng, length, 1), 300, 2200, order=2) * flutter(rng, length, 6, 0.4) * surge**1.5
    foam = band(colored(rng, length, 0.3), 1800, 8500, order=2) * flutter(rng, length, 20, 0.35) * surge**2
    y = ocean * 1.0 + sub * 1.0 + mid * 0.35 + foam * 0.16
    return loop_end(y, d, xf, -21)


def build_wave_crash(rng):
    """7 s: the swell builds, the wave slams down, foam washes over the ground and hisses away."""
    d = 7.0
    n = n_of(d)
    t = t_axis(d)
    hit = 0.9
    rise = np.clip(t / hit, 0, 1) ** 2.2 * (t < hit)
    build = band(colored(rng, d, 1.2), 80, 2500) * rise * flutter(rng, d, 10, 0.3)
    after = np.clip((t - hit) / 0.02, 0, 1)
    boom = place_at(d, thump(rng, 1.5, 85, 34, 0.35) * 1.3, hit)
    slam = place_at(d, band(white(rng, 1.5), 60, 2500) * env(1.5, 0.003, 0.18), hit)
    splash = place_at(d, band(white(rng, 3.0), 900, 9000) * env(3.0, 0.004, 0.5), hit)
    wash = band(colored(rng, d, 0.8), 150, 3500) * after * np.exp(-np.maximum(t - hit, 0) / 1.5) * flutter(rng, d, 12, 0.35)
    foam = band(colored(rng, d, 0.2), 2000, 9000) * after * np.exp(-np.maximum(t - hit, 0) / 2.6) * flutter(rng, d, 28, 0.4)
    hiss = band(white(rng, d), 3500, 10000) * after * np.exp(-np.maximum(t - hit, 0) / 3.4) * 0.25
    drain = band(colored(rng, d, 1.5), 40, 400) * after * np.exp(-np.maximum(t - hit, 0) / 2.0)
    x = build * 0.5 + boom * 0.9 + slam * 0.7 + splash * 0.35 + wash * 0.55 + foam * 0.2 + hiss * 0.14 + drain * 0.8
    x = verb(x, tail(rng, 2.0, 0.5, 2500, 40), 1.0)[:n]
    return finish(x, -20)


def build_rushing_water(rng):
    """Seamless 8 s: a torrent over land: turbulent roar, boiling bubbles, slaps against things."""
    d, xf = 8.0, 1.5
    length = d + xf
    swell = irregular(rng, length, d, 0.15, (1, 2, 3, 5))
    roar = band(colored(rng, length, 0.9), 120, 4500, order=2) * flutter(rng, length, 18, 0.5) * swell
    low = band(colored(rng, length, 1.6), 40, 300, order=2) * flutter(rng, length, 3, 0.3) * swell
    froth = band(colored(rng, length, 0.3), 2500, 9500, order=2) * flutter(rng, length, 40, 0.5) * swell
    gurgle = plinks(rng, length, 60, 250, 1100)
    boil = drops(rng, length, 700, 800, 6500, (0.0008, 0.004), 0.8, kernels=30)
    slaps = drops(rng, length, 9, 150, 900, (0.006, 0.03), 0.7, kernels=14)
    y = roar * 0.8 + low * 0.9 + froth * 0.12 + gurgle * 0.12 + boil * 0.07 + slaps * 0.35
    return loop_end(y, d, xf, -22)


# --- debris -----------------------------------------------------------------


def smash(rng, d, wood, stone, creak, falling):
    """A structure failing: a wrenching creak, a first big impact, splintering, and the pieces
    falling and settling."""
    n = n_of(d)
    events = []
    # The main blow, then the fall of the pieces
    for k in range(int(wood)):
        events.append((rng.uniform(0.0, d * 0.7) if k else 0.0, wood_knock(rng, rng.uniform(90, 700), rng.uniform(0.01, 0.06), (1.4 if k == 0 else rng.uniform(0.2, 0.8)))))
    for k in range(int(stone)):
        events.append((rng.uniform(0.0, d * 0.75) if k else 0.01, stone_hit(rng, rng.uniform(500, 2200), rng.uniform(0.006, 0.025), (1.2 if k == 0 else rng.uniform(0.2, 0.6)))))
    hits = scatter(rng, d, d, [(t, s) for t, s in events if t < d - 0.4])
    body = place_at(d, thump(rng, 0.5, 110, 45, 0.09, 1.2), 0.0)
    wrench = np.zeros(n)
    if creak:
        t = t_axis(creak)
        f = 180 + 120 * np.sin(2 * np.pi * 5 * t) + 800 * (t / creak)
        saw = np.sin(2 * np.pi * np.cumsum(f) / SR) + 0.5 * np.sin(4 * np.pi * np.cumsum(f) / SR)
        wrench = place_at(d, (saw * (0.5 + 0.5 * white(rng, creak)) * np.sin(np.pi * t / creak)) * 0.1, 0.0)
    splinter = grains(rng, d, env(d, 0.002, d * 0.3) * 4000.0, 800, 8000, (0.0002, 0.001), 0.9)
    rubble = grains(rng, d, env(d, 0.01, d * 0.4) * 1800.0 * falling, 200, 3500, (0.0005, 0.004), 0.9, bands=5)
    roar = band(colored(rng, d, 1), 80, 1800) * env(d, 0.01, d * 0.25) * 0.5
    x = hits + body * 1.0 + wrench + splinter * 0.12 + rubble * 0.1 + roar * 0.35
    x = verb(band(x, high=9500), tail(rng, 1.2, 0.3, 2800, 60), 0.5)[:n]
    return x


def build_debris_crash1(rng):
    """1.8 s: a roof torn off, all wood, a long wrench first."""
    return finish(smash(rng, 1.8, 16, 3, 0.25, 0.8), -21)


def build_debris_crash2(rng):
    """1.5 s: a wall collapsing, stone and timber, a heavy fall."""
    return finish(smash(rng, 1.5, 7, 12, 0.0, 1.5), -21)


def build_debris_crash3(rng):
    """2.2 s: a stone wall giving way, a long grumbling fall."""
    return finish(smash(rng, 2.2, 9, 18, 0.12, 1.8), -21)


def main():
    write_ogg("disaster/tornado_roar", build_tornado_roar)
    write_ogg("disaster/tornado_debris", build_tornado_debris)
    write_ogg("disaster/eruption_rumble", build_eruption_rumble)
    write_ogg("disaster/eruption_blast1", build_eruption_blast1)
    write_ogg("disaster/eruption_blast2", build_eruption_blast2)
    write_ogg("disaster/lava_hiss", build_lava_hiss)
    write_ogg("disaster/tsunami_roar", build_tsunami_roar)
    write_ogg("disaster/wave_crash", build_wave_crash)
    write_ogg("disaster/rushing_water", build_rushing_water)
    write_ogg("disaster/debris_crash1", build_debris_crash1)
    write_ogg("disaster/debris_crash2", build_debris_crash2)
    write_ogg("disaster/debris_crash3", build_debris_crash3)


if __name__ == "__main__":
    main()
