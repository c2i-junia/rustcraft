#!/usr/bin/env python3
"""Procedurally generates the sounds of the later features into assets/sounds/: the armour, the
bow and its arrows, the experience, the engraving table, the anvil, the trade and the villagers' voices,
the breeding and the taming, a mob falling into water, and the stings of the progress (a depth
reached, an achievement, a boss, the victory, the credits, a skin imported), and the critical
blows and the sweeps of the melee, and the mounts: a saddle put on, a boat's oars and a blow on its
hull, and the shield's parry and the crossbow's loading and shot, and the weight of the blows: the
swing of each weapon, a blow landing on each armour, a guard's clash, a guard broken and the chime of a
perfect parry, and the fishing: a rod cast,
a bite and the line drawn in; and the creatures of the seas and the deep caves: the fish, the
Mossback, the Shardling and the Slagcrawler; and the companions: horse armour put on, a lead
tied, a chest strapped on a donkey and a wolf's bite; and the furniture: a chair sat on, and an item
put in a frame or turned in it; and the alchemy: an alembic bubbling open, a potion drunk, a splash
potion shattering and a vial filled; and food chewed, a bite at a time; and the signal: the click of a lever or a button, a ram
that pushes or draws back, and an ejector that throws; and the gravity crystals: the hum of a lit
one, a seamless loop, and the whoomp of a body whose gravity turns; and the Ember Wings: a flap,
and the rush and the sparks of an ember dive; and the chain grapple: a throw, the hook catching,
the chain reeled in a click at a time, and let go; and the world that carries: the boing of a
bounce mushroom and the whirr of a zipline's pulley, a seamless loop; and the Storm Wings and
the Veil Wings: an electric dash and the zap of a full charge, the soft hum of a hover, and the
roaring wind of a wind river, both seamless loops; and the ether runes: a blink, a rising column
raised, an ether bridge opened and one of its slabs fading; and the ice axes biting into a
wall, and the wingbeat of a ridden wyvern; and the air accessories: the whoof of an air jump,
the Rocket Boots catching fire, their roar, a seamless loop, and their cough as the fuel runs
out; the creak of the Spring Soles fully charged and the twang of their jump, and the thud of
the Anvil Heels' slam; the blow of the Gust Bellows and the whoosh of the Dash Bracer; the
hiss of the jetpack, a seamless loop, and the clank of the magnetic boots catching a wall; and
the vehicles: an engine and a propeller, both seamless loops, a crash, and an
anchor dropped and lifted, and the whine of an electric motor and the hiss of an ion thruster,
both seamless loops; and electricity: the hum of a machine at work, the swish of a wind
turbine's blades and the whir of an air regenerator, all seamless loops, the zap of a Tesla
coil's arc, the clack of a breaker, a strike caught by a lightning rod, and the click of a ship's
plug.

Built with the primitives of `generate_sounds.py` (its seed, its loudness and its output), so
that they sound of a piece with the others; every sound is synthesised here, entirely original
(MIT, like the code). The chimes are struck bars and small bells, of our own tuning; metal is
banks of inharmonic modes, leather and cloth filtered noise, the bow a plucked string over a
wooden stave that creaks by stick-slip.

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_feature_sounds.py [output_dir] [--only PREFIX]
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_sounds import (
    NASAL,
    VOWEL_A,
    VOWEL_E,
    VOWEL_I,
    VOWEL_O,
    VOWEL_U,
    band,
    colored,
    contact_stone,
    contact_wood,
    curve,
    env,
    finish,
    formants,
    glottal,
    grains,
    density,
    hurt_of,
    loop_swell,
    loudness,
    mix,
    modes,
    n_of,
    outdoors,
    place_at,
    rubble,
    seam,
    sweep,
    t_axis,
    thump,
    vibrato,
    white,
    whoosh,
    write_ogg,
)

# --- shared voices ----------------------------------------------------------


def bell(rng, d, f0, tau, ratios=(1.0, 2.0, 2.99, 4.15), bright=0.5):
    """A small struck bell or bar: partials over `f0`, the higher dying sooner."""
    spec = [(f0 * r, tau / r**0.6, bright ** i) for i, r in enumerate(ratios)]
    return modes(rng, d, spec, 0.003)


def notes(rng, d, seq, tau=0.3, ratios=(1.0, 2.0, 2.99, 4.15), bright=0.5):
    """Bells struck one after the other, seq = [(time, freq, gain), ...]."""
    return mix(np.zeros(n_of(d)), *(place_at(d, bell(rng, d - t, f, tau, ratios, bright) * g, t) for t, f, g in seq))


def clinks(rng, d, times, f_low, f_high, tau=0.04):
    """Small metal pieces knocking: a short inharmonic ring each."""
    parts = []
    for t in times:
        f0 = rng.uniform(f_low, f_high)
        ring = modes(rng, 0.25, [(f0, tau, 1.0), (f0 * 2.32, tau * 0.6, 0.6), (f0 * 4.11, tau * 0.4, 0.35)], 0.04)
        tick = band(white(rng, 0.25), 3000, 12000) * env(0.25, 0.0002, 0.0008) * 0.4
        parts.append(place_at(d, (ring + tick) * rng.uniform(0.5, 1.0), t))
    return mix(np.zeros(n_of(d)), *parts)


def rustle(rng, d, swells, low=600, high=3500):
    """Leather or cloth moving: filtered noise in swells, swells = [(time, length), ...]."""
    out = np.zeros(n_of(d))
    for t, length in swells:
        x = band(colored(rng, length, 1), low, high) * np.sin(np.pi * t_axis(length) / length) ** 2
        out += place_at(d, x, t)
    creak = grains(rng, d, np.full(n_of(d), 250.0), low, high * 1.5, (0.0004, 0.002), 0.5, bands=3)
    return out + creak * 0.3 * (out != 0)


# --- armour -----------------------------------------------------------------

METALS = {
    # lowest ring, highest ring, its decay: bronze warmer and longer, iron brighter
    "bronze": (1300, 2600, 0.07),
    "iron": (2000, 4200, 0.05),
    # hard and glassy
    "diamond": (3000, 6400, 0.06),
}


def build_leather_on(rng):
    """A strap pulled tight: leather sliding then settling, with a soft pat."""
    d = 0.35
    x = rustle(rng, d, [(0.0, 0.16), (0.12, 0.18)], 500, 3000)
    pat = thump(rng, d, 160, 90, 0.025) * 0.5
    return finish(mix(x, place_at(d, pat, 0.2)), -25)


def build_leather_off(rng):
    d = 0.3
    x = rustle(rng, d, [(0.0, 0.22)], 700, 3800)
    return finish(x, -26)


def build_metal_on(rng, metal):
    """The piece slipped on: plates knocking, then settling on cloth."""
    low, high, tau = METALS[metal]
    d = 0.45
    knocks = clinks(rng, d, [0.0, 0.07 + rng.uniform(0, 0.02), 0.19 + rng.uniform(0, 0.03)], low, high, tau)
    cloth = rustle(rng, d, [(0.0, 0.2)], 600, 3000)
    return finish(outdoors(rng, knocks + cloth * 0.25, 0.08), -22)


def build_metal_off(rng, metal):
    low, high, tau = METALS[metal]
    d = 0.35
    knocks = clinks(rng, d, [0.0, 0.1 + rng.uniform(0, 0.02)], low * 0.9, high * 0.9, tau)
    cloth = rustle(rng, d, [(0.0, 0.18)], 600, 3000)
    return finish(outdoors(rng, knocks + cloth * 0.3, 0.08), -24)


def build_armour_break(rng):
    """A piece giving way: a snap, then its bits falling."""
    d = 0.6
    snap = band(white(rng, d), 1200, 9000) * env(d, 0.0003, 0.006)
    crack = modes(rng, d, [(620, 0.03, 1.0), (1540, 0.02, 0.7), (2900, 0.012, 0.5)], 0.05)
    bits = rubble(rng, d, 9, 2200, 5200, 0.05)
    return finish(outdoors(rng, snap * 0.6 + crack * 0.5 + bits * 0.6 + thump(rng, d, 200, 90, 0.03) * 0.4), -17)


# --- bow --------------------------------------------------------------------


def build_bow_draw(rng):
    """The stave bending: a stick-slip creak quickening as the string comes back, under a
    tightening hum."""
    d = 0.85
    rate = curve(d, (0, 18), (0.6, 55), (d, 70))
    phase = np.cumsum(rate) / 44100
    ticks = np.diff(np.floor(phase), prepend=0.0) * rng.uniform(0.5, 1.0, n_of(d))
    wood = modes(rng, 0.02, [(520, 0.004, 1.0), (1380, 0.002, 0.5), (2600, 0.001, 0.3)])
    creak = np.convolve(ticks, wood)[: n_of(d)]
    creak = band(creak, 300, 4000)
    hum = band(colored(rng, d, 1), 180, 900) * curve(d, (0, 0.0), (0.7, 0.4), (d, 0.3))
    shape = curve(d, (0, 0), (0.05, 0.7), (0.6, 1.0), (d, 0.6))
    return finish((creak + hum * 0.08) * shape, -26)


def build_bow_loose(rng):
    """The string let go: a low twang, the stave's knock and the arrow's hiss leaving."""
    d = 0.45
    f0 = rng.uniform(170, 190)
    string = modes(rng, d, [(f0 * k, 0.09 / k**0.5, 1 / k) for k in range(1, 8)], 0.004)
    string *= vibrato(d, 30, 0.004, rng)
    knock = place_at(d, contact_wood(rng, 0.7), 0.0)
    hiss = whoosh(rng, d, 1500, 7000, 0.01, 0.06)
    return finish(outdoors(rng, string * 0.7 + knock * 0.5 + hiss * 0.25), -18)


def build_arrow_hit_block(rng):
    """The head biting in, then the shaft quivering."""
    d = 0.5
    bite = band(white(rng, d), 800, 6000) * env(d, 0.0002, 0.004) + thump(rng, d, 300, 140, 0.02) * 0.6
    t = t_axis(d)
    quiver = np.sin(2 * np.pi * 420 * t) * (0.5 + 0.5 * np.sin(2 * np.pi * 38 * t)) * env(d, 0.003, 0.09)
    return finish(outdoors(rng, bite + band(quiver, 200, 3000) * 0.35), -20)


def build_arrow_hit_flesh(rng):
    """A dull thwack into a body."""
    d = 0.25
    body = thump(rng, d, 190, 70, 0.04) + band(colored(rng, d, 2), high=1200) * env(d, 0.0005, 0.02) * 0.8
    slap = band(white(rng, d), 600, 3500) * env(d, 0.0003, 0.006) * 0.4
    return finish(outdoors(rng, body + slap), -18)


def build_arrow_hit_player(rng):
    """The same thwack, through clothes."""
    d = 0.28
    body = thump(rng, d, 170, 65, 0.045) + band(colored(rng, d, 2), high=900) * env(d, 0.0005, 0.02) * 0.8
    cloth = band(colored(rng, d, 1), 900, 4000) * env(d, 0.002, 0.03) * 0.25
    return finish(outdoors(rng, body + cloth), -18)


def build_arrow_pickup(rng):
    """The shaft pulled out and tapped against the others in the quiver."""
    d = 0.3
    pull = band(colored(rng, d, 1), 1200, 5000) * env(d, 0.005, 0.03)
    taps = mix(np.zeros(n_of(d)), *(place_at(d, contact_wood(rng, 0.35)[: n_of(0.15)] * g, t) for t, g in ((0.07, 1.0), (0.15, 0.6))))
    return finish(pull * 0.3 + taps, -23)


# --- experience -------------------------------------------------------------


def build_orb(rng, f0):
    """A drop of light: a tiny glassy bell, quickly gone."""
    d = 0.22
    x = bell(rng, d, f0, 0.07, (1.0, 2.0, 3.01), 0.35)
    shimmer = band(white(rng, d), 6000, 12000) * env(d, 0.001, 0.01) * 0.05
    return finish(x + shimmer, -25)


def build_level_up(rng):
    """Three bells climbing a major chord, the last ringing on with its octave."""
    d = 1.1
    f = 784.0
    seq = [(0.0, f, 0.8), (0.09, f * 1.26, 0.85), (0.18, f * 1.5, 0.9), (0.18, f * 2.0, 0.35)]
    x = notes(rng, d, seq, 0.32)
    sparkle = grains(rng, d, density(d, 0.2, 0.25, 120), 5000, 11000, (0.0005, 0.002), 0.5, bands=3)
    return finish(outdoors(rng, x + sparkle * 0.04, 0.15), -19)


# --- engraving table --------------------------------------------------------


def build_engraving_open(rng):
    """Stone lid sliding aside, and a low hum waking under it."""
    d = 0.7
    grind = grains(rng, d, density(d, 0.04, 0.12, 2500), 400, 4000, (0.0003, 0.0015), 0.7)
    knock = contact_stone(rng, 0.5)[: n_of(d)]
    t = t_axis(d)
    hum = (np.sin(2 * np.pi * 110 * t) + 0.4 * np.sin(2 * np.pi * 165 * t)) * curve(d, (0, 0), (0.25, 0.5), (d, 0))
    return finish(grind * 0.4 + place_at(d, knock * 0.6, 0.12)[: n_of(d)] + hum * 0.25, -22)


def build_enchant(rng):
    """A rising shimmer of bells, and the hum that bound it fading."""
    d = 1.0
    base = 523.0
    seq = [(i * 0.07, base * r, 0.5 + 0.1 * i) for i, r in enumerate((1.0, 1.19, 1.5, 1.78, 2.0))]
    x = notes(rng, d, seq, 0.25, (1.0, 2.76, 5.4), 0.35)
    t = t_axis(d)
    hum = np.sin(2 * np.pi * 220 * t) * vibrato(d, 5, 0.3, rng) * curve(d, (0, 0.5), (d, 0))
    sparkle = grains(rng, d, density(d, 0.1, 0.3, 300), 4000, 11000, (0.0004, 0.002), 0.6, bands=3)
    return finish(outdoors(rng, x + hum * 0.08 + sparkle * 0.06, 0.15), -19)


def build_enchant_refused(rng):
    """The hum trying to wake and dying: a dull falling tone under a thud."""
    d = 0.4
    t = t_axis(d)
    f = 180 * np.exp(-t / 0.4)
    tone = np.sin(2 * np.pi * np.cumsum(f) / 44100) * env(d, 0.01, 0.12)
    body = thump(rng, d, 140, 70, 0.04)
    return finish(band(tone * 0.6 + body, high=1500), -22)


# --- anvil ------------------------------------------------------------------


def anvil_strike(rng, f0, tau):
    """A hammer on the anvil: a heavy inharmonic ring over a dull knock."""
    d = 0.9
    ring = modes(rng, d, [(f0, tau, 1.0), (f0 * 2.76, tau * 0.7, 0.7), (f0 * 5.40, tau * 0.45, 0.45), (f0 * 8.93, tau * 0.3, 0.25)], 0.01)
    tick = band(white(rng, d), 2500, 10000) * env(d, 0.0002, 0.002) * 0.5
    knock = thump(rng, d, 180, 90, 0.03) * 0.6
    return ring + tick + knock


def build_anvil_open(rng):
    """The hammer laid on the anvil: a light double tap."""
    d = 0.6
    taps = clinks(rng, d, [0.0, 0.11], 1700, 2100, 0.09)
    return finish(outdoors(rng, taps, 0.1), -24)


def build_anvil_use(rng):
    """Two strikes of the hammer, the second the louder."""
    d = 1.2
    first = anvil_strike(rng, 1150, 0.16) * 0.6
    second = anvil_strike(rng, 1180, 0.22)
    x = place_at(d, first, 0.0) + place_at(d, second, 0.22)
    return finish(outdoors(rng, x, 0.12), -19)


# --- trade ------------------------------------------------------------------


def build_trade_open(rng):
    """A satchel opened onto the counter."""
    d = 0.35
    x = rustle(rng, d, [(0.0, 0.14)], 700, 3500)
    knock = contact_wood(rng, 0.5)[: n_of(0.2)]
    return finish(mix(x, place_at(d, knock * 0.8, 0.12)), -23)


def build_trade_done(rng):
    """Coins counted out onto the counter."""
    d = 0.55
    times = np.sort(rng.uniform(0.0, 0.25, 5))
    coins = clinks(rng, d, times, 3200, 5600, 0.05)
    return finish(outdoors(rng, coins, 0.08), -21)


def build_trade_refused(rng):
    """A coin put down flat and pushed back: a dead tick and a low thud."""
    d = 0.3
    tick = modes(rng, d, [(2400, 0.008, 1.0), (5300, 0.004, 0.4)])
    body = thump(rng, d, 130, 65, 0.04)
    return finish(band(tick * 0.4 + place_at(d, body, 0.04), high=2500), -22)


# --- villagers --------------------------------------------------------------

# Pitch, vowels and breath of each trade's voice: the farmer warm, the smith gruff and low, the
# cartographer quick and high, the fisher husky, the shepherd soft and mid, the librarian thin and
# precise, the healer gentle and airy, the mason deep and round. They speak no words, a hum and a
# vowel or two.
VILLAGERS = {
    "farmer": (150, [NASAL, VOWEL_O, VOWEL_A], 0.08),
    "smith": (100, [VOWEL_U, VOWEL_A, VOWEL_O], 0.2),
    "cartographer": (205, [VOWEL_E, VOWEL_I, NASAL], 0.06),
    "fisher": (130, [VOWEL_O, VOWEL_E, VOWEL_U], 0.16),
    "shepherd": (170, [VOWEL_A, NASAL, VOWEL_E], 0.1),
    "librarian": (225, [VOWEL_I, VOWEL_E, VOWEL_O], 0.04),
    "healer": (190, [VOWEL_A, VOWEL_O, NASAL], 0.14),
    "mason": (115, [VOWEL_O, VOWEL_U, NASAL], 0.12),
}


def villager_voice(rng, villager, syllables, rise):
    """A few syllables at the voice's pitch, the last one bending up (`rise` > 1) or down."""
    f0, vowels, breath = VILLAGERS[villager]
    out = []
    for i, length in enumerate(syllables):
        last = i == len(syllables) - 1
        start = f0 * rng.uniform(0.95, 1.08)
        end = start * (rise if last else rng.uniform(0.9, 1.05))
        f = curve(length, (0, start), (length, end))
        x = glottal(rng, f, breath, 0.015)
        spec = vowels[(i + rng.integers(2)) % len(vowels)]
        x = formants(x, spec, 0.15) * env(length, 0.02, length * 0.4)
        out.append((x, length))
    d = sum(length for _, length in out) + 0.05 * len(out) + 0.1
    t, y = 0.0, np.zeros(n_of(d))
    for x, length in out:
        y += place_at(d, x, t)
        t += length + rng.uniform(0.02, 0.06)
    return y


