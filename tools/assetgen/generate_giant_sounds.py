#!/usr/bin/env python3
"""Procedurally generates the sounds of the giants (`docs/rfcs/giants.md`) into assets/sounds/:

- `giant/`: the footfalls of a giant (`step_1` to `step_3`: a deep thud and a long rumbling tail,
  low-passed, felt more than heard), a slam of a foot or a fist (`slam`, bigger, with debris
  crackling down), a huge body falling (`crash`: the thud, then a rock slide), a thrown boulder
  bursting (`impact`), a wyrm's fire breath (`breath`, a seamless loop of 3 s) and one beat of
  its huge wings (`wings`);
- the voices of the three families, in `mob/<folder>/` (the calls of `audio::sounds::CreatureCall`:
  `cry1`, `cry2`, `approach`, `attack`, `hurt`, and `roar`): the Cairn Titan's stone grinding into a
  groan, the Ember Wyrm's rasping roar with a crackle of fire in it, the Stone Behemoth's bellow,
  like a horn.

Built with the primitives of `generate_sounds.py` (its seed per file, its loudness and its output,
mastered by `sound_master.py`), so that they sound of a piece with the others; every sound is
synthesised here, entirely original (MIT, like the code). A giant's voice is a small creature's
slowed and deepened as far as it goes: a buzz of 30 to 90 Hz through the formants of a cavern, a
horn or a furnace's throat, with the body's own noises (stone on stone, fire) layered in.

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_giant_sounds.py [output_dir] [--only PREFIX]
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sound_master  # noqa: E402
from generate_sounds import (  # noqa: E402
    band,
    colored,
    contact_dirt,
    contact_stone,
    crackle,
    curve,
    env,
    finish,
    flame,
    formants,
    glottal,
    grind,
    loop_swell,
    loudness,
    mix,
    modes,
    n_of,
    outdoors,
    place_at,
    rubble,
    seam,
    thump,
    vibrato,
    whoosh,
    write_ogg,
)

# The breath is a seamless loop: its filters must wrap round its seam
sound_master.LOOPS.add("giant/breath")


# --- the ground ---------------------------------------------------------------


def rumble(rng, d, tau, low=18, high=110, attack=0.03):
    """The ground shaking after a blow: brown noise far down, swelling and dying slowly."""
    shake = band(colored(rng, d, 2), low, high, order=2)
    wobble = 1 + 0.35 * band(rng.standard_normal(n_of(d)), high=6) * 10
    return shake * np.clip(wobble, 0.2, None) * env(d, attack, tau)


def far(x, cutoff=260):
    """Heard through the ground and from far: only the depths, a little of the crunch."""
    return band(x, high=cutoff, order=2)


def echo(rng, x, delays=(0.21, 0.47, 0.83), gain=0.32):
    """The blow thrown back by hills: a few dark late echoes."""
    out = x.copy()
    for k, delay in enumerate(delays):
        late = band(x, high=500 / (k + 1), order=2) * gain / (k + 1) ** 0.7
        out = mix(out, place_at(len(x) / 44100 + delay, late, delay))
    return out


def build_step(rng):
    """A giant's footfall: a deep thud that rolls on for seconds, low-passed; the earth crushed
    under the foot, a faint crunch."""
    d = 3.2
    boom = thump(rng, d, rng.uniform(52, 62), rng.uniform(24, 29), rng.uniform(0.3, 0.42))
    body = thump(rng, d, 110, 45, 0.09) * 0.5
    roll = rumble(rng, d, rng.uniform(0.8, 1.1)) * 1.1
    crunch = band(contact_dirt(rng, 1.2), 150, 1400)
    crunch = place_at(d, crunch, 0.005) * 0.18
    x = far(boom + body + roll, 300) + crunch
    return finish(echo(rng, x), -13)


def build_slam(rng):
    """A foot or a fist slammed down with all its weight: the thud, a crack of stone, the debris
    thrown up rattling down for a second, and the long rumble."""
    d = 4.0
    boom = thump(rng, d, 70, 24, 0.55) * 1.2
    crack = place_at(d, contact_stone(rng, 1.4) + contact_stone(rng, 1.0) * 0.6, 0.004) * 0.55
    chunks = sum(place_at(d, contact_stone(rng, rng.uniform(0.4, 0.9)), t) * rng.uniform(0.15, 0.35)
                 for t in np.sort(rng.uniform(0.25, 1.6, 14)))
    pebbles = rubble(rng, d, 40, 900, 3500, 0.35) * 0.35
    dust = band(colored(rng, d, 1), 200, 1500) * env(d, 0.05, 0.5) * 0.12
    roll = rumble(rng, d, 1.4) * 1.3
    x = far(boom + roll, 320) + band(crack + chunks + pebbles + dust, high=6000)
    return finish(echo(rng, x), -11)


def build_crash(rng):
    """A giant falling: its knees, then its whole body striking the ground, and a slide of rock
    and earth running on after it."""
    d = 6.0
    knees = place_at(d, thump(rng, 2.0, 66, 26, 0.35), 0.0) * 0.7
    body = place_at(d, thump(rng, 3.0, 58, 20, 0.7) + thump(rng, 3.0, 120, 40, 0.12) * 0.5, 0.55) * 1.3
    slide = place_at(d, grind(rng, 4.5, 60, 900, 5) * curve(4.5, (0, 0), (0.15, 1), (2.0, 0.6), (4.5, 0)), 0.6)
    stones = sum(place_at(d, contact_stone(rng, rng.uniform(0.4, 1.1)), t) * rng.uniform(0.12, 0.3)
                 for t in np.sort(rng.uniform(0.6, 4.0, 30)))
    pebbles = place_at(d, rubble(rng, 4.5, 60, 700, 3000, 0.6), 0.6) * 0.3
    roll = rumble(rng, d, 1.8) * 1.4
    x = far(knees + body + roll, 320) + band(slide * 0.5 + stones + pebbles, high=6000)
    return finish(echo(rng, x, gain=0.4), -10)


def build_impact(rng):
    """A thrown boulder bursting where it lands: a sharp crack, the thud, shards flying and
    rattling down."""
    d = 3.0
    crack = place_at(d, contact_stone(rng, 1.6) + contact_stone(rng, 1.3) * 0.7, 0.0) * 0.8
    burst = band(colored(rng, d, 1), 120, 3000) * env(d, 0.002, 0.08) * 0.6
    boom = thump(rng, d, 95, 30, 0.35)
    shards = sum(place_at(d, contact_stone(rng, rng.uniform(0.3, 0.8)), t) * rng.uniform(0.1, 0.3)
                 for t in np.sort(rng.uniform(0.1, 1.4, 20)))
    pebbles = rubble(rng, d, 35, 1000, 4000, 0.3) * 0.3
    roll = rumble(rng, d, 1.0) * 0.9
    x = far(boom + roll, 320) + band(crack + burst + shards + pebbles, high=7000)
    return finish(echo(rng, x), -11)


# --- the wyrm's breath and wings ------------------------------------------------


def build_breath(rng):
    """Seamless loop of 3 s: a wyrm breathing fire, a furnace roaring open, gusting, crackling,
    a deep rumble under it. The noise is crossfaded at the seam with equal power."""
    d, xf = 3.0, 0.5
    n = d + xf
    roar = flame(rng, n, 60, 900) * 1.0
    throat = band(colored(rng, n, 2), 30, 220, order=2) * 1.4
    hiss = band(colored(rng, n, 1), 700, 2600, order=2) * 0.18
    pops = crackle(rng, n, 90, 900, 5000) * 0.22
    x = (roar + throat + hiss) * loop_swell(rng, n, d, 0.25, (1, 2, 3, 5)) + pops
    x = seam(x, d, xf)
    return x * 10 ** ((-14 - loudness(x)) / 20)


def build_wings(rng):
    """One beat of wings twenty blocks across: the air pressed down in a heavy whoosh, the
    membranes drawn taut with a deep flap at its end."""
    d = 1.6
    push = whoosh(rng, d, 45, 650, 0.18, 0.28)
    air = band(colored(rng, d, 1), 250, 1800) * curve(d, (0, 0), (0.2, 0.5), (0.45, 0.25), (1.2, 0)) * 0.3
    flap = place_at(d, band(colored(rng, 0.25, 1), 120, 900) * env(0.25, 0.004, 0.05), 0.33) * 0.8
    low = place_at(d, thump(rng, 1.2, 55, 28, 0.25), 0.3) * 0.9
    return finish(outdoors(rng, push + air + flap + low, 0.2), -14)


# --- the voices ------------------------------------------------------------------


def voice(rng, d, f0, spec, noise=0.3, jitter=0.03, q=0.16, vib=(3.0, 0.03)):
    """A huge throat: a buzz along the pitch `f0` ((time, Hz) pairs) through `spec`."""
    pitch = curve(d, *f0) * vibrato(d, vib[0], vib[1], rng)
    return formants(glottal(rng, pitch, noise, jitter), spec, q)


CAVERN = [(160, 1.0), (390, 0.6), (850, 0.25), (1600, 0.08)]  # the titan's chest, a hollow of stone
HORN = [(220, 0.8), (480, 1.0), (900, 0.55), (1500, 0.2)]  # the behemoth's: a long brass throat
FURNACE = [(300, 1.0), (720, 0.7), (1250, 0.35), (2100, 0.1)]  # the wyrm's: a throat of fire


def titan_groan(rng, d, f0, swell, grinding=1.0):
    """Stone grinding on stone, and a groan rising out of it from deep in the chest."""
    g = voice(rng, d, f0, CAVERN, noise=0.45, jitter=0.06, q=0.2) * curve(d, *swell)
    stone = grind(rng, d, 40, 700, 3.5) * curve(d, *swell) * 0.8 * grinding
    deep = band(colored(rng, d, 2), 20, 90) * curve(d, *swell) * 0.8
    pebbles = rubble(rng, d, int(8 * d), 800, 3000, d / 3) * 0.12
    return g + stone + deep + pebbles


def build_titan_roar(rng):
    """The titan's roar: a grinding of stone that swells into a long groan, low and rising, then
    breaking off, pebbles falling from it."""
    d = 3.4
    x = titan_groan(rng, d, ((0, 34), (0.8, 42), (2.0, 47), (2.8, 40), (d, 30)),
                    ((0, 0), (0.5, 0.6), (1.2, 1.0), (2.6, 0.9), (d, 0)))
    return finish(echo(rng, outdoors(rng, x, 0.2)), -12)


def build_titan_cry(rng, pitch):
    """A slow groan of the titan, as a hill settling."""
    d = 2.2
    x = titan_groan(rng, d, ((0, 36 * pitch), (1.0, 41 * pitch), (d, 33 * pitch)), ((0, 0), (0.6, 1.0), (1.5, 0.7), (d, 0)))
    return finish(outdoors(rng, x, 0.18), -16)


def build_titan_approach(rng):
    """Angry: a deep grinding growl that does not stop."""
    d = 2.4
    x = titan_groan(rng, d, ((0, 32), (d, 36)), ((0, 0.2), (0.4, 1.0), (2.0, 1.0), (d, 0.1)), grinding=1.4)
    return finish(outdoors(rng, x, 0.18), -14)


def build_titan_attack(rng):
    """Its heave: a short grunt of effort, and stone grating."""
    d = 1.0
    x = titan_groan(rng, d, ((0, 46), (0.3, 52), (d, 38)), ((0, 0), (0.12, 1.0), (0.5, 0.6), (d, 0)), grinding=1.2)
    return finish(outdoors(rng, x), -13)


def build_titan_hurt(rng):
    """A crack in it, and a short groan."""
    d = 1.0
    crack = mix(contact_stone(rng, 1.5), modes(rng, 0.6, [(220, 0.1, 1.0), (470, 0.06, 0.6), (930, 0.04, 0.3)]) * 0.5)
    x = mix(crack * 0.7, place_at(d, titan_groan(rng, 0.85, ((0, 50), (0.85, 36)), ((0, 0), (0.08, 1), (0.85, 0))), 0.05))
    return finish(x, -13)


def wyrm_rasp(rng, d, f0, swell, fire=1.0, rasp=0.7):
    """A wyrm's call: a rasping roar out of a burning throat, crackling."""
    g = voice(rng, d, f0, FURNACE, noise=rasp, jitter=0.08, q=0.18, vib=(5.5, 0.04))
    s = curve(d, *swell)
    burn = flame(rng, d, 80, 1200) * s * 0.6 * fire
    pops = crackle(rng, d, 70, 900, 4500) * s * 0.3 * fire
    chest = band(colored(rng, d, 2), 25, 140) * s * 0.7
    return g * s + burn + pops + chest


