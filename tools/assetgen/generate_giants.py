"""Builds the giants of `docs/rfcs/giants.md`, assets/models/animated/<Name>.glb, voxel by voxel in
Blender: the Cairn Titan (CairnTitan, `giants/titan.py`), the Ember Wyrm (EmberWyrm,
`giants/wyrm.py`) and the Stone Behemoth (StoneBehemoth, `giants/behemoth.py`), and the boulder
a titan throws (Boulder, `giants/boulder.py`). All are our own designs.

They go through the rigid-part pipeline of `generate_abyss_creatures.py`: each module sculpts its
creature with the vision's primitives (`abyss_life/vox.py`) in a `Sculpt`, cut into rigid parts
with pivots that hang from each other, which `generate_hostiles.py` meshes over one palette
(colours marked `*` glow); faces of one plane and colour are merged into polygons. One glTF unit
is one block at the giant's native size (the size `mobs.ron` names `giant.native`); the model faces
-Y in Blender (+Z in glTF) and its origin is the bottom-centre of its box in the game.

The clips are posed here rather than keyed by hand: a module sets, frame by frame, a `Pose` (the
offset and turn of each part, in the model's axes) and places the limbs with a two-joint solver
(`Pose.limb`), so that a foot planted on the ground stays where it is while the body moves over
it. Every frame is keyed, at 24 fps; the clips are sorted by name into the glTF's animations. A
part a module lists in `HIDDEN` (the titan's boulder) is scaled to 0 at rest and in every clip
that does not show it.

`--render DIR` draws each giant over its box (pink) from the front, the side, above and three
quarters, and a sheet per clip of its frames from three quarters and the side, on a floor at the
bottom of its box (none under a flying clip); `--hero DIR` draws one picture of each, three
quarters on a plain light ground, 1600x1000, with Cycles on the GPU. Both print, for each clip,
where the feet, hands and mouth are at the frames that matter.

Usage:
  blender -b --factory-startup -t 2 --python tools/assetgen/generate_giants.py -- [Name ...]
  blender -b --factory-startup -t 2 --python tools/assetgen/generate_giants.py -- --render DIR [--clips Walk,Fall] [Name ...]
    (`--clips -`: the views alone)
  blender -b --factory-startup -t 2 --python tools/assetgen/generate_giants.py -- --hero DIR [Name ...]
"""

import math
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import generate_abyss_creatures as ac  # noqa: E402
import generate_hostiles as h  # noqa: E402
from giants import behemoth, boulder, titan, wyrm  # noqa: E402

PI = math.pi
FPS = h.FPS
GIANTS = {"CairnTitan": titan, "EmberWyrm": wyrm, "StoneBehemoth": behemoth, "Boulder": boulder}


# ------------------------------------------------------------------ axes

def B(v):
    """A point or offset of the model (+X forward, +Y left, +Z up) in Blender's axes, where the
    model faces -Y: (left, back, up)."""
    return np.array([v[1], -v[0], v[2]], float)


def M(b):
    """Back from Blender's axes to the model's."""
    return np.array([-b[1], b[0], b[2]], float)


def rmat(rot):
    """The turn (pitch, roll, yaw) in degrees as a matrix in Blender's axes: pitch about the
    left-right axis (positive leans the front down, swings a hanging limb back), roll about the
    long axis (positive lowers the left side), yaw about the vertical (positive turns left);
    applied in that order (Blender's Euler XYZ)."""
    return np.array(Euler([math.radians(a) for a in rot], "XYZ").to_matrix())


def euler(R, compat=None):
    """The matrix `R` as Euler XYZ degrees, the nearest to `compat` (degrees)."""
    m = Matrix([list(r) for r in R])
    e = m.to_euler("XYZ", Euler([math.radians(a) for a in compat], "XYZ")) if compat is not None else m.to_euler("XYZ")
    return tuple(math.degrees(a) for a in e)


def unit(v):
    v = np.asarray(v, float)
    return v / (np.linalg.norm(v) or 1.0)


# ------------------------------------------------------------------ sculpting helpers