def build_villager_cry(rng, villager, variant):
    syllables, rise = ([0.14, 0.22], 1.15) if variant == 1 else ([0.12, 0.1, 0.2], 0.85)
    return finish(outdoors(rng, villager_voice(rng, villager, syllables, rise)), -21)


def build_villager_hurt(rng, villager):
    x = villager_voice(rng, villager, [0.16], 0.8)
    return hurt_of(rng, x * 0.8, -16, VILLAGERS[villager][0])


# --- animals ----------------------------------------------------------------


def build_love(rng):
    """Hearts rising: two soft notes climbing, a bubble of air between."""
    d = 0.6
    x = notes(rng, d, [(0.0, 880, 0.7), (0.11, 1175, 0.8)], 0.18, (1.0, 2.0, 3.0), 0.25)
    return finish(outdoors(rng, x, 0.1), -24)


def build_birth(rng):
    """A soft pop, then three little notes rising."""
    d = 0.7
    pop = thump(rng, d, 380, 180, 0.03) + band(colored(rng, d, 1), 300, 2500) * env(d, 0.002, 0.02) * 0.3
    x = notes(rng, d, [(0.1, 1046, 0.5), (0.17, 1318, 0.55), (0.24, 1568, 0.6)], 0.15, (1.0, 2.0, 3.0), 0.25)
    return finish(outdoors(rng, pop * 0.6 + x, 0.1), -21)


def build_tamed(rng):
    """A warm chord, struck together, and a breath of contentment under it."""
    d = 0.9
    x = notes(rng, d, [(0.0, 659, 0.7), (0.02, 830, 0.6), (0.04, 988, 0.5)], 0.35, (1.0, 2.0, 3.0), 0.3)
    breath = band(colored(rng, d, 1), 200, 1200) * curve(d, (0, 0), (0.2, 0.3), (0.7, 0))
    return finish(outdoors(rng, x + breath * 0.15, 0.12), -20)


def build_mob_splash(rng):
    """A body flopping into water: a slap, a short spray and a few bubbles."""
    total = 0.7
    entry = band(colored(rng, total, 1), 200, 4000) * env(total, 0.003, 0.05)
    spray = band(white(rng, total), 2000, 8000) * env(total, 0.008, 0.08)
    gulp = thump(rng, total, 260, 110, 0.04)
    parts = [entry * 0.6, spray * 0.1, gulp * 0.3]
    for offset in np.sort(rng.exponential(0.1, 14)):
        if offset > total - 0.15:
            continue
        f0 = rng.uniform(300, 1100)
        tau = 0.015 * 900 / f0
        t = t_axis(tau * 8)
        bubble = np.sin(2 * np.pi * np.cumsum(f0 * (1 + 2.5 * t)) / 44100) * env(tau * 8, 0.001, tau)
        parts.append(place_at(total, bubble * rng.uniform(0.15, 0.4), 0.02 + offset))
    return finish(outdoors(rng, mix(*parts)), -18)


# --- progress ---------------------------------------------------------------


def build_depth(rng):
    """A low, discreet sting: a deep fifth swelling out of nothing, and a far bell."""
    d = 2.0
    t = t_axis(d)
    drone = sum(g * np.sin(2 * np.pi * f * t + rng.uniform(0, 6.3)) for f, g in ((55, 1.0), (82.5, 0.6), (110, 0.3)))
    drone *= curve(d, (0, 0), (0.5, 1.0), (d, 0))
    far = place_at(d, bell(rng, d, 330, 0.5, (1.0, 2.76, 5.4), 0.3), 0.3)[: n_of(d)]
    return finish(drone + band(far, high=2000) * 0.15, -26)


def build_achievement(rng):
    """A short bright chime: two bells, a fifth apart."""
    d = 0.8
    x = notes(rng, d, [(0.0, 1046, 0.8), (0.1, 1568, 0.9)], 0.25, (1.0, 2.0, 2.99, 4.15), 0.4)
    return finish(x, -21)


def build_boss_bar(rng):
    """Something great has noticed you: a deep drum, and a low dissonant swell."""
    d = 1.6
    drum = thump(rng, d, 90, 38, 0.25) + band(colored(rng, d, 2), high=300) * env(d, 0.002, 0.1) * 0.5
    t = t_axis(d)
    saw = sum(((t * f) % 1.0) * 2 - 1 for f in (73.4, 77.8))
    swell = band(saw, high=600) * curve(d, (0, 0), (0.5, 0.5), (1.1, 0.4), (d, 0))
    return finish(outdoors(rng, drum + swell * 0.3, 0.2), -18)


def build_victory(rng):
    """The boss beaten: bells climbing to a chord that rings out."""
    d = 2.4
    f = 523.0
    seq = [(0.0, f, 0.6), (0.12, f * 1.26, 0.65), (0.24, f * 1.5, 0.7), (0.42, f * 2.0, 0.8), (0.42, f * 1.26 * 2, 0.4), (0.42, f * 1.5 * 2, 0.35)]
    x = notes(rng, d, seq, 0.6)
    t = t_axis(d)
    pad = sum(np.sin(2 * np.pi * g * t) for g in (f / 2, f * 0.75)) * curve(d, (0, 0), (0.5, 0.4), (d, 0))
    return finish(outdoors(rng, x + pad * 0.1, 0.2), -17)


