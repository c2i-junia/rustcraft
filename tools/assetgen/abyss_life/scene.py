"""Renders the precipice prototype scene with the creatures and plants of the upper Abyss.

    blender -b ABYSS.blend -P scene.py -- OUT.png SPEC.json W H samples

SPEC keys: cam [x,y,z], target [x,y,z], lens, sun [az, el] (degrees), haze, exposure,
mist_top, night (bool), moon [az, el, energy], mist_glow, look,
items: [{fn, args, loc, yaw, pitch, roll, scale}]   (degrees)
swarms: [{fn, args, n, lo [x,y,z], hi [x,y,z], scale [a,b], seed, yaw_jitter, pitch, roll}]
lights: [{loc, energy, color, radius}]
"""
import sys
import os
import json
import math
import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vox  # noqa: E402
import creatures  # noqa: E402
import flora  # noqa: E402

a = sys.argv[sys.argv.index("--") + 1:]
out, spec = a[0], json.load(open(a[1]))
W, H, samples = int(a[2]), int(a[3]), int(a[4])
scene = bpy.context.scene


def build(fn, args):
    mod = creatures if hasattr(creatures, fn) else flora
    return getattr(mod, fn)(**(args or {}))


R = math.radians
for it in spec.get("items", []):
    M = build(it["fn"], it.get("args"))
    ob = M.to_blender(it["fn"])
    vox.place(ob, it["loc"], R(it.get("yaw", 0)), R(it.get("pitch", 0)), R(it.get("roll", 0)), it.get("scale", 1))
    if "fwd" in it:  # orient by vectors: model +X along fwd, model +Z along up
        from mathutils import Matrix
        f = Vector(it["fwd"]).normalized(); u = Vector(it["up"])
        u = (u - f * f.dot(u)).normalized(); y = u.cross(f)
        ob.rotation_mode = "QUATERNION"
        ob.rotation_quaternion = Matrix((f, y, u)).transposed().to_quaternion()

for sw in spec.get("swarms", []):
    M = build(sw["fn"], sw.get("args"))
    base = M.to_blender(sw["fn"])
    rng = np.random.default_rng(sw.get("seed", 1))
    lo, hi = np.array(sw["lo"], float), np.array(sw["hi"], float)
    s0, s1 = sw.get("scale", [1, 1])
    pts = sw.get("points")
    n = len(pts) if pts else sw["n"]
    for i in range(n):
        ob = base if i == 0 else base.copy()
        if i:
            scene.collection.objects.link(ob)
        p = pts[i] if pts else lo + (hi - lo) * rng.random(3)
        if sw.get("rmax"):
            while np.hypot(p[0], p[1]) > sw["rmax"]:
                p = lo + (hi - lo) * rng.random(3)
        yaw = R(sw.get("yaw", 0)) + R(sw.get("yaw_jitter", 180)) * rng.uniform(-1, 1)
        vox.place(ob, tuple(p), yaw, R(sw.get("pitch", 0)) * rng.uniform(-1, 1), R(sw.get("roll", 0)) * rng.uniform(-1, 1),
                  float(s0 + (s1 - s0) * rng.random()))

for li in spec.get("lights", []):
    L = bpy.data.lights.new("pt", "POINT")
    L.energy = li.get("energy", 500)
    L.color = li.get("color", (1.0, 0.7, 0.35))
    L.shadow_soft_size = li.get("radius", 0.5)
    o = bpy.data.objects.new("pt", L)
    o.location = li["loc"]
    scene.collection.objects.link(o)

# ------------------------------------------------------------------ camera, sun, sky
cam = scene.camera
cam.location = spec["cam"]
cam.rotation_euler = (Vector(spec["target"]) - cam.location).to_track_quat("-Z", "Y").to_euler()
cam.data.lens = spec.get("lens", 20)
if spec.get("roll"):
    cam.rotation_euler.rotate_axis("Z", R(spec["roll"]))

az, el = R(spec.get("sun", [-30, 45])[0]), R(spec.get("sun", [-30, 45])[1])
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
if el < R(12):
    warm = max(0.0, el / R(12))
    sun.data.color = (1.0, 0.72 + 0.24 * warm, 0.5 + 0.4 * warm)
    sun.data.energy = 2.2 + 2.0 * warm