def build_wyrm_roar(rng):
    """The wyrm's roar: a long rasping roar that climbs and holds, fire crackling in it."""
    d = 3.2
    x = wyrm_rasp(rng, d, ((0, 70), (0.5, 92), (1.8, 98), (2.6, 84), (d, 60)),
                  ((0, 0), (0.25, 0.7), (0.6, 1.0), (2.4, 0.9), (d, 0)))
    return finish(echo(rng, outdoors(rng, x, 0.2)), -11)


def build_wyrm_cry(rng, pitch):
    """A call across the sky: shorter, falling at its end."""
    d = 1.8
    x = wyrm_rasp(rng, d, ((0, 88 * pitch), (0.5, 104 * pitch), (d, 72 * pitch)), ((0, 0), (0.2, 1.0), (1.2, 0.8), (d, 0)), fire=0.6)
    return finish(outdoors(rng, x, 0.18), -15)


def build_wyrm_approach(rng):
    """Hunting: a low hissing growl, embers crackling in its throat."""
    d = 2.2
    x = wyrm_rasp(rng, d, ((0, 58), (d, 64)), ((0, 0.2), (0.5, 1.0), (1.8, 0.9), (d, 0)), fire=1.2, rasp=1.0)
    return finish(outdoors(rng, x, 0.15), -15)