def build_credits(rng):
    """A warm chord opening slowly, as the names start to rise."""
    d = 2.2
    t = t_axis(d)
    chord = sum(g * np.sin(2 * np.pi * f * t) * vibrato(d, 4.5, 0.002, rng) for f, g in ((196, 1.0), (247, 0.7), (294, 0.6), (392, 0.3)))
    chord *= curve(d, (0, 0), (0.7, 1.0), (d, 0))
    x = notes(rng, d, [(0.5, 784, 0.25)], 0.5)
    return finish(chord + x, -23)


def build_skin_import(rng):
    """A skin taken in: a soft blip and its answer a fourth higher."""
    d = 0.3
    x = notes(rng, d, [(0.0, 784, 0.7), (0.07, 1046, 0.8)], 0.08, (1.0, 2.0, 3.0), 0.25)
    return finish(x, -23)


def build_critical(rng):
    """A critical blow: a hard crack on the body, and a bright metallic ring over it."""
    d = 0.4
    crack = band(white(rng, d), 1500, 9000) * env(d, 0.0002, 0.006)
    body = thump(rng, d, 240, 80, 0.035)
    ring = modes(rng, d, [(1850, 0.12, 1.0), (1850 * 2.41, 0.07, 0.5), (1850 * 3.87, 0.04, 0.3)], 0.01)
    return finish(outdoors(rng, crack * 0.6 + body * 0.7 + ring * 0.35), -17)


def build_sweep(rng):
    """The sweep of a sword: the blade cutting the air in a wide arc, its swell rising then falling."""
    d = 0.4
    swing = whoosh(rng, d, 900, 6000, 0.09, 0.08)
    edge = band(white(rng, d), 4000, 11000) * env(d, 0.12, 0.04) * 0.3
    return finish(outdoors(rng, swing + edge), -19)


def build_shield_block(rng):
    """A blow parried by a shield: a dull knock on planks, their ring, and the iron rim's clink."""
    d = 0.45
    knock = thump(rng, d, 170, 85, 0.05)
    planks = modes(rng, d, [(240, 0.06, 1.0), (410, 0.04, 0.6), (690, 0.03, 0.4)], 0.01)
    crack = band(white(rng, d), 800, 4000) * env(d, 0.0003, 0.008)
    rim = clinks(rng, d, [0.005], 1900, 2600, 0.03)
    return finish(outdoors(rng, knock * 0.9 + planks * 0.5 + crack * 0.35 + rim * 0.2), -17)


# The swing of each weapon class: the band of its air, how fast it swells and dies, its
# loudness, and how much of a low body of air it pushes. A sword cuts high and quick, an axe
# and a mace push heavier air, slower; a spear thrusts, short and thin.
SWINGS = {
    "sword": (1100, 7000, 0.05, 0.045, -21, 0.2),
    "axe": (450, 3200, 0.07, 0.06, -20, 0.5),
    "spear": (1600, 8000, 0.03, 0.035, -22, 0.1),
    "mace": (160, 1600, 0.09, 0.08, -19, 0.8),
}


def build_swing(rng, weapon):
    """A weapon swung: the air cut by its blade or its head, in its own band."""
    low, high, attack, tau, lufs, weight = SWINGS[weapon]
    d = 0.35
    air = whoosh(rng, d, low, high, attack, tau)
    edge = band(white(rng, d), high * 0.6, min(high * 1.6, 15000)) * env(d, attack, tau * 0.6) * 0.25
    body = whoosh(rng, d, 90, 500, attack * 1.2, tau * 1.3) * weight
    return finish(outdoors(rng, air + edge + body), lufs)


def build_impact(rng, armour):
    """A blow landing on a player, as what it wears sounds: a dull thud on the body, the slap
    of leather over it, the rattle of iron or bronze links, or the hard glassy ring of
    diamond."""
    d = 0.4
    thud = thump(rng, d, 190, 70, 0.04)
    slap = band(white(rng, d), 400, 3000) * env(d, 0.0004, 0.012)
    if armour == "flesh":
        x = thud * 0.9 + slap * 0.5
    elif armour == "leather":
        hide = band(colored(rng, d, 1), 700, 4500) * env(d, 0.0003, 0.02)
        x = thud * 0.8 + slap * 0.3 + hide * 0.6
    elif armour == "mail":
        links = clinks(rng, d, [0.0, 0.012, 0.025, 0.04, 0.06], 2200, 4200, 0.025)
        ring = modes(rng, d, [(1900, 0.06, 1.0), (1900 * 2.37, 0.04, 0.5)], 0.01)
        x = thud * 0.7 + slap * 0.2 + links * 0.5 + ring * 0.2
    else:
        ring = modes(rng, d, [(2900, 0.09, 1.0), (2900 * 2.21, 0.06, 0.6), (2900 * 3.53, 0.04, 0.4)], 0.003)
        tick = band(white(rng, d), 5000, 14000) * env(d, 0.0002, 0.002)
        x = thud * 0.6 + ring * 0.35 + tick * 0.4
    return finish(outdoors(rng, x), -17)


def build_guard_clash(rng):
    """A blow stopped by a guard: steel meeting the rim of a shield, a bright clash that rings
    on over the knock of the wood."""
    d = 0.6
    crack = band(white(rng, d), 2000, 12000) * env(d, 0.0002, 0.004)
    ring = modes(rng, d, [(1480, 0.16, 1.0), (1480 * 1.73, 0.12, 0.7), (1480 * 2.81, 0.08, 0.5), (1480 * 4.07, 0.05, 0.3)], 0.006)
    knock = thump(rng, d, 220, 110, 0.03) * 0.5
    return finish(outdoors(rng, crack * 0.5 + ring * 0.4 + knock), -18)


def build_guard_break(rng):
    """A guard knocked down: a heavy blow on the shield, its planks cracking and splinters
    flying off."""
    d = 0.7
    blow = thump(rng, d, 160, 55, 0.07)
    crack = band(white(rng, d), 600, 5000) * env(d, 0.0003, 0.02)
    planks = modes(rng, d, [(210, 0.08, 1.0), (370, 0.05, 0.6), (620, 0.04, 0.4)], 0.02)
    splinters = rubble(rng, d, 7, 900, 2200, 0.08)
    return finish(outdoors(rng, blow + crack * 0.6 + planks * 0.4 + splinters * 0.4, 0.15), -16)


def build_parry_chime(rng):
    """A perfect parry: the blade caught clean, a short bright clash that opens into a clear high
    chime, two small bells a fifth apart ringing on."""
    d = 0.9
    clash = band(white(rng, d), 3000, 13000) * env(d, 0.0002, 0.003)
    chime = bell(rng, d, 1568, 0.45, (1.0, 2.0, 3.0, 4.2), 0.45)
    fifth = place_at(d, bell(rng, d - 0.03, 2349, 0.35, (1.0, 2.0, 3.0), 0.35), 0.03)[: n_of(d)]
    return finish(outdoors(rng, clash * 0.35 + chime * 0.5 + fifth * 0.3), -17)


def build_crossbow_load(rng):
    """A crossbow cranked: the ratchet clicking slower as the string tightens, the stave
    creaking under it, and the latch snapping shut."""
    d = 1.25
    times = [0.04 + 1.05 * (k / 9) ** 1.3 for k in range(9)]
    ratchet = clinks(rng, d, times, 2600, 3600, 0.012)
    rate = curve(d, (0, 20), (0.8, 50), (d, 60))
    ticks = np.diff(np.floor(np.cumsum(rate) / 44100), prepend=0.0) * rng.uniform(0.5, 1.0, n_of(d))
    wood = modes(rng, 0.02, [(480, 0.004, 1.0), (1300, 0.002, 0.5)])
    creak = band(np.convolve(ticks, wood)[: n_of(d)], 300, 3500) * curve(d, (0, 0.2), (1.0, 1.0), (d, 0.4))
    latch = clinks(rng, d, [1.15], 1500, 1900, 0.03) + place_at(d, contact_wood(rng, 0.5), 1.15) * 0.4
    return finish(ratchet * 0.5 + creak * 0.4 + latch * 0.8, -24)


def build_crossbow_shot(rng):
    """A loaded crossbow let go: the latch's click, the short heavy string's snap and the bolt's
    hiss."""
    d = 0.45
    click = clinks(rng, d, [0.0], 2200, 2800, 0.01)
    f0 = rng.uniform(120, 135)
    string = modes(rng, d, [(f0 * k, 0.06 / k**0.5, 1 / k) for k in range(1, 7)], 0.002)
    snap = band(white(rng, d), 1500, 9000) * env(d, 0.0003, 0.01)
    knock = thump(rng, d, 260, 90, 0.03)
    hiss = whoosh(rng, d, 1800, 8000, 0.008, 0.05)
    return finish(outdoors(rng, click * 0.4 + string * 0.6 + snap * 0.5 + knock * 0.6 + hiss * 0.3), -18)


# --- mounts -----------------------------------------------------------------

def build_saddle(rng):
    """A saddle thrown on a horse: the leather flapping down, its girth pulled tight and a
    buckle's clink."""
    d = 0.6
    flap = thump(rng, d, 190, 95, 0.04) * 0.6 + band(colored(rng, d, 1), 300, 2500) * env(d, 0.002, 0.05) * 0.5
    girth = rustle(rng, d, [(0.18, 0.2), (0.32, 0.16)], 500, 3200)
    buckle = clinks(rng, d, [0.46], 2300, 4200, 0.03)
    return finish(outdoors(rng, flap + girth * 0.6 + buckle * 0.35), -22)


def build_boat_paddle(rng):
    """An oar's stroke: the blade dipping in, the water pushed along it, the drops it lifts."""
    d = 0.7
    dip = band(colored(rng, d, 1), 250, 3000) * env(d, 0.004, 0.04)
    push = band(colored(rng, d, 1), 180, 1400) * env(d, 0.12, 0.14)
    parts = [dip * 0.5, push * 0.35]
    for offset in np.sort(rng.uniform(0.25, 0.55, 6)):
        f0 = rng.uniform(600, 1500)
        tau = 0.012 * 900 / f0
        t = t_axis(tau * 8)
        drop = np.sin(2 * np.pi * np.cumsum(f0 * (1 + 2.0 * t)) / 44100) * env(tau * 8, 0.001, tau)
        parts.append(place_at(d, drop * rng.uniform(0.1, 0.25), offset))
    return finish(mix(*parts), -26)


def build_boat_hit(rng):
    """A blow on the hull: a hollow wooden knock that rings in the planks."""
    d = 0.5
    knock = thump(rng, d, 210, 120, 0.05)
    hull = modes(rng, d, [(330, 0.09, 1.0), (520, 0.06, 0.6), (870, 0.04, 0.4)], 0.02)
    crack = band(white(rng, d), 900, 5000) * env(d, 0.0005, 0.012)
    return finish(outdoors(rng, knock * 0.8 + hull * 0.5 + crack * 0.3), -19)


def build_horse_armour(rng):
    """Horse armour put on: its plates clanking together as they settle, and the straps
    buckled."""
    d = 0.7
    plates = clinks(rng, d, [0.0, 0.07, 0.16], 900, 2600, 0.06)
    settle = thump(rng, d, 170, 90, 0.05) * 0.5
    straps = rustle(rng, d, [(0.3, 0.16)], 500, 3000)
    buckle = clinks(rng, d, [0.52], 2400, 4200, 0.03)
    return finish(outdoors(rng, plates * 0.6 + settle + straps * 0.5 + buckle * 0.3), -21)


def build_lead(rng):
    """A lead tied or untied: the rope pulled taut with a creak, and a knot drawn tight."""
    d = 0.5
    t = t_axis(d)
    creak = band(colored(rng, d, 1), 400, 2200) * (0.6 + 0.4 * np.sign(np.sin(2 * np.pi * 45 * t)))
    creak *= curve(d, (0, 0), (0.08, 1), (0.25, 0.3), (d, 0))
    tug = thump(rng, d, 140, 80, 0.03) * 0.5
    knot = rustle(rng, d, [(0.3, 0.12)], 700, 3500)
    return finish(outdoors(rng, creak * 0.5 + tug + knot * 0.5), -24)


