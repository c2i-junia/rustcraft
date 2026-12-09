"""Builds the hostiles of the biomes, assets/models/animated/<Name>.glb, voxel by voxel in Blender,
with the parts, palettes and exporter of `generate_hostiles.py`: the Dunelurker of the dunes, the
Snatchling of the jungle, the Rimeback of the snows and the Frost Shard it throws, the Brinefang
of the open sea, and the Gloomborer and the Hushstalker of the deep rock. Their clips are Attack,
Idle and Walk, as the hostiles' (glTF animations 0, 1 and 2); colours marked `*` glow. All are
our own designs.

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_bestiary.py -- [Name ...]
  blender --background --factory-startup --python tools/assetgen/generate_bestiary.py -- --render DIR
"""

import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate_hostiles as h  # noqa: E402
from generate_hostiles import bob, box, keys, mirror, swing  # noqa: E402

PI = math.pi


# ------------------------------------------------------------------ Dunelurker

def dunelurker():
    """A flat, wide burrower of the dunes: a disc of sandy plates with a ridge of spines, eyes on
    short stalks, and two hooked forelimbs it springs with."""
    rng = random.Random(61)
    PLATE = ["#d8b878", "#c9a866", "#e2c68c", "#bf9c5a"]
    SPINE = ["#8a5a2b", "#6f4621"]
    BELLY = "#a07c48"
    EYE = "*#f4e04a"
    body = {}
    for i in range(-7, 7):
        for j in range(-6, 7):
            r = math.hypot(i + 0.5, j * 0.95)
            if r > 7.2:
                continue
            top = 2 + round(3 * max(0.0, 1 - (r / 7.4) ** 2))
            body[(i, j, 1)] = BELLY
            for k in range(2, top + 1):
                body[(i, j, k)] = rng.choice(PLATE)
    for j in range(-3, 6, 2):  # the ridge of spines down its back
        for k in range(6, 6 + (3 if j < 3 else 2)):
            body[(-1, j, k)] = SPINE[k % 2]
            body[(0, j, k)] = SPINE[(k + 1) % 2]
    for side in (-3, 2):  # eyes on stalks at the front
        body[(side, -6, 5)] = rng.choice(PLATE)
        body[(side, -6, 6)] = EYE
    hook = {}
    box(hook, range(-6, -4), range(-9, -6), range(1, 3), lambda *_: rng.choice(PLATE))
    hook[(-5, -10, 2)] = SPINE[0]
    hook[(-4, -10, 2)] = SPINE[1]
    tail = {}
    box(tail, range(-1, 1), range(7, 11), range(1, 3), lambda *_: rng.choice(PLATE))
    tail[(-1, 11, 3)] = SPINE[0]
    tail[(0, 11, 3)] = SPINE[0]
    tail[(0, 12, 4)] = "#3d2a14"  # the sting
    parts = {"body": body, "hook_L": hook, "hook_R": mirror(hook), "tail": tail}
    pivots = {"body": (0, 0, 1), "hook_L": (-5, -6, 2), "hook_R": (5, -6, 2), "tail": (0, 7, 2)}
    return parts, pivots, {"hook_L": (0, 0, 20), "hook_R": (0, 0, -20), "tail": (25, 0, 0)}


