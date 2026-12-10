"""Helpers of the giants' concept art: the voxel giants (`beasts/`), the in-game models, an
explorer for scale, footprints."""
import importlib
import math
import os
import sys

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
for p in (HERE, os.path.join(HERE, "beasts"), os.path.join(HERE, "..", "abyss_life")):
    if p not in sys.path:
        sys.path.insert(0, p)
import vox  # noqa: E402

R = math.radians

# name: (module, function, kwargs, size in blocks for framing)
BEASTS = {
    "sovereign": ("sovereign", "sovereign", {}, 100),
    "forge": ("forge", "forge", {}, 38),
    "grove": ("grove", "grove", {}, 60),
    "hillcrab": ("hillcrab", "hillcrab", {}, 28),
    "tusker": ("tusker", "tusker", {}, 34),
    "wanderer": ("wanderer", "wanderer", {}, 84),
    "turtle": ("turtle", "turtle", {}, 100),
    "worm": ("worm", "worm", {}, 70),
    "drake": ("drake", "drake", {}, 44),
    "tempest": ("tempest", "tempest", {}, 120),
    "whale": ("whale", "whale", {}, 126),
}


def beast(name, **kw):
    mod, fn, args, _ = BEASTS[name]
    m = importlib.import_module(mod)
    a = dict(args)
    a.update(kw)
    M = getattr(m, fn)(**a)
    return M.to_blender(name)


def game_model(name, clip=None, frame=None, scale=1.0, loc=(0, 0, 0), yaw=0.0):
    """Imports assets/models/animated/NAME.glb, posed at `frame` of `clip` (game models face +Z
    in glTF, -Y in Blender: yaw 0 faces -Y; we turn them to face +X like the voxel models)."""
    path = os.path.join(ROOT, "assets", "models", "animated", name + ".glb")
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    roots = [o for o in new if o.parent is None]
    if clip is not None:
        act = next((a for a in bpy.data.actions if a.name.startswith(clip)), None)
        for o in new:
            if o.animation_data is None:
                continue
            for t in o.animation_data.nla_tracks:  # the importer stacks every clip in the NLA
                t.mute = True
            if act is not None:
                o.animation_data.action = act
        if frame is not None:
            bpy.context.scene.frame_set(frame)
    piv = bpy.data.objects.new(name + "_root", None)
    bpy.context.scene.collection.objects.link(piv)
    for r in roots:
        r.parent = piv
    piv.location = loc
    piv.rotation_euler = (0, 0, yaw + math.pi / 2)
    piv.scale = (scale, scale, scale)
    return piv


def explorer(loc, yaw=0.0, scale=1.0):
    import creatures
    ob = creatures.explorer().to_blender("explorer")
    vox.place(ob, loc, yaw, scale=scale)
    return ob


def footprints(land, pts, w=7, ln=11, sink=1):
    """Flattened, sunk prints along `pts` [(x, y, yaw)]: the trail a giant leaves."""
    dirt = land.named("print", (104, 82, 60), jitter=0.12)
    for (x, y, yaw) in pts:
        c, s = math.cos(yaw), math.sin(yaw)
        for i in range(-ln, ln + 1):
            for j in range(-w, w + 1):
                if (i / ln) ** 2 + (j / w) ** 2 > 1:
                    continue
                px, py = x + c * i * 0.5 - s * j * 0.5, y + s * i * 0.5 + c * j * 0.5
                ii, jj = land.ij(px, py)
                if not (0 <= ii < land.shape[0] and 0 <= jj < land.shape[1]):
                    continue
                h = land.height[ii, jj]
                land.m[ii, jj, h - sink:] = 0
                land.m[ii, jj, h - sink - 1] = dirt
                land.height[ii, jj] = h - sink


