"""Builds the concept scene in Blender from gen.py's quads and saves it.

    blender -b --factory-startup -P build.py -- QUADS.npz OUT.blend
"""
import sys
import math
import numpy as np
import bpy

argv = sys.argv[sys.argv.index("--") + 1:]
QUADS, OUT = argv[0], argv[1]
d = np.load(QUADS)
quads = d["quads"]
quads = quads[quads[:, 6] != 22]   # no birds: they read as debris at this scale
X0, Y0, Z0 = d["origin"]
MIST_TOP = float(d["mist_top"])

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

# --------------------------------------------------------------- palette (linear-ish sRGB)
PAL = {
    1: (214, 203, 176), 2: (178, 140, 92), 3: (150, 150, 143), 4: (184, 166, 132), 5: (118, 108, 96),
    6: (70, 112, 42), 7: (84, 136, 50), 8: (124, 90, 62), 9: (66, 116, 48), 10: (42, 84, 38),
    11: (104, 74, 46), 12: (52, 108, 176), 13: (205, 228, 245), 14: (58, 100, 38), 15: (150, 145, 132),
    16: (104, 99, 92), 17: (255, 190, 70), 18: (52, 52, 58), 19: (70, 70, 76), 20: (120, 210, 255),
    21: (222, 204, 150), 22: (28, 26, 24), 23: (230, 220, 120),
}
GRASS_SIDE = (112, 92, 62)
EMIT = {17: 6.0, 20: 5.0, 13: 0.35}
ROUGH = {12: 0.08, 13: 0.25}


def srgb_to_lin(c):
    c = np.asarray(c, np.float32) / 255
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


# --------------------------------------------------------------- mesh from quads
n = len(quads)
axis = quads[:, 0]
sign = quads[:, 1]
cell = quads[:, 2:5].astype(np.float32)
L = quads[:, 5].astype(np.float32)
mat = quads[:, 6]
E = np.eye(3, dtype=np.float32)
u_ax = (axis + 1) % 3
v_ax = (axis + 2) % 3
base = cell.copy()
base[np.arange(n), axis] += (sign == 1)
eu = E[u_ax] * L[:, None]
ev = E[v_ax]
p0 = base
p1 = base + eu
p2 = base + eu + ev
p3 = base + ev
corners = np.stack([p0, p1, p2, p3], axis=1)
neg = sign == -1
corners[neg] = corners[neg][:, ::-1]
corners += np.array([X0, Y0, Z0], np.float32)
verts = corners.reshape(-1, 3)

me = bpy.data.meshes.new("abyss")
me.vertices.add(len(verts))
me.vertices.foreach_set("co", verts.ravel())
me.loops.add(n * 4)
me.loops.foreach_set("vertex_index", np.arange(n * 4, dtype=np.int32))
me.polygons.add(n)
me.polygons.foreach_set("loop_start", np.arange(0, n * 4, 4, dtype=np.int32))
me.update(calc_edges=True)

lut = np.zeros((32, 3), np.float32)
for k, c in PAL.items():
    lut[k] = srgb_to_lin(c)
cols = lut[mat]
grass_side = (mat == 7) & ~((axis == 2) & (sign == 1))
cols[grass_side] = srgb_to_lin(GRASS_SIDE)
col4 = np.concatenate([cols, np.ones((n, 1), np.float32)], axis=1)
a = me.attributes.new("col", "FLOAT_COLOR", "FACE")
a.data.foreach_set("color", col4.ravel())
emit = np.zeros(n, np.float32)
rough = np.full(n, 0.92, np.float32)
for k, v in EMIT.items():
    emit[mat == k] = v
for k, v in ROUGH.items():
    rough[mat == k] = v
a = me.attributes.new("emit", "FLOAT", "FACE")
a.data.foreach_set("value", emit)
a = me.attributes.new("rough", "FLOAT", "FACE")
a.data.foreach_set("value", rough)
ob = bpy.data.objects.new("abyss", me)
scene.collection.objects.link(ob)
print("mesh", n, "quads", flush=True)