def build_pack_chest(rng):
    """A chest strapped onto a donkey: the box set down on its back with a hollow knock, and
    its straps pulled tight."""
    d = 0.7
    knock = thump(rng, d, 200, 110, 0.05)
    box = modes(rng, d, [(310, 0.08, 1.0), (480, 0.05, 0.5)], 0.02)
    straps = rustle(rng, d, [(0.25, 0.14), (0.42, 0.14)], 500, 3200)
    return finish(outdoors(rng, knock * 0.8 + box * 0.4 + straps * 0.6), -21)


def build_wolf_bite(rng):
    """A wolf's bite: a short growl, then the snap of its jaws."""
    d = 0.45
    f0 = curve(d, (0, 110), (0.2, 140), (d, 90)) * vibrato(d, 28, 0.1, rng)
    growl = formants(glottal(rng, f0, 0.5, 0.08), VOWEL_U) * curve(d, (0, 0), (0.05, 1), (0.22, 0.6), (0.3, 0))
    snap = band(white(rng, d), 1500, 7000) * env(d, 0.0003, 0.008)
    teeth = clinks(rng, d, [0.26], 1800, 3000, 0.012)
    return finish(outdoors(rng, growl * 0.6 + place_at(d, snap[: n_of(0.1)], 0.25) * 0.8 + teeth * 0.4), -18)


# --- furniture --------------------------------------------------------------


def build_sit(rng):
    """Sitting down on a wooden chair: a soft knock of the seat and the creak of its joints."""
    d = 0.5
    t = t_axis(d)
    knock = thump(rng, d, 180, 95, 0.04) * 0.7
    creak = band(colored(rng, d, 1), 500, 2600) * (0.6 + 0.4 * np.sign(np.sin(2 * np.pi * 38 * t)))
    creak *= curve(d, (0, 0), (0.06, 0.2), (0.14, 1), (0.32, 0.25), (d, 0))
    return finish(outdoors(rng, knock + creak * 0.35), -23)


def build_frame_turn(rng):
    """An item put in a frame, or turned in it: a light wooden click and a rub on leather."""
    d = 0.3
    click = modes(rng, d, [(900, 0.025, 1.0), (1650, 0.015, 0.5)], 0.003)
    rub = rustle(rng, d, [(0.05, 0.1)], 800, 3800)
    return finish(outdoors(rng, click * 0.7 + rub * 0.35), -24)


# --- alchemy ----------------------------------------------------------------


def blips(rng, d, count, start, end, f_low=300, f_high=900, gain=(0.15, 0.35)):
    """Bubbles bursting in a liquid: short blips that rise in pitch."""
    parts = []
    for offset in np.sort(rng.uniform(start, end, count)):
        f0 = rng.uniform(f_low, f_high)
        tau = 0.02 * 500 / f0
        t = t_axis(tau * 7)
        blip = np.sin(2 * np.pi * np.cumsum(f0 * (1 + 3.0 * t)) / 44100) * env(tau * 7, 0.002, tau)
        parts.append(place_at(d, blip * rng.uniform(*gain), offset))
    return mix(np.zeros(n_of(d)), *parts)


def build_alembic_open(rng):
    """An alembic opened: the liquid in its flask simmering, a clink of its glass."""
    d = 0.9
    simmer = blips(rng, d, 14, 0.0, 0.75)
    hiss = band(colored(rng, d, 1), 2000, 6000) * curve(d, (0, 0), (0.1, 0.2), (0.6, 0.15), (d, 0))
    clink = bell(rng, d, 2400, 0.25, (1.0, 2.76, 5.4), 0.35)
    return finish(outdoors(rng, simmer + hiss * 0.3 + clink * 0.25), -23)


def build_potion_drink(rng):
    """A potion drunk: three gulps, and a little sigh of glass."""
    d = 0.8
    gulps = []
    for t0 in (0.05, 0.27, 0.49):
        gulp = thump(rng, 0.2, 240, 120, 0.04) * 0.7 + blips(rng, 0.2, 3, 0.0, 0.08, 200, 500)
        gulps.append(place_at(d, gulp, t0))
    clink = place_at(d, bell(rng, 0.2, 2900, 0.08, (1.0, 2.76), 0.3), 0.7)
    return finish(outdoors(rng, mix(np.zeros(n_of(d)), *gulps) + clink * 0.2), -21)


def build_potion_shatter(rng):
    """A splash potion shattering: the glass breaking into shards, and the liquid splashing."""
    d = 0.9
    crack = band(white(rng, d), 2500, 9000) * env(d, 0.0005, 0.03)
    shards = clinks(rng, d, sorted(rng.uniform(0.02, 0.35, 7)), 2800, 6500, 0.05)
    splash = band(colored(rng, d, 1), 400, 3500) * curve(d, (0, 0), (0.03, 1), (0.25, 0.3), (d, 0))
    drip = blips(rng, d, 6, 0.2, 0.7, 500, 1200, (0.05, 0.15))
    return finish(outdoors(rng, crack * 0.7 + shards * 0.5 + splash * 0.6 + drip), -18)


def build_vial_fill(rng):
    """A glass vial filled at the water: the water gurgling in as the air bubbles out."""
    d = 0.6
    gurgle = blips(rng, d, 12, 0.0, 0.45, 350, 1100)
    pour = band(colored(rng, d, 1), 600, 3000) * curve(d, (0, 0), (0.05, 0.5), (0.4, 0.3), (d, 0))
    return finish(outdoors(rng, gurgle + pour * 0.3), -23)


# --- food -------------------------------------------------------------------


def build_eat(rng):
    """A bite of food chewed: the jaw closing on it, a crunch of crumbs and a wet smack."""
    d = 0.22
    jaw = thump(rng, d, 170, 90, 0.025) * 0.6
    crunch = grains(rng, d, curve(d, (0, 0), (0.008, 2600), (0.06, 900), (0.12, 0), (d, 0)), 900, 5200,
                    (0.0003, 0.0012), 0.7, bands=4)
    smack = band(colored(rng, d, 1), 300, 1800) * curve(d, (0, 0), (0.05, 0), (0.08, 0.5), (0.16, 0), (d, 0))
    return finish(outdoors(rng, jaw + crunch * 0.8 + smack * 0.35), -22)


# --- the Ember Wings ---------------------------------------------------------


def build_wing_flap(rng):
    """A flap of the Ember Wings: the feathers pushing the air down in one deep beat, a soft
    rustle of them, and the low thump of the stroke."""
    d = 0.5
    beat = whoosh(rng, d, 180, 1400, 0.07, 0.11)
    rustling = rustle(rng, d, [(0.02, 0.16), (0.14, 0.12)], 900, 4500) * 0.25
    thump_ = thump(rng, d, 90, 50, 0.06) * 0.5
    return finish(outdoors(rng, beat + rustling + thump_), -19)


def build_ember_dive(rng):
    """The burst of an ember dive: air rushing past as the glider pulls out, rising, and a
    crackle of sparks thrown off the wings."""
    d = 0.9
    t = t_axis(d)
    rush = band(colored(rng, d, 1), 300, 4000, order=2) * curve(d, (0, 0), (0.08, 1), (0.35, 0.6), (d, 0))
    whistle = np.sin(2 * np.pi * np.cumsum(np.interp(t, [0, d], [700, 1300])) / 44100)
    whistle *= curve(d, (0, 0), (0.1, 0.12), (0.5, 0.05), (d, 0))
    sparks = grains(rng, d, curve(d, (0, 0), (0.05, 400), (0.3, 120), (0.7, 0), (d, 0)), 2500, 9000,
                    (0.0001, 0.0006), 1.0, bands=4)
    return finish(outdoors(rng, rush * 0.8 + whistle + sparks * 0.35), -18)


# --- the chain grapple -------------------------------------------------------


def build_grapple_throw(rng):
    """The hook of a chain grapple thrown: a short whip of air, and the chain paying out after
    it, its links rattling faster then thinning."""
    d = 0.45
    whip = whoosh(rng, d, 500, 3200, 0.03, 0.09)
    times = [0.03 + 0.32 * (k / 10) ** 0.8 for k in range(10)]
    chain = clinks(rng, d, times, 2300, 3900, 0.018)
    return finish(outdoors(rng, whip * 0.7 + chain * 0.45), -21)


def build_grapple_hook(rng):
    """The hook catching on a block: an iron clank against it, a thunk, and the chain pulled
    taut with a last jingle."""
    d = 0.5
    clank = modes(rng, d, [(1350, 0.07, 1.0), (2900, 0.045, 0.6), (4700, 0.025, 0.35)], 0.003)
    knock = thump(rng, d, 260, 140, 0.02) * 0.6
    jingle = clinks(rng, d, [0.07, 0.11, 0.16], 2800, 4200, 0.014)
    return finish(outdoors(rng, clank * 0.6 + knock + jingle * 0.35), -19)


def build_grapple_reel(rng):
    """One click of the reel of a chain grapple: a ratchet's pawl snapping over a tooth, and a
    link dragged after it."""
    d = 0.12
    pawl = modes(rng, d, [(3100, 0.008, 1.0), (5200, 0.005, 0.5), (1800, 0.012, 0.3)], 0.001)
    link = clinks(rng, d, [0.02], 2200, 3000, 0.01)
    return finish(outdoors(rng, pawl * 0.7 + link * 0.4), -26)


def build_grapple_release(rng):
    """A chain grapple let go: the hook knocked off its block, and the chain going slack with a
    falling rattle."""
    d = 0.45
    knock = modes(rng, d, [(1150, 0.04, 1.0), (2500, 0.025, 0.5)], 0.003) * 0.5
    times = [0.02 + 0.3 * (k / 6) ** 1.4 for k in range(6)]
    slack = clinks(rng, d, times, 1800, 3200, 0.02) * curve(d, (0, 1), (d, 0.4))
    return finish(outdoors(rng, knock + slack * 0.5), -23)


# --- the world that carries ---------------------------------------------------


def build_bounce(rng):
    """A body thrown up off a bounce mushroom: the soft thud of the cap giving, then a rubbery
    boing rising as it springs back, and a puff of air."""
    d = 0.6
    give = thump(rng, d, 120, 60, 0.05) * 0.8
    boing = sweep(d, 140, 420, 0.12) * curve(d, (0, 0), (0.02, 1), (0.18, 0.6), (0.5, 0))
    wobble = 1 + 0.25 * np.sin(2 * np.pi * 22 * t_axis(d))
    puff = whoosh(rng, d, 300, 1800, 0.02, 0.1) * 0.3
    return finish(outdoors(rng, give + boing * wobble * 0.6 + puff, 0.15), -18)


def build_zipline_whirr(rng):
    """Seamless 2 s loop of a pulley running along a steel cable: a hum of 180 Hz and its
    harmonics, the rollers' ticks, and a hiss of the cable under them. The client speeds it up
    and makes it louder with the speed of the slide. Every partial has a whole number of cycles
    in the loop; the hiss is crossfaded at the seam with equal power."""
    d, xf = 2.0, 0.4
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    hum = tone(360, 1.0) + tone(720, 0.45) + tone(1080, 0.25) + tone(722, 0.2)
    ticks = sum(tone(cycles, 0.05) for cycles in (24 * 40, 24 * 80)) * (0.5 + 0.5 * np.sin(2 * np.pi * 24 * t / d))
    hiss = band(colored(rng, d + xf, 1), 2500, 8000, order=2)
    hiss = seam(hiss * loop_swell(rng, d + xf, d, 0.3, (1, 2)), d, xf)
    y = hum * loop_swell(rng, d, d, 0.15, (1, 2)) + ticks + hiss * 0.12
    return y * 10 ** ((-24 - loudness(y)) / 20)


# --- the Storm Wings, the Veil Wings and the wind rivers ---------------------