def noise(Mo, scale, seed, octaves=3):
    """Smooth noise in about [-1, 1] over the voxels of a `Model`: sums of products of sines."""
    rng = np.random.default_rng(seed)
    n = np.zeros(Mo.shape, np.float32)
    total = 0.0
    for k in range(octaves):
        f = 2 * PI * (2 ** k) / scale
        for _ in range(3):
            d, e = unit(rng.normal(size=3)), unit(rng.normal(size=3))
            ph = rng.uniform(0, 2 * PI, 2)
            n += (np.sin((Mo.X * d[0] + Mo.Y * d[1] + Mo.Z * d[2]) * f + ph[0])
                  * np.sin((Mo.X * e[0] + Mo.Y * e[1] + Mo.Z * e[2]) * f + ph[1]) / 2 ** k)
            total += 1 / 2 ** k
    return n / total * 2.5


def orient(yaw=0.0, pitch=0.0, roll=0.0):
    """Axes turned in the model's space (columns: the local x, y, z), in degrees: yaw turns +X
    toward +Y, pitch lowers +X, roll raises +Y."""
    cy, sy = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    cp, sp = math.cos(math.radians(pitch)), math.sin(math.radians(pitch))
    cr, sr = math.cos(math.radians(roll)), math.sin(math.radians(roll))
    Rz = np.array([[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]])
    Ry = np.array([[cp, 0, sp], [0, 1, 0], [-sp, 0, cp]])
    Rx = np.array([[1, 0, 0], [0, cr, -sr], [0, sr, cr]])
    return Rz @ Ry @ Rx


def frame_axes(forward, up_hint=(0, 0, 1)):
    """Axes (columns) whose x is `forward` and whose z is as near `up_hint` as it can be."""
    x = unit(forward)
    z = np.asarray(up_hint, float) - np.dot(up_hint, x) * x
    if np.linalg.norm(z) < 1e-6:
        z = np.array([1.0, 0, 0]) - x[0] * x
    z = unit(z)
    return np.stack([x, np.cross(z, x), z], 1)


def rock(sc, c, r, p=2.4, rot=None, rough=0.1, field=None):
    """A boulder: a superellipsoid of radii `r` round `c` (its sides flatter as `p` grows), turned
    by `rot` (axes as `orient` gives), its surface roughened by the sculpt's noise."""
    Mo = sc.M
    c, r = np.asarray(c, float), np.asarray(r, float)
    reach = r.max() * (1.0 + rough) + Mo.vs
    sl = Mo._sub(c - reach, c + reach)
    d = [Mo.X[sl] - c[0], Mo.Y[sl] - c[1], Mo.Z[sl] - c[2]]
    if rot is not None:
        d = [d[0] * rot[0, k] + d[1] * rot[1, k] + d[2] * rot[2, k] for k in range(3)]
    v = (np.abs(d[0] / r[0]) ** p + np.abs(d[1] / r[1]) ** p + np.abs(d[2] / r[2]) ** p) ** (1 / p)
    nz = (field if field is not None else sc.nz)[sl]
    return Mo._full(sl, v <= 1 + rough * nz)


def surface(sc):
    """The voxels of the parts that have an empty neighbour."""
    occ = sc.owner >= 0
    inner = occ.copy()
    for axis in range(3):
        for step in (1, -1):
            inner &= np.roll(occ, step, axis)
        edge = [slice(None)] * 3
        edge[axis] = 0
        inner[tuple(edge)] = False
        edge[axis] = -1
        inner[tuple(edge)] = False
    return occ & ~inner


def upward(sc):
    """The voxels of the parts with no voxel over them."""
    occ = sc.owner >= 0
    above = np.zeros_like(occ)
    above[:, :, :-1] = occ[:, :, 1:]
    return occ & ~above


def facing_up(sc, steep=0.6, radius=2):
    """The voxels of the parts with nothing over them on a surface that faces the sky: its
    normal, from the smoothed fill, at least `steep` up."""
    full = blur(sc.owner >= 0, radius)
    gx, gy, gz = np.gradient(full)
    norm = np.sqrt(gx * gx + gy * gy + gz * gz) + 1e-6
    return upward(sc) & (-gz / norm > steep)


