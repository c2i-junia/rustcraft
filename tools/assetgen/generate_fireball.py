"""Builds the fireball a mod launches, assets/models/animated/Fireball.glb, voxel by voxel in
Blender, with the voxels, the palettes and the exporter of generate_hostiles.py: a glowing cube of
fire 6 voxels wide (0.375), a white-hot core under orange and red flames, with tongues of flame on
its faces out to 8 voxels (`MobKind::Fireball`, the Bed Wars fireball, a box of 0.375). Its clips:
Walk (its flight) tumbles it, Idle and Attack stand still.

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_fireball.py
"""

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate_hostiles as gh  # noqa: E402
from generate_hostiles import ROOT, box  # noqa: E402

# A leading `*` makes a voxel glow (generate_hostiles.py)
CORE, HOT, FLAME, EMBER = "*#fff2b0", "*#ffd24a", "*#ff8c1a", "*#e0400c"


def fireball():
    """Its middle on the origin, as it flies: a 6x6x6 cube, its heart white-hot, then hot, then
    flames, and a tongue of flame on each face."""
    rng = random.Random(23)
    body = {}

    def shade(i, j, k):
        depth = min(i + 3, 2 - i, j + 3, 2 - j, k, 5 - k)
        if depth >= 2:
            return CORE
        if depth == 1:
            return HOT
        return rng.choice((FLAME, FLAME, EMBER))

    box(body, range(-3, 3), range(-3, 3), range(0, 6), shade)
    tongues = ((-4, -1, 3), (-4, 0, 2), (3, 0, 2), (3, -1, 3), (0, -4, 2), (-1, -4, 3),
               (-1, 3, 3), (0, 3, 2), (0, 0, -1), (-1, -1, -1), (-1, 0, 6), (0, -1, 6))
    for cell in tongues:
        body[cell] = rng.choice((FLAME, EMBER))
    return {"body": body}, {"body": (0, 0, 3)}, {}


def clips():
    still = {"body": [(0, None, None), (24, None, None)]}
    tumble = {"body": [(0, None, (0, 0, 0)), (6, None, (90, 0, 90)), (12, None, (180, 0, 180)),
                       (18, None, (270, 0, 270)), (24, None, (360, 0, 360))]}
    return {"Attack": still, "Idle": still, "Walk": tumble}


gh.MOBS["Fireball"] = ("Fireball", fireball, clips)
# its tumble at an even pace, as the ember's spin
gh.LINEAR.add("Fireball")

if __name__ == "__main__":
    gh.export("Fireball", ROOT / "assets" / "models" / "animated" / "Fireball.glb")
