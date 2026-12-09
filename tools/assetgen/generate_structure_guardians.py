"""Builds the guardians of the great structures, assets/models/animated/<Name>.glb, voxel by voxel
in Blender, with the parts, palettes and exporter of `generate_hostiles.py`: the Dunecaller of
the sunken desert temple, the Iron Castellan of the ruined mountain fortress and the Tidecaller
of the drowned city. Their clips are Attack, Idle and Walk, as the hostiles' (glTF animations 0,
1 and 2); colours marked `*` glow. All are our own designs.

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_structure_guardians.py -- [Name ...]
  blender --background --factory-startup --python tools/assetgen/generate_structure_guardians.py -- --render DIR
"""

import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate_hostiles as h  # noqa: E402
from generate_hostiles import bob, box, keys, mirror, swing  # noqa: E402

PI = math.pi


# ------------------------------------------------------------------ Dunecaller

def dunecaller():
    """A tall priest in a robe of pale sandstone banded with ochre and terracotta cloth, a
    faceless mask of gold with two turquoise eyes under a sandstone hood, sand pouring from its
    sleeves, and in its right hand a staff crowned with a golden sun disc."""
    rng = random.Random(301)
    ROBE = ["#d9c9a0", "#cfbd92", "#e3d5b0", "#c8b488"]
    SHADE = "#a8936a"
    OCHRE = ["#c8862e", "#b8762a"]
    TERRA = ["#a5502e", "#934428"]
    GOLD = ["#d9a520", "#e8b830", "#c49018"]
    GOLD_D = "#8f6a14"
    EYE = "*#3ff0d8"
    SAND = ["#e8d29a", "#dcc285", "#f0dca8"]
    SUN = ["*#ffd65a", "*#ffe98a"]
    robe = {}
    for k in range(0, 29):
        half = 6 if k < 12 else 5 if k < 24 else 4
        for i in range(-half, half):
            for j in range(-4, 4):
                if k < 2 and rng.random() < 0.25:
                    continue  # a frayed hem dragged through sand
                robe[(i, j, k)] = SHADE if k < 2 else rng.choice(ROBE)
    for (i, j, k) in list(robe):  # two bands of cloth around the robe
        if k in (8, 9):
            robe[(i, j, k)] = rng.choice(TERRA)
        elif k in (20, 21):
            robe[(i, j, k)] = rng.choice(OCHRE)
    for k in range(2, 29):  # a sash hanging down the front, ochre edged with terracotta
        robe[(-1, -5, k)] = rng.choice(OCHRE)
        robe[(0, -5, k)] = rng.choice(OCHRE)
        if k % 4 == 0:
            robe[(-1, -5, k)] = TERRA[0]
            robe[(0, -5, k)] = TERRA[0]
    for i in range(-6, 6):  # a mantle over the shoulders
        for j in range(-5, 5):
            if abs(i + 0.5) > 2.5 or abs(j + 0.5) > 3.5:
                robe[(i, j, 28)] = rng.choice(OCHRE if (i + j) % 2 else TERRA)
    head = {}
    box(head, range(-4, 4), range(-4, 4), range(29, 37), lambda *_: rng.choice(ROBE))  # the hood
    box(head, range(-3, 3), range(-5, -4), range(30, 36), lambda *_: rng.choice(GOLD))  # the mask
    for i in range(-3, 3):
        head[(i, -5, 29)] = GOLD_D  # its chin
    head[(-2, -6, 33)] = EYE
    head[(1, -6, 33)] = EYE
    for i in (-3, 2):
        head[(i, -5, 33)] = GOLD_D
    for i in range(-2, 2):  # a crest of gold over the brow, three rays
        head[(i, -5, 36)] = GOLD[0]
    for i in (-2, 1):
        head[(i, -5, 37)] = GOLD[1]
    head[(-1, -5, 38)] = GOLD[1]
    head[(0, -5, 38)] = GOLD[1]
    for k in range(29, 37):  # the edge of the hood around the mask
        head[(-4, -5, k)] = rng.choice(ROBE)
        head[(3, -5, k)] = rng.choice(ROBE)
    sleeve = {}
    box(sleeve, range(-8, -6), range(-2, 2), range(14, 28), lambda *_: rng.choice(ROBE))
    box(sleeve, range(-9, -5), range(-3, 3), range(11, 14), lambda *_: rng.choice(ROBE))  # the cuff
    for j in range(-3, 3):
        sleeve[(-9, j, 12)] = rng.choice(OCHRE)
    sleeve[(-8, -1, 10)] = GOLD_D  # the hand, gloved in gold
    sleeve[(-7, -1, 10)] = GOLD_D
    for k in range(2, 10):  # the sand pouring out, thinning as it falls
        for i in (-8, -7):
            for j in (-1, 0):
                if rng.random() < 0.9 - (10 - k) * 0.08:
                    sleeve[(i, j + (1 if k < 6 else 0), k)] = rng.choice(SAND)
    staff = dict(sleeve)
    staff.pop((-8, -1, 10), None)
    for k in range(4, 35):  # the staff, held forward of the cuff
        staff[(-8, -4, k)] = GOLD_D if k % 7 == 0 else "#7a5a34"
    for i in range(-12, -3):  # the sun disc
        for k in range(34, 43):
            d = math.hypot(i + 7.5, k - 38)
            if d < 4.4:
                staff[(i, -4, k)] = rng.choice(SUN) if d < 1.6 else rng.choice(GOLD)
    for (i, k) in ((-8, 43), (-13, 38), (-3, 38), (-11, 41), (-5, 41)):  # its rays
        staff[(i, -4, k)] = GOLD[1]
    parts = {"robe": robe, "head": head, "arm_L": staff, "arm_R": mirror(sleeve)}
    pivots = {"robe": (0, 0, 0), "head": (0, 0, 29), "arm_L": (-7, 0, 27), "arm_R": (7, 0, 27)}
    return parts, pivots, {"arm_L": (-25, 0, 0), "arm_R": (-50, 0, -15), "head": (6, 0, 8)}


