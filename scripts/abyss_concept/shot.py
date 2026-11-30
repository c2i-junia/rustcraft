"""Renders one camera of the concept scene.

    blender -b SCENE.blend -P shot.py -- OUT.png cx cy cz tx ty tz lens W H samples sun_az sun_el [haze_mult]
"""
import sys
import math
import bpy
from mathutils import Vector

a = sys.argv[sys.argv.index("--") + 1:]
out = a[0]
cx, cy, cz, tx, ty, tz, lens = map(float, a[1:8])
W, H, samples = int(a[8]), int(a[9]), int(a[10])
az, el = math.radians(float(a[11])), math.radians(float(a[12]))
haze_mult = float(a[13]) if len(a) > 13 else 1.0
exposure = float(a[14]) if len(a) > 14 else -0.6
mist_top = float(a[15]) if len(a) > 15 else None

scene = bpy.context.scene
cam = scene.camera
cam.location = (cx, cy, cz)
direction = Vector((tx, ty, tz)) - cam.location
cam.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
cam.data.lens = lens

sun = bpy.data.objects["sun"]
sdir = Vector((math.cos(el) * math.cos(az), math.cos(el) * math.sin(az), math.sin(el)))
sun.rotation_euler = (-sdir).to_track_quat("-Z", "Y").to_euler()
sky = next(n for n in scene.world.node_tree.nodes if n.type == "TEX_SKY")
try:
    sky.sun_direction = sdir
except Exception:
    pass
for attr, val in (("sun_elevation", el), ("sun_rotation", az - math.pi / 2)):
    if hasattr(sky, attr):
        setattr(sky, attr, val)
if el < math.radians(12):
    warm = max(0.0, el / math.radians(12))
    sun.data.color = (1.0, 0.72 + 0.24 * warm, 0.5 + 0.4 * warm)
    sun.data.energy = 2.2 + 2.0 * warm
hz = next(m for m in bpy.data.materials if m.name == "haze")
pv = next(n for n in hz.node_tree.nodes if n.type == "PRINCIPLED_VOLUME")
pv.inputs["Density"].default_value *= haze_mult

if mist_top is not None:
    mo = bpy.data.objects["mist"]
    lo = mo.location.z - mo.scale.z
    hi = mist_top + 14
    mo.location.z = (lo + hi) / 2
    mo.scale.z = (hi - lo) / 2
    mm = bpy.data.materials["mist"]
    ma = next(n for n in mm.node_tree.nodes if n.type == "MATH" and n.operation == "MULTIPLY_ADD")
    ma.inputs[2].default_value = mist_top - 32

prefs = bpy.context.preferences.addons["cycles"].preferences
for dev in ("OPTIX", "CUDA"):
    try:
        prefs.compute_device_type = dev
        prefs.get_devices()
        gpus = [d for d in prefs.devices if d.type == dev]
        if gpus:
            for d in prefs.devices:
                d.use = d.type == dev
            scene.cycles.device = "GPU"
            break
    except TypeError:
        continue
scene.cycles.samples = samples
scene.view_settings.exposure = exposure
vt = a[16] if len(a) > 16 else "AgX"
look = a[17] if len(a) > 17 else ""
try:
    scene.view_settings.view_transform = vt
except TypeError as e:
    print("VT", e)
if look:
    try:
        scene.view_settings.look = look
    except TypeError as e:
        print("LOOK", e)
scene.cycles.use_denoising = True
scene.render.resolution_x = W
scene.render.resolution_y = H
scene.render.resolution_percentage = 100
scene.render.filepath = out
scene.render.image_settings.file_format = "PNG"
bpy.ops.render.render(write_still=True)
print("wrote", out, scene.cycles.device)
