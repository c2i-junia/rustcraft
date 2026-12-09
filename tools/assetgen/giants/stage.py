"""Sky, sun, haze, camera and render settings for the giants' concept art (Cycles, GPU when
there is one). Units are blocks; +Z up."""
import math

import bpy
from mathutils import Vector

R = math.radians


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    world = bpy.data.worlds.new("world")
    scene.world = world
    return scene


def sky(scene, sun_az=-40, sun_el=35, strength=1.0, haze=0.0012, haze_color=(0.86, 0.9, 1.0),
        sun_energy=4.2, sun_color=(1.0, 0.95, 0.86), night=False, tint=None,
        haze_center=(0, 0, 150), haze_size=(1400, 1400, 340)):
    """A physical sky with its sun lamp, and a world volume of `haze` density for aerial
    perspective (the far giants fade into the air, which is what makes them big)."""
    w = scene.world
    w.use_nodes = True
    nt = w.node_tree
    for n in list(nt.nodes):
        nt.nodes.remove(n)
    out = nt.nodes.new("ShaderNodeOutputWorld")
    bg = nt.nodes.new("ShaderNodeBackground")
    az, el = R(sun_az), R(sun_el)
    sdir = Vector((math.cos(el) * math.cos(az), math.cos(el) * math.sin(az), math.sin(el)))
    if night:
        bg.inputs[0].default_value = (0.004, 0.008, 0.022, 1)
        bg.inputs[1].default_value = 1.0
    else:
        sk = nt.nodes.new("ShaderNodeTexSky")
        for t in ("MULTIPLE_SCATTERING", "SINGLE_SCATTERING", "NISHITA"):
            try:
                sk.sky_type = t
                break
            except TypeError:
                continue
        for attr, val in (("sun_direction", sdir),):
            try:
                setattr(sk, attr, val)
            except Exception:
                pass
        for attr, val in (("sun_elevation", el), ("sun_rotation", az - math.pi / 2), ("altitude", 200.0)):
            if hasattr(sk, attr):
                try:
                    setattr(sk, attr, val)
                except Exception:
                    pass
        if hasattr(sk, "sun_disc"):
            sk.sun_disc = True
        if tint is not None:
            mix = nt.nodes.new("ShaderNodeMix")
            mix.data_type = "RGBA"
            mix.blend_type = "MULTIPLY"
            mix.inputs[0].default_value = 1.0
            nt.links.new(sk.outputs[0], mix.inputs[6])
            mix.inputs[7].default_value = (*tint, 1)
            nt.links.new(mix.outputs[2], bg.inputs[0])
        else:
            nt.links.new(sk.outputs[0], bg.inputs[0])
        bg.inputs[1].default_value = strength
    nt.links.new(bg.outputs[0], out.inputs["Surface"])
    if haze > 0:
        haze_box(haze, haze_color, haze_center, haze_size)
    L = bpy.data.lights.new("sun", "SUN")
    L.energy = 0.0 if night else sun_energy
    L.color = sun_color
    L.angle = R(1.2)
    o = bpy.data.objects.new("sun", L)
    o.rotation_euler = (-sdir).to_track_quat("-Z", "Y").to_euler()
    scene.collection.objects.link(o)
    return o


def haze_box(density, color, center, size):
    """Aerial perspective: a box of thin scattering air around the scene (a world volume would
    swallow the sun, whose shadow rays never leave it)."""
    bpy.ops.mesh.primitive_cube_add(size=1)
    o = bpy.context.active_object
    o.name = "haze"
    o.location = center
    o.scale = size
    m = bpy.data.materials.new("haze")
    m.use_nodes = True
    nt = m.node_tree
    for n in list(nt.nodes):
        if n.type == "BSDF_PRINCIPLED":
            nt.nodes.remove(n)
    out = next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")
    vol = nt.nodes.new("ShaderNodeVolumePrincipled")
    vol.inputs["Density"].default_value = density
    vol.inputs["Color"].default_value = (*color, 1)
    vol.inputs["Anisotropy"].default_value = 0.3
    nt.links.new(vol.outputs[0], out.inputs["Volume"])
    o.data.materials.append(m)
    o.visible_shadow = False
    return o


