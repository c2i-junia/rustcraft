"""Renders each proposed block as an isometric icon, OUTDIR/<name>.png.

    blender -b --factory-startup -P shelf.py -- TEXDIR OUTDIR SIZE samples
"""
import sys
import os
import math
import bpy
from mathutils import Vector

a = sys.argv[sys.argv.index("--") + 1:]
TEX, OUT, W, S = a[0], a[1], int(a[2]), int(a[3]); H = W
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

BLOCKS = [  # (side, top, emit, alpha)
    ("penchant_log", "penchant_log_top", 0, False), ("penchant_planks", None, 0, False),
    ("amadou", None, 0, False), ("amadou_gills", None, 1.5, False), ("vouivre_scales", None, 0, False),
    ("ombrelle_silk", None, 0.2, True), ("brume_glass", None, 0, True), ("nid_tresse", None, 0, False),
    ("lampe_fruit", None, 4.0, False), ("barbe", None, 0, True),
]


def mat(name, emit, alpha):
    m = bpy.data.materials.new(name); m.use_nodes = True
    nt = m.node_tree
    b = next(x for x in nt.nodes if x.type == "BSDF_PRINCIPLED")
    im = nt.nodes.new("ShaderNodeTexImage")
    im.image = bpy.data.images.load(os.path.join(TEX, name + ".png"))
    im.interpolation = "Closest"
    nt.links.new(im.outputs["Color"], b.inputs["Base Color"])
    b.inputs["Roughness"].default_value = 0.85
    if emit:
        nt.links.new(im.outputs["Color"], b.inputs["Emission Color"])
        b.inputs["Emission Strength"].default_value = emit
    if alpha:
        nt.links.new(im.outputs["Alpha"], b.inputs["Alpha"])
    return m


for i, (side, top, emit, alpha) in enumerate(BLOCKS):
    col, row = i % 5, i // 5
    bpy.ops.mesh.primitive_cube_add(size=1, location=(0, 0, 0.5))
    ob = bpy.context.active_object
    ob.name = side
    bpy.ops.object.mode_set(mode="EDIT"); bpy.ops.uv.cube_project(cube_size=1.0); bpy.ops.object.mode_set(mode="OBJECT")
    ob.data.materials.append(mat(side, emit, alpha))
    if top:
        ob.data.materials.append(mat(top, emit, alpha))
        for p in ob.data.polygons:
            if abs(p.normal.z) > 0.5:
                p.material_index = 1

w = bpy.data.worlds.new("w"); scene.world = w; w.use_nodes = True
bg = next(x for x in w.node_tree.nodes if x.type == "BACKGROUND")
bg.inputs[0].default_value = (0.82, 0.85, 0.82, 1); bg.inputs[1].default_value = 0.9
bpy.ops.mesh.primitive_plane_add(size=200, location=(0, 0, 0)); bpy.context.active_object.is_shadow_catcher = True
sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN")); scene.collection.objects.link(sun)
sun.data.energy = 3.0; sun.rotation_euler = (math.radians(45), 0, math.radians(-30)); sun.data.angle = math.radians(4)
cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam")); scene.collection.objects.link(cam); scene.camera = cam
cam.data.type = "ORTHO"; cam.data.ortho_scale = 2.0
c = Vector((0, 0, 0.5))
cam.location = c + Vector((-6, -8, 6.5))
cam.rotation_euler = (c - cam.location).to_track_quat("-Z", "Y").to_euler()
scene.render.engine = "CYCLES"; scene.cycles.samples = S; scene.cycles.use_denoising = True
scene.render.film_transparent = True
scene.view_settings.view_transform = "Standard"
scene.render.resolution_x, scene.render.resolution_y = W, H
os.makedirs(OUT, exist_ok=True)
names = [b[0] for b in BLOCKS]
for n in names:
    for m in names:
        o = bpy.data.objects[m]
        o.hide_render = m != n
    scene.render.filepath = os.path.join(OUT, n + ".png")
    bpy.ops.render.render(write_still=True)
print("wrote", OUT)
