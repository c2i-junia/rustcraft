"""Model sheet of a creature on a paper backdrop.

    blender -b --factory-startup -P sheet.py -- OUT.png SPEC.json W H samples

SPEC: {"items": [{"fn": "vouivre", "args": {...}, "loc": [x,y,z], "yaw": deg, "pitch": deg,
        "roll": deg, "scale": s}], "cam": [x,y,z], "target": [x,y,z], "lens": mm,
        "bg": [r,g,b], "night": false}
"""
import sys
import os
import json
import math
import importlib
import bpy
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vox  # noqa: E402
import creatures  # noqa: E402
import flora  # noqa: E402

a = sys.argv[sys.argv.index("--") + 1:]
out, spec = a[0], json.load(open(a[1]))
W, H, samples = int(a[2]), int(a[3]), int(a[4])

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

for it in spec["items"]:
    mod = creatures if hasattr(creatures, it["fn"]) else flora
    M = getattr(mod, it["fn"])(**it.get("args", {}))
    ob = M.to_blender(it["fn"])
    vox.place(ob, it.get("loc", (0, 0, 0)), math.radians(it.get("yaw", 0)), math.radians(it.get("pitch", 0)),
              math.radians(it.get("roll", 0)), it.get("scale", 1))

bg = spec.get("bg", [238, 241, 238])
night = spec.get("night", False)
world = bpy.data.worlds.new("w"); scene.world = world
world.use_nodes = True
b = next(x for x in world.node_tree.nodes if x.type == "BACKGROUND")
b.inputs[0].default_value = (*[vox.srgb(c) for c in bg], 1)
b.inputs[1].default_value = 0.08 if night else 0.9

# floor that catches shadows only, in the backdrop colour
if spec.get("floor", True):
    bpy.ops.mesh.primitive_plane_add(size=400, location=(0, 0, spec.get("floor_z", 0)))
    fl = bpy.context.active_object
    fl.is_shadow_catcher = True

sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
scene.collection.objects.link(sun)
sun.data.energy = 0.25 if night else 3.2
sun.data.angle = math.radians(3)
sun.rotation_euler = (math.radians(40), math.radians(10), math.radians(spec.get("sun_az", -40)))
if night:
    sun.data.color = (0.6, 0.7, 1.0)

cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
scene.collection.objects.link(cam); scene.camera = cam
if "view" in spec:
    import numpy as np
    pts = []
    for o in scene.objects:
        if o.type == "MESH" and not getattr(o, "is_shadow_catcher", False):
            pts += [o.matrix_world @ Vector(c) for c in o.bound_box]
    P = np.array([tuple(p) for p in pts])
    lo, hi = P.min(0), P.max(0)
    c = (lo + hi) / 2
    r = np.linalg.norm(hi - lo) / 2
    az, el = math.radians(spec["view"]["az"]), math.radians(spec["view"]["el"])
    lens = spec.get("lens", 50)
    fov = 2 * math.atan(18 / lens) * min(1, H / W) if W > H else 2 * math.atan(18 / lens)
    dist = r / math.sin(fov / 2) * spec["view"].get("fill", 1.0)
    dirv = Vector((math.cos(el) * math.cos(az), math.cos(el) * math.sin(az), math.sin(el)))
    spec["target"] = list(c)
    spec["cam"] = list(Vector(c) + dirv * dist)
cam.location = spec["cam"]
d = Vector(spec["target"]) - cam.location
cam.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()
cam.data.lens = spec.get("lens", 50)
cam.data.clip_end = 5000

scene.render.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
for dev in ("OPTIX", "CUDA"):
    try:
        prefs.compute_device_type = dev
        prefs.get_devices()
        if any(d.type == dev for d in prefs.devices):
            for d in prefs.devices:
                d.use = d.type == dev
            scene.cycles.device = "GPU"
            break
    except TypeError:
        continue
scene.cycles.samples = samples
scene.cycles.use_denoising = True
scene.render.film_transparent = spec.get("transparent", False)
scene.view_settings.view_transform = "AgX"
try:
    scene.view_settings.look = "AgX - Base Contrast"
except TypeError:
    pass
scene.view_settings.exposure = spec.get("exposure", 0.0)
scene.render.resolution_x, scene.render.resolution_y = W, H
scene.render.filepath = out
bpy.ops.render.render(write_still=True)
print("wrote", out, scene.cycles.device)
