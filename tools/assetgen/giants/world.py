"""Voxel landscapes for the giants' concept art: terrain, trees, houses, an explorer for scale.

Everything is in blocks (1 Blender unit = 1 block): +X east, +Y north, +Z up. A landscape is a
dense grid of block colours (`Land`), meshed by the vision's voxel mesher (`abyss_life/vox.py`).
"""
import math
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "abyss_life"))
import vox  # noqa: E402


def noise2(shape, scale, seed, octaves=4, persistence=0.5):
    """Smooth value noise in [-1, 1] over a 2D grid, `scale` blocks per base cell."""
    rng = np.random.default_rng(seed)
    out = np.zeros(shape, np.float32)
    amp, total = 1.0, 0.0
    for o in range(octaves):
        s = max(1.0, scale / (2 ** o))
        gx, gy = int(shape[0] / s) + 3, int(shape[1] / s) + 3
        g = rng.uniform(-1, 1, (gx, gy)).astype(np.float32)
        x = np.arange(shape[0]) / s
        y = np.arange(shape[1]) / s
        x0 = np.floor(x).astype(int)
        y0 = np.floor(y).astype(int)
        tx = x - x0
        ty = y - y0
        tx = tx * tx * (3 - 2 * tx)
        ty = ty * ty * (3 - 2 * ty)
        a = g[x0][:, y0]
        b = g[x0 + 1][:, y0]
        c = g[x0][:, y0 + 1]
        d = g[x0 + 1][:, y0 + 1]
        tx = tx[:, None]
        ty = ty[None, :]
        out += amp * ((a * (1 - tx) + b * tx) * (1 - ty) + (c * (1 - tx) + d * tx) * ty)
        total += amp
        amp *= persistence
    return out / total


class Land:
    """A box of blocks [x0, x0+nx) x [y0, y0+ny) x [z0, z0+nz) holding palette indices."""

    def __init__(self, x0, y0, z0, nx, ny, nz, seed=1):
        self.lo = np.array((x0, y0, z0), np.float32)
        self.vs = 1.0
        self.shape = (nx, ny, nz)
        self.m = np.zeros(self.shape, np.int16)
        self.pal = [None]
        self.rng = np.random.default_rng(seed)
        self.height = None
        self._named = {}

    def color(self, rgb, emit=0.0, trans=0.0, rough=0.9, jitter=0.08):
        self.pal.append((tuple(rgb), emit, trans, rough, jitter))
        return len(self.pal) - 1

    def named(self, name, rgb, **kw):
        if name not in self._named:
            self._named[name] = self.color(rgb, **kw)
        return self._named[name]

    # vox.Model's mesher only reads m, pal, lo, vs, shape
    faces = vox.Model.faces

    def to_blender(self, name, mat=None):
        return vox.Model.to_blender(self, name, mat)

    def ij(self, x, y):
        return int(math.floor(x - self.lo[0])), int(math.floor(y - self.lo[1]))

    def top(self, x, y):
        """World z of the top face of the ground at (x, y)."""
        i, j = self.ij(x, y)
        i = min(max(i, 0), self.shape[0] - 1)
        j = min(max(j, 0), self.shape[1] - 1)
        return float(self.height[i, j] + self.lo[2])

    def get(self, x, y, z):
        i, j, k = int(math.floor(x - self.lo[0])), int(math.floor(y - self.lo[1])), int(math.floor(z - self.lo[2]))
        if 0 <= i < self.shape[0] and 0 <= j < self.shape[1] and 0 <= k < self.shape[2]:
            return int(self.m[i, j, k])
        return -1

    def set(self, x, y, z, idx):
        i, j, k = int(math.floor(x - self.lo[0])), int(math.floor(y - self.lo[1])), int(math.floor(z - self.lo[2]))
        if 0 <= i < self.shape[0] and 0 <= j < self.shape[1] and 0 <= k < self.shape[2]:
            self.m[i, j, k] = idx

    def fill_box(self, lo, hi, idx, only_empty=False):
        a = [max(0, int(math.floor(lo[d] - self.lo[d]))) for d in range(3)]
        b = [min(self.shape[d], int(math.ceil(hi[d] - self.lo[d]))) for d in range(3)]
        if any(b[d] <= a[d] for d in range(3)):
            return
        sl = tuple(slice(a[d], b[d]) for d in range(3))
        if only_empty:
            sub = self.m[sl]
            sub[sub == 0] = idx
        else:
            self.m[sl] = idx

    def clear_box(self, lo, hi):
        self.fill_box(lo, hi, 0)


# ------------------------------------------------------------------ terrain

BIOMES = {
    # top, under, stone, extra
    "meadow": dict(top=(98, 152, 58), under=(122, 88, 60), stone=(122, 122, 124)),
    "forest": dict(top=(76, 130, 48), under=(110, 80, 54), stone=(118, 118, 120)),
    "mountain": dict(top=(110, 146, 70), under=(116, 84, 58), stone=(128, 126, 126)),
    "desert": dict(top=(222, 200, 142), under=(208, 184, 128), stone=(196, 166, 112)),
    "tundra": dict(top=(238, 244, 250), under=(120, 92, 66), stone=(120, 124, 132)),
    "ash": dict(top=(70, 62, 60), under=(52, 46, 44), stone=(44, 40, 40)),
    "coast": dict(top=(96, 150, 60), under=(122, 88, 60), stone=(122, 122, 124)),
}