def clips_dunecaller():
    # it glides, the staff planted at each step
    walk = {"robe": bob(0.5, period=24), "arm_L": swing(10, period=24, phase=PI),
            "arm_R": swing(8, period=24), "head": swing(4, period=24, axis=1)}
    idle = {"robe": bob(0.5, period=48, frames=48), "arm_R": swing(6, period=48, frames=48),
            "head": keys((0, (0, 0, 0)), (16, (0, 0, 15)), (32, (0, 0, -15)), (48, (0, 0, 0)))}
    # the sun staff raised high, then swept down before it
    attack = {"arm_L": keys((0, (0, 0, 0)), (6, (-160, 0, -10)), (10, (-40, 0, 0)), (18, (0, 0, 0))),
              "arm_R": keys((0, (0, 0, 0)), (6, (-90, 0, 20)), (18, (0, 0, 0))),
              "head": keys((0, (0, 0, 0)), (6, (-15, 0, 0)), (10, (10, 0, 0)), (18, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Iron Castellan

def iron_castellan():
    """A massive automaton knight of slate and rusted iron: pillar legs, a riveted chest, a helm
    built like a crenellated tower with a glowing orange slit, a tall pavise on its left arm and
    a flanged mace in its right fist."""
    rng = random.Random(311)
    SLATE = ["#3d4450", "#4a525e", "#343a44", "#444b57"]
    IRON = ["#6e7178", "#7d8087", "#61646b"]
    RUST = ["#8a4a2a", "#a0582c", "#7a3f24"]
    RIVET = "#b3b6bc"
    SLIT = ["*#ff8a1e", "*#ffb04a"]
    WOOD = ["#5a3d24", "#4d3420"]
    iron = lambda *_: rng.choice(RUST) if rng.random() < 0.15 else rng.choice(IRON)
    slate = lambda *_: rng.choice(SLATE)
    leg = {}
    box(leg, range(-6, -1), range(-3, 3), range(3, 15), slate)
    box(leg, range(-7, -1), range(-4, 3), range(0, 3), iron)  # the sabaton
    for k in (6, 10):
        box(leg, range(-6, -1), range(-4, -3), range(k, k + 2), iron)  # bands of iron
    leg[(-4, -4, 12)] = RIVET
    body = {}
    box(body, range(-7, 7), range(-4, 4), range(15, 33), slate)
    box(body, range(-6, 6), range(-5, -4), range(17, 31), iron)  # the breastplate
    for i in range(-6, 6, 3):
        body[(i, -6, 30)] = RIVET
        body[(i, -6, 18)] = RIVET
    for k in range(18, 30):  # a seam of rust down the middle
        body[(-1 if k % 3 else 0, -5, k)] = rng.choice(RUST)
    box(body, range(-8, 8), range(-4, 4), range(15, 17), iron)  # the belt
    head = {}
    box(head, range(-4, 4), range(-4, 4), range(33, 41), slate)
    for i in range(-5, 5):  # the battlements
        for j in range(-5, 5):
            if i in (-5, 4) or j in (-5, 4):
                head[(i, j, 40)] = rng.choice(SLATE)
                if (i + j) % 2 == 0:
                    head[(i, j, 41)] = rng.choice(SLATE)
                    head[(i, j, 42)] = rng.choice(IRON)
    for i in range(-3, 3):  # the slit of fire
        head[(i, -5, 36)] = rng.choice(SLIT)
    for i in (-4, 3):
        head[(i, -5, 36)] = rng.choice(RUST)
    box(head, range(-4, 4), range(-5, -4), range(33, 35), iron)  # the bevor
    mace = {}
    box(mace, range(-11, -7), range(-2, 2), range(16, 32), iron)
    box(mace, range(-12, -7), range(-3, 3), range(28, 33), slate)  # the pauldron
    box(mace, range(-11, -7), range(-3, 2), range(10, 16), slate)  # the gauntlet
    for k in range(4, 27):  # the haft, upright in the fist
        mace[(-10, -5, k)] = rng.choice(WOOD) if 10 <= k < 16 else IRON[2]
    box(mace, range(-12, -7), range(-7, -2), range(26, 31), iron)  # the head
    for (i, j, k) in ((-13, -5, 28), (-7, -5, 28), (-10, -8, 28), (-10, -2, 28), (-10, -5, 31),
                      (-13, -5, 27), (-7, -5, 27), (-10, -8, 27)):
        mace[(i, j, k)] = rng.choice(RUST)  # its flanges
    shield = {}
    box(shield, range(7, 11), range(-2, 2), range(16, 32), iron)
    box(shield, range(7, 12), range(-3, 3), range(28, 33), slate)
    box(shield, range(7, 11), range(-3, 2), range(12, 16), slate)
    for i in range(4, 13):  # the pavise, before the left arm
        for k in range(5, 30):
            top = 29 if 6 <= i <= 10 else 28
            if k <= top:
                rim = i in (4, 12) or k in (5, top)
                shield[(i, -6, k)] = rng.choice(IRON) if rim else rng.choice(SLATE)
                shield[(i, -5, k)] = rng.choice(WOOD)
    for i in range(7, 10):  # its device: a rusted tower
        for k in range(9, 22):
            shield[(i, -7, k)] = rng.choice(RUST)
    for i in (6, 8, 10):
        shield[(i, -7, 22)] = RUST[0]
        shield[(i, -7, 23)] = RUST[0]
    shield[(8, -7, 10)] = WOOD[1]  # its gate
    shield[(8, -7, 11)] = WOOD[1]
    for (i, k) in ((4, 5), (12, 5), (4, 29), (12, 28)):
        shield[(i, -7, k)] = RIVET
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": mace,
             "arm_R": shield}
    pivots = {"leg_L": (-4, 0, 15), "leg_R": (4, 0, 15), "body": (0, 0, 15), "head": (0, 0, 33),
              "arm_L": (-9.5, 0, 31), "arm_R": (9.5, 0, 31)}
    return parts, pivots, {"arm_L": (-40, 0, -10), "arm_R": (-10, 0, 10), "head": (0, 0, -8)}


def clips_iron_castellan():
    walk = {"leg_L": swing(14, period=32), "leg_R": swing(14, period=32, phase=PI),
            "arm_L": swing(12, period=32, phase=PI), "arm_R": swing(4, period=32),
            "body": bob(-0.7, period=16), "head": swing(3, period=32, axis=2)}
    idle = {"body": bob(0.3, period=48, frames=48), "head": swing(8, period=48, frames=48, axis=2),
            "arm_L": swing(3, period=48, frames=48)}
    # the shield thrust forward, then the mace brought down over it
    attack = {"arm_R": keys((0, (0, 0, 0)), (5, (-25, 0, 0)), (14, (-15, 0, 0)), (20, (0, 0, 0))),
              "arm_L": keys((0, (0, 0, 0)), (7, (-165, 0, -10)), (11, (-15, 0, 0)), (20, (0, 0, 0))),
              "body": keys((0, (0, 0, 0)), (7, (-8, 0, 0)), (11, (12, 0, 0)), (20, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Tidecaller

def tidecaller():
    """A slender figure of dark blue-green skin set with shells and coral, azure, pink and
    amber, long hair of kelp down to its knees, glowing aqua eyes, and a staff of branching
    coral in its right hand."""
    rng = random.Random(321)
    SKIN = ["#1f4a4a", "#24555a", "#1a3f44", "#2a5e60"]
    BELLY = ["#3d7a72", "#468679"]
    CORAL = ["#3fa9e0", "#e86f9a", "#e8a33a"]
    SHELL = ["#efe3cf", "#e0cfb2"]
    KELP = ["#2f6b3a", "#3e8247", "#4f9a4a", "#28592f"]
    EYE = "*#6ff7e8"
    PEARL = "*#dffcff"
    skin = lambda *_: rng.choice(SKIN)
    leg = {}
    box(leg, range(-4, -1), range(-1, 2), range(0, 14), skin)
    leg[(-4, -2, 0)] = SKIN[2]
    leg[(-3, -2, 0)] = SKIN[2]
    leg[(-4, -1, 6)] = rng.choice(SHELL)  # shells on the shin
    body = {}
    box(body, range(-4, 4), range(-2, 3), range(14, 28), skin)
    box(body, range(-2, 2), range(-3, -2), range(16, 25), lambda *_: rng.choice(BELLY))
    for i in range(-5, 5):  # a skirt of kelp ribbons
        for j in range(-3, 4):
            if abs(i + 0.5) > 3.5 or j in (-3, 3):
                for k in range(16 - rng.randint(3, 8), 17):
                    body[(i, j, k)] = rng.choice(KELP)
    for (i, j, k) in ((-3, -3, 26), (2, -3, 25), (-4, -3, 22), (3, -3, 20), (-1, -4, 26),
                      (0, -4, 26), (3, 0, 27), (-4, 1, 27)):  # coral and shells set in the chest
        body[(i, j, k)] = rng.choice(CORAL + SHELL)
    body[(0, -4, 21)] = PEARL
    head = {}
    box(head, range(-3, 3), range(-3, 3), range(28, 35), skin)
    head[(-2, -4, 32)] = EYE
    head[(1, -4, 32)] = EYE
    for i in range(-1, 1):
        head[(i, -4, 29)] = SKIN[2]
    for i in range(-4, 4):  # the hair: kelp from the crown to the knees, behind
        for j in range(-3, 4):
            if abs(i + 0.5) > 2.5 or j == 3:
                if j < -1 and abs(i + 0.5) > 2.5 and rng.random() < 0.5:
                    continue
                for k in range(35 - (rng.randint(4, 8) if j < 1 else rng.randint(14, 22)), 35):
                    head[(i, j, k)] = rng.choice(KELP)
        head[(i, 0, 35)] = rng.choice(KELP)
    for (i, k, c) in ((-3, 36, 0), (-3, 37, 0), (-4, 37, 0), (0, 36, 1), (0, 37, 1), (1, 38, 1),
                      (-1, 38, 1), (2, 36, 2), (2, 37, 2), (3, 37, 2)):  # a crown of coral
        head[(i, -1, k)] = CORAL[c]
    arm = {}
    box(arm, range(-6, -4), range(-1, 1), range(12, 27), skin)
    arm[(-7, 0, 25)] = rng.choice(SHELL)
    arm[(-7, -1, 20)] = CORAL[0]
    staff = dict(arm)
    for k in range(2, 33):  # the coral staff, held forward of the hand
        staff[(-6, -3, k)] = CORAL[1] if k % 5 else CORAL[2]
    for (i, k) in ((-7, 33), (-8, 34), (-8, 35), (-5, 33), (-4, 34), (-4, 35), (-6, 34),
                   (-6, 35), (-9, 36), (-3, 36), (-6, 37)):  # its branches
        staff[(i, -3, k)] = CORAL[1] if k < 36 else CORAL[0]
    staff[(-6, -3, 36)] = PEARL
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": staff,
             "arm_R": mirror(arm)}
    pivots = {"leg_L": (-2.5, 0, 14), "leg_R": (2.5, 0, 14), "body": (0, 0, 14), "head": (0, 0, 28),
              "arm_L": (-5, 0, 26), "arm_R": (5, 0, 26)}
    return parts, pivots, {"arm_L": (-20, 0, 0), "arm_R": (-30, 0, -20), "head": (-6, 0, 10)}


def clips_tidecaller():
    # a swaying, swimming gait
    walk = {"leg_L": swing(20, period=28), "leg_R": swing(20, period=28, phase=PI),
            "arm_L": swing(8, period=28, phase=PI), "arm_R": swing(16, period=28),
            "body": swing(5, period=28, axis=1), "head": swing(6, period=28, axis=1)}
    idle = {"body": bob(0.5, period=48, frames=48), "arm_R": swing(10, period=48, frames=48, axis=1),
            "head": keys((0, (0, 0, 0)), (16, (6, 0, 12)), (32, (-4, 0, -12)), (48, (0, 0, 0)))}
    # the coral staff swept up, both arms raised to call the tide
    attack = {"arm_L": keys((0, (0, 0, 0)), (6, (-150, 0, -15)), (11, (-60, 0, 0)), (18, (0, 0, 0))),
              "arm_R": keys((0, (0, 0, 0)), (6, (-150, 0, 15)), (11, (-60, 0, 0)), (18, (0, 0, 0))),
              "head": keys((0, (0, 0, 0)), (6, (-20, 0, 0)), (18, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


CREATURES = {
    "Dunecaller": ("ImplorateurDesDunes", dunecaller, clips_dunecaller),
    "IronCastellan": ("ChatelainDeFer", iron_castellan, clips_iron_castellan),
    "Tidecaller": ("ImplorateurDesMarees", tidecaller, clips_tidecaller),
}
FRAMING = {"Dunecaller": (1.4, 0), "IronCastellan": (1.4, 0), "Tidecaller": (1.3, 0)}


def main():
    # The builder of the hostiles makes these too
    h.MOBS.clear()
    h.MOBS.update(CREATURES)
    h.FRAMING.update(FRAMING)
    args = h.ARGS
    if "--render" in args:
        out = Path(args[args.index("--render") + 1])
        out.mkdir(parents=True, exist_ok=True)
        for name in args[args.index("--render") + 2:] or list(CREATURES):
            scene = h.set_scene()
            root, _ = h.build(name, scene.collection, posed=True)
            centre, lift = FRAMING[name]
            root.location.z = lift
            h.ground(scene.collection)
            h.lights(scene.collection)
            h.camera(scene, scene.collection, (0, 0, centre), 4.2, centre + 0.8)
            h.render(scene, out / f"{name}.png", 600, 600)
        return
    for name in args or CREATURES:
        h.export(name, h.ROOT / "assets" / "models" / "animated" / f"{name}.glb")


if __name__ == "__main__":
    main()
