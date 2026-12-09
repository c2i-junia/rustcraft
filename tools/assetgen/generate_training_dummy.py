"""Builds the training dummy, assets/models/animated/TrainingDummy.glb, voxel by voxel in Blender,
with the voxels, the palettes and the exporter of generate_hostiles.py (`MobKind::TrainingDummy`,
0.6 wide and 1.9 tall): a sack of straw bound with rope on a post set in a wooden foot, a red and
white target on its chest, a stitched face, and a wooden arm holding a stick of a sword. Its
clips: Idle sways a little; Walk stands still (it never walks); Attack, played as the dummy
spars, raises the arm for half a second, a wind-up to read, then cuts down at 0.6 s, when its
blow lands on the server (`server::mob::dummy::WINDUP_TICKS`).

Usage:
  blender --background --factory-startup --python tools/assetgen/generate_training_dummy.py
"""

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate_hostiles as gh  # noqa: E402
from generate_hostiles import ROOT, box, keys, swing  # noqa: E402

WOOD, WOOD_D, WOOD_L = "#8a6338", "#6b4a28", "#a47a48"
STRAW = ["#d9b45a", "#c9a24a", "#e6c36a"]
SACK, SACK_D = "#b89a6c", "#9c805a"
ROPE = "#7a5a34"
RED, WHITE, STITCH = "#c33a2c", "#efe6d2", "#3a2a1c"
STEEL, STEEL_D = "#c8ccd2", "#8e949c"


def dummy():
    """Its foot on the origin, facing -Y."""
    rng = random.Random(11)
    post = {}
    # the foot: a cross of planks
    box(post, range(-5, 5), range(-1, 1), range(0, 2), WOOD_D)
    box(post, range(-1, 1), range(-5, 5), range(0, 2), WOOD_D)
    # the post up to the waist
    box(post, range(-1, 1), range(-1, 1), range(2, 12), lambda i, j, k: WOOD if (k + i) % 4 else WOOD_L)

    body = {}
    box(body, range(-4, 4), range(-2, 3), range(12, 24), lambda i, j, k: rng.choice(STRAW))
    for i in range(-4, 4):
        for j in range(-2, 3):
            for k in (14, 21):
                body[(i, j, k)] = ROPE
    # the target on the chest: rings of red and white, a red bull's eye
    for i in range(-3, 3):
        for k in range(15, 21):
            r = max(abs(i + 0.5), abs(k - 17.5))
            body[(i, -3, k)] = RED if r < 1 or 2 <= r < 3 else WHITE
    head = {}
    box(head, range(-3, 3), range(-2, 3), range(24, 30), lambda i, j, k: SACK if (i + k) % 3 else SACK_D)
    # a stitched face: two crosses for eyes, a line for a mouth
    for (i, k) in ((-2, 28), (-1, 27), (-2, 26), (1, 28), (0, 27), (1, 26)):
        head[(i, -3, k)] = STITCH
    for i in range(-2, 2):
        head[(i, -3, 25)] = STITCH
    # the knot of the sack on top
    box(head, range(-1, 1), range(0, 1), range(30, 31), ROPE)

    arm = {}
    # a plank from the shoulder, then the stick of a sword held forward
    box(arm, range(4, 6), range(-1, 1), range(14, 22), WOOD)
    box(arm, range(4, 6), range(-6, -1), range(14, 16), STEEL)
    box(arm, range(4, 6), range(-7, -6), range(14, 16), STEEL_D)
    box(arm, range(3, 7), range(-2, -1), range(13, 17), WOOD_D)
    parts = {"post": post, "body": body, "head": head, "arm": arm}
    pivots = {"post": (0, 0, 0), "body": (0, 0, 12), "head": (0, 0, 24), "arm": (5, 0, 21)}
    pose = {"arm": (-60, 0, 0)}
    return parts, pivots, pose


def clips():
    still = {"post": [(0, None, None), (24, None, None)]}
    idle = {"body": swing(2, period=72, frames=72, axis=1), "head": swing(3, period=72, frames=72, axis=1, phase=0.6),
            "arm": swing(3, period=72, frames=72)}
    attack = {"arm": keys((0, (0, 0, 0)), (12, (-150, 0, 0)), (14, (-155, 0, 0)), (15, (-40, 0, 0)), (24, (0, 0, 0))),
              "body": keys((0, (0, 0, 0)), (12, (6, 0, 0)), (15, (-10, 0, 0)), (24, (0, 0, 0)))}
    return {"Attack": attack, "Idle": idle, "Walk": still}


gh.MOBS["TrainingDummy"] = ("TrainingDummy", dummy, clips)

if __name__ == "__main__":
    gh.export("TrainingDummy", ROOT / "assets" / "models" / "animated" / "TrainingDummy.glb")