if spec.get("night"):
    sun.data.energy = 0.0
    bg = next(n for n in scene.world.node_tree.nodes if n.type == "BACKGROUND")
    # a deep blue night sky instead of the physical one
    wn = scene.world.node_tree
    for l in list(bg.inputs[0].links):
        wn.links.remove(l)
    bg.inputs[0].default_value = (0.006, 0.010, 0.026, 1)
    bg.inputs[1].default_value = 1.0
    maz, mel, men = spec.get("moon", [140, 40, 0.35])
    md = Vector((math.cos(R(mel)) * math.cos(R(maz)), math.cos(R(mel)) * math.sin(R(maz)), math.sin(R(mel))))
    moon = bpy.data.objects.new("moon", bpy.data.lights.new("moon", "SUN"))
    moon.data.energy = men
    moon.data.color = (0.62, 0.72, 1.0)
    moon.data.angle = R(1.0)
    moon.rotation_euler = (-md).to_track_quat("-Z", "Y").to_euler()
    scene.collection.objects.link(moon)
    clouds = bpy.data.materials.get("cloud")
    if clouds:
        b = next(x for x in clouds.node_tree.nodes if x.type == "BSDF_PRINCIPLED")
        b.inputs["Emission Strength"].default_value = 0.004
    # stars: tiny emissive points far away on a dome
    rng = np.random.default_rng(4)
    v = rng.normal(size=(1800, 3)); v[:, 2] = np.abs(v[:, 2]) + 0.05
    v /= np.linalg.norm(v, axis=1)[:, None]
    me = bpy.data.meshes.new("stars")
    me.from_pydata((v * 9000).tolist(), [], [])
    so = bpy.data.objects.new("stars", me)
    scene.collection.objects.link(so)
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=6)
    st = bpy.context.active_object
    sm = bpy.data.materials.new("star"); sm.use_nodes = True
    e = sm.node_tree.nodes.new("ShaderNodeEmission"); e.inputs["Strength"].default_value = 6
    e.inputs["Color"].default_value = (0.85, 0.9, 1, 1)
    o = next(x for x in sm.node_tree.nodes if x.type == "OUTPUT_MATERIAL")
    sm.node_tree.links.new(e.outputs[0], o.inputs["Surface"])
    st.data.materials.append(sm)
    st.parent = so
    so.instance_type = "VERTS"

hz = next(m for m in bpy.data.materials if m.name == "haze")
pv = next(n for n in hz.node_tree.nodes if n.type == "PRINCIPLED_VOLUME")
pv.inputs["Density"].default_value *= spec.get("haze", 1.0)
mm = bpy.data.materials["mist"]
mpv = next(n for n in mm.node_tree.nodes if n.type == "PRINCIPLED_VOLUME")
if spec.get("mist_albedo") is not None:
    mpv.inputs["Color"].default_value = (*spec["mist_albedo"], 1)
if spec.get("mist_glow"):
    g = spec["mist_glow"]
    mpv.inputs["Emission Color"].default_value = (1.0, 0.62, 0.3, 1)
    mpv.inputs["Emission Strength"].default_value = g
if spec.get("mist_top") is not None:
    mt = spec["mist_top"]
    mo = bpy.data.objects["mist"]
    lo = mo.location.z - mo.scale.z
    hi = mt + 14
    mo.location.z = (lo + hi) / 2
    mo.scale.z = (hi - lo) / 2
    ma = next(n for n in mm.node_tree.nodes if n.type == "MATH" and n.operation == "MULTIPLY_ADD")
    ma.inputs[2].default_value = mt - 32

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
scene.view_settings.view_transform = "AgX"
try:
    scene.view_settings.look = spec.get("look", "AgX - Punchy")
except TypeError:
    pass
scene.view_settings.exposure = spec.get("exposure", -1.0)
scene.render.resolution_x, scene.render.resolution_y = W, H
scene.render.resolution_percentage = 100
scene.render.filepath = out
scene.render.image_settings.file_format = "PNG"
bpy.ops.render.render(write_still=True)
print("wrote", out, scene.cycles.device)