def terrain(land, base, relief, scale, seed, biome="meadow", sea=None, snow_line=None,
            ridge=None, shape=None, sand_band=2):
    """Fills `land` with a height field: `base` + `relief` x noise, plus a `ridge` function of
    (X, Y) arrays (world coords) if given, then `shape(X, Y, H) -> H` for hand-made features."""
    nx, ny, nz = land.shape
    X = land.lo[0] + np.arange(nx)[:, None] + 0.5 + np.zeros((1, ny))
    Y = land.lo[1] + np.arange(ny)[None, :] + 0.5 + np.zeros((nx, 1))
    H = base + relief * noise2((nx, ny), scale, seed, octaves=5)
    if ridge is not None:
        H = H + ridge(X, Y)
    if shape is not None:
        H = shape(X, Y, H)
    H = np.clip(np.round(H - land.lo[2]).astype(int), 1, nz - 1)
    land.height = H
    b = BIOMES[biome]
    top = land.named("top_" + biome, b["top"], jitter=0.1)
    under = land.named("under_" + biome, b["under"], jitter=0.08)
    stone = land.named("stone_" + biome, b["stone"], jitter=0.09)
    stone2 = land.named("stone2_" + biome, tuple(int(c * 0.86) for c in b["stone"]), jitter=0.09)
    snow = land.named("snow", (240, 246, 252), jitter=0.03)
    sand = land.named("sand", (224, 206, 150), jitter=0.06)
    gravel = land.named("gravel", (136, 128, 122), jitter=0.12)
    k = np.arange(nz)[None, None, :]
    Hk = H[:, :, None]
    solid = k < Hk
    land.m[solid] = stone
    strata = (np.sin(k * 0.9 + noise2((nx, ny), 40, seed + 3)[:, :, None] * 3) > 0.55) & solid
    land.m[strata] = stone2
    # slope: steep columns show stone, flat ones a soil cap
    gx, gy = np.gradient(H.astype(np.float32))
    slope = np.hypot(gx, gy)
    soil = (k >= Hk - 3) & solid & (slope[:, :, None] < 1.6)
    land.m[soil] = under
    cap = (k == Hk - 1) & (slope[:, :, None] < 1.6)
    land.m[cap] = top
    if sea is not None:
        s = int(round(sea - land.lo[2]))
        beach = cap & (Hk <= s + sand_band)
        land.m[beach] = sand
        land.m[(k >= Hk - 3) & solid & (Hk <= s + sand_band)] = sand
        land.m[(k == Hk - 1) & (Hk < s - 2)] = gravel
    if snow_line is not None:
        sl = snow_line - land.lo[2] + 4 * noise2((nx, ny), 16, seed + 9)[:, :, None]
        land.m[(k == Hk - 1) & (Hk > sl)] = snow
        land.m[(k == Hk - 2) & (Hk > sl + 6) & (slope[:, :, None] < 1.6)] = snow
    return H


def water(land, sea, name="water"):
    """A flat sea surface as its own object (a glassy plane over the land's extent)."""
    import bpy
    x0, y0 = land.lo[0], land.lo[1]
    x1, y1 = x0 + land.shape[0], y0 + land.shape[1]
    me = bpy.data.meshes.new(name)
    me.from_pydata([(x0, y0, sea - 0.12), (x1, y0, sea - 0.12), (x1, y1, sea - 0.12), (x0, y1, sea - 0.12)],
                   [], [(0, 1, 2, 3)])
    ob = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(ob)
    m = bpy.data.materials.new("water")
    m.use_nodes = True
    b = next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (0.05, 0.22, 0.34, 1)
    b.inputs["Roughness"].default_value = 0.06
    b.inputs["Transmission Weight"].default_value = 0.85
    b.inputs["IOR"].default_value = 1.33
    nt = m.node_tree
    next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")
    vol = nt.nodes.new("ShaderNodeVolumeAbsorption")
    vol.inputs["Color"].default_value = (0.2, 0.55, 0.62, 1)
    vol.inputs["Density"].default_value = 0.12
    ob.data.materials.append(m)
    # a slab under the surface so that light through it is absorbed
    bpy.ops.mesh.primitive_cube_add(size=1)
    slab = bpy.context.active_object
    slab.name = name + "_body"
    slab.scale = (x1 - x0, y1 - y0, 40)
    slab.location = ((x0 + x1) / 2, (y0 + y1) / 2, sea - 0.13 - 20)
    sm = bpy.data.materials.new("sea_body")
    sm.use_nodes = True
    snt = sm.node_tree
    for n in list(snt.nodes):
        if n.type == "BSDF_PRINCIPLED":
            snt.nodes.remove(n)
    so = next(n for n in snt.nodes if n.type == "OUTPUT_MATERIAL")
    sv = snt.nodes.new("ShaderNodeVolumePrincipled")
    sv.inputs["Color"].default_value = (0.1, 0.4, 0.5, 1)
    sv.inputs["Density"].default_value = 0.08
    sv.inputs["Absorption Color"].default_value = (0.1, 0.45, 0.55, 1)
    snt.links.new(sv.outputs[0], so.inputs["Volume"])
    slab.data.materials.append(sm)
    return ob