def clips_dunelurker():
    walk = {"hook_L": swing(20, period=8, axis=2), "hook_R": swing(20, period=8, axis=2, phase=PI),
            "body": bob(0.3, period=8), "tail": swing(10, period=8, axis=2)}
    idle = {"body": bob(0.15, period=48, frames=48), "tail": swing(6, period=48, frames=48, axis=2)}
    attack = {"hook_L": keys((0, (0, 0, 0)), (3, (35, 0, 40)), (7, (-10, 0, -10)), (14, (0, 0, 0))),
              "hook_R": keys((0, (0, 0, 0)), (3, (35, 0, -40)), (7, (-10, 0, 10)), (14, (0, 0, 0))),
              "tail": keys((0, (0, 0, 0)), (4, (50, 0, 0)), (8, (-20, 0, 0)), (14, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Snatchling

def snatchling():
    """A small, lean thief of the canopy: mossy fur, a pale mask round big amber eyes, long arms
    with quick fingers and a long ringed tail."""
    rng = random.Random(71)
    FUR = ["#5b6b2e", "#4e5d27", "#667836"]
    RING = "#2a2f17"
    MASK = "#d9cfa4"
    EYE, PUPIL = "*#ffb020", "#1a1206"
    leg = {}
    box(leg, range(-3, -1), range(-1, 1), range(0, 5), lambda *_: rng.choice(FUR))
    body = {}
    box(body, range(-3, 3), range(-2, 2), range(5, 10), lambda *_: rng.choice(FUR))
    head = {}
    box(head, range(-3, 3), range(-3, 2), range(10, 14), lambda *_: rng.choice(FUR))
    for i in range(-3, 3):
        head[(i, -3, 11)] = MASK
        head[(i, -3, 12)] = MASK
    for i in (-2, 1):
        head[(i, -4, 12)] = EYE
    head[(-2, -4, 11)] = PUPIL
    head[(1, -4, 11)] = PUPIL
    for side in (-4, 3):  # big ears
        head[(side, 0, 13)] = rng.choice(FUR)
        head[(side, 0, 14)] = rng.choice(FUR)
        head[(side, 0, 15)] = MASK
    arm = {}
    box(arm, range(-5, -3), range(-1, 1), range(2, 9), lambda *_: rng.choice(FUR))
    arm[(-5, -2, 2)] = MASK
    tail = {}
    for n, j in enumerate(range(2, 9)):
        k = 6 + n // 2
        tail[(-1, j, k)] = RING if n % 2 else rng.choice(FUR)
        tail[(0, j, k)] = RING if n % 2 else rng.choice(FUR)
    for k in range(10, 13):
        tail[(-1, 8, k)] = RING if k % 2 else rng.choice(FUR)
        tail[(0, 8, k)] = RING if k % 2 else rng.choice(FUR)
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": arm,
             "arm_R": mirror(arm), "tail": tail}
    pivots = {"leg_L": (-2, 0, 5), "leg_R": (2, 0, 5), "body": (0, 0, 5), "head": (0, 0, 10),
              "arm_L": (-4, 0, 9), "arm_R": (4, 0, 9), "tail": (0, 2, 6)}
    return parts, pivots, {"arm_R": (-60, 0, 0), "tail": (0, 0, 15), "head": (0, 0, -12)}


def clips_snatchling():
    walk = {"leg_L": swing(35, period=8), "leg_R": swing(35, period=8, phase=PI),
            "arm_L": swing(30, period=8, phase=PI), "arm_R": swing(30, period=8),
            "body": bob(0.4, period=4), "tail": swing(15, period=8, axis=2)}
    idle = {"tail": swing(12, period=36, frames=72, axis=2),
            "head": keys((0, (0, 0, 0)), (18, (0, 0, 25)), (36, (0, 0, -25)), (54, (0, 0, 0)), (72, (0, 0, 0)))}
    attack = {"arm_L": keys((0, (0, 0, 0)), (3, (-100, 0, 0)), (7, (-30, 0, 0)), (12, (0, 0, 0))),
              "arm_R": keys((0, (0, 0, 0)), (4, (-100, 0, 0)), (8, (-30, 0, 0)), (12, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Rimeback and its shard

def rimeback():
    """A hunched beast of the snows: shaggy white fur, a back grown with spikes of blue ice, long
    arms that throw, a low head with glowing pale eyes."""
    rng = random.Random(81)
    FUR = ["#e8eef2", "#d9e2e8", "#f4f7f9", "#c8d3db"]
    SKIN = "#5d6f80"
    ICE = ["*#9fd8ff", "*#c4ecff", "#7cc4f0"]
    EYE = "*#d8f6ff"
    fur = lambda *_: rng.choice(FUR)
    leg = {}
    box(leg, range(-5, -1), range(-2, 2), range(0, 9), fur)
    box(leg, range(-5, -1), range(-3, 2), range(0, 1), SKIN)
    body = {}
    box(body, range(-6, 6), range(-3, 4), range(9, 21), fur)
    for (i, j, height) in ((-3, 2, 4), (0, 3, 6), (3, 2, 4), (-1, 1, 3), (2, 0, 3), (-4, 0, 2)):
        for k in range(21, 21 + height):
            body[(i, j, k)] = rng.choice(ICE)
    for (i, k) in ((-6, 18), (5, 16), (-6, 13), (5, 20)):
        body[(i - 1 if i < 0 else i + 1, 1, k)] = rng.choice(ICE)
    head = {}
    box(head, range(-4, 4), range(-7, -1), range(16, 22), fur)
    box(head, range(-3, 3), range(-8, -6), range(16, 19), SKIN)  # the muzzle
    head[(-3, -8, 20)] = EYE
    head[(2, -8, 20)] = EYE
    arm = {}
    box(arm, range(-9, -6), range(-2, 1), range(5, 20), fur)
    box(arm, range(-9, -6), range(-3, 1), range(4, 6), SKIN)
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": arm,
             "arm_R": mirror(arm)}
    pivots = {"leg_L": (-3, 0, 9), "leg_R": (3, 0, 9), "body": (0, 0, 9), "head": (0, -2, 19),
              "arm_L": (-7.5, -0.5, 19), "arm_R": (7.5, -0.5, 19)}
    return parts, pivots, {"arm_R": (-120, 0, 10), "head": (-6, 0, 8), "body": (10, 0, 0)}


def clips_rimeback():
    walk = {"leg_L": swing(22, period=24), "leg_R": swing(22, period=24, phase=PI),
            "arm_L": swing(14, period=24, phase=PI), "arm_R": swing(14, period=24),
            "body": bob(-0.5, period=12), "head": swing(5, period=24, axis=2)}
    idle = {"body": bob(0.3, period=48, frames=48), "arm_L": swing(4, period=48, frames=48),
            "arm_R": swing(4, period=48, frames=48, phase=PI)}
    # the throw: the right arm swings back over its head and down
    attack = {"arm_R": keys((0, (0, 0, 0)), (5, (-160, 0, 0)), (9, (-40, 0, 0)), (16, (0, 0, 0))),
              "body": keys((0, (0, 0, 0)), (5, (-8, 0, 0)), (9, (12, 0, 0)), (16, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


def frost_shard():
    """A shard of blue ice, 2x2x3, centred 2 voxels above the origin."""
    rng = random.Random(83)
    ICE = ["*#bfeaff", "*#8fd2ff", "*#e6f8ff"]
    shard = {}
    box(shard, range(-1, 1), range(-1, 1), range(1, 3), lambda *_: rng.choice(ICE))
    shard[(0, -2, 2)] = ICE[1]
    shard[(-1, 1, 1)] = ICE[2]
    return {"shard": shard}, {"shard": (0, 0, 2)}, {}


def clips_frost_shard():
    spin = {"shard": [(f, None, (360 * f / 12, 0, 360 * f / 24)) for f in range(0, 25, 3)]}
    return {"Attack": spin, "Idle": spin, "Walk": spin}


# ------------------------------------------------------------------ Brinefang

def brinefang():
    """An eel of the open sea: a long dark-teal body in four segments with a pale belly and a
    glowing lateral line, and a wide head of needle teeth."""
    rng = random.Random(91)
    SKIN = ["#1f4b52", "#25575f", "#1a3f45"]
    BELLY = "#9cc7b8"
    LINE = "*#57f0d2"
    TOOTH, MOUTH, EYE = "#f0ecdc", "#0b1517", "*#e8ff7a"
    parts, pivots = {}, {}
    for n, (j0, half) in enumerate(((-4, 3), (0, 3), (4, 2), (8, 2))):
        seg = {}
        box(seg, range(-half, half), range(j0, j0 + 4), range(1, 1 + 2 * half),
            lambda i, j, k: BELLY if k == 1 else rng.choice(SKIN))
        for j in range(j0, j0 + 4):
            seg[(-half, j, half + 1)] = LINE
            seg[(half - 1, j, half + 1)] = LINE
        if n == 3:  # the fin of the tail
            for k in range(0, 7):
                seg[(-1, j0 + 4, k)] = SKIN[0]
                seg[(0, j0 + 4, k)] = SKIN[0]
        parts[f"seg{n}"] = seg
        pivots[f"seg{n}"] = (0, j0, 3)
    head = {}
    box(head, range(-4, 4), range(-9, -4), range(1, 7), lambda *_: rng.choice(SKIN))
    for i in range(-4, 4):
        head[(i, -10, 2)] = MOUTH
        head[(i, -10, 3)] = TOOTH if i % 2 else MOUTH
        head[(i, -10, 1)] = TOOTH if i % 2 == 0 else BELLY
    head[(-4, -9, 6)] = EYE
    head[(3, -9, 6)] = EYE
    parts["head"] = head
    pivots["head"] = (0, -5, 3)
    return parts, pivots, {"head": (-10, 0, 10), "seg1": (0, 0, 8), "seg3": (0, 0, -12)}


def clips_brinefang():
    def wave(amp, period, frames):
        return {f"seg{n}": swing(amp, period=period, frames=frames, axis=2, phase=n * PI / 2) for n in range(4)}
    walk = {**wave(14, 12, 24), "head": swing(8, period=12, axis=2, phase=-PI / 2)}
    idle = {**wave(5, 48, 48), "head": swing(3, period=48, frames=48, axis=2, phase=-PI / 2)}
    attack = {"head": keys((0, (0, 0, 0)), (3, (20, 0, 0)), (6, (-25, 0, 0)), (12, (0, 0, 0))),
              **wave(6, 12, 12)}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Gloomborer

def gloomborer():
    """A worm of the deep rock: ringed segments of gloomrock grey, a blunt head whose three
    grinding plates turn, and pale glowing pits for eyes."""
    rng = random.Random(101)
    HIDE = ["#3b3646", "#443e52", "#332e3d"]
    RING = "#5a5170"
    PLATE = ["#8a8396", "#a49db0"]
    EYE = "*#c9b8ff"
    parts, pivots = {}, {}
    for n, (j0, half) in enumerate(((-3, 5), (1, 5), (5, 4), (9, 3))):
        seg = {}
        box(seg, range(-half, half), range(j0, j0 + 4), range(0, 2 * half),
            lambda i, j, k: RING if j == j0 else rng.choice(HIDE))
        parts[f"seg{n}"] = seg
        pivots[f"seg{n}"] = (0, j0, 5)
    head = {}
    box(head, range(-5, 5), range(-8, -3), range(0, 10), lambda *_: rng.choice(HIDE))
    head[(-5, -8, 7)] = EYE
    head[(4, -8, 7)] = EYE
    parts["head"] = head
    pivots["head"] = (0, -3, 5)
    drill = {}
    for i in range(-4, 4):
        for k in range(1, 9):
            r = math.hypot(i + 0.5, k - 4.5)
            if r < 4.2:
                drill[(i, -9, k)] = PLATE[(i + k) % 2]
                if r < 2.5:
                    drill[(i, -10, k)] = PLATE[(i + k + 1) % 2]
    drill[(-1, -11, 4)] = PLATE[1]
    drill[(0, -11, 5)] = PLATE[1]
    parts["drill"] = drill
    pivots["drill"] = (0, -9, 5)
    return parts, pivots, {"drill": (0, 30, 0), "seg2": (0, 0, 10)}


def clips_gloomborer():
    def wave(amp, period, frames):
        return {f"seg{n}": swing(amp, period=period, frames=frames, axis=2, phase=n * PI / 2) for n in range(4)}
    # the drill turns about the axis of the body (y in Blender)
    def turn(frames, turns):
        return [(f, None, (0, 360 * turns * f / frames, 0)) for f in range(0, frames + 1, max(1, frames // 8))]
    walk = {**wave(6, 24, 24), "drill": turn(24, 1)}
    idle = {**wave(2, 48, 48), "drill": turn(48, 0.25)}
    attack = {"drill": turn(12, 2), "head": keys((0, (0, 0, 0)), (4, (-12, 0, 0)), (8, (6, 0, 0)), (12, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Hushstalker

def hushstalker():
    """A tall, gaunt thing of the deep, blind: pale ashen skin, a smooth face with no eyes but a
    pair of great fanned ears, and long arms ending in hooked claws."""
    rng = random.Random(111)
    SKIN = ["#b9b4a8", "#aca79b", "#c5c0b4"]
    SHADE = "#7d786e"
    EAR = ["#d6a8a0", "#c4948c"]
    CLAW = "#2b2826"
    MOUTH = "#3a1f22"
    skin = lambda *_: rng.choice(SKIN)
    leg = {}
    box(leg, range(-3, -1), range(-1, 1), range(0, 12), skin)
    body = {}
    box(body, range(-4, 4), range(-2, 2), range(12, 23), skin)
    for k in range(13, 22, 2):  # ribs
        for i in range(-4, 4):
            body[(i, -2, k)] = SHADE
    head = {}
    box(head, range(-3, 3), range(-4, 2), range(23, 29), skin)
    for i in range(-2, 2):
        head[(i, -4, 24)] = MOUTH
    for side in (-1, 1):  # the fanned ears
        x0 = -4 if side < 0 else 3
        for d in range(4):
            for k in range(24 + d // 2, 30 - d // 2):
                head[(x0 + side * d, -1, k)] = EAR[(d + k) % 2]
    arm = {}
    box(arm, range(-6, -4), range(-1, 1), range(8, 23), skin)
    for i in (-6, -5):
        arm[(i, -1, 7)] = CLAW
        arm[(i, -2, 6)] = CLAW
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": arm,
             "arm_R": mirror(arm)}
    pivots = {"leg_L": (-2, 0, 12), "leg_R": (2, 0, 12), "body": (0, 0, 12), "head": (0, -1, 23),
              "arm_L": (-5, 0, 22), "arm_R": (5, 0, 22)}
    return parts, pivots, {"head": (0, 0, 20), "arm_L": (-30, 0, -10), "arm_R": (-30, 0, 10)}


def clips_hushstalker():
    walk = {"leg_L": swing(20, period=24), "leg_R": swing(20, period=24, phase=PI),
            "arm_L": swing(10, period=24, phase=PI), "arm_R": swing(10, period=24),
            "head": swing(10, period=24, axis=2)}
    # it stands still and turns its head to listen
    idle = {"head": keys((0, (0, 0, 0)), (20, (0, 0, 35)), (32, (0, 0, 35)), (52, (0, 0, -35)),
                         (64, (0, 0, -35)), (72, (0, 0, 0)))}
    attack = {"arm_L": keys((0, (0, 0, 0)), (4, (-110, 0, -20)), (8, (10, 0, 0)), (16, (0, 0, 0))),
              "arm_R": keys((0, (0, 0, 0)), (6, (-110, 0, 20)), (10, (10, 0, 0)), (16, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


CREATURES = {
    "Dunelurker": ("GuetteDune", dunelurker, clips_dunelurker),
    "Snatchling": ("Chapardeur", snatchling, clips_snatchling),
    "Rimeback": ("DosDeGivre", rimeback, clips_rimeback),
    "FrostShard": ("EclatDeGivre", frost_shard, clips_frost_shard),
    "Brinefang": ("CrocSaumure", brinefang, clips_brinefang),
    "Gloomborer": ("ForeTenebres", gloomborer, clips_gloomborer),
    "Hushstalker": ("TraqueSilence", hushstalker, clips_hushstalker),
}
FRAMING = {"Dunelurker": (0.25, 0), "Snatchling": (0.45, 0), "Rimeback": (0.95, 0),
           "FrostShard": (0.3, 0.2), "Brinefang": (0.25, 0), "Gloomborer": (0.35, 0),
           "Hushstalker": (1.0, 0)}


def main():
    # The builder of the hostiles makes these too
    h.MOBS.clear()
    h.MOBS.update(CREATURES)
    h.FRAMING.update(FRAMING)
    h.LINEAR.update({"FrostShard", "Gloomborer"})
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
            h.camera(scene, scene.collection, (0, 0, centre), 2.4, centre + 0.5)
            h.render(scene, out / f"{name}.png", 600, 600)
        return
    for name in args or CREATURES:
        h.export(name, h.ROOT / "assets" / "models" / "animated" / f"{name}.glb")


if __name__ == "__main__":
    main()