def voxel_material(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    for nd in list(nt.nodes):
        nt.nodes.remove(nd)
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    geo = nt.nodes.new("ShaderNodeNewGeometry")
    attr = nt.nodes.new("ShaderNodeAttribute"); attr.attribute_name = "col"
    em = nt.nodes.new("ShaderNodeAttribute"); em.attribute_name = "emit"
    ro = nt.nodes.new("ShaderNodeAttribute"); ro.attribute_name = "rough"
    # block id = floor(P - N/2); texel id = floor((P - N*0.01) * 8)
    sc = nt.nodes.new("ShaderNodeVectorMath"); sc.operation = "SCALE"
    nt.links.new(geo.outputs["Normal"], sc.inputs[0]); sc.inputs["Scale"].default_value = 0.5
    sub = nt.nodes.new("ShaderNodeVectorMath"); sub.operation = "SUBTRACT"
    nt.links.new(geo.outputs["Position"], sub.inputs[0]); nt.links.new(sc.outputs[0], sub.inputs[1])
    fl = nt.nodes.new("ShaderNodeVectorMath"); fl.operation = "FLOOR"
    nt.links.new(sub.outputs[0], fl.inputs[0])
    wn = nt.nodes.new("ShaderNodeTexWhiteNoise"); wn.noise_dimensions = "3D"
    nt.links.new(fl.outputs[0], wn.inputs["Vector"])
    sc8 = nt.nodes.new("ShaderNodeVectorMath"); sc8.operation = "SCALE"
    sc8.inputs["Scale"].default_value = 8.0
    sc2 = nt.nodes.new("ShaderNodeVectorMath"); sc2.operation = "SCALE"
    nt.links.new(geo.outputs["Normal"], sc2.inputs[0]); sc2.inputs["Scale"].default_value = 0.01
    sub2 = nt.nodes.new("ShaderNodeVectorMath"); sub2.operation = "SUBTRACT"
    nt.links.new(geo.outputs["Position"], sub2.inputs[0]); nt.links.new(sc2.outputs[0], sub2.inputs[1])
    nt.links.new(sub2.outputs[0], sc8.inputs[0])
    fl8 = nt.nodes.new("ShaderNodeVectorMath"); fl8.operation = "FLOOR"
    nt.links.new(sc8.outputs[0], fl8.inputs[0])
    wn8 = nt.nodes.new("ShaderNodeTexWhiteNoise"); wn8.noise_dimensions = "3D"
    nt.links.new(fl8.outputs[0], wn8.inputs["Vector"])
    # factor = (0.86 + 0.22*block) * (0.88 + 0.2*texel)
    def lin(inp, a, b):
        m1 = nt.nodes.new("ShaderNodeMath"); m1.operation = "MULTIPLY_ADD"
        nt.links.new(inp, m1.inputs[0]); m1.inputs[1].default_value = a; m1.inputs[2].default_value = b
        return m1.outputs[0]
    f1 = lin(wn.outputs["Value"], 0.22, 0.86)
    f2 = lin(wn8.outputs["Value"], 0.2, 0.88)
    mul = nt.nodes.new("ShaderNodeMath"); mul.operation = "MULTIPLY"
    nt.links.new(f1, mul.inputs[0]); nt.links.new(f2, mul.inputs[1])
    cm = nt.nodes.new("ShaderNodeVectorMath"); cm.operation = "SCALE"
    nt.links.new(attr.outputs["Color"], cm.inputs[0]); nt.links.new(mul.outputs[0], cm.inputs["Scale"])
    nt.links.new(cm.outputs[0], bsdf.inputs["Base Color"])
    nt.links.new(ro.outputs["Fac"], bsdf.inputs["Roughness"])
    nt.links.new(attr.outputs["Color"], bsdf.inputs["Emission Color"])
    nt.links.new(em.outputs["Fac"], bsdf.inputs["Emission Strength"])
    nt.links.new(bsdf.outputs[0], out.inputs["Surface"])
    return m


ob.data.materials.append(voxel_material("voxel"))

# --------------------------------------------------------------- far land (heightfield)
rng = np.random.default_rng(3)
tab = rng.random((512, 512)).astype(np.float32)


def vnoise(x, y, scale, seed=0):
    x = x / scale + seed * 37.1
    y = y / scale + seed * 91.7
    xi = np.floor(x).astype(np.int64); yi = np.floor(y).astype(np.int64)
    xf = x - xi; yf = y - yi
    xf = xf * xf * (3 - 2 * xf); yf = yf * yf * (3 - 2 * yf)
    t = lambda a, b: tab[a & 511, b & 511]
    a = t(xi, yi) * (1 - xf) + t(xi + 1, yi) * xf
    b = t(xi, yi + 1) * (1 - xf) + t(xi + 1, yi + 1) * xf
    return (a * (1 - yf) + b * yf) * 2 - 1


STEP = 6
ext = 3600
g = np.arange(-ext, ext + 1, STEP, dtype=np.float32)
GX, GY = np.meshgrid(g, g, indexing="ij")
RR = np.hypot(GX, GY)
hh = 76 + 4 * vnoise(GX, GY, 300, 1)
mount = np.clip((RR - 900) / 900, 0, 1) * np.clip(vnoise(GX, GY, 700, 2) * 1.4 + 0.3, 0, None) * 150
mount += np.clip((RR - 700) / 600, 0, 1) * np.clip(vnoise(GX, GY, 260, 4) + 0.1, 0, None) * 45
hh = np.floor((hh + mount) / 1.0)
inside = (np.abs(GX) < 322) & (np.abs(GY) < 322)
hh[inside] = 40       # hidden under the voxel model
nv = len(g)
verts2 = np.stack([GX.ravel(), GY.ravel(), hh.ravel()], 1)
ii = np.arange(nv - 1)
I, J = np.meshgrid(ii, ii, indexing="ij")
v00 = (I * nv + J).ravel()
faces2 = np.stack([v00, v00 + nv, v00 + nv + 1, v00 + 1], 1)
keep = ~(inside[:-1, :-1] & inside[1:, 1:] & inside[1:, :-1] & inside[:-1, 1:]).ravel()
faces2 = faces2[keep]
me2 = bpy.data.meshes.new("far")
me2.vertices.add(len(verts2)); me2.vertices.foreach_set("co", verts2.ravel())
me2.loops.add(len(faces2) * 4); me2.loops.foreach_set("vertex_index", faces2.ravel().astype(np.int32))
me2.polygons.add(len(faces2)); me2.polygons.foreach_set("loop_start", np.arange(0, len(faces2) * 4, 4, dtype=np.int32))
me2.update(calc_edges=True)
hv = hh.ravel()
slope_col = np.where(hv[:, None] > 175, srgb_to_lin((235, 238, 242)),
                     np.where(hv[:, None] > 120, srgb_to_lin((120, 116, 108)), srgb_to_lin((80, 130, 50))))
forest = (vnoise(GX, GY, 50, 7).ravel() > 0.15) & (hv < 110)
slope_col[forest] = srgb_to_lin((48, 92, 40))
a = me2.attributes.new("col", "FLOAT_COLOR", "POINT")
a.data.foreach_set("color", np.concatenate([slope_col, np.ones((len(hv), 1))], 1).astype(np.float32).ravel())
for nm, val in (("emit", 0.0), ("rough", 0.95)):
    a = me2.attributes.new(nm, "FLOAT", "POINT"); a.data.foreach_set("value", np.full(len(hv), val, np.float32))
ob2 = bpy.data.objects.new("far", me2)
scene.collection.objects.link(ob2)
ob2.data.materials.append(ob.data.materials[0])

# --------------------------------------------------------------- voxel clouds, ring open over the shaft
cs = 8
cg = np.arange(-2400, 2400, cs, dtype=np.float32)
CX, CY = np.meshgrid(cg, cg, indexing="ij")
dens = vnoise(CX, CY, 180, 11) + 0.5 * vnoise(CX, CY, 60, 12) - 0.12
cr = np.hypot(CX, CY)
dens -= 1.2 * np.clip((330 - cr) / 120, 0, 1)        # the hole above the mouth
dens += 0.25 * np.exp(-((cr - 420) / 90) ** 2)         # a ring that gathers around it
cells = np.argwhere(dens > 0.32)
cz0 = 192
bx = []
for (i, j) in cells:
    bx.append((cg[i], cg[j]))
bx = np.array(bx, np.float32)
nb = len(bx)
cube = np.array([[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], np.float32)
cube_f = np.array([[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]])
vv = (cube[None] * np.array([cs, cs, 5], np.float32) + np.concatenate([bx, np.full((nb, 1), cz0, np.float32)], 1)[:, None]).reshape(-1, 3)
ff = (cube_f[None] + (np.arange(nb) * 8)[:, None, None]).reshape(-1, 4)
me3 = bpy.data.meshes.new("clouds")
me3.vertices.add(len(vv)); me3.vertices.foreach_set("co", vv.ravel())
me3.loops.add(len(ff) * 4); me3.loops.foreach_set("vertex_index", ff.ravel().astype(np.int32))
me3.polygons.add(len(ff)); me3.polygons.foreach_set("loop_start", np.arange(0, len(ff) * 4, 4, dtype=np.int32))
me3.update(calc_edges=True)
cm = bpy.data.materials.new("cloud"); cm.use_nodes = True
b = cm.node_tree.nodes.get("Principled BSDF") or next(x for x in cm.node_tree.nodes if x.type == "BSDF_PRINCIPLED")
b.inputs["Base Color"].default_value = (1, 1, 1, 1)
b.inputs["Roughness"].default_value = 1.0
b.inputs["Emission Color"].default_value = (1, 1, 1, 1)
b.inputs["Emission Strength"].default_value = 0.6
ob3 = bpy.data.objects.new("clouds", me3)
ob3.data.materials.append(cm)
ob3.visible_shadow = False
scene.collection.objects.link(ob3)
print("clouds", nb, flush=True)

# --------------------------------------------------------------- the mist sea + spray + haze
def volume_box(name, lo, hi):
    bpy.ops.mesh.primitive_cube_add()
    o = bpy.context.active_object
    o.name = name
    o.location = [(a + b) / 2 for a, b in zip(lo, hi)]
    o.scale = [(b - a) / 2 for a, b in zip(lo, hi)]
    return o


mist = volume_box("mist", (-300, -300, Z0 + 1), (300, 300, MIST_TOP + 14))
mm = bpy.data.materials.new("mist"); mm.use_nodes = True
nt = mm.node_tree
for x in list(nt.nodes):
    nt.nodes.remove(x)
out = nt.nodes.new("ShaderNodeOutputMaterial")
pv = nt.nodes.new("ShaderNodeVolumePrincipled")
pv.inputs["Color"].default_value = (0.95, 0.95, 0.97, 1)
pv.inputs["Anisotropy"].default_value = 0.3
pv.inputs["Emission Color"].default_value = (0.9, 0.93, 1.0, 1)
pv.inputs["Emission Strength"].default_value = 0.012
tc = nt.nodes.new("ShaderNodeTexCoord")
sep = nt.nodes.new("ShaderNodeSeparateXYZ")
nt.links.new(tc.outputs["Object"], sep.inputs[0])
geo = nt.nodes.new("ShaderNodeNewGeometry")
sepw = nt.nodes.new("ShaderNodeSeparateXYZ")
nt.links.new(geo.outputs["Position"], sepw.inputs[0])
noise = nt.nodes.new("ShaderNodeTexNoise")
noise.inputs["Scale"].default_value = 0.011
noise.inputs["Detail"].default_value = 6
noise.inputs["Roughness"].default_value = 0.6
nt.links.new(geo.outputs["Position"], noise.inputs["Vector"])
# top(x,y) = MIST_TOP + 14*(noise-0.5); density = clamp((top - z)/7, 0, 1) * 0.09
m1 = nt.nodes.new("ShaderNodeMath"); m1.operation = "MULTIPLY_ADD"
nt.links.new(noise.outputs["Fac"], m1.inputs[0]); m1.inputs[1].default_value = 64; m1.inputs[2].default_value = MIST_TOP - 32
m2 = nt.nodes.new("ShaderNodeMath"); m2.operation = "SUBTRACT"
nt.links.new(m1.outputs[0], m2.inputs[0]); nt.links.new(sepw.outputs["Z"], m2.inputs[1])
m3 = nt.nodes.new("ShaderNodeMath"); m3.operation = "DIVIDE"; m3.use_clamp = True
nt.links.new(m2.outputs[0], m3.inputs[0]); m3.inputs[1].default_value = 9
m4 = nt.nodes.new("ShaderNodeMath"); m4.operation = "MULTIPLY"
nt.links.new(m3.outputs[0], m4.inputs[0]); m4.inputs[1].default_value = 0.12
n2 = nt.nodes.new("ShaderNodeTexNoise")
n2.inputs["Scale"].default_value = 0.045
n2.inputs["Detail"].default_value = 4
nt.links.new(geo.outputs["Position"], n2.inputs["Vector"])
m5 = nt.nodes.new("ShaderNodeMath"); m5.operation = "MULTIPLY_ADD"
nt.links.new(n2.outputs["Fac"], m5.inputs[0]); m5.inputs[1].default_value = 2.2; m5.inputs[2].default_value = -0.55
m6 = nt.nodes.new("ShaderNodeMath"); m6.operation = "MULTIPLY"; m6.use_clamp = False
nt.links.new(m4.outputs[0], m6.inputs[0]); nt.links.new(m5.outputs[0], m6.inputs[1])
m7 = nt.nodes.new("ShaderNodeMath"); m7.operation = "MAXIMUM"
nt.links.new(m6.outputs[0], m7.inputs[0]); m7.inputs[1].default_value = 0.0
nt.links.new(m7.outputs[0], pv.inputs["Density"])
nt.links.new(pv.outputs[0], out.inputs["Volume"])
mist.data.materials.append(mm)
mist.visible_shadow = True

haze = volume_box("haze", (-3600, -3600, -80), (3600, 3600, 420))
hm = bpy.data.materials.new("haze"); hm.use_nodes = True
nt = hm.node_tree
for x in list(nt.nodes):
    nt.nodes.remove(x)
out = nt.nodes.new("ShaderNodeOutputMaterial")
pv = nt.nodes.new("ShaderNodeVolumePrincipled")
pv.inputs["Color"].default_value = (0.62, 0.78, 1.0, 1)
pv.inputs["Density"].default_value = 0.00016
pv.inputs["Anisotropy"].default_value = 0.6
nt.links.new(pv.outputs[0], out.inputs["Volume"])
haze.data.materials.append(hm)
haze.visible_shadow = False

# --------------------------------------------------------------- sky and sun
world = bpy.data.worlds.new("sky"); scene.world = world
world.use_nodes = True
wn = world.node_tree
bg = next(x for x in wn.nodes if x.type == "BACKGROUND")
sky = wn.nodes.new("ShaderNodeTexSky")
types = [i.identifier for i in bpy.types.ShaderNodeTexSky.bl_rna.properties["sky_type"].enum_items]
print("sky types", types, flush=True)
for want in ("MULTIPLE_SCATTERING", "NISHITA", "SINGLE_SCATTERING"):
    if want in types:
        sky.sky_type = want
        break
wn.links.new(sky.outputs[0], bg.inputs[0])
bg.inputs["Strength"].default_value = 0.35

sun_data = bpy.data.lights.new("sun", "SUN")
sun_data.energy = 4.2
sun_data.angle = math.radians(0.8)
sun_data.color = (1.0, 0.96, 0.9)
sun = bpy.data.objects.new("sun", sun_data)
scene.collection.objects.link(sun)

cam_data = bpy.data.cameras.new("cam")
cam_data.clip_end = 20000
cam = bpy.data.objects.new("cam", cam_data)
scene.collection.objects.link(cam)
scene.camera = cam

scene.render.engine = "CYCLES"
scene.cycles.volume_step_rate = 2.0
scene.cycles.volume_max_steps = 256
scene.view_settings.view_transform = "AgX"
bpy.ops.wm.save_as_mainfile(filepath=OUT)
print("saved", OUT)
