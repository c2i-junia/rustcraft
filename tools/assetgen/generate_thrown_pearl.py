"""Builds the rift pearl in flight, assets/models/animated/ThrownPearl.glb, voxel by voxel in
Blender, with the voxels, the palettes and the exporter of generate_hostiles.py: a round pearl 4
voxels wide, deep teal with a pale glint and a dark rift across (`MobKind::ThrownPearl`, 0.25
wide). Its clips: Walk (its flight) spins it, Idle and Attack stand still.

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_thrown_pearl.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate_hostiles as gh  # noqa: E402
from generate_hostiles import ROOT, box  # noqa: E402

PEARL, DEEP, GLINT, RIFT = "#2fa596", "#186e6e", "#c8faf0", "#141e3c"


def shade(i, j, k):
    """The glint on a top corner, the rift down the middle of the front, the rest mottled."""
    if (i, j, k) == (-1, -2, 3):
        return GLINT
    if i in (-1, 0) and j == -2 and k in (1, 2):
        return RIFT
    return DEEP if (i + j + k) % 3 == 0 else PEARL


def pearl():
    """Its middle on the origin, as it flies."""
    body = {}
    box(body, range(-2, 2), range(-1, 1), range(0, 4), shade)
    box(body, range(-1, 1), range(-2, 2), range(0, 4), shade)
    box(body, range(-1, 1), range(-1, 1), range(-1, 5), shade)
    box(body, range(-2, 2), range(-2, 2), range(1, 3), shade)
    return {"body": body}, {"body": (0, 0, 2)}, {}


def clips():
    still = {"body": [(0, None, None), (24, None, None)]}
    spin = {"body": [(0, None, (0, 0, 0)), (6, None, (0, 0, 90)), (12, None, (0, 0, 180)),
                     (18, None, (0, 0, 270)), (24, None, (0, 0, 360))]}
    return {"Attack": still, "Idle": still, "Walk": spin}


gh.MOBS["ThrownPearl"] = ("ThrownPearl", pearl, clips)

if __name__ == "__main__":
    gh.export("ThrownPearl", ROOT / "assets" / "models" / "animated" / "ThrownPearl.glb")