def blur(a, radius):
    """`a` averaged over a cube of side 2 * radius + 1 (zeros outside)."""
    out = a.astype(np.float32)
    for axis in range(3):
        c = np.cumsum(np.pad(out, [(radius + 1, radius) if k == axis else (0, 0) for k in range(3)]), axis=axis)
        hi = [slice(None)] * 3
        lo = [slice(None)] * 3
        n = out.shape[axis]
        hi[axis] = slice(2 * radius + 1, 2 * radius + 1 + n)
        lo[axis] = slice(0, n)
        out = (c[tuple(hi)] - c[tuple(lo)]) / (2 * radius + 1)
    return out


def creases(sc, colour, of=None, threshold=0.6, radius=2, keep=()):
    """Darkens the visible voxels in hollows (where much of the cube round them is full): the
    cracks between the stones."""
    full = blur(sc.owner >= 0, radius)
    mask = surface(sc) & (full > threshold) & ~glowing(sc) & ~np.isin(sc.colour, [sc._colour(c) for c in keep])
    sc.paint(mask, colour, of=of)


def glowing(sc):
    """The voxels of a glowing colour."""
    glow = np.array([c.startswith("*") for c in sc.palette] or [False])
    return (sc.owner >= 0) & glow[np.clip(sc.colour, 0, len(glow) - 1)]


def of_colours(sc, colours):
    ids = [sc.palette.index(c) for c in colours if c in sc.palette]
    return (sc.owner >= 0) & np.isin(sc.colour, ids)


def tufts(sc, base, colours, chance, height=3, seed=5):
    """Grass: on `chance` of the voxels of `base`, a blade 1 to `height` voxels tall, of the part
    under it."""
    rng = np.random.default_rng(seed)
    pick = base & (rng.random(base.shape) < chance)
    tall = rng.integers(1, height + 1, base.shape)
    ids = np.array([sc._colour(c) for c in colours])
    for i, j, k in np.argwhere(pick):
        for dz in range(1, int(tall[i, j, k]) + 1):
            if k + dz >= sc.owner.shape[2] or sc.owner[i, j, k + dz] >= 0:
                break
            sc.owner[i, j, k + dz] = sc.owner[i, j, k]
            sc.colour[i, j, k + dz] = ids[rng.integers(len(ids))]


def drape(sc, base, colour, chance, depth=1, seed=6):
    """Spills the voxels of `base` down over the edges: the voxels under them on the surface take
    `colour`, each with `chance`."""
    rng = np.random.default_rng(seed)
    skin = surface(sc)
    m = base
    for _ in range(depth):
        below = np.zeros_like(m)
        below[:, :, :-1] = m[:, :, 1:]
        m = below & skin & (rng.random(m.shape) < chance) & ~glowing(sc)
        sc.paint(m, colour)


# ------------------------------------------------------------------ posing

