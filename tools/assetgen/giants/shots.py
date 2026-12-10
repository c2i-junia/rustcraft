"""Renders the giants' concept art: a model sheet of one giant, or a named shot.

    blender -b --factory-startup -t 2 -P tools/assetgen/giants/shots.py -- sheet NAME OUT.png W H SAMPLES
    blender -b --factory-startup -t 2 -P tools/assetgen/giants/shots.py -- shot NAME OUT.png W H SAMPLES

The giants are voxel models (`beasts/`), the in-game ones (`assets/models/animated/*.glb`) are
imported posed at a frame of a clip. Units are blocks.
"""
import os
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
for p in (HERE, os.path.join(HERE, "beasts"), os.path.join(HERE, "..", "abyss_life")):
    sys.path.insert(0, p)
import stage  # noqa: E402
from kit import BEASTS, R, beast, explorer  # noqa: E402
from scenes import SCENES  # noqa: E402


# ------------------------------------------------------------------ the sheet

def sheet(name, out, w, h, samples):
    scene = stage.reset()
    size = BEASTS[name][3]
    ob = beast(name)
    lo = Vector(ob.bound_box[0])
    hi = Vector(ob.bound_box[6])
    if lo.z < 0:  # a flyer, or a worm out of the ground: lift it over the floor
        ob.location.z = -lo.z + (4 if name != "worm" else 0)
        hi.z += ob.location.z
        lo.z += ob.location.z
    c = (lo + hi) / 2
    bpy.ops.mesh.primitive_plane_add(size=size * 20)
    g = bpy.context.active_object
    m = bpy.data.materials.new("ground")
    m.use_nodes = True
    b = next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (0.18, 0.2, 0.16, 1)
    b.inputs["Roughness"].default_value = 0.95
    g.data.materials.append(m)
    explorer((lo.x + (hi.x - lo.x) * 0.9, hi.y * 0.15 + 4, 0), yaw=R(200))
    stage.sky(scene, sun_az=-35, sun_el=32, haze=0.0)
    d = max(hi.x - lo.x, hi.y - lo.y, hi.z - lo.z) * 1.55
    if os.environ.get("SHEET_ABOVE"):
        stage.camera(scene, (c.x + d * 0.5, c.y - d * 0.55, c.z + d * 0.75), (c.x, c.y, c.z), lens=40)
    else:
        stage.camera(scene, (c.x + d * 0.78, c.y - d * 0.62, c.z * 0.55 + d * 0.12), (c.x, c.y, c.z * 0.92), lens=40)
    stage.render(scene, out, w, h, samples, exposure=-1.2)


def main():
    a = sys.argv[sys.argv.index("--") + 1:]
    mode, name, out, w, h, samples = a[0], a[1], a[2], int(a[3]), int(a[4]), int(a[5])
    if mode == "sheet":
        sheet(name, out, w, h, samples)
        return
    scene = stage.reset()
    opts = SCENES[name](scene) or {}
    stage.render(scene, out, w, h, samples, exposure=opts.get("exposure", 0.0), look=opts.get("look", "AgX - Punchy"),
                 view=opts.get("view", "AgX"))


main()