def build_storm_dash(rng):
    """The dash of the Storm Wings: air torn open in a fast rising rush, a zap sliding down
    through it, and a crackle of sparks."""
    d = 0.45
    t = t_axis(d)
    rush = band(colored(rng, d, 1), 400, 6500, order=2) * curve(d, (0, 0), (0.04, 1), (0.25, 0.6), (d, 0))
    zap = np.sin(2 * np.pi * np.cumsum(np.interp(t, [0, 0.15, d], [2600, 500, 300])) / 44100)
    zap *= curve(d, (0, 0), (0.005, 0.5), (0.2, 0.15), (d, 0)) * (1 + 0.5 * np.sign(np.sin(2 * np.pi * 90 * t)))
    sparks = grains(rng, d, curve(d, (0, 0), (0.02, 900), (0.25, 350), (0.5, 0), (d, 0)), 2500, 11000,
                    (0.0001, 0.0006), 1.1, bands=4)
    thump_ = thump(rng, d, 110, 50, 0.05) * 0.4
    return finish(outdoors(rng, rush * 0.8 + zap * 0.25 + sparks * 0.4 + thump_), -18)


def build_storm_charged(rng):
    """A full charge of the Storm Wings: a zap climbing fast in pitch, a few sparks, and a
    bright chime on top."""
    d = 0.25
    t = t_axis(d)
    climb = np.sin(2 * np.pi * np.cumsum(np.interp(t, [0, 0.18], [500, 2400])) / 44100)
    climb *= curve(d, (0, 0), (0.01, 0.6), (0.17, 0.5), (0.22, 0)) * (1 + 0.4 * np.sign(np.sin(2 * np.pi * 70 * t)))
    sparks = grains(rng, d, curve(d, (0, 600), (0.15, 300), (0.25, 0)), 3000, 10000, (0.0001, 0.0005), 1.0, bands=4)
    chime = notes(rng, d, [(0.1, 2637, 0.6), (0.14, 3520, 0.45)], 0.12)
    return finish(outdoors(rng, climb * 0.35 + sparks * 0.3 + chime * 0.5), -21)


def build_veil_hover(rng):
    """Seamless 2 s loop of the Veil Wings hovering: a soft hum of 220 Hz and its fifth, a
    breathing whisper of air above it. Every partial has a whole number of cycles in the loop;
    the whisper is crossfaded at the seam with equal power."""
    d, xf = 2.0, 0.5
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    hum = tone(440, 1.0) + tone(442, 0.5) + tone(660, 0.3) + tone(880, 0.12)
    air = band(colored(rng, d + xf, 1), 1200, 7000, order=2)
    air = seam(air * loop_swell(rng, d + xf, d, 0.5, (1, 2)), d, xf)
    y = hum * loop_swell(rng, d, d, 0.25, (1, 2)) * 0.5 + air * 0.35
    return y * 10 ** ((-29 - loudness(y)) / 20)


def build_wind_river(rng):
    """Seamless 4 s loop of a wind river: a roaring rush of low and middle air, gusting slowly,
    with a deeper rumble under it and a hiss of it tearing past. The noise is crossfaded at the
    seam with equal power; the gusts are of whole numbers of cycles."""
    d, xf = 4.0, 1.0
    low = band(colored(rng, d + xf, 2), 60, 400, order=2)
    low = seam(low * loop_swell(rng, d + xf, d, 0.35, (1, 2)), d, xf)
    mid = band(colored(rng, d + xf, 1), 200, 1400, order=2)
    mid = seam(mid * loop_swell(rng, d + xf, d, 0.5, (1, 2, 3)), d, xf)
    hiss = band(colored(rng, d + xf, 1), 1800, 6000, order=2)
    hiss = seam(hiss * loop_swell(rng, d + xf, d, 0.7, (1, 3)), d, xf)
    y = low * 0.9 + mid * 1.0 + hiss * 0.25
    return y * 10 ** ((-23 - loudness(y)) / 20)


# --- the ether runes ---------------------------------------------------------


def build_ether_step(rng):
    """A blink of the Rune of the Ether Step: air sucked in and snapped shut, a glassy chirp
    falling through it, and a shimmer of fine sparkle after."""
    d = 0.5
    t = t_axis(d)
    suck = band(colored(rng, d, 1), 900, 7000, order=2) * curve(d, (0, 0), (0.06, 1), (0.09, 0.1), (0.3, 0), (d, 0))
    chirp = np.sin(2 * np.pi * np.cumsum(np.interp(t, [0, 0.08, 0.3], [3400, 1500, 1100])) / 44100)
    chirp *= curve(d, (0, 0), (0.07, 0), (0.08, 0.6), (0.3, 0.1), (d, 0))
    shimmer = notes(rng, d, [(0.08, 2093, 0.4), (0.13, 3136, 0.3), (0.19, 4186, 0.2)], 0.18, bright=0.35)
    return finish(outdoors(rng, suck * 0.6 + chirp * 0.25 + shimmer * 0.4), -20)


def build_rising_column(rng):
    """A rising column raised: a breath of air swelling up from below for a second and a
    half, a hum climbing a fifth under it, and a shimmer of bells at its top."""
    d = 1.6
    t = t_axis(d)
    air = band(colored(rng, d, 1), 300, 3500, order=2) * curve(d, (0, 0), (0.6, 1), (1.2, 0.6), (d, 0))
    hum = np.sin(2 * np.pi * np.cumsum(np.interp(t, [0, 1.2], [220, 330])) / 44100)
    hum *= curve(d, (0, 0), (0.3, 0.5), (1.2, 0.4), (d, 0))
    bells = notes(rng, d, [(0.55, 1319, 0.35), (0.75, 1760, 0.3), (0.95, 2637, 0.25)], 0.4, bright=0.4)
    return finish(outdoors(rng, air * 0.7 + hum * 0.35 + bells * 0.35), -21)


def build_ether_bridge(rng):
    """An ether bridge opened: a soft chord of glass struck and left to ring, with a breath
    of air under it."""
    d = 1.0
    chord = notes(rng, d, [(0.0, 988, 0.5), (0.03, 1480, 0.4), (0.06, 1976, 0.3)], 0.45, bright=0.3)
    air = whoosh(rng, d, 600, 4000, 0.05, 0.25) * 0.3
    return finish(outdoors(rng, chord + air), -22)


def build_ether_slab_fade(rng):
    """A slab of an ether bridge fading: a faint tinkle, two small high bells."""
    d = 0.4
    tinkle = notes(rng, d, [(0.0, 3520, 0.5), (0.05, 4699, 0.35)], 0.12, bright=0.3)
    return finish(outdoors(rng, tinkle), -30)



def build_axe_bite(rng):
    """An ice axe biting into a wall: the pick's sharp chock into stone or ice, a ring of its
    steel, and a few chips trickling off."""
    d = 0.35
    chock = thump(rng, d, 420, 220, 0.015) * 0.8
    ring = modes(rng, d, [(2300, 0.03, 1.0), (3900, 0.02, 0.5), (6100, 0.012, 0.3)], 0.002)
    chips = clinks(rng, d, [0.04, 0.07, 0.11], 3200, 5200, 0.01)
    return finish(outdoors(rng, chock + ring * 0.35 + chips * 0.2), -20)


def build_mount_wingbeat(rng):
    """A wingbeat of a ridden wyvern: a broad leathery stroke, lower and heavier than a flap of
    the Ember Wings, the membrane snapping taut at its end."""
    d = 0.7
    beat = whoosh(rng, d, 90, 900, 0.1, 0.16)
    snap = rustle(rng, d, [(0.12, 0.05)], 500, 2500) * 0.4
    thump_ = thump(rng, d, 60, 35, 0.09) * 0.7
    return finish(outdoors(rng, beat + snap + thump_), -17)


# --- the air accessories -----------------------------------------------------


def build_air_jump(rng):
    """An air jump of the Gust Anklet: a soft whoof of air pushed down under the feet, a breath
    rising after it."""
    d = 0.45
    push = whoosh(rng, d, 160, 1100, 0.015, 0.07)
    breath = band(colored(rng, d, 1), 700, 3500, order=2) * curve(d, (0, 0), (0.04, 0.5), (0.25, 0.15), (d, 0))
    thump_ = thump(rng, d, 120, 60, 0.04) * 0.35
    return finish(outdoors(rng, push + breath * 0.4 + thump_), -21)


def rocket_rush(rng, d):
    """The noise of a flame jet: a low rumble of burning under a rough hiss."""
    rumble = band(colored(rng, d, 2), 50, 350, order=2)
    hiss = band(colored(rng, d, 1), 900, 6000, order=2)
    crackle = grains(rng, d, np.full(n_of(d), 60.0), 1500, 7000, (0.0002, 0.001), 1.0, bands=4)
    return rumble * 1.0 + hiss * 0.35 + crackle * 0.25


def build_rocket_ignite(rng):
    """The Rocket Boots catching fire: a pop of the burner, and the jet swelling and fading."""
    d = 0.6
    pop = thump(rng, d, 180, 70, 0.03) * 0.7
    jet = rocket_rush(rng, d) * curve(d, (0, 0), (0.03, 1), (0.3, 0.7), (d, 0))
    return finish(outdoors(rng, pop + jet), -19)


def build_rocket_roar(rng):
    """Seamless 2 s loop of the Rocket Boots thrusting: the roar of their two jets, gusting a
    little. The noise is crossfaded at the seam with equal power."""
    d, xf = 2.0, 0.4
    jet = rocket_rush(rng, d + xf)
    jet = seam(jet * loop_swell(rng, d + xf, d, 0.2, (1, 2, 3)), d, xf)
    return jet * 10 ** ((-22 - loudness(jet)) / 20)


def build_rocket_cough(rng):
    """The Rocket Boots out of fuel: two sputters of the dying flame and a puff of smoke."""
    d = 0.6
    sputter = sum(
        place_at(d, band(colored(rng, 0.08, 1), 120, 2200, order=2) * env(0.08, 0.004, 0.025), at)
        for at in (0.0, 0.13)
    )
    puff = whoosh(rng, d, 300, 1500, 0.04, 0.12) * curve(d, (0, 0), (0.2, 0), (0.25, 1), (d, 1))
    return finish(outdoors(rng, sputter + puff * 0.3), -22)


def build_spring_creak(rng):
    """The Spring Soles fully charged: the iron springs creaking tight under the heels, and a
    small click as they lock."""
    d = 0.45
    rate = curve(d, (0, 30), (0.3, 70), (d, 70))
    phase = np.cumsum(rate) / 44100
    ticks = np.diff(np.floor(phase), prepend=0.0) * rng.uniform(0.5, 1.0, n_of(d))
    steel = modes(rng, 0.03, [(1150, 0.006, 1.0), (2900, 0.003, 0.5), (4700, 0.002, 0.3)])
    strain = band(np.convolve(ticks, steel)[: n_of(d)], 600, 6000)
    strain = strain * curve(d, (0, 0), (0.05, 0.6), (0.3, 1.0), (0.34, 0))
    click = place_at(d, modes(rng, 0.05, [(3200, 0.004, 1.0), (5100, 0.002, 0.5)]), 0.34)
    return finish(strain + click * 0.7, -24)


def build_spring_jump(rng):
    """A charged jump of the Spring Soles: the twang of the springs let go, ringing down, under a
    thump of the push and a puff of air."""
    d = 0.6
    twang = sweep(d, 520, 260, 0.14) * curve(d, (0, 0), (0.01, 1), (0.15, 0.5), (0.5, 0))
    wobble = 1 + 0.3 * np.sin(2 * np.pi * 30 * t_axis(d))
    push = thump(rng, d, 140, 70, 0.04) * 0.7
    puff = whoosh(rng, d, 250, 1600, 0.015, 0.08) * 0.3
    return finish(outdoors(rng, push + twang * wobble * 0.5 + puff, 0.15), -19)


def build_slam_thud(rng):
    """The landing of a slam of the Anvil Heels: a deep heavy thud into the ground, the iron of
    the heels ringing in it, and dust and grit thrown out."""
    d = 0.9
    boom = thump(rng, d, 90, 38, 0.12) * 1.0
    knock = thump(rng, d, 260, 120, 0.025) * 0.6
    ring = modes(rng, d, [(410, 0.25, 1.0), (1090, 0.12, 0.5), (2230, 0.06, 0.3)]) * 0.12
    grit = rubble(rng, d, 12, 1500, 5000, 0.08) * 0.4
    dust = whoosh(rng, d, 200, 1400, 0.02, 0.25) * 0.35
    return finish(outdoors(rng, boom + knock + ring + grit + dust, 0.2), -15)


