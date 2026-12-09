"""Builds the three minecarts, assets/models/animated/Minecart.glb, ChestMinecart.glb and
FurnaceMinecart.glb, voxel by voxel in Blender, with the voxels, the palettes and the exporter of
generate_hostiles.py: a tub of riveted iron 14 voxels wide, 20 long and 10 high on four wheels,
empty for a rider (`shared::players::riding::seat_offset`), with a chest of oak in it, or with a
furnace of cobblestone. Their three clips (Attack, Idle, Walk) stand still, as the boat's.

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_minecarts.py
"""

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate_hostiles as gh  # noqa: E402
from generate_hostiles import ROOT, box  # noqa: E402

IRON = ["#8c8f94", "#7e8186", "#9a9da2", "#85888d"]
RIVET, RIM = "#5b5e63", "#6a6d72"
WHEEL, AXLE = "#3a3b3e", "#2a2b2d"
PLANKS = ["#a0824f", "#8f7343", "#b08f58"]
LATCH, CHEST_DARK = "#c9c9c9", "#5a4527"
STONE = ["#7a7a80", "#6c6c72", "#86868c", "#5e5e64"]
MOUTH, EMBER = "#1a1615", "*#ff8c1a"


def tub(rng):
    """The tub faces -Y in Blender, its ends at y = -10 and 9, its wheels on the origin."""
    iron = lambda *_: rng.choice(IRON)
    cart = {}
    box(cart, range(-7, 7), range(-10, 10), range(2, 3), iron)  # the floor
    for i in (-7, 6):  # the sides
        box(cart, range(i, i + 1), range(-10, 10), range(3, 10), iron)
    for j in (-10, 9):  # the ends
        box(cart, range(-7, 7), range(j, j + 1), range(3, 10), iron)
    for (i, j, k) in list(cart):  # the rim, riveted
        if k == 9:
            cart[(i, j, k)] = RIVET if (i + j) % 4 == 0 else RIM
    for j in (-7, -6, 5, 6):  # the wheels and their axles
        box(cart, range(-7, 7), range(j, j + 1), range(1, 2), AXLE)
        for i in (-8, 7):
            box(cart, range(i, i + 1), range(j, j + 1), range(0, 3), WHEEL)
    return cart


def minecart():
    cart = tub(random.Random(31))
    return {"cart": cart}, {"cart": (0, 0, 0)}, {}


def chest_minecart():
    rng = random.Random(37)
    cart = tub(rng)
    plank = lambda *_: rng.choice(PLANKS)
    box(cart, range(-6, 6), range(-9, 9), range(3, 14), plank)
    for i in range(-6, 6):  # the lid's seam
        for j in range(-9, 9):
            if i in (-6, 5) or j in (-9, 8):
                cart[(i, j, 10)] = CHEST_DARK
    box(cart, range(-1, 1), range(-10, -9), range(9, 12), LATCH)
    return {"cart": cart}, {"cart": (0, 0, 0)}, {}


def furnace_minecart():
    rng = random.Random(41)
    cart = tub(rng)
    stone = lambda *_: rng.choice(STONE)
    box(cart, range(-6, 6), range(-9, 9), range(3, 14), stone)
    box(cart, range(-3, 3), range(-10, -9), range(4, 9), MOUTH)  # the mouth, at the front
    box(cart, range(-2, 2), range(-10, -9), range(4, 6), EMBER)
    box(cart, range(-1, 1), range(-1, 1), range(14, 17), STONE[3])  # the chimney
    return {"cart": cart}, {"cart": (0, 0, 0)}, {}


def clips():
    still = {"cart": [(0, None, None), (24, None, None)]}
    return {"Attack": still, "Idle": still, "Walk": still}


gh.MOBS["Minecart"] = ("Minecart", minecart, clips)
gh.MOBS["ChestMinecart"] = ("ChestMinecart", chest_minecart, clips)
gh.MOBS["FurnaceMinecart"] = ("FurnaceMinecart", furnace_minecart, clips)

if __name__ == "__main__":
    for name in ("Minecart", "ChestMinecart", "FurnaceMinecart"):
        gh.export(name, ROOT / "assets" / "models" / "animated" / f"{name}.glb")