def build_wyrm_attack(rng):
    """A bite: jaws snapping shut, a short snarl."""
    d = 0.9
    snap = place_at(d, mix(contact_stone(rng, 1.0) * 0.5, thump(rng, 0.3, 160, 70, 0.04)), 0.18)
    x = wyrm_rasp(rng, d, ((0, 100), (0.2, 115), (d, 80)), ((0, 0), (0.08, 1.0), (0.4, 0.5), (d, 0)), fire=0.5)
    return finish(mix(x, snap), -13)


def build_wyrm_hurt(rng):
    """A shriek of pain, higher, cut short."""
    d = 0.9
    x = wyrm_rasp(rng, d, ((0, 140), (0.15, 165), (d, 110)), ((0, 0), (0.05, 1.0), (0.5, 0.5), (d, 0)), fire=0.4, rasp=0.9)
    return finish(x, -13)


def bellow(rng, d, f0, swell, brass=1.0):
    """The behemoth's voice: a bellow like a horn blown low, a little rough, with breath in it."""
    g = voice(rng, d, f0, HORN, noise=0.15, jitter=0.02, q=0.12, vib=(4.0, 0.015))
    s = curve(d, *swell)
    tone = g * s * brass
    breath = band(colored(rng, d, 1), 200, 1500) * s * 0.12
    chest = band(colored(rng, d, 2), 25, 120) * s * 0.6
    return tone + breath + chest