def build_gust_bellows(rng):
    """A gust of the Gust Bellows: the creak of the leather squeezed, then a hard breath of air
    out of the nozzle, a whistle in it, trailing off."""
    d = 0.7
    creak = band(colored(rng, d, 1), 300, 1200, order=2) * curve(d, (0, 0), (0.02, 0.3), (0.06, 0))
    blow = whoosh(rng, d, 250, 2600, 0.03, 0.18)
    whistle = sweep(d, 1700, 1250, 0.25) * curve(d, (0, 0), (0.05, 0.12), (0.3, 0.03), (0.5, 0))
    puff = thump(rng, d, 160, 80, 0.03) * 0.3
    return finish(outdoors(rng, creak * 0.5 + blow + whistle + puff, 0.18), -19)


def build_dash_whoosh(rng):
    """A dash of the Dash Bracer: a short sharp whoosh of air torn past, rising then cut, a ring
    of the bronze in it."""
    d = 0.4
    rush = band(colored(rng, d, 1), 600, 5000, order=2) * curve(d, (0, 0), (0.08, 1.0), (0.2, 0.25), (d, 0))
    low = whoosh(rng, d, 120, 900, 0.03, 0.08) * 0.6
    ring = modes(rng, d, [(1320, 0.08, 1.0), (2790, 0.04, 0.4)]) * 0.05
    return finish(outdoors(rng, rush + low + ring, 0.12), -20)


# --- the accessories of weightlessness --------------------------------------


def build_jetpack_hiss(rng):
    """Seamless 2 s loop of the jetpack pushing: a cold hiss of gas through its two nozzles,
    brighter and thinner than the Rocket Boots' roar, over a faint whistle. The noise is
    crossfaded at the seam with equal power."""
    d, xf = 2.0, 0.4
    gas = band(colored(rng, d + xf, 0.6), 1800, 9000, order=2)
    body = band(colored(rng, d + xf, 1.2), 300, 1600, order=2) * 0.35
    jet = (gas + body) * loop_swell(rng, d + xf, d, 0.12, (1, 2, 4))
    jet = seam(jet, d, xf)
    return jet * 10 ** ((-24 - loudness(jet)) / 20)


def build_magnet_clank(rng):
    """The magnetic boots catching a wall: a heavy iron clank, the soles slapping on, and a
    short ring of the plates."""
    d = 0.5
    knock = thump(rng, d, 170, 65, 0.025) * 0.8
    slap = band(colored(rng, d, 1), 400, 3000, order=2) * env(d, 0.001, 0.015) * 0.5
    ring = modes(rng, d, [(640, 0.12, 1.0), (1530, 0.07, 0.6), (2380, 0.05, 0.4)]) * 0.25
    return finish(outdoors(rng, knock + slap + ring), -20)


# --- signal -----------------------------------------------------------------


def build_signal_click(rng):
    """A lever pulled or a button pressed: a dry snap of metal on stone and a tiny spring."""
    d = 0.2
    snap = modes(rng, d, [(2400, 0.012, 1.0), (3700, 0.008, 0.6), (1300, 0.02, 0.4)], 0.002)
    knock = thump(rng, d, 320, 180, 0.015) * 0.5
    return finish(outdoors(rng, snap * 0.6 + knock), -24)


def build_ram(rng):
    """A ram pushing or drawing back: a heavy thud, a slide of stone on stone and a clank."""
    d = 0.55
    thud = thump(rng, d, 110, 55, 0.08)
    slide = band(colored(rng, d, 1), 250, 1800) * curve(d, (0, 0), (0.02, 1), (0.18, 0.5), (0.3, 0))
    clank = place_at(d, modes(rng, 0.3, [(620, 0.05, 1.0), (1450, 0.03, 0.5)], 0.01), 0.12)
    return finish(outdoors(rng, thud * 0.8 + slide * 0.4 + clank * 0.35), -20)


def build_ejector(rng):
    """An ejector throwing: the twang of a spring, a rattle of its works and a puff of air."""
    d = 0.45
    t = t_axis(d)
    twang = np.sin(2 * np.pi * (260 + 120 * np.exp(-t / 0.05)) * t) * env(d, 0.002, 0.09)
    rattle = band(white(rng, d), 1500, 5000) * curve(d, (0, 0), (0.01, 0.8), (0.08, 0.2), (0.15, 0))
    puff = whoosh(rng, d, 300, 2500, 0.01, 0.06) * 0.3
    return finish(outdoors(rng, twang * 0.6 + rattle * 0.35 + puff), -22)


# --- gravity crystals -------------------------------------------------------


def build_gravity_hum(rng):
    """Seamless 6 s loop of a lit gravity crystal: a glassy drone of 110 Hz and its fifth, each
    doubled a little off so that they beat slowly, a high ring of the gem swelling in and out, and
    a breath of air. Every partial has a whole number of cycles in the loop, so the tones wrap at
    the seam by themselves; the air is crossfaded there with equal power."""
    d, xf = 6.0, 1.5
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    drone = tone(660, 1.0) + tone(662, 0.6) + tone(990, 0.5) + tone(993, 0.35) + tone(1320, 0.2)
    ring = sum(
        tone(cycles, gain) * loop_swell(rng, d, d, 0.9, (1, 2, 3))
        for cycles, gain in ((5280, 0.07), (5283, 0.05), (7920, 0.04), (10560, 0.025))
    )
    air = band(colored(rng, d + xf, 1), 1500, 6000, order=2)
    air = seam(air * loop_swell(rng, d + xf, d, 0.5, (1, 2, 3)), d, xf)
    y = drone * loop_swell(rng, d, d, 0.2, (1, 2)) + ring + air * 0.05
    return y * 10 ** ((-28 - loudness(y)) / 20)


def build_gravity_turn(rng):
    """A body's gravity turning: a deep whoomp falling in pitch, air drawn past and a glassy
    chime of the crystal ringing out."""
    d = 0.9
    body = sweep(d, 150, 42, 0.09) * curve(d, (0, 0), (0.025, 1), (0.25, 0.45), (0.7, 0))
    air = whoosh(rng, d, 250, 2200, 0.06, 0.16) * curve(d, (0, 0.2), (0.08, 1), (0.5, 0.3), (d, 0))
    chime = place_at(d, modes(rng, 0.8, [(1320, 0.25, 1.0), (1980, 0.18, 0.5), (2640, 0.12, 0.3)], 0.003), 0.03)
    return finish(outdoors(rng, body + air * 0.35 + chime * 0.08, 0.2), -19)


# --- fishing ----------------------------------------------------------------


def drops(rng, d, count, start, end, f_low=600, f_high=1500, gain=(0.1, 0.25)):
    """Drops of water falling back: short rising blips."""
    parts = []
    for offset in np.sort(rng.uniform(start, end, count)):
        f0 = rng.uniform(f_low, f_high)
        tau = 0.012 * 900 / f0
        t = t_axis(tau * 8)
        drop = np.sin(2 * np.pi * np.cumsum(f0 * (1 + 2.0 * t)) / 44100) * env(tau * 8, 0.001, tau)
        parts.append(place_at(d, drop * rng.uniform(*gain), offset))
    return mix(np.zeros(n_of(d)), *parts)


def build_fishing_cast(rng):
    """A rod cast: the rod swishing through the air and the line whistling off the reel."""
    d = 0.6
    swish = band(colored(rng, d, 1), 500, 3000) * curve(d, (0, 0), (0.06, 1), (0.22, 0))
    t = t_axis(d)
    whirr = np.sin(2 * np.pi * np.cumsum(np.interp(t, [0, d], [2600, 1900])) / 44100)
    whirr *= (0.5 + 0.5 * np.sign(np.sin(2 * np.pi * 70 * t))) * curve(d, (0, 0), (0.1, 0.6), (0.5, 0))
    return finish(outdoors(rng, swish * 0.7 + whirr * 0.12), -22)


def build_fishing_bite(rng):
    """A bite: the float pulled under with a plop, and the bubbles that rise after it."""
    d = 0.7
    plop = thump(rng, d, 420, 160, 0.035) * 0.7
    slap = band(colored(rng, d, 1), 400, 3500) * env(d, 0.002, 0.03) * 0.4
    bubbles = drops(rng, d, 9, 0.05, 0.45, 350, 1100, (0.15, 0.35))
    return finish(outdoors(rng, plop + slap + bubbles), -18)


def build_fishing_reel(rng):
    """The line drawn in: the reel clicking round fast, and a drip of water off the float."""
    d = 0.6
    times = np.arange(0.0, 0.32, 0.028) + rng.uniform(0, 0.004, 12)
    ratchet = clinks(rng, d, list(times), 2600, 3600, 0.012)
    water = drops(rng, d, 4, 0.3, 0.5)
    return finish(outdoors(rng, ratchet * 0.6 + water), -22)


# --- the seas and the deep caves ---------------------------------------------

def bubbles(rng, d, count, low, high):
    """Small bubbles rising: short sine blips gliding up."""
    out = np.zeros(n_of(d))
    for offset in np.sort(rng.uniform(0.0, d - 0.06, count)):
        f0 = rng.uniform(low, high)
        length = rng.uniform(0.02, 0.05)
        blip = sweep(length, f0, f0 * 1.8, 0.02) * env(length, 0.002, length / 3)
        out += place_at(d, blip * rng.uniform(0.4, 1.0), offset)
    return out


def build_fish_cry(rng, low, high):
    """A fish: a few bubbles, and the flick of its tail."""
    d = 0.5
    flick = band(colored(rng, d, 1), 400, 2500) * env(d, 0.004, 0.03)
    return finish(bubbles(rng, d, 5, low, high) + place_at(d, flick * 0.3, rng.uniform(0.0, 0.2)), -24)


def build_fish_hurt(rng, low, high):
    """A fish struck: a wet slap and a burst of bubbles."""
    d = 0.4
    slap = band(white(rng, d), 600, 5000) * env(d, 0.0005, 0.02)
    return finish(slap * 0.6 + bubbles(rng, d, 9, low * 1.2, high * 1.2), -19)


def build_mossback_cry(rng):
    """A slow grazer of the caves: a low, hollow hum from under its shell, and a damp crunch."""
    d = 0.9
    f0 = rng.uniform(70, 85) * curve(d, (0, 1.0), (0.5, 1.12), (d, 0.95))
    hum = formants(glottal(rng, f0, 0.2), [(300, 1.0), (620, 0.5), (1100, 0.2)]) * env(d, 0.12, 0.35)
    crunch = grains(rng, d, np.full(n_of(d), 40), 800, 4000, (0.0005, 0.002), 0.6, bands=3) * curve(d, (0, 0), (0.5, 0.2), (d, 0))
    return finish(outdoors(rng, hum + crunch), -24)


def build_mossback_hurt(rng):
    d = 0.4
    knock = thump(rng, d, 160, 70, 0.06) + modes(rng, d, [(410, 0.05, 1.0), (690, 0.03, 0.5)], 0.02) * 0.4
    groan = formants(glottal(rng, np.full(n_of(d), 95.0), 0.25), [(350, 1.0), (700, 0.4)]) * env(d, 0.02, 0.12)
    return finish(knock * 0.7 + groan * 0.6, -18)


def crystal_chime(rng, d, f0, tau=0.25):
    """A shard of crystal ringing: bright, glassy, slightly out of tune with itself."""
    return modes(rng, d, [(f0, tau, 1.0), (f0 * 2.76, tau * 0.6, 0.5), (f0 * 5.4, tau * 0.3, 0.25)], 0.01)


def build_shardling_cry(rng):
    """Its legs of crystal tinkling as it shifts."""
    d = 0.8
    x = mix(np.zeros(n_of(d)), *(place_at(d, crystal_chime(rng, 0.4, rng.uniform(1800, 3200), 0.12) * rng.uniform(0.3, 0.8), t) for t in np.sort(rng.uniform(0, 0.5, 5))))
    return finish(outdoors(rng, x), -25)


