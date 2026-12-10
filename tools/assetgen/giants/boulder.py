"""The boulder a Cairn Titan throws (Boulder): the titan's own (`titan.py`), a rough grey rock
with lichen on its top and earth still under it, 2.6 across at the titan's native size, the
origin at the bottom-centre of its box. One part, `rock`, turning about its centre. Voxel 1/5.

The game scales it with the titan that threw it (`mobs.ron`'s size of the boulder is this box).

| clip | what |
|---|---|
| Idle, Attack, 1 s | still |
| Walk, 1 s | one tumble forward, as it flies |"""

import math

VS = 1 / 5
RADIUS = 1.3
BOX = (2 * RADIUS, 2 * RADIUS, 2 * RADIUS)  # width, height, depth
CENTRE = (0.0, 0.0, RADIUS)

MARKS = {"centre": ("rock", CENTRE)}
EVENTS = {"Walk": [0, 12], "Idle": [0], "Attack": [0]}
PREVIEW = {"Walk": [0, 6, 12, 18], "Idle": [0], "Attack": [0]}
HERO = ("Idle", 0, (0.8, 0.62, 0.22), 36)


def sculpt():
    import numpy as np

    import generate_giants as gg
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-1.6, -1.6, -0.1), (1.6, 1.6, 2.8), VS, 23)
    Mo = sc.M
    Z = Mo.Z
    sc.nz = gg.noise(Mo, 1.3, 7)
    rng = np.random.default_rng(23)
    greys = [shades(c, 0.07) for c in ("#7f7c75", "#8b877f", "#6f6c66", "#78746b", "#837868")]
    lichen = shades("#9fa77c", 0.06)
    dirt = shades("#6a5038", 0.08)

    sc.part("rock", CENTRE)
    # the titan's boulder, a little rounder to fill its box
    rock = gg.rock(sc, CENTRE, (1.35, 1.3, 1.3), p=2.2, rough=0.12)
    sc.put("rock", rock & (Z < CENTRE[2] - 0.55), dirt)
    for _ in range(6):
        c = CENTRE + rng.normal(0, 0.45, 3)
        sc.put("rock", rock & gg.rock(sc, c, (0.7, 0.7, 0.7), p=2.0, rough=0.2), greys[rng.integers(len(greys))])
    sc.put("rock", rock, greys[0])
    sc.paint(gg.facing_up(sc) & (gg.noise(Mo, 0.6, 13) > 0.2), lichen)
    return sc


def clips(rig):
    import generate_giants as gg
    out = {}
    for name in ("Idle", "Attack"):
        clip = gg.Clip(rig, 24)
        for f in (0, 24):
            clip.add(f, gg.Pose(rig).set("rock", rot=(0, 0, 0)))
        out[name] = clip
    walk = gg.Clip(rig, 24)
    for f in range(25):
        walk.add(f, gg.Pose(rig).set("rock", rot=(360 * f / 24, 0, 0)))
    out["Walk"] = walk
    return out