def moon(scene, az=140, el=40, energy=0.4, color=(0.6, 0.72, 1.0)):
    md = Vector((math.cos(R(el)) * math.cos(R(az)), math.cos(R(el)) * math.sin(R(az)), math.sin(R(el))))
    L = bpy.data.lights.new("moon", "SUN")
    L.energy = energy
    L.color = color
    L.angle = R(1.0)
    o = bpy.data.objects.new("moon", L)
    o.rotation_euler = (-md).to_track_quat("-Z", "Y").to_euler()
    scene.collection.objects.link(o)


def point(loc, energy=2000, color=(1.0, 0.55, 0.2), radius=2.0):
    L = bpy.data.lights.new("pt", "POINT")
    L.energy = energy
    L.color = color
    L.shadow_soft_size = radius
    o = bpy.data.objects.new("pt", L)
    o.location = loc
    bpy.context.scene.collection.objects.link(o)
    return o


def camera(scene, loc, target, lens=35, roll=0.0, dof=None):
    cd = bpy.data.cameras.new("cam")
    cd.lens = lens
    cd.clip_start = 0.1
    cd.clip_end = 20000
    o = bpy.data.objects.new("cam", cd)
    scene.collection.objects.link(o)
    o.location = loc
    o.rotation_euler = (Vector(target) - Vector(loc)).to_track_quat("-Z", "Y").to_euler()
    if roll:
        o.rotation_euler.rotate_axis("Z", R(roll))
    if dof:
        cd.dof.use_dof = True
        cd.dof.focus_distance = dof[0]
        cd.dof.aperture_fstop = dof[1]
    scene.camera = o
    return o


def clouds(loc, size, density=0.6, seed=0, color=(1, 1, 1)):
    """A soft cloud bank: a box of noise-shaped volume."""
    bpy.ops.mesh.primitive_cube_add(size=2)  # object coords -1..1, scale = half extents
    o = bpy.context.active_object
    o.name = "cloud"
    o.location = loc
    o.scale = size
    m = bpy.data.materials.new("cloud")
    m.use_nodes = True
    nt = m.node_tree
    for n in list(nt.nodes):
        if n.type == "BSDF_PRINCIPLED":
            nt.nodes.remove(n)
    out = next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")
    tc = nt.nodes.new("ShaderNodeTexCoord")
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.inputs["Scale"].default_value = 1.6
    noise.inputs["Detail"].default_value = 6
    noise.noise_dimensions = "4D"
    noise.inputs["W"].default_value = seed
    nt.links.new(tc.outputs["Object"], noise.inputs["Vector"])
    # fade to the box's edges: 1 - |object coord| along each axis (object space is -1..1)
    sep = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(tc.outputs["Object"], sep.inputs[0])
    fade = None
    for ax in ("X", "Y", "Z"):
        ab = nt.nodes.new("ShaderNodeMath")
        ab.operation = "ABSOLUTE"
        nt.links.new(sep.outputs[ax], ab.inputs[0])
        sub = nt.nodes.new("ShaderNodeMath")
        sub.operation = "SUBTRACT"
        sub.inputs[0].default_value = 1.0
        nt.links.new(ab.outputs[0], sub.inputs[1])
        if fade is None:
            fade = sub
        else:
            mul = nt.nodes.new("ShaderNodeMath")
            mul.operation = "MULTIPLY"
            nt.links.new(fade.outputs[0], mul.inputs[0])
            nt.links.new(sub.outputs[0], mul.inputs[1])
            fade = mul
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.36
    ramp.color_ramp.elements[1].position = 0.52
    mulf = nt.nodes.new("ShaderNodeMath")
    mulf.operation = "MULTIPLY"
    nt.links.new(noise.outputs["Fac"], mulf.inputs[0])
    pw = nt.nodes.new("ShaderNodeMath")
    pw.operation = "POWER"
    pw.inputs[1].default_value = 0.35
    nt.links.new(fade.outputs[0], pw.inputs[0])
    nt.links.new(pw.outputs[0], mulf.inputs[1])
    nt.links.new(mulf.outputs[0], ramp.inputs["Fac"])
    dens = nt.nodes.new("ShaderNodeMath")
    dens.operation = "MULTIPLY"
    dens.inputs[1].default_value = density
    nt.links.new(ramp.outputs["Color"], dens.inputs[0])
    vol = nt.nodes.new("ShaderNodeVolumePrincipled")
    vol.inputs["Color"].default_value = (*color, 1)
    vol.inputs["Anisotropy"].default_value = 0.5
    nt.links.new(dens.outputs[0], vol.inputs["Density"])
    nt.links.new(vol.outputs[0], out.inputs["Volume"])
    o.data.materials.append(m)
    return o


