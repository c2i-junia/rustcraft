"""Builds the guardians of the dungeons, assets/models/animated/<Name>.glb, voxel by voxel in
Blender, with the parts, palettes and exporter of `generate_hostiles.py`: the Thornwarden of the
ruins, the Hollow King of the crypts and the Obsidian Sentinel of the sanctuaries. Their clips
are Attack, Idle and Walk, as the hostiles' (glTF animations 0, 1 and 2); colours marked `*`
glow. All are our own designs.

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_guardians.py -- [Name ...]
  blender --background --factory-startup --python tools/assetgen/generate_guardians.py -- --render DIR
"""

import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate_hostiles as h  # noqa: E402
from generate_hostiles import bob, box, keys, mirror, swing  # noqa: E402

PI = math.pi


# ------------------------------------------------------------------ Thornwarden

def thornwarden():
    """A hulk of worn masonry grown over with brambles: pillar legs, a broad chest of hewn stone
    split by thorny vines and moss, a small sunken head with green eyes, a right arm ending in a
    great knot of thorns and a left one of plain stone."""
    rng = random.Random(201)
    STONE = ["#8d8a84", "#7b7872", "#9c9891", "#6e6b66"]
    MOSS = ["#4f7a2c", "#5e8c34", "#3f6524"]
    VINE = ["#3b5a22", "#2f4a1b"]
    THORN = "#d9cfa4"
    EYE = "*#9dff5a"
    stone = lambda *_: rng.choice(STONE)
    leg = {}
    box(leg, range(-7, -2), range(-2, 3), range(0, 14), stone)
    for k in range(2, 14, 3):
        leg[(-7, rng.randint(-2, 2), k)] = rng.choice(VINE)
    body = {}
    box(body, range(-9, 9), range(-5, 5), range(14, 32), stone)
    for (i, j, k) in list(body):  # moss on the shoulders, vines across the chest
        if k >= 30 and rng.random() < 0.55:
            body[(i, j, k)] = rng.choice(MOSS)
    for n in range(-9, 9):
        k = 16 + (n * 7) % 14
        body[(n, -6, k)] = rng.choice(VINE)
        body[(n, -6, k + 1)] = rng.choice(VINE)
        if n % 3 == 0:
            body[(n, -7, k + 1)] = THORN
    for (i, k) in ((-4, 33), (2, 32), (6, 33), (-7, 32)):  # thorns from the back
        body[(i, 3, k)] = THORN
        body[(i, 3, k - 1)] = rng.choice(VINE)
    head = {}
    box(head, range(-4, 4), range(-7, -1), range(29, 36), stone)
    for i in range(-4, 4):
        head[(i, -8, 34)] = rng.choice(MOSS)  # a brow of moss
    head[(-3, -8, 32)] = EYE
    head[(2, -8, 32)] = EYE
    club = {}
    box(club, range(-14, -9), range(-3, 2), range(10, 30), stone)
    box(club, range(-16, -7), range(-5, 4), range(3, 11), lambda *_: rng.choice(VINE + MOSS))
    for (i, j, k) in ((-17, 0, 6), (-6, -1, 7), (-12, -6, 5), (-11, 4, 8), (-13, 0, 2), (-15, -4, 9)):
        club[(i, j, k)] = THORN
    arm = {}
    box(arm, range(9, 13), range(-2, 2), range(12, 30), stone)
    box(arm, range(9, 14), range(-3, 3), range(9, 13), stone)
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": club,
             "arm_R": arm}
    pivots = {"leg_L": (-5, 0, 14), "leg_R": (5, 0, 14), "body": (0, 0, 14), "head": (0, -3, 30),
              "arm_L": (-11.5, -0.5, 29), "arm_R": (11, 0, 29)}
    return parts, pivots, {"arm_L": (-70, 0, -10), "head": (0, 0, 10)}


