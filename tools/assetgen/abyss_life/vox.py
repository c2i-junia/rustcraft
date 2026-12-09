"""Voxel models built from primitives, turned into Blender meshes.

A model is a dense grid of voxels of side `vs` (in blocks) over a box in model space
(+X forward, +Y left, +Z up). Each voxel holds a palette index (0 = empty). Primitives
fill voxels whose centre falls inside a shape; `mesh()` emits the visible faces with
per-face colour, emission, translucency and roughness attributes read by `material()`.
"""
import math
import numpy as np

try:
    import bpy
except ImportError:  # the geometry part works outside Blender too
    bpy = None


def srgb(c):
    c = np.asarray(c, np.float32) / 255
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


class Model:
    def __init__(self, lo, hi, vs, seed=1):
        self.vs = vs
        self.lo = np.array(lo, np.float32)
        hi = np.array(hi, np.float32)
        self.shape = tuple(int(math.ceil(v)) for v in (hi - self.lo) / vs)
        self.m = np.zeros(self.shape, np.int16)
        ax = [self.lo[i] + (np.arange(self.shape[i]) + 0.5) * vs for i in range(3)]
        self.X, self.Y, self.Z = np.meshgrid(*ax, indexing="ij")
        self.pal = [None]   # index -> (rgb, emit, trans, rough, jitter)
        self.rng = np.random.default_rng(seed)

    # ----------------------------------------------------------- palette
    def color(self, rgb, emit=0.0, trans=0.0, rough=0.85, jitter=0.07):
        self.pal.append((tuple(rgb), emit, trans, rough, jitter))
        return len(self.pal) - 1

    # ----------------------------------------------------------- masks
    def _sub(self, lo, hi):
        """Slices of the voxels whose centres may lie in the box [lo, hi]."""
        a = np.floor((np.asarray(lo, np.float32) - self.lo) / self.vs).astype(int) - 1
        b = np.ceil((np.asarray(hi, np.float32) - self.lo) / self.vs).astype(int) + 1
        a = np.clip(a, 0, self.shape); b = np.clip(b, 0, self.shape)
        return tuple(slice(int(i), int(j)) for i, j in zip(a, b))

    def _full(self, sl, sub):
        m = np.zeros(self.shape, bool)
        m[sl] = sub
        return m

    def P(self):
        return self.X, self.Y, self.Z

    def ellipsoid(self, c, r, rot=None):
        rm = max(r)
        sl = self._sub(np.asarray(c) - rm, np.asarray(c) + rm)
        X, Y, Z = self.X[sl], self.Y[sl], self.Z[sl]
        dx, dy, dz = X - c[0], Y - c[1], Z - c[2]
        if rot is not None:
            R = np.asarray(rot, np.float32)
            dx, dy, dz = (R[0, 0] * dx + R[1, 0] * dy + R[2, 0] * dz,
                          R[0, 1] * dx + R[1, 1] * dy + R[2, 1] * dz,
                          R[0, 2] * dx + R[1, 2] * dy + R[2, 2] * dz)
        return self._full(sl, (dx / r[0]) ** 2 + (dy / r[1]) ** 2 + (dz / r[2]) ** 2 <= 1)

    def capsule(self, a, b, ra, rb=None):
        rb = ra if rb is None else rb
        a = np.asarray(a, np.float32); b = np.asarray(b, np.float32)
        ab = b - a
        rm = max(ra, rb)
        sl = self._sub(np.minimum(a, b) - rm, np.maximum(a, b) + rm)
        X, Y, Z = self.X[sl], self.Y[sl], self.Z[sl]
        L2 = float(ab @ ab) or 1e-6
        t = ((X - a[0]) * ab[0] + (Y - a[1]) * ab[1] + (Z - a[2]) * ab[2]) / L2
        t = np.clip(t, 0, 1)
        d2 = (X - a[0] - t * ab[0]) ** 2 + (Y - a[1] - t * ab[1]) ** 2 + (Z - a[2] - t * ab[2]) ** 2
        r = ra + (rb - ra) * t
        return self._full(sl, d2 <= r * r)

    def tube(self, pts, radii):
        m = np.zeros(self.shape, bool)
        for i in range(len(pts) - 1):
            m |= self.capsule(pts[i], pts[i + 1], radii[i], radii[i + 1])
        return m

    def tri(self, a, b, c, thick=None):
        """Voxels within thick/2 of the plane of triangle abc whose projection is inside it."""
        thick = self.vs * 1.05 if thick is None else thick
        a, b, c = (np.asarray(v, np.float32) for v in (a, b, c))
        n = np.cross(b - a, c - a)
        nn = np.linalg.norm(n)
        if nn < 1e-6:
            return np.zeros(self.shape, bool)
        n /= nn
        sl = self._sub(np.minimum(np.minimum(a, b), c) - thick, np.maximum(np.maximum(a, b), c) + thick)
        px, py, pz = self.X[sl] - a[0], self.Y[sl] - a[1], self.Z[sl] - a[2]
        d = px * n[0] + py * n[1] + pz * n[2]
        v0, v1 = b - a, c - a
        d00, d01, d11 = v0 @ v0, v0 @ v1, v1 @ v1
        den = d00 * d11 - d01 * d01
        d20 = px * v0[0] + py * v0[1] + pz * v0[2]
        d21 = px * v1[0] + py * v1[1] + pz * v1[2]
        v = (d11 * d20 - d01 * d21) / den
        w = (d00 * d21 - d01 * d20) / den
        u = 1 - v - w
        e = -0.02
        return self._full(sl, (np.abs(d) <= thick / 2) & (u >= e) & (v >= e) & (w >= e))

    def fan(self, pts, thick=None):
        m = np.zeros(self.shape, bool)
        for i in range(1, len(pts) - 1):
            m |= self.tri(pts[0], pts[i], pts[i + 1], thick)
        return m

    def strip(self, A, B, thick=None):
        """Membrane between two polylines of equal length."""
        m = np.zeros(self.shape, bool)
        for i in range(len(A) - 1):
            m |= self.tri(A[i], A[i + 1], B[i + 1], thick)
            m |= self.tri(A[i], B[i + 1], B[i], thick)
        return m

    def box(self, lo, hi):
        return ((self.X >= lo[0]) & (self.X <= hi[0]) & (self.Y >= lo[1]) & (self.Y <= hi[1])
                & (self.Z >= lo[2]) & (self.Z <= hi[2]))

    # ----------------------------------------------------------- writing
    def put(self, mask, idx, only_empty=False, only=None):
        if only_empty:
            mask = mask & (self.m == 0)
        if only is not None:
            mask = mask & np.isin(self.m, np.atleast_1d(only))
        self.m[mask] = idx

    def solid(self):
        return self.m > 0

    def mirror_y(self):
        """Copy the +Y half onto -Y (models are symmetric about Y = 0 when lo/hi are)."""
        ny = self.shape[1]
        half = self.m[:, ny // 2:, :]
        self.m[:, : ny - ny // 2, :] = np.maximum(self.m[:, : ny - ny // 2, :], half[:, ::-1, :][:, : ny - ny // 2, :])

    # ----------------------------------------------------------- faces
    def faces(self):
        """(verts (n,4,3), idx (n,), normal axis/sign) of the visible faces."""
        m = self.m
        pal_trans = np.array([0] + [p[2] for p in self.pal[1:]], np.float32)
        occ = m > 0
        opaque = occ & (pal_trans[m] < 0.5)
        out_v, out_i = [], []
        vs = self.vs
        for axis in range(3):
            for sign in (-1, 1):
                nb_m = np.zeros_like(m)
                sl_dst = [slice(None)] * 3
                sl_src = [slice(None)] * 3
                if sign == 1:
                    sl_dst[axis] = slice(0, -1); sl_src[axis] = slice(1, None)
                else:
                    sl_dst[axis] = slice(1, None); sl_src[axis] = slice(0, -1)
                nb_m[tuple(sl_dst)] = m[tuple(sl_src)]
                nb_opaque = (nb_m > 0) & (pal_trans[nb_m] < 0.5)
                # a face shows when the neighbour is empty, or is translucent and differs
                vis = occ & ~nb_opaque & ~((nb_m > 0) & (nb_m == m) & (pal_trans[m] >= 0.5))
                vis &= ~(opaque & nb_opaque)
                ijk = np.argwhere(vis)
                if not len(ijk):
                    continue
                base = self.lo + ijk * vs
                u = (axis + 1) % 3; v = (axis + 2) % 3
                o = base.copy()
                if sign == 1:
                    o[:, axis] += vs
                eu = np.zeros(3, np.float32); eu[u] = vs
                ev = np.zeros(3, np.float32); ev[v] = vs
                quad = np.stack([o, o + eu, o + eu + ev, o + ev], 1)
                if sign == -1:
                    quad = quad[:, ::-1]
                out_v.append(quad)
                out_i.append(m[vis])
        return np.concatenate(out_v), np.concatenate(out_i)

    def to_blender(self, name, mat=None):
        if not (self.m > 0).any():
            self.m[tuple(s // 2 for s in self.shape)] = 1 if len(self.pal) > 1 else 0
        verts, idx = self.faces()
        n = len(idx)
        me = bpy.data.meshes.new(name)
        vv = verts.reshape(-1, 3)
        me.vertices.add(len(vv)); me.vertices.foreach_set("co", vv.ravel())
        me.loops.add(n * 4); me.loops.foreach_set("vertex_index", np.arange(n * 4, dtype=np.int32))
        me.polygons.add(n); me.polygons.foreach_set("loop_start", np.arange(0, n * 4, 4, dtype=np.int32))
        me.update(calc_edges=True)
        # per-voxel jitter keyed on the voxel, so faces of one voxel agree
        cen = verts.mean(1)
        key = np.floor((cen - self.lo) / self.vs * 0.999).astype(np.int64)
        h = (key[:, 0] * 73856093) ^ (key[:, 1] * 19349663) ^ (key[:, 2] * 83492791)
        jit = ((h % 1000) / 1000.0).astype(np.float32) * 2 - 1
        col = np.zeros((n, 4), np.float32); col[:, 3] = 1
        emit = np.zeros(n, np.float32); trans = np.zeros(n, np.float32); rough = np.zeros(n, np.float32)
        for k in range(1, len(self.pal)):
            rgb, e, t, r, j = self.pal[k]
            sel = idx == k
            if not sel.any():
                continue
            c = srgb(rgb)[None, :] * (1 + j * jit[sel])[:, None]
            col[sel, :3] = c
            emit[sel] = e; trans[sel] = t; rough[sel] = r
        for nm, data, kind in (("col", col, "FLOAT_COLOR"), ("emit", emit, "FLOAT"),
                               ("trans", trans, "FLOAT"), ("rough", rough, "FLOAT")):
            a = me.attributes.new(nm, kind, "FACE")
            a.data.foreach_set("color" if kind == "FLOAT_COLOR" else "value", data.ravel())
        ob = bpy.data.objects.new(name, me)
        bpy.context.scene.collection.objects.link(ob)
        ob.data.materials.append(mat or material())
        return ob


_MAT = None


def material():
    """Principled from the face attributes, mixed toward a translucent film by `trans`."""
    global _MAT
    if _MAT is not None and _MAT.name in bpy.data.materials:
        return _MAT
    m = bpy.data.materials.new("creature")
    m.use_nodes = True
    nt = m.node_tree
    for nd in list(nt.nodes):
        nt.nodes.remove(nd)
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    col = nt.nodes.new("ShaderNodeAttribute"); col.attribute_name = "col"
    em = nt.nodes.new("ShaderNodeAttribute"); em.attribute_name = "emit"
    tr = nt.nodes.new("ShaderNodeAttribute"); tr.attribute_name = "trans"
    ro = nt.nodes.new("ShaderNodeAttribute"); ro.attribute_name = "rough"
    nt.links.new(col.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(col.outputs["Color"], bsdf.inputs["Emission Color"])
    nt.links.new(em.outputs["Fac"], bsdf.inputs["Emission Strength"])
    nt.links.new(ro.outputs["Fac"], bsdf.inputs["Roughness"])
    tl = nt.nodes.new("ShaderNodeBsdfTranslucent")
    nt.links.new(col.outputs["Color"], tl.inputs["Color"])
    tp = nt.nodes.new("ShaderNodeBsdfTransparent")
    emn = nt.nodes.new("ShaderNodeEmission")
    nt.links.new(col.outputs["Color"], emn.inputs["Color"])
    nt.links.new(em.outputs["Fac"], emn.inputs["Strength"])
    film = nt.nodes.new("ShaderNodeMixShader")
    film.inputs[0].default_value = 0.45
    nt.links.new(tl.outputs[0], film.inputs[1]); nt.links.new(tp.outputs[0], film.inputs[2])
    film2 = nt.nodes.new("ShaderNodeAddShader")
    nt.links.new(film.outputs[0], film2.inputs[0]); nt.links.new(emn.outputs[0], film2.inputs[1])
    mix = nt.nodes.new("ShaderNodeMixShader")
    nt.links.new(tr.outputs["Fac"], mix.inputs[0])
    nt.links.new(bsdf.outputs[0], mix.inputs[1]); nt.links.new(film2.outputs[0], mix.inputs[2])
    nt.links.new(mix.outputs[0], out.inputs["Surface"])
    _MAT = m
    return m


def place(ob, loc, yaw=0.0, pitch=0.0, roll=0.0, scale=1.0):
    """Model +X forward: yaw turns it about Z (radians, 0 = facing +X)."""
    ob.location = loc
    ob.rotation_mode = "ZYX"
    ob.rotation_euler = (roll, -pitch, yaw)
    ob.scale = (scale, scale, scale)
    return ob