def fire_volume(loc, size, rot=(0, 0, 0), strength=30.0, density=0.8, color=(1.0, 0.45, 0.1), seed=0):
    """A cone/box of glowing smoke for breath and burning forests."""
    bpy.ops.mesh.primitive_cone_add(vertices=24, radius1=1, radius2=0.15, depth=2)
    o = bpy.context.active_object
    o.name = "fire"
    o.location = loc
    o.rotation_euler = rot
    o.scale = size
    m = bpy.data.materials.new("fire")
    m.use_nodes = True
    nt = m.node_tree
    for n in list(nt.nodes):
        if n.type == "BSDF_PRINCIPLED":
            nt.nodes.remove(n)
    out = next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")
    tc = nt.nodes.new("ShaderNodeTexCoord")
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.inputs["Scale"].default_value = 3.5
    noise.inputs["Detail"].default_value = 8
    noise.noise_dimensions = "4D"
    noise.inputs["W"].default_value = seed
    nt.links.new(tc.outputs["Object"], noise.inputs["Vector"])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.45
    ramp.color_ramp.elements[1].position = 0.75
    nt.links.new(noise.outputs["Fac"], ramp.inputs["Fac"])
    vol = nt.nodes.new("ShaderNodeVolumePrincipled")
    vol.inputs["Color"].default_value = (0.08, 0.06, 0.05, 1)
    vol.inputs["Emission Color"].default_value = (*color, 1)
    dm = nt.nodes.new("ShaderNodeMath")
    dm.operation = "MULTIPLY"
    dm.inputs[1].default_value = density
    nt.links.new(ramp.outputs["Color"], dm.inputs[0])
    em = nt.nodes.new("ShaderNodeMath")
    em.operation = "MULTIPLY"
    em.inputs[1].default_value = strength
    nt.links.new(ramp.outputs["Color"], em.inputs[0])
    nt.links.new(dm.outputs[0], vol.inputs["Density"])
    nt.links.new(em.outputs[0], vol.inputs["Emission Strength"])
    nt.links.new(vol.outputs[0], out.inputs["Volume"])
    o.data.materials.append(m)
    return o


def render(scene, path, w, h, samples=96, exposure=0.0, look="AgX - Punchy", bounces=6, view="AgX"):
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
    scene.cycles.max_bounces = bounces
    scene.cycles.volume_bounces = 1
    scene.cycles.volume_step_rate = 4.0
    scene.cycles.volume_max_steps = 256
    scene.view_settings.view_transform = view
    try:
        scene.view_settings.look = look
    except TypeError:
        pass
    scene.view_settings.exposure = exposure
    scene.render.resolution_x, scene.render.resolution_y = w, h
    scene.render.resolution_percentage = 100
    scene.render.filepath = path
    scene.render.image_settings.file_format = "PNG"
    bpy.ops.render.render(write_still=True)
    print("wrote", path, scene.cycles.device)