def snort(rng, d=0.45):
    return band(colored(rng, d, 1), 150, 1800) * env(d, 0.01, 0.09)


def build_behemoth_roar(rng):
    """The behemoth's roar: a long bellow, like a horn sounded in a valley, swelling and falling."""
    d = 3.2
    x = bellow(rng, d, ((0, 48), (0.4, 58), (2.2, 62), (2.8, 52), (d, 44)),
               ((0, 0), (0.35, 0.8), (0.8, 1.0), (2.5, 0.95), (d, 0)))
    return finish(echo(rng, outdoors(rng, x, 0.2)), -12)


def build_behemoth_cry(rng, pitch):
    """A lowing bellow as it grazes."""
    d = 2.0
    x = bellow(rng, d, ((0, 52 * pitch), (0.6, 60 * pitch), (d, 48 * pitch)), ((0, 0), (0.4, 1.0), (1.4, 0.8), (d, 0)))
    return finish(outdoors(rng, x, 0.18), -16)


def build_behemoth_approach(rng):
    """Angry: snorts, and a rough low bellow under them."""
    d = 2.0
    snorts = sum(place_at(d, snort(rng), t) for t in (0.0, 0.55))
    x = snorts * 0.9 + place_at(d, bellow(rng, 1.2, ((0, 44), (1.2, 50)), ((0, 0), (0.3, 1), (1.2, 0)), 0.8), 0.8)
    return finish(outdoors(rng, x, 0.15), -15)


def build_behemoth_attack(rng):
    """It lowers its horns: a hard snort and a grunt."""
    d = 0.9
    x = mix(snort(rng, 0.5) * 1.2, place_at(d, bellow(rng, 0.6, ((0, 62), (0.6, 50)), ((0, 0), (0.06, 1), (0.6, 0))), 0.18))
    return finish(x, -13)


def build_behemoth_hurt(rng):
    """A knock on its stone, and a short bellow of pain."""
    d = 0.9
    knock = mix(contact_stone(rng, 1.3) * 0.6, thump(rng, 0.4, 130, 50, 0.06))
    x = mix(knock, place_at(d, bellow(rng, 0.8, ((0, 78), (0.8, 56)), ((0, 0), (0.06, 1), (0.8, 0))), 0.04))
    return finish(x, -13)


VOICES = {
    "cairn_titan": (build_titan_cry, build_titan_approach, build_titan_attack, build_titan_hurt, build_titan_roar),
    "ember_wyrm": (build_wyrm_cry, build_wyrm_approach, build_wyrm_attack, build_wyrm_hurt, build_wyrm_roar),
    "stone_behemoth": (build_behemoth_cry, build_behemoth_approach, build_behemoth_attack, build_behemoth_hurt,
                       build_behemoth_roar),
}


def main():
    for i in range(1, 4):
        write_ogg(f"giant/step_{i}", build_step)
    write_ogg("giant/slam", build_slam)
    write_ogg("giant/crash", build_crash)
    write_ogg("giant/impact", build_impact)
    write_ogg("giant/breath", build_breath)
    write_ogg("giant/wings", build_wings)
    for folder, (cry, approach, attack, hurt, roar) in VOICES.items():
        write_ogg(f"mob/{folder}/cry1", cry, 1.0)
        write_ogg(f"mob/{folder}/cry2", cry, 0.88)
        write_ogg(f"mob/{folder}/approach", approach)
        write_ogg(f"mob/{folder}/attack", attack)
        write_ogg(f"mob/{folder}/hurt", hurt)
        write_ogg(f"mob/{folder}/roar", roar)


if __name__ == "__main__":
    main()