def clips_thornwarden():
    walk = {"leg_L": swing(18, period=28), "leg_R": swing(18, period=28, phase=PI),
            "arm_L": swing(10, period=28, phase=PI), "arm_R": swing(12, period=28),
            "body": bob(-0.6, period=14), "head": swing(4, period=28, axis=2)}
    idle = {"body": bob(0.4, period=48, frames=48), "arm_L": swing(4, period=48, frames=48),
            "head": swing(6, period=48, frames=48, axis=2)}
    # the club raised, then brought down on the ground: the thorns burst
    attack = {"arm_L": keys((0, (0, 0, 0)), (6, (-150, 0, -10)), (10, (20, 0, 0)), (18, (0, 0, 0))),
              "body": keys((0, (0, 0, 0)), (6, (-8, 0, 0)), (10, (14, 0, 0)), (18, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Hollow King

def hollow_king():
    """A tall crowned husk: a skull of yellowed bone with violet light in its sockets under a
    crown of tarnished bronze, a tattered robe of dark purple to the ground, and long bony
    arms."""
    rng = random.Random(211)
    ROBE = ["#3a2346", "#2f1c3a", "#452b52"]
    HEM = "#1d1124"
    TRIM = "#9a7b3a"
    BONE = ["#d8cfae", "#c9bf9c", "#e2dabd"]
    CROWN = ["#b08d3c", "#8c6f2c"]
    GEM = "*#c070ff"
    EYE = "*#b45cff"
    robe = {}
    for k in range(0, 26):
        half = 6 if k < 10 else 5 if k < 20 else 4
        for i in range(-half, half):
            for j in range(-4, 4):
                if k < 3 and rng.random() < 0.3:
                    continue  # the hem in rags
                robe[(i, j, k)] = HEM if k < 3 else rng.choice(ROBE)
    for k in range(4, 26):  # a band of trim down the front
        robe[(-1, -5, k)] = TRIM
        robe[(0, -5, k)] = TRIM
    for i in range(-6, 6):  # the collar
        for j in range(-4, 4):
            if abs(i + 0.5) > 3.5 or abs(j + 0.5) > 2.5:
                robe[(i, j, 26)] = rng.choice(ROBE)
    head = {}
    box(head, range(-3, 3), range(-4, 2), range(26, 33), lambda *_: rng.choice(BONE))
    for i in (-2, 1):  # the sockets, lit
        head[(i, -5, 30)] = EYE
        head[(i, -5, 29)] = "#1a1020"
    for i in range(-2, 2):  # the jaw
        head[(i, -5, 27)] = rng.choice(BONE) if i % 2 else "#1a1020"
    for i in range(-4, 4):  # the crown, its points
        for j in range(-5, 3):
            if i in (-4, 3) or j in (-5, 2):
                head[(i, j, 33)] = rng.choice(CROWN)
                if (i + j) % 3 == 0:
                    head[(i, j, 34)] = rng.choice(CROWN)
                    head[(i, j, 35)] = CROWN[0]
    head[(0, -6, 33)] = GEM
    arm = {}
    box(arm, range(-8, -6), range(-1, 1), range(10, 25), lambda *_: rng.choice(ROBE))
    box(arm, range(-8, -6), range(-1, 1), range(5, 10), lambda *_: rng.choice(BONE))
    for i in (-8, -7):  # long fingers
        arm[(i, -2, 4)] = BONE[0]
        arm[(i, -2, 3)] = BONE[1]
    parts = {"robe": robe, "head": head, "arm_L": arm, "arm_R": mirror(arm)}
    pivots = {"robe": (0, 0, 0), "head": (0, -1, 26), "arm_L": (-7, 0, 24), "arm_R": (7, 0, 24)}
    return parts, pivots, {"arm_L": (-60, 0, -15), "arm_R": (-40, 0, 20), "head": (8, 0, -10)}


def clips_hollow_king():
    # it glides rather than walks: the robe sways, the arms hang
    walk = {"robe": bob(0.5, period=24), "arm_L": swing(8, period=24, phase=PI),
            "arm_R": swing(8, period=24), "head": swing(5, period=24, axis=1)}
    idle = {"robe": bob(0.6, period=48, frames=48), "head": keys((0, (0, 0, 0)), (16, (0, 0, 20)),
                                                                 (32, (0, 0, -20)), (48, (0, 0, 0)))}
    attack = {"arm_L": keys((0, (0, 0, 0)), (4, (-120, 0, -25)), (8, (-20, 0, 10)), (14, (0, 0, 0))),
              "arm_R": keys((0, (0, 0, 0)), (5, (-120, 0, 25)), (9, (-20, 0, -10)), (14, (0, 0, 0))),
              "head": keys((0, (0, 0, 0)), (5, (-15, 0, 0)), (14, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ Obsidian Sentinel

def obsidian_sentinel():
    """A giant of obsidian blocks veined with lava: squat legs, a wide chest with a molten core,
    a head that is a single slit of fire, and great square fists cracked with light."""
    rng = random.Random(221)
    OBS = ["#1a1324", "#231a30", "#140e1c", "#2c2140"]
    SHEEN = "#4a3a66"
    CRACK = ["*#ff5a00", "*#ff7d12", "*#ffa51f"]
    CORE = ["*#ffd24a", "*#fff1a8"]
    obs = lambda *_: rng.choice(OBS)
    leg = {}
    box(leg, range(-9, -3), range(-3, 4), range(0, 13), obs)
    leg[(-9, -3, 6)] = rng.choice(CRACK)
    leg[(-9, -3, 7)] = rng.choice(CRACK)
    body = {}
    box(body, range(-11, 11), range(-6, 6), range(13, 35), obs)
    for (i, j, k) in list(body):  # sheen on the edges, cracks of lava
        if (abs(i + 0.5) > 10 or k == 34) and rng.random() < 0.3:
            body[(i, j, k)] = SHEEN
    for start in ((-8, 30), (5, 28), (-3, 18), (7, 16)):
        i, k = start
        for step in range(6):
            body[(i, -7, k)] = rng.choice(CRACK)
            i += rng.choice((-1, 0, 1))
            k -= 1
    box(body, range(-3, 3), range(-7, -6), range(22, 28), lambda *_: rng.choice(CORE))
    head = {}
    box(head, range(-5, 5), range(-6, 3), range(35, 43), obs)
    for i in range(-4, 4):  # the slit of fire
        head[(i, -7, 39)] = rng.choice(CORE)
    head[(-5, -7, 39)] = CRACK[0]
    head[(4, -7, 39)] = CRACK[0]
    arm = {}
    box(arm, range(-16, -11), range(-3, 3), range(14, 33), obs)
    box(arm, range(-17, -10), range(-4, 4), range(6, 14), obs)  # the fist
    for k in (8, 10, 12):
        arm[(-17, rng.randint(-3, 3), k)] = rng.choice(CRACK)
        arm[(rng.randint(-17, -11), -5, k)] = rng.choice(CRACK)
    parts = {"leg_L": leg, "leg_R": mirror(leg), "body": body, "head": head, "arm_L": arm,
             "arm_R": mirror(arm)}
    pivots = {"leg_L": (-6, 0, 13), "leg_R": (6, 0, 13), "body": (0, 0, 13), "head": (0, -2, 35),
              "arm_L": (-13.5, 0, 32), "arm_R": (13.5, 0, 32)}
    return parts, pivots, {"arm_L": (-30, 0, -15), "arm_R": (-30, 0, 15), "body": (6, 0, 0)}


def clips_obsidian_sentinel():
    walk = {"leg_L": swing(14, period=32), "leg_R": swing(14, period=32, phase=PI),
            "arm_L": swing(10, period=32, phase=PI), "arm_R": swing(10, period=32),
            "body": bob(-0.8, period=16)}
    idle = {"body": bob(0.3, period=48, frames=48), "head": swing(5, period=48, frames=48, axis=2)}
    # both fists raised over its head and slammed into the ground
    attack = {"arm_L": keys((0, (0, 0, 0)), (7, (-170, 0, -15)), (11, (-30, 0, 0)), (20, (0, 0, 0))),
              "arm_R": keys((0, (0, 0, 0)), (7, (-170, 0, 15)), (11, (-30, 0, 0)), (20, (0, 0, 0))),
              "body": keys((0, (0, 0, 0)), (7, (-10, 0, 0)), (11, (16, 0, 0)), (20, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": walk}


CREATURES = {
    "Thornwarden": ("GardienDesRonces", thornwarden, clips_thornwarden),
    "HollowKing": ("RoiCreux", hollow_king, clips_hollow_king),
    "ObsidianSentinel": ("SentinelleObsidienne", obsidian_sentinel, clips_obsidian_sentinel),
}
FRAMING = {"Thornwarden": (1.3, 0), "HollowKing": (1.2, 0), "ObsidianSentinel": (1.4, 0)}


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