# ------------------------------------------------------------------ props

def oak(land, x, y, h=None, leaves=(64, 116, 44), trunk=(106, 80, 52), r=None):
    z = land.top(x, y)
    h = h or int(land.rng.integers(4, 7))
    r = r or 2.4 + land.rng.random() * 0.8
    t = land.named("trunk%s" % (trunk,), trunk, jitter=0.06)
    lf = land.named("leaf%s" % (leaves,), leaves, jitter=0.14)
    land.fill_box((x, y, z), (x + 1, y + 1, z + h), t)
    cx, cy, cz = x + 0.5, y + 0.5, z + h
    for i in range(int(-r - 1), int(r + 2)):
        for j in range(int(-r - 1), int(r + 2)):
            for k in range(-2, int(r) + 1):
                d = (i / r) ** 2 + (j / r) ** 2 + (k / (r * 0.8)) ** 2
                if d <= 1 and land.rng.random() > 0.08 and land.get(cx + i, cy + j, cz + k) == 0:
                    land.set(cx + i, cy + j, cz + k, lf)


def spruce(land, x, y, h=None, leaves=(44, 84, 52), trunk=(84, 62, 44)):
    z = land.top(x, y)
    h = h or int(land.rng.integers(7, 13))
    t = land.named("trunk%s" % (trunk,), trunk, jitter=0.06)
    lf = land.named("leaf%s" % (leaves,), leaves, jitter=0.12)
    land.fill_box((x, y, z), (x + 1, y + 1, z + h), t)
    for k in range(2, h + 2):
        r = max(0.0, (h + 1 - k) * 0.42) + (0.6 if k % 2 else 0)
        for i in range(-int(r) - 1, int(r) + 2):
            for j in range(-int(r) - 1, int(r) + 2):
                if i * i + j * j <= r * r + 0.3 and (i or j or k >= h) and land.get(x + i, y + j, z + k) == 0:
                    land.set(x + i, y + j, z + k, lf)
    land.set(x, y, z + h + 1, lf)


def forest(land, n, lo, hi, kinds=("oak",), seed=3, avoid=None, density_fn=None, min_top=None, max_top=None, **kw):
    rng = np.random.default_rng(seed)
    placed = 0
    tries = 0
    while placed < n and tries < n * 20:
        tries += 1
        x = int(rng.uniform(lo[0], hi[0]))
        y = int(rng.uniform(lo[1], hi[1]))
        if avoid is not None and avoid(x, y):
            continue
        if density_fn is not None and rng.random() > density_fn(x, y):
            continue
        i, j = land.ij(x, y)
        if not (2 <= i < land.shape[0] - 2 and 2 <= j < land.shape[1] - 2):
            continue
        z = land.top(x, y)
        if min_top is not None and z < min_top:
            continue
        if max_top is not None and z > max_top:
            continue
        gx = land.height[i + 1, j] - land.height[i - 1, j]
        gy = land.height[i, j + 1] - land.height[i, j - 1]
        if abs(gx) + abs(gy) > 3:
            continue
        kind = kinds[int(rng.integers(len(kinds)))]
        (oak if kind == "oak" else spruce)(land, x, y, **kw)
        placed += 1


def house(land, x, y, w=5, d=6, h=4, roof=(150, 64, 48), wall=(214, 196, 160), beam=(98, 70, 46), yaw_x=True):
    z = land.top(x, y)
    W = land.named("wall%s" % (wall,), wall, jitter=0.05)
    B = land.named("beam%s" % (beam,), beam, jitter=0.05)
    R = land.named("roof%s" % (roof,), roof, jitter=0.07)
    G = land.named("window", (255, 196, 110), emit=3.0, jitter=0.0)
    land.fill_box((x - 1, y - 1, z - 3), (x + w + 1, y + d + 1, z), land.named("found", (120, 118, 116)), only_empty=False)
    land.fill_box((x, y, z), (x + w, y + d, z + h), W)
    land.clear_box((x + 1, y + 1, z), (x + w - 1, y + d - 1, z + h))
    for cx in (x, x + w - 1):
        for cy in (y, y + d - 1):
            land.fill_box((cx, cy, z), (cx + 1, cy + 1, z + h), B)
    land.set(x + w // 2, y, z + 1, G)
    land.set(x, y + d // 2, z + 1, G)
    for k in range(0, w // 2 + 2):
        land.fill_box((x - 1 + k, y - 1, z + h + k), (x + w + 1 - k, y + d + 1, z + h + k + 1), R)


def explorer():
    import creatures
    return creatures.explorer()


def mesh_land(land, name="land"):
    return land.to_blender(name)