class Rig:
    """The parts' pivots and parents, for posing: Blender's axes, in blocks."""

    def __init__(self, sc, hidden=()):
        self.vs = sc.vs
        self.hidden = set(hidden)
        self.names = list(sc.names)
        self.parents = dict(sc.parents)
        self.pivot = {n: B(p) for n, p in sc.pivots.items()}
        done, order = set(), []
        while len(order) < len(self.names):
            for n in self.names:
                if n not in done and (self.parents[n] is None or self.parents[n] in done):
                    order.append(n)
                    done.add(n)
        self.order = order
        # a few voxels of each part, to find how low a pose reaches
        parts = sc.rig()[0]
        self.samples = {}
        for n, cells in parts.items():
            c = np.array(list(cells), float)
            surface_cells = c[:: max(1, len(c) // 400)]
            self.samples[n] = (surface_cells + 0.5) * sc.vs

    def rest(self, part):
        """The pivot of `part` at rest, in the model's axes."""
        return M(self.pivot[part])


class Pose:
    """The turn and offset of each part at one frame. Turns are (pitch, roll, yaw) in degrees
    (see `rmat`), offsets (forward, left, up) in blocks, both relative to the parent."""

    def __init__(self, rig):
        self.rig = rig
        self.off, self.R, self.scale = {}, {}, {}
        self._world = None

    def set(self, part, off=None, rot=None, scale=None):
        if off is not None:
            self.off[part] = B(off)
        if rot is not None:
            self.R[part] = rot if isinstance(rot, np.ndarray) else rmat(rot)
        if scale is not None:
            self.scale[part] = tuple(scale)
        self._world = None
        return self

    def side(self, part, side, off=None, rot=None):
        """Sets `part`_`side`, given as the left one: the right one is mirrored."""
        s = 1 if side == "L" else -1
        self.set(f"{part}_{side}", None if off is None else (off[0], s * off[1], off[2]),
                 None if rot is None else (rot[0], s * rot[1], s * rot[2]))
        return self

    def world(self):
        """Each part's pivot and axes in the world, Blender's axes."""
        if self._world is None:
            out = {}
            for n in self.rig.order:
                par = self.rig.parents[n]
                loc = self.rig.pivot[n] - (self.rig.pivot[par] if par else 0) + self.off.get(n, 0)
                P0, R0 = out[par] if par else (np.zeros(3), np.eye(3))
                out[n] = (P0 + R0 @ loc, R0 @ self.R.get(n, np.eye(3)))
            self._world = out
        return self._world

    def at(self, part, q):
        """Where the point `q` of `part` (model, at rest) is, in the model's axes."""
        P, R = self.world()[part]
        return M(P + R @ (B(q) - self.rig.pivot[part]))

    def axes(self, part):
        """The world turn of `part`, Blender's axes."""
        return self.world()[part][1]

    def shown(self, part):
        """Whether `part` shows: a hidden part only while a pose scales it up."""
        return self.scale.get(part, (0, 0, 0) if part in self.rig.hidden else (1, 1, 1))[0] != 0

    def lowest(self, parts=None):
        """The lowest height a voxel of the parts reaches."""
        w = self.world()
        low = 1e9
        for n in parts or self.rig.names:
            if not self.shown(n):
                continue
            P, R = w[n]
            pts = (self.rig.samples[n] - self.rig.pivot[n]) @ R.T + P
            low = min(low, pts[:, 2].min())
        return low

    def limb(self, upper, lower, end, target, pole, end_rot=None, end_point=None):
        """Turns `upper` and `lower` so that the point `end_point` (model, at rest; the pivot of
        `end` by default) of `end` reaches `target` (model), its joint bent toward `pole` (a
        direction, model); `end_rot` (pitch, roll, yaw in the world, or axes in Blender's) turns
        `end` in the world, else it keeps its turn on `lower`. The joint is a hinge across the
        plane in which the limb is bent at rest. Returns how far short the reach falls."""
        rig = self.rig
        part = isinstance(end, str)  # else the end is a point of `lower` (model, at rest)
        for n in (upper, lower, end) if part else (upper, lower):
            self.R.pop(n, None)
        self._world = None
        w = self.world()
        par = rig.parents[upper]
        Rp = w[par][1] if par else np.eye(3)
        S = w[upper][0]
        u0 = rig.pivot[lower] - rig.pivot[upper]
        v0 = (rig.pivot[end] if part else B(end)) - rig.pivot[lower]
        T = B(target)
        Re = None
        if end_rot is not None:
            Re = end_rot if isinstance(end_rot, np.ndarray) else rmat(end_rot)
        if end_point is not None and part:
            q = B(end_point) - rig.pivot[end]
            # where the end's pivot must be for its point to be on the target
            T = T - (Re @ q if Re is not None else q)
        l1, l2 = np.linalg.norm(u0), np.linalg.norm(v0)
        d = T - S
        dist = np.linalg.norm(d)
        r = min(max(dist, abs(l1 - l2) + 1e-4), l1 + l2 - 1e-4)
        n = d / (dist or 1.0)
        p = B(pole)
        p = unit(p - np.dot(p, n) * n)
        ca = (l1 * l1 + r * r - l2 * l2) / (2 * l1 * r)
        sa = math.sqrt(max(0.0, 1 - ca * ca))
        E = S + l1 * (ca * n + sa * p)
        W = S + r * n
        # the upper part: its rest frame (its direction, and the bend of the lower one across it)
        # onto the new one
        e1 = unit(u0)
        e2 = unit(v0 - np.dot(v0, e1) * e1)
        F0 = np.stack([e1, e2, np.cross(e1, e2)], 1)
        f1 = unit(E - S)
        f2 = unit((W - E) - np.dot(W - E, f1) * f1)
        F1 = np.stack([f1, f2, np.cross(f1, f2)], 1)
        Ru = F1 @ F0.T
        self.R[upper] = Rp.T @ Ru
        # the lower part: a hinge about the rest plane's normal
        wl = Ru.T @ (W - E)
        axis = np.cross(e1, e2)
        ang = math.atan2(np.dot(np.cross(v0, wl), axis), np.dot(v0, wl))
        self.R[lower] = np.array(Matrix.Rotation(ang, 3, Vector(axis)))
        if Re is not None and part:
            self.R[end] = (Ru @ self.R[lower]).T @ Re
        self._world = None
        return dist - r


class Clip:
    """The poses of a clip, frame by frame, turned into keys."""

    def __init__(self, rig, length):
        self.rig, self.length = rig, length
        self.poses = {}

    def add(self, frame, pose):
        self.poses[frame] = pose

    def keys(self):
        """{part: [(frame, offset in voxels, rotation in degrees[, scale])]}, every part a pose
        touches keyed at every frame."""
        parts = [n for n in self.rig.names if any(n in p.off or n in p.R or n in p.scale for p in self.poses.values())]
        scaled = {n for n in parts if any(n in p.scale for p in self.poses.values())}
        out = {n: [] for n in parts}
        last = {}
        for frame in sorted(self.poses):
            pose = self.poses[frame]
            for n in parts:
                off = pose.off.get(n, np.zeros(3)) / self.rig.vs
                rot = euler(pose.R.get(n, np.eye(3)), last.get(n))
                last[n] = rot
                key = (frame, tuple(float(v) for v in off), rot)
                if n in scaled:
                    key += (pose.scale.get(n, (1, 1, 1)),)
                out[n].append(key)
        return out


def curve(*keys, period=None):
    """A value (a number or a tuple) through `keys` (frame, value): a monotone cubic between them
    (it never overshoots a key, and stops at each key that is a turn), cyclic over `period`."""
    xs = [float(k[0]) for k in keys]
    ys = [np.atleast_1d(np.asarray(k[1], float)) for k in keys]
    scalar = np.ndim(keys[0][1]) == 0
    if period:
        xs = [xs[-2] - period] + xs + [xs[1] + period]
        ys = [ys[-2]] + ys + [ys[1]]
    xs, ys = np.array(xs), np.array(ys)
    hs = np.diff(xs)
    ds = np.diff(ys, axis=0) / hs[:, None]
    m = np.zeros_like(ys)  # the slopes: Fritsch and Carlson's, flat at the ends of a one-shot
    for k in range(1, len(xs) - 1):
        w1, w2 = 2 * hs[k] + hs[k - 1], hs[k] + 2 * hs[k - 1]
        for c in range(ys.shape[1]):
            a, b = ds[k - 1, c], ds[k, c]
            if a * b > 0:
                m[k, c] = (w1 + w2) / (w1 / a + w2 / b)

    def f(x):
        if period:
            x = (x - xs[1]) % period + xs[1]
        if x <= xs[0]:
            v = ys[0]
        elif x >= xs[-1]:
            v = ys[-1]
        else:
            k = int(np.searchsorted(xs, x) - 1)
            t = (x - xs[k]) / hs[k]
            h00, h10 = 2 * t ** 3 - 3 * t ** 2 + 1, t ** 3 - 2 * t ** 2 + t
            h01, h11 = -2 * t ** 3 + 3 * t ** 2, t ** 3 - t ** 2
            v = h00 * ys[k] + h10 * hs[k] * m[k] + h01 * ys[k + 1] + h11 * hs[k] * m[k + 1]
        return float(v[0]) if scalar else tuple(float(a) for a in v)
    return f


def smooth(t):
    t = min(max(t, 0.0), 1.0)
    return t * t * (3 - 2 * t)


# ------------------------------------------------------------------ building and exporting

def build(name, sc, coll):
    """The giant as an empty holding its parts, each hanging from its parent's object."""
    parts, pivots, parents = sc.rig()
    h.VOX = sc.vs
    colours = sorted({c for cells in parts.values() for c in cells.values()})
    assert len(colours) <= h.P * h.P, f"{name}: {len(colours)} colours, the palette holds {h.P * h.P}"
    mats, index = h.materials(colours, name)
    root = bpy.data.objects.new(name, None)
    coll.objects.link(root)
    objects = {}
    for part in sc.names:
        obj = h.part_object(f"{name}_{part}", parts[part], pivots[part], mats, index, coll)
        ac.merge_flat(obj)
        parent = parents[part]
        obj.parent = objects[parent] if parent else root
        origin = pivots[parent] if parent else (0, 0, 0)
        obj.location = tuple((p - o) * sc.vs for p, o in zip(pivots[part], origin))
        objects[part] = obj
    return root, objects


def made(name):
    """The giant's sculpt, rig and clips."""
    mod = GIANTS[name]
    sc = mod.sculpt()
    rig = Rig(sc, getattr(mod, "HIDDEN", ()))
    clips = mod.clips(rig)
    return mod, sc, rig, clips


def export(name, path):
    scene = h.empty_scene()
    mod, sc, rig, clips = made(name)
    root, objects = build(name, sc, scene.collection)
    hidden = set(getattr(mod, "HIDDEN", ()))
    for clip in sorted(clips):
        per_part = clips[clip].keys()
        unknown = set(per_part) - set(objects)
        assert not unknown, f"{name} {clip}: no part {unknown}"
        length = clips[clip].length
        for part, obj in objects.items():
            ks = per_part.get(part)
            if not ks:
                scale = ((0, 0, 0),) if part in hidden else ()
                ks = [(0, None, None) + scale, (length, None, None) + scale]
            elif part in hidden and len(ks[0]) < 4:
                ks = [k + ((1, 1, 1),) for k in ks]
            ac.add_clip(obj, clip, ks)
    for part in hidden:
        objects[part].scale = (0, 0, 0)
    for obj in scene.objects:
        obj.select_set(True)
    path.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.export_scene.gltf(filepath=str(path), export_format="GLB", use_selection=True,
                              use_active_scene=True, export_animations=True,
                              export_animation_mode="NLA_TRACKS",
                              export_optimize_animation_keep_anim_object=True)
    for o in objects.values():
        o.data.calc_loop_triangles()
    triangles = sum(len(o.data.loop_triangles) for o in objects.values())
    print(f"wrote {path}: {triangles} triangles, {len(objects)} parts, clips "
          + ", ".join(f"{c} {clips[c].length / FPS:.2f} s" for c in sorted(clips)))


def report(name, mod, clips):
    """Prints where the points that matter (`mod.MARKS`: name -> (part, point at rest)) are at
    the frames that matter (`mod.EVENTS`: clip -> frames)."""
    marks = getattr(mod, "MARKS", {})
    print(f"{name}: positions (forward, left, up) in blocks at the native size")
    for clip in sorted(clips):
        frames = sorted(set(getattr(mod, "EVENTS", {}).get(clip, [0])))
        for frame in frames:
            pose = clips[clip].poses[min(clips[clip].poses, key=lambda f: abs(f - frame))]
            row = ", ".join(f"{m} ({', '.join(f'{v:.2f}' for v in pose.at(part, q))})" for m, (part, q) in marks.items())
            print(f"  {clip} {frame} ({frame / FPS:.2f} s): {row}; lowest {pose.lowest():.2f}")


# ------------------------------------------------------------------ previews

def gpu(scene, samples):
    """Cycles on the GPU (OptiX, else CUDA), denoised."""
    try:
        scene.render.engine = "CYCLES"
    except TypeError as e:
        print(e)
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = kind
        except TypeError:
            continue
        prefs.get_devices()
        devices = [d for d in prefs.devices if d.type == kind]
        if devices:
            for d in prefs.devices:
                d.use = d.type == kind
            scene.cycles.device = "GPU"
            break
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    if scene.cycles.device == "GPU":
        try:
            scene.cycles.denoiser = "OPTIX"
        except TypeError as e:
            print(e)
    scene.render.use_persistent_data = True
    scene.render.threads_mode = "FIXED"
    scene.render.threads = 2


def floor(coll, size, colour=(0.42, 0.4, 0.37)):
    mesh = bpy.data.meshes.new("floor")
    r = size
    mesh.from_pydata([(-r, -r, 0), (r, -r, 0), (r, r, 0), (-r, r, 0)], [], [(0, 1, 2, 3)])
    mat = bpy.data.materials.new("floor")
    bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (*colour, 1)
    bsdf.inputs["Roughness"].default_value = 0.95
    mesh.materials.append(mat)
    obj = bpy.data.objects.new("floor", mesh)
    coll.objects.link(obj)
    return obj


def apply(objects, keys, frame):
    """Poses the objects as `keys` (a clip's) at `frame`."""
    for part, obj in objects.items():
        ks = keys.get(part)
        rest = obj.get("rest")
        if rest is None:
            obj["rest"] = rest = list(obj.location)
        if not ks:
            obj.location, obj.rotation_euler = rest, (0, 0, 0)
            continue
        k = min(ks, key=lambda k: abs(k[0] - frame))
        obj.location = tuple(r + o * h.VOX for r, o in zip(rest, k[1]))
        obj.rotation_euler = tuple(math.radians(a) for a in k[2])
        obj.scale = k[3] if len(k) > 3 else (1, 1, 1)


def bounds(pose):
    """The box of a pose's voxels, model axes."""
    w = pose.world()
    pts = []
    for n in pose.rig.names:
        if not pose.shown(n):
            continue
        P, R = w[n]
        pts.append((pose.rig.samples[n] - pose.rig.pivot[n]) @ R.T + P)
    pts = np.concatenate(pts)
    lo, hi = pts.min(0), pts.max(0)
    return np.array([-hi[1], lo[0], lo[2]]), np.array([-lo[1], hi[0], hi[2]])


def aim(scene, target, direction, radius, ortho=False, lens=50):
    """A camera looking at `target` (model) from `direction` (model), far enough to hold a sphere
    of `radius`."""
    t = Vector(B(target))
    d = Vector(B(unit(direction)))
    if ortho:
        ac.look(scene, tuple(t + d * (radius * 4 + 20)), tuple(t), ortho=radius * 2.2)
    else:
        dist = radius / math.sin(math.atan(18 / lens)) * 1.08
        ac.look(scene, tuple(t + d * dist), tuple(t), lens=lens)
    scene.camera.data.clip_end = 2000


VIEWS = {"front": (1, 0.0, 0.0), "three": (0.75, 0.6, 0.35), "side": (0, 1, 0.0), "top": (0.001, 0, 1),
         "back": (-0.7, -0.55, 0.4)}


def sheet(paths, out, cols, label=None):
    """Tiles the pictures `paths` into one, `cols` a row, each named under it."""
    from PIL import Image, ImageDraw
    ims = [Image.open(p).convert("RGB") for p in paths]
    w, hh = ims[0].size
    rows = (len(ims) + cols - 1) // cols
    canvas = Image.new("RGB", (w * cols, hh * rows), (255, 255, 255))
    draw = ImageDraw.Draw(canvas)
    for k, (im, p) in enumerate(zip(ims, paths)):
        x, y = (k % cols) * w, (k // cols) * hh
        canvas.paste(im, (x, y))
        draw.text((x + 6, y + 4), label(p) if label else Path(p).stem, fill=(20, 20, 20))
    canvas.save(out)
    for p in paths:
        Path(p).unlink()


def previews(out, name):
    out.mkdir(parents=True, exist_ok=True)
    mod, sc, rig, clips = made(name)
    scene = ac.sky_scene()
    gpu(scene, 24)
    root, objects = build(name, sc, scene.collection)
    report(name, mod, clips)
    hidden = set(getattr(mod, "HIDDEN", ()))
    for part in hidden:
        objects[part].scale = (0, 0, 0)
    box = ac.box_outline(scene.collection, mod.BOX, mod.BOX[1] / 2)
    ground = floor(scene.collection, 200)
    lo, hi = bounds(Pose(rig))
    centre = (lo + hi) / 2
    radius = np.linalg.norm(hi - lo) / 2
    tiles = []
    for view, direction in VIEWS.items():
        ortho = view in ("front", "side", "top")
        aim(scene, centre, direction, radius, ortho=ortho)
        path = out / f"{name}_{view}.png"
        h.render(scene, path, 640, 640)
        tiles.append(path)
    sheet(tiles, out / f"{name}_views.png", 3)
    bpy.data.objects.remove(box)
    flying = getattr(mod, "FLYING", set())
    only = getattr(mod, "PREVIEW_ONLY", None)
    if "--clips" in h.ARGS:  # `--clips Walk,Fall`, or `--clips -` for the views alone
        only = set(h.ARGS[h.ARGS.index("--clips") + 1].split(","))
    for clip_name in sorted(clips):
        if only and clip_name not in only:
            continue
        clip = clips[clip_name]
        keys = clip.keys()
        frames = getattr(mod, "PREVIEW", {}).get(clip_name) or [round(clip.length * k / 6) for k in range(6)]
        ground.hide_render = clip_name in flying
        los, his = [], []
        for frame in frames:
            pose = clip.poses[min(clip.poses, key=lambda f: abs(f - frame))]
            a, b = bounds(pose)
            los.append(a)
            his.append(b)
        lo, hi = np.min(los, 0), np.max(his, 0)
        centre = (lo + hi) / 2
        radius = np.linalg.norm(hi - lo) / 2
        tiles = []
        for view in ("three", "side"):
            for frame in frames:
                apply(objects, keys, frame)
                aim(scene, centre, VIEWS[view], radius, ortho=view == "side")
                path = out / f"{name}_{clip_name}_{view}_{frame:03d}.png"
                h.render(scene, path, 360, 360)
                tiles.append(path)
        sheet(tiles, out / f"{name}_{clip_name}.png", len(frames),
              label=lambda p: "f" + Path(p).stem.rsplit("_", 1)[1] + " " + Path(p).stem.split("_")[-2])
        apply(objects, {}, 0)
        for part in hidden:
            objects[part].scale = (0, 0, 0)
        print(f"rendered {name} {clip_name}")


def hero(out, name):
    """One picture of the giant, three quarters on a plain light ground."""
    out.mkdir(parents=True, exist_ok=True)
    mod, sc, rig, clips = made(name)
    scene = h.empty_scene()
    gpu(scene, 160)
    scene.view_settings.view_transform = "Standard"  # AgX greys the embers out
    world = bpy.data.worlds.new("sky")
    scene.world = world
    bg = next(n for n in world.node_tree.nodes if n.type == "BACKGROUND")
    bg.inputs["Color"].default_value = (0.74, 0.8, 0.9, 1)
    bg.inputs["Strength"].default_value = 0.8
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 2.6
    sun.data.angle = math.radians(4)
    sun.rotation_euler = (math.radians(42), math.radians(18), math.radians(-38))
    scene.collection.objects.link(sun)
    root, objects = build(name, sc, scene.collection)
    floor(scene.collection, 400, (0.78, 0.76, 0.71))
    clip_name, frame, direction, lens = mod.HERO
    keys = clips[clip_name].keys() if clip_name else {}
    pose = clips[clip_name].poses[frame] if clip_name else Pose(rig)
    for part in getattr(mod, "HIDDEN", ()):
        objects[part].scale = (0, 0, 0)
    apply(objects, keys, frame)
    lo, hi = bounds(pose)
    centre = (lo + hi) / 2
    radius = np.linalg.norm(hi - lo) / 2
    aim(scene, centre, direction, radius * 1.05, lens=lens)
    h.render(scene, out / f"{name}_hero.png", 1600, 1000)


def main():
    args = list(h.ARGS)
    if "--clips" in args:
        del args[args.index("--clips"):args.index("--clips") + 2]
    for flag, run in (("--render", previews), ("--hero", hero)):
        if flag in args:
            out = Path(args[args.index(flag) + 1])
            for name in args[args.index(flag) + 2:] or GIANTS:
                run(out, name)
            return
    for name in args or GIANTS:
        export(name, h.ROOT / "assets" / "models" / "animated" / f"{name}.glb")


if __name__ == "__main__":
    main()