def build_shardling_approach(rng):
    """It skitters, its claws clicking on the stone, chiming."""
    d = 1.2
    clicks = grains(rng, d, np.full(n_of(d), 30), 2500, 9000, (0.0002, 0.0007), 0.5, bands=3)
    chimes = mix(np.zeros(n_of(d)), *(place_at(d, crystal_chime(rng, 0.3, rng.uniform(2200, 3600), 0.08) * 0.4, t) for t in np.sort(rng.uniform(0, 1.0, 8))))
    return finish(outdoors(rng, clicks * 0.5 + chimes), -21)


def build_shardling_attack(rng):
    """Its claw snapping shut: a hard click and a sharp ring."""
    d = 0.4
    snap = band(white(rng, d), 2500, 11000) * env(d, 0.0002, 0.003)
    return finish(snap * 0.8 + crystal_chime(rng, d, 2600, 0.1) * 0.6, -16)


def build_shardling_hurt(rng):
    """A crack through its shell, and the ring of the split crystal."""
    d = 0.45
    crack = band(white(rng, d), 1500, 9000) * env(d, 0.0003, 0.01)
    ring = crystal_chime(rng, d, 1900, 0.18) + crystal_chime(rng, d, 1900 * 1.06, 0.15)
    return finish(crack * 0.7 + ring * 0.5, -17)


def slag_hiss(rng, d, rate):
    """Hot slag: a hiss over a crackle."""
    hiss = band(white(rng, d), 2500, 8000) * 0.15
    pops = grains(rng, d, np.full(n_of(d), rate), 900, 6000, (0.0005, 0.003), 0.9, bands=4)
    return hiss + pops * 0.5


def build_slagcrawler_cry(rng):
    """It breathes out a hot hiss, its slag crackling."""
    d = 0.9
    breath = band(colored(rng, d, 1), 200, 1500) * env(d, 0.15, 0.3)
    return finish(outdoors(rng, slag_hiss(rng, d, 30) * env(d, 0.05, 0.4) + breath * 0.5), -24)


def build_slagcrawler_approach(rng):
    """It crawls fast, grinding on the rock, hissing."""
    d = 1.3
    grind = grains(rng, d, np.full(n_of(d), 45), 150, 1500, (0.002, 0.006), 0.6, bands=3)
    return finish(outdoors(rng, (slag_hiss(rng, d, 50) + grind * 0.6) * curve(d, (0, 0.3), (0.3, 1), (d, 1))), -21)


def build_slagcrawler_attack(rng):
    """A searing bite: a flare of hiss and a dull crunch."""
    d = 0.45
    flare = band(white(rng, d), 1500, 9000) * env(d, 0.01, 0.08)
    crunch = thump(rng, d, 200, 80, 0.04) + band(white(rng, d), 600, 3000) * env(d, 0.0005, 0.01)
    return finish(flare * 0.5 + place_at(d, crunch * 0.8, 0.05), -16)


def build_slagcrawler_hurt(rng):
    d = 0.4
    crack = band(white(rng, d), 800, 6000) * env(d, 0.0005, 0.015)
    return finish(crack * 0.6 + slag_hiss(rng, d, 80) * env(d, 0.002, 0.1) + thump(rng, d, 150, 60, 0.05) * 0.6, -17)


FISH = {"glintfin": (1500, 2600), "shoalback": (700, 1300)}
CAVE_CREATURES = {
    "shardling": (build_shardling_cry, build_shardling_approach, build_shardling_attack, build_shardling_hurt),
    "slagcrawler": (build_slagcrawler_cry, build_slagcrawler_approach, build_slagcrawler_attack, build_slagcrawler_hurt),
}


# --- the vehicles ------------------------------------------------------------


def build_vehicle_engine(rng):
    """Seamless 2 s loop of a vehicle's engine idling: two cylinders firing 25 times a second,
    a little unevenly (a lope at half that), through the rumble of a muffler, and the faint whine
    of its gears. The client plays it faster and louder with the throttle. Every partial has a
    whole number of cycles in the loop; the rumble is crossfaded at the seam with equal power."""
    d, xf = 2.0, 0.4
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    firing = sum(tone(50 * k, 1.0 / k**0.9) for k in range(1, 14))
    lope = 1 + 0.35 * np.sin(2 * np.pi * 25 * t / d + rng.uniform(0, 2 * np.pi))
    rumble = band(colored(rng, d + xf, 2), 40, 450, order=2)
    rumble = seam(rumble * loop_swell(rng, d + xf, d, 0.2, (1, 2)), d, xf)
    whine = tone(1300, 0.03) + tone(2600, 0.01)
    y = firing * lope * 0.6 + rumble * 0.8 + whine
    return y * 10 ** ((-22 - loudness(y)) / 20)


def build_vehicle_propeller(rng):
    """Seamless 2 s loop of a propeller turning: air chopped by its two blades 16 times a second,
    over the hum of its shaft. The client speeds it up with the spin of the blades. The noise is
    crossfaded at the seam with equal power; the chop and the hum wrap whole."""
    d, xf = 2.0, 0.4
    t = t_axis(d)
    air = seam(band(colored(rng, d + xf, 1), 150, 1600, order=2), d, xf)
    chop = 0.3 + 0.7 * np.abs(np.sin(np.pi * 32 * t / d)) ** 3
    hum = 0.2 * np.sin(2 * np.pi * 64 * t / d) + 0.08 * np.sin(2 * np.pi * 128 * t / d)
    y = air * chop + hum
    return y * 10 ** ((-24 - loudness(y)) / 20)


def build_vehicle_crash(rng):
    """A vehicle crashing into something hard: a heavy thud of the hull, its planks cracking,
    and the blocks torn off it clattering down."""
    d = 1.2
    hit = thump(rng, d, 120, 45, 0.09)
    hull = modes(rng, d, [(240, 0.12, 1.0), (410, 0.08, 0.6), (690, 0.05, 0.4)], 0.03)
    crack = band(white(rng, d), 700, 6000) * env(d, 0.0005, 0.03)
    debris = rubble(rng, d, 9, 700, 2600, 0.12)
    return finish(outdoors(rng, hit + hull * 0.5 + crack * 0.5 + debris * 0.5, 0.18), -17)


def build_vehicle_anchor_drop(rng):
    """An anchor dropped: its chain running out fast, link after link, and the iron coming to
    rest with a heavy clunk."""
    d = 1.1
    times = np.cumsum(rng.uniform(0.028, 0.045, 18))
    chain = clinks(rng, d, times, 1500, 2700, 0.03) * np.minimum(1.0, 0.4 + t_axis(d) * 1.5)
    clunk = thump(rng, d, 140, 60, 0.08)
    iron = modes(rng, d, [(310, 0.1, 1.0), (520, 0.07, 0.5), (860, 0.04, 0.3)], 0.03)
    rest = place_at(d, clunk[: n_of(d - 0.8)] + iron[: n_of(d - 0.8)] * 0.4, 0.8)
    return finish(outdoors(rng, chain * 0.6 + rest, 0.15), -19)


def build_vehicle_anchor_lift(rng):
    """An anchor lifted: its chain hauled in a link at a time, slowing, and a latch snapping
    shut."""
    d = 1.0
    times = np.cumsum(rng.uniform(0.05, 0.07, 10) * np.linspace(1.0, 1.6, 10))
    chain = clinks(rng, d, times, 1300, 2300, 0.035)
    latch = clinks(rng, d, [0.85], 2600, 3000, 0.05) + place_at(d, thump(rng, 0.15, 260, 120, 0.02), 0.85)
    return finish(outdoors(rng, chain * 0.6 + latch * 0.8, 0.12), -20)


def build_vehicle_motor(rng):
    """Seamless 2 s loop of a vehicle's electric motor driving: a soft whine of 280 Hz and its
    harmonics, the second doubled a little off so that it beats, the thin singing of its
    inverter above, a faint ripple of its poles and a breath of its fan. No firing, no rumble:
    the client plays it faster as the vehicle goes faster, a whine that rises. Every partial has
    a whole number of cycles in the loop; the breath is crossfaded at the seam with equal power."""
    d, xf = 2.0, 0.4
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    whine = tone(560, 1.0) + tone(1120, 0.4) + tone(1121, 0.25) + tone(1680, 0.15) + tone(2240, 0.06)
    inverter = tone(2800, 0.03) + tone(3360, 0.015)
    ripple = 1 + 0.08 * np.sin(2 * np.pi * 28 * t / d + rng.uniform(0, 2 * np.pi))
    fan = seam(band(colored(rng, d + xf, 1), 300, 1800, order=2), d, xf)
    y = whine * ripple * loop_swell(rng, d, d, 0.06, (1, 2)) + inverter + fan * 0.12
    return y * 10 ** ((-24 - loudness(y)) / 20)


def build_vehicle_ion_thruster(rng):
    """Seamless 2 s loop of an ion thruster firing: a thin airy hiss of its jet, a cold buzz of its
    grid at 147 Hz under it, and a faint high shimmer, fluttering a little. The client plays it
    faster as it pushes harder. The hiss is crossfaded at the seam with equal power; the tones and
    the flutter wrap whole."""
    d, xf = 2.0, 0.4
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    hiss = band(colored(rng, d + xf, 0.8), 900, 5500, order=2)
    hiss = seam(hiss * loop_swell(rng, d + xf, d, 0.15, (2, 3, 5)), d, xf)
    buzz = tone(294, 0.12) + tone(588, 0.07) + tone(589, 0.05) + tone(882, 0.03)
    shimmer = tone(3528, 0.015) * loop_swell(rng, d, d, 0.8, (1, 3))
    y = hiss + buzz + shimmer
    return y * 10 ** ((-26 - loudness(y)) / 20)


# --- electricity ---------------------------------------------------------------


def build_power_hum(rng):
    """Seamless 4 s loop of a machine at work on the power: a warm hum of 100 Hz and its
    harmonics, the second doubled a little off so that it beats slowly, and a faint whisper of a
    coil above it. Every partial has a whole number of cycles in the loop, so the tones wrap at the
    seam by themselves; the whisper is crossfaded there with equal power."""
    d, xf = 4.0, 1.0
    t = t_axis(d)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    hum = tone(400, 1.0) + tone(800, 0.45) + tone(801, 0.3) + tone(1200, 0.12) + tone(1600, 0.05)
    coil = band(colored(rng, d + xf, 1), 900, 3000, order=2)
    coil = seam(coil * loop_swell(rng, d + xf, d, 0.4, (1, 2)), d, xf)
    y = hum * loop_swell(rng, d, d, 0.12, (1, 2)) + coil * 0.04
    return y * 10 ** ((-30 - loudness(y)) / 20)


def build_power_swish(rng):
    """Seamless 2 s loop of the blades of a wind turbine sweeping the air: six soft swishes, a
    blade passing every third of a second, over a low breath of wind. The client plays it faster
    as the rotor turns faster. The noise is crossfaded at the seam with equal power; the sweeps
    are of whole numbers of cycles, so they wrap."""
    d, xf = 2.0, 0.4
    t = t_axis(d)
    air = seam(band(colored(rng, d + xf, 1), 250, 1400, order=2), d, xf)
    passes = 0.15 + 0.85 * np.abs(np.sin(np.pi * 6 * t / d)) ** 4
    breath = seam(band(colored(rng, d + xf, 2), 60, 400, order=2), d, xf)
    y = air * passes + breath * 0.5
    return y * 10 ** ((-30 - loudness(y)) / 20)


