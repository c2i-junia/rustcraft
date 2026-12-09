"""Builds the orb of ether of The Orb, assets/models/animated/EtherOrb.glb, voxel by voxel in
Blender, with the voxels, the palettes and the exporter of generate_hostiles.py
(`MobKind::EtherOrb`, 0.9 across): a ball of teal ether, paler toward its glowing heart, girdled
by two rings of runes of gold set crosswise, so that its spin and its roll show. It glows: its palette is also its emission. Its clips: Idle
turns it slowly about its upright; Walk and Attack the same (it never walks nor strikes).

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_ether_orb.py
"""

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate_hostiles as gh  # noqa: E402
from generate_hostiles import ROOT, keys  # noqa: E402

# the teal of the ether (the runes, the ether bar), from its depth to its heart
DEEP, ETHER, PALE, HEART = "#12666e", "#1f9aa3", "#52d1cf", "#b8fff4"
GOLD, GOLD_D = "#f2c14e", "#c8922a"
RADIUS = 7.0


def orb():
    """Its bottom on the origin, its centre 7 voxels up."""
    rng = random.Random(56)
    ball = {}
    centre = (0.0, 0.0, RADIUS)
    for i in range(-7, 7):
        for j in range(-7, 7):
            for k in range(0, 14):
                x, y, z = i + 0.5 - centre[0], j + 0.5 - centre[1], k + 0.5 - centre[2]
                r = (x * x + y * y + z * z) ** 0.5
                if r > RADIUS:
                    continue
                # the shell is what shows: dark at the rim, the light swirling in it
                swirl = rng.random()
                if abs(z) < 1.0 or abs(x) < 1.0:
                    colour = GOLD if (int(y + 8) + int(z + 8) + int(x + 8)) % 3 else GOLD_D
                elif r > RADIUS - 1.2:
                    colour = DEEP if swirl < 0.35 else ETHER
                elif r > RADIUS - 2.5:
                    colour = PALE if swirl < 0.3 else ETHER
                else:
                    colour = HEART
                ball[(i, j, k)] = colour
    parts = {"orb": ball}
    pivots = {"orb": (0, 0, RADIUS)}
    return parts, pivots, {}


def clips():
    turn = {"orb": keys((0, (0, 0, 0)), (24, (0, 0, 120)), (48, (0, 0, 240)), (72, (0, 0, 360)))}
    return {"Attack": turn, "Idle": turn, "Walk": turn}


_build = gh.build


def glowing_build(name, collection):
    """The model as generate_hostiles builds it, its palette also its light: the orb glows in the
    dark (the exporter writes the emission, with its strength)."""
    root, objects = _build(name, collection)
    for obj in objects.values():
        for material in obj.data.materials:
            nodes = material.node_tree.nodes
            bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
            texture = next(n for n in nodes if n.type == "TEX_IMAGE")
            material.node_tree.links.new(texture.outputs["Color"], bsdf.inputs["Emission Color"])
            bsdf.inputs["Emission Strength"].default_value = 1.6
    return root, objects


gh.build = glowing_build
gh.MOBS["EtherOrb"] = ("EtherOrb", orb, clips)
gh.LINEAR.add("EtherOrb")  # a steady turn

if __name__ == "__main__":
    gh.export("EtherOrb", ROOT / "assets" / "models" / "animated" / "EtherOrb.glb")