def build_power_zap(rng):
    """The arc of a Tesla coil: a buzz tearing down in pitch, a crackle of sparks through it, and
    a soft snap of the air at its start."""
    d = 0.4
    t = t_axis(d)
    pitch = np.interp(t, [0, 0.05, d], [900, 240, 160])
    buzz = np.sin(2 * np.pi * np.cumsum(pitch) / 44100)
    buzz = np.sign(buzz) * np.abs(buzz) ** 0.5
    buzz = band(buzz, 80, 2400) * curve(d, (0, 0), (0.004, 1), (0.12, 0.45), (0.3, 0.1), (d, 0))
    sparks = grains(rng, d, curve(d, (0, 1400), (0.1, 600), (0.3, 80), (d, 0)), 1800, 8000,
                    (0.0001, 0.0005), 1.0, bands=4)
    snap = band(white(rng, d), 600, 5000) * env(d, 0.0005, 0.008)
    return finish(outdoors(rng, buzz * 0.35 + sparks * 0.5 + snap * 0.3), -22)


def build_power_clack(rng):
    """A breaker thrown: the heavy clack of its lever snapping over, the knock of its box, and a
    short ring of its contacts."""
    d = 0.3
    clack = modes(rng, d, [(1500, 0.015, 1.0), (2300, 0.01, 0.5), (900, 0.025, 0.6)], 0.004)
    knock = thump(rng, d, 240, 120, 0.03) * 0.7
    ring = place_at(d, modes(rng, 0.25, [(3100, 0.04, 0.3), (4400, 0.03, 0.15)], 0.002), 0.004)
    return finish(outdoors(rng, clack * 0.5 + knock + ring * 0.2), -23)


def build_power_strike(rng):
    """A strike caught by a lightning rod: a crack of the bolt, a deep thump of its blow, and the
    rod sizzling out as its charge runs into the batteries."""
    d = 1.3
    crack = band(white(rng, d), 500, 7000) * env(d, 0.0005, 0.02)
    blow = thump(rng, d, 130, 45, 0.18)
    sizzle = grains(rng, d, curve(d, (0, 0), (0.02, 1600), (0.4, 700), (1.1, 60), (d, 0)), 2000,
                    9000, (0.0001, 0.0004), 0.9, bands=5)
    hiss = band(colored(rng, d, 1), 1500, 6000) * curve(d, (0, 0), (0.03, 0.6), (0.5, 0.2), (1.2, 0))
    return finish(outdoors(rng, crack * 0.6 + blow * 0.8 + sizzle * 0.35 + hiss * 0.15, 0.2), -19)


def build_power_regenerator(rng):
    """Seamless 4 s loop of an air regenerator at work: a low whir of its fan, 90 Hz and its
    harmonics, its blades chopping the hiss of the air it breathes out 15 times a second, softly.
    Every partial and the chop have whole numbers of cycles in the loop; the air is crossfaded at
    the seam with equal power."""
    d, xf = 4.0, 1.0
    t = t_axis(d)
    tl = t_axis(d + xf)

    def tone(cycles, gain):
        return gain * np.sin(2 * np.pi * cycles * t / d + rng.uniform(0, 2 * np.pi))

    whir = tone(360, 1.0) + tone(720, 0.35) + tone(1080, 0.12) + tone(361, 0.4)
    chop = 0.75 + 0.25 * np.abs(np.sin(np.pi * 60 * tl / d + rng.uniform(0, np.pi))) ** 2
    air = band(colored(rng, d + xf, 1), 250, 2400, order=2)
    air = seam(air * chop * loop_swell(rng, d + xf, d, 0.15, (1, 2)), d, xf)
    y = whir * loop_swell(rng, d, d, 0.1, (1, 2)) * 0.35 + air
    return y * 10 ** ((-30 - loudness(y)) / 20)


def build_power_plug(rng):
    """A ship's plug pushed into its socket or pulled out: its pins sliding home, then the
    bright double click of its latch, a short tick of a spark, and the light thunk of its housing:
    smaller and brighter than a breaker's clack."""
    d = 0.3
    slide = band(white(rng, 0.03), 1200, 5000) * curve(0.03, (0, 0), (0.02, 1), (0.03, 0))
    first = modes(rng, 0.1, [(1900, 0.008, 1.0), (1150, 0.012, 0.7), (2700, 0.006, 0.4)], 0.004)
    second = modes(rng, 0.1, [(2100, 0.006, 0.8), (1300, 0.01, 0.5)], 0.004)
    spark = band(white(rng, 0.01), 4000, 9000) * env(0.01, 0.0003, 0.0015)
    thunk = thump(rng, 0.15, 320, 180, 0.012)
    y = (
        place_at(d, slide * 0.4, 0.0)
        + place_at(d, first, 0.03)
        + place_at(d, second * 0.6, 0.045)
        + place_at(d, spark * 0.25, 0.032)
        + place_at(d, thunk * 0.2, 0.03)
    )
    return finish(outdoors(rng, y), -23)


def main():
    write_ogg("armour/leather_on", build_leather_on)
    write_ogg("armour/leather_off", build_leather_off)
    for metal in METALS:
        write_ogg(f"armour/{metal}_on", build_metal_on, metal)
        write_ogg(f"armour/{metal}_off", build_metal_off, metal)
    write_ogg("armour/break", build_armour_break)
    write_ogg("bow/draw", build_bow_draw)
    write_ogg("bow/loose", build_bow_loose)
    write_ogg("bow/hit_block", build_arrow_hit_block)
    write_ogg("bow/hit_creature", build_arrow_hit_flesh)
    write_ogg("bow/hit_player", build_arrow_hit_player)
    write_ogg("bow/pickup", build_arrow_pickup)
    for i, f0 in enumerate((1760, 1975, 2217), start=1):
        write_ogg(f"player/orb{i}", build_orb, f0)
    write_ogg("player/level_up", build_level_up)
    write_ogg("ui/engraving_open", build_engraving_open)
    write_ogg("ui/enchant", build_enchant)
    write_ogg("ui/enchant_refused", build_enchant_refused)
    write_ogg("ui/anvil_open", build_anvil_open)
    write_ogg("ui/anvil_use", build_anvil_use)
    write_ogg("ui/trade_open", build_trade_open)
    write_ogg("ui/trade_done", build_trade_done)
    write_ogg("ui/trade_refused", build_trade_refused)
    for villager in VILLAGERS:
        for i in (1, 2):
            write_ogg(f"mob/{villager}/cry{i}", build_villager_cry, villager, i)
        write_ogg(f"mob/{villager}/hurt", build_villager_hurt, villager)
    write_ogg("mob/love", build_love)
    write_ogg("mob/birth", build_birth)
    write_ogg("mob/tamed", build_tamed)
    write_ogg("liquid/mob_splash", build_mob_splash)
    write_ogg("ui/depth", build_depth)
    write_ogg("ui/achievement", build_achievement)
    write_ogg("ui/boss_bar", build_boss_bar)
    write_ogg("ui/victory", build_victory)
    write_ogg("ui/credits", build_credits)
    write_ogg("ui/skin_import", build_skin_import)
    write_ogg("combat/critical", build_critical)
    write_ogg("combat/sweep", build_sweep)
    write_ogg("mob/saddle", build_saddle)
    write_ogg("boat/paddle", build_boat_paddle)
    write_ogg("boat/hit", build_boat_hit)
    write_ogg("combat/shield_block", build_shield_block)
    write_ogg("combat/crossbow_load", build_crossbow_load)
    write_ogg("combat/crossbow_shot", build_crossbow_shot)
    for weapon in SWINGS:
        write_ogg(f"combat/swing_{weapon}", build_swing, weapon)
    for armour in ("flesh", "leather", "mail", "diamond"):
        write_ogg(f"combat/impact_{armour}", build_impact, armour)
    write_ogg("combat/guard_clash", build_guard_clash)
    write_ogg("combat/guard_break", build_guard_break)
    write_ogg("combat/parry_chime", build_parry_chime)
    write_ogg("fishing/cast", build_fishing_cast)
    write_ogg("fishing/bite", build_fishing_bite)
    write_ogg("fishing/reel", build_fishing_reel)
    for fish, (low, high) in FISH.items():
        for i in (1, 2):
            write_ogg(f"mob/{fish}/cry{i}", build_fish_cry, low, high)
        write_ogg(f"mob/{fish}/hurt", build_fish_hurt, low, high)
    for i in (1, 2):
        write_ogg(f"mob/mossback/cry{i}", build_mossback_cry)
    write_ogg("mob/mossback/hurt", build_mossback_hurt)
    for creature, (cry, approach, attack, hurt) in CAVE_CREATURES.items():
        for i in (1, 2):
            write_ogg(f"mob/{creature}/cry{i}", cry)
        write_ogg(f"mob/{creature}/approach", approach)
        write_ogg(f"mob/{creature}/attack", attack)
        write_ogg(f"mob/{creature}/hurt", hurt)
    write_ogg("mob/horse_armour", build_horse_armour)
    write_ogg("mob/lead", build_lead)
    write_ogg("mob/pack_chest", build_pack_chest)
    write_ogg("mob/wolf_bite", build_wolf_bite)
    write_ogg("furniture/sit", build_sit)
    write_ogg("furniture/frame", build_frame_turn)
    write_ogg("alchemy/alembic", build_alembic_open)
    write_ogg("alchemy/drink", build_potion_drink)
    write_ogg("alchemy/shatter", build_potion_shatter)
    write_ogg("alchemy/fill", build_vial_fill)
    for i in (1, 2, 3):
        write_ogg(f"player/eat{i}", build_eat)
    write_ogg("signal/click", build_signal_click)
    write_ogg("signal/ram", build_ram)
    write_ogg("signal/ejector", build_ejector)
    write_ogg("gravity/hum", build_gravity_hum)
    write_ogg("gravity/turn", build_gravity_turn)
    write_ogg("player/wing_flap", build_wing_flap)
    write_ogg("player/ember_dive", build_ember_dive)
    write_ogg("player/grapple_throw", build_grapple_throw)
    write_ogg("player/grapple_hook", build_grapple_hook)
    write_ogg("player/grapple_reel", build_grapple_reel)
    write_ogg("player/grapple_release", build_grapple_release)
    write_ogg("player/bounce", build_bounce)
    write_ogg("player/zipline_whirr", build_zipline_whirr)
    write_ogg("player/storm_dash", build_storm_dash)
    write_ogg("player/storm_charged", build_storm_charged)
    write_ogg("player/veil_hover", build_veil_hover)
    write_ogg("player/wind_river", build_wind_river)
    write_ogg("player/ether_step", build_ether_step)
    write_ogg("player/rising_column", build_rising_column)
    write_ogg("player/ether_bridge", build_ether_bridge)
    write_ogg("player/ether_slab_fade", build_ether_slab_fade)
    write_ogg("player/axe_bite", build_axe_bite)
    write_ogg("player/mount_wingbeat", build_mount_wingbeat)
    write_ogg("player/air_jump", build_air_jump)
    write_ogg("player/rocket_ignite", build_rocket_ignite)
    write_ogg("player/rocket_roar", build_rocket_roar)
    write_ogg("player/rocket_cough", build_rocket_cough)
    write_ogg("player/spring_creak", build_spring_creak)
    write_ogg("player/spring_jump", build_spring_jump)
    write_ogg("player/slam_thud", build_slam_thud)
    write_ogg("player/gust_bellows", build_gust_bellows)
    write_ogg("player/dash_whoosh", build_dash_whoosh)
    write_ogg("player/jetpack_hiss", build_jetpack_hiss)
    write_ogg("player/magnet_clank", build_magnet_clank)
    write_ogg("vehicle/engine", build_vehicle_engine)
    write_ogg("vehicle/propeller", build_vehicle_propeller)
    write_ogg("vehicle/crash", build_vehicle_crash)
    write_ogg("vehicle/anchor_drop", build_vehicle_anchor_drop)
    write_ogg("vehicle/anchor_lift", build_vehicle_anchor_lift)
    write_ogg("vehicle/motor", build_vehicle_motor)
    write_ogg("vehicle/ion_thruster", build_vehicle_ion_thruster)
    write_ogg("power/hum", build_power_hum)
    write_ogg("power/swish", build_power_swish)
    write_ogg("power/zap", build_power_zap)
    write_ogg("power/clack", build_power_clack)
    write_ogg("power/strike", build_power_strike)
    write_ogg("power/regenerator", build_power_regenerator)
    write_ogg("power/plug", build_power_plug)


if __name__ == "__main__":
    main()
