"""Builds the creatures of the precipice of the Abyss pack, assets/models/animated/<Name>.glb, voxel
by voxel in Blender: the Strata Wyvern (AbyssWyvern), la Vieille, its matriarch (AbyssMatriarch),
the Rock Swift (AbyssSwift) and the Parasol (AbyssParasol). Their shapes are those of the
vision's concept models (`tools/assetgen/abyss_life/creatures.py`: `vouivre`, `vouivre(old=True)`,
`piqueroc`, `ombrelle`), drawn with its primitives (`abyss_life/vox.py`) and cut into rigid parts
with pivots, which `generate_hostiles.py` turns into meshes over one palette (colours marked `*`
glow). Unlike the hostiles' parts, these hang from each other (a wing's outer half from its inner
half, a tail's tip from its root), so that a wing folds and a tail sways; a clip key may also
scale a part (the parasol's bell pulses).

Under the Veil, each built by a module of its own in `abyss_creatures/`: the Garden Tortoise
(AbyssTortoise, voxel 1/6), the Weaver (AbyssWeaver, voxel 1/10), the Root Prowler (AbyssProwler,
voxel 1/14), whose legs are set on the ground by a little two-joint solver, and, in the Veil, the
Mist Snatcher (AbyssSnatcher, voxel 1/8), a mass of fog with six tendrils of three parts, and the
Veil Serpent (AbyssSerpent, voxel 1/3), 36 long, a chain of segments each hanging from the one ahead.

Each creature has a voxel size of its own, so that one unit of the model is one block: the
wyvern 1/5, la Vieille 1/4, the parasol 1/8, the swift 1/16. They face -Y in Blender (+Z in
glTF); their origin is the bottom of their box in the game, whose centre their body is on (their
`lift` is 0): the boxes are smaller than the wings on purpose. Clips Attack, Idle and Walk, at
24 fps; the client pitches and banks a flyer along its flight, so no flying clip bakes a pitch in
(a perched wyvern, still, rears up on its wrists). Faces of one plane and colour are merged into
polygons. All are our own designs.

`--render DIR` draws each creature over its box (pink) against the sky, from the front, the side,
above and below, and its clips at their most turned frame and their middle; a perched one on a
floor at the bottom of its box. A long one (`LONG`, the serpent) is drawn whole in wide pictures,
its head up close and against white fog, and its clips' frames from above and the side.

Usage:
  blender -b --factory-startup -t 16 --python tools/assetgen/generate_abyss_creatures.py -- [Name ...]
  blender -b --factory-startup -t 16 --python tools/assetgen/generate_abyss_creatures.py -- --render DIR [Name ...]
"""

import colorsys
import math
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Vector

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "abyss_life"))
import generate_hostiles as h  # noqa: E402
from creatures import lerp, spline  # noqa: E402
from vox import Model  # noqa: E402
from abyss_creatures.prowler import clips_prowler, prowler  # noqa: E402
from abyss_creatures.snatcher import clips_snatcher, snatcher  # noqa: E402
from abyss_creatures import serpent as serpent_mod  # noqa: E402
from abyss_creatures import tortoise as tortoise_mod  # noqa: E402
from abyss_creatures import weaver as weaver_mod  # noqa: E402

PI = math.pi
FPS = h.FPS


# ------------------------------------------------------------------ sculpting into parts

def shades(colour, jitter=0.06, n=3):
    """`colour` and its lighter and darker variants, as the vision's per-voxel jitter."""
    glow = colour.startswith("*")
    r, g, b = (c / 255 for c in bytes.fromhex(colour.lstrip("*#")))
    hh, ll, ss = colorsys.rgb_to_hls(r, g, b)
    out = []
    for f in np.linspace(-jitter, jitter, n):
        rr, gg, bb = colorsys.hls_to_rgb(hh, min(1.0, max(0.0, ll * (1 + f))), ss)
        out.append(("*" if glow else "") + "#%02x%02x%02x" % tuple(round(c * 255) for c in (rr, gg, bb)))
    return out


class Sculpt:
    """A grid of voxels in the vision's model space (+X forward, +Y left, +Z up, in blocks),
    each owned by one part and of one colour. The vision's primitives (`Model`) make the masks;
    `put` gives the voxels of a mask to a part."""

    def __init__(self, lo, hi, vs, seed):
        self.vs = vs
        lo = [math.floor(v / vs) * vs for v in lo]
        self.M = Model(lo, hi, vs, seed)
        self.cell0 = np.round(np.asarray(lo) / vs).astype(int)
        self.owner = np.full(self.M.shape, -1, np.int16)
        self.colour = np.zeros(self.M.shape, np.int16)
        self.rng = np.random.default_rng(seed)
        self.names, self.pivots, self.parents, self.palette = [], {}, {}, []

    def part(self, name, pivot, parent=None):
        """A part turning about `pivot` (model space), hanging from `parent`."""
        self.names.append(name)
        self.pivots[name] = tuple(float(v) for v in pivot)
        self.parents[name] = parent
        return name

    def capsule(self, a, b, ra, rb=None):
        """The vision's capsule, never thinner than a line of voxels, so that a thin horn or
        finger has no gap."""
        rb = ra if rb is None else rb
        return self.M.capsule(a, b, max(ra, 0.62 * self.vs), max(rb, 0.62 * self.vs))

    def tube(self, pts, radii):
        m = np.zeros(self.M.shape, bool)
        for i in range(len(pts) - 1):
            m |= self.capsule(pts[i], pts[i + 1], radii[i], radii[i + 1])
        return m

    def line(self, pts):
        """A path of single voxels along the polyline `pts`, each touching the next by a face:
        a thread as thin as the grid allows."""
        m = np.zeros(self.M.shape, bool)
        last = None
        for a, b in zip(pts, pts[1:]):
            a, b = np.asarray(a, float), np.asarray(b, float)
            for t in np.linspace(0, 1, int(np.linalg.norm(b - a) / self.vs * 3) + 2):
                cell = np.floor((a + (b - a) * t - self.M.lo) / self.vs).astype(int)
                if last is not None:
                    for axis in range(3):  # step one axis at a time
                        if cell[axis] != last[axis]:
                            last = last.copy()
                            last[axis] = cell[axis]
                            m[tuple(last)] = True
                last = cell
                m[tuple(cell)] = True
        return m

    def _colour(self, colour):
        if colour not in self.palette:
            self.palette.append(colour)
        return self.palette.index(colour)

    def put(self, part, mask, colour, over=False, of=None):
        """The voxels of `mask` (left as they are when another part has them, unless `over`;
        only those of the parts `of`, when given) go to `part`, each of a colour of `colour`
        (a colour, or a list a voxel picks from at random)."""
        if of is not None:
            mask = mask & np.isin(self.owner, [self.names.index(p) for p in of])
        elif not over:
            mask = mask & (self.owner < 0)
        ids = np.array([self._colour(c) for c in ([colour] if isinstance(colour, str) else colour)])
        self.owner[mask] = self.names.index(part)
        self.colour[mask] = ids[self.rng.integers(len(ids), size=int(mask.sum()))]

    def paint(self, mask, colour, of=None):
        """Recolours the voxels of `mask` that parts already have (of the parts `of`)."""
        mask = mask & (self.owner >= 0)
        if of is not None:
            mask &= np.isin(self.owner, [self.names.index(p) for p in of])
        ids = np.array([self._colour(c) for c in ([colour] if isinstance(colour, str) else colour)])
        self.colour[mask] = ids[self.rng.integers(len(ids), size=int(mask.sum()))]

    def rig(self):
        """The parts as the hostiles' cells, {(i, j, k): colour} on the grid of Blender (facing
        -Y: the model's +X is Blender's -Y, its +Y Blender's +X), their pivots in cells, and
        their parents."""
        parts = {n: {} for n in self.names}
        for a, b, c in np.argwhere(self.owner >= 0):
            x, y, z = self.cell0 + (a, b, c)
            parts[self.names[self.owner[a, b, c]]][(int(y), int(-x - 1), int(z))] = self.palette[self.colour[a, b, c]]
        pivots = {n: (p[1] / self.vs, -p[0] / self.vs, p[2] / self.vs) for n, p in self.pivots.items()}
        empty = [n for n, cells in parts.items() if not cells]
        assert not empty, f"parts with no voxel: {empty}"
        return parts, pivots, dict(self.parents)


# ------------------------------------------------------------------ the wyverns

def wyvern(old=False):
    """The Strata Wyvern, after the vision's `vouivre`: a long banded body whose back takes the
    colours of the cliff's strata, a pale belly, rose membranes with amber tips, amber eyes, two
    pairs of swept horns and a diamond rudder at the end of its long tail; drawn gliding, its
    wings held out. `old` makes la Vieille: half as big again, greyer, moss and ferns on her back,
    her horns longer, her left wing torn."""
    K = 19 / 12.6 if old else 13 / 12.6  # wingspan 19 or 13 (the vision's is 12.6)
    vs = 1 / 4 if old else 1 / 5
    # the model is moved so that the middle of the body, under the wings (the vision's x = -0.4),
    # is over the origin, and the body's axis at the middle of the box's height (1.4 or 1.8)
    rise = (0.9 if old else 0.7) - 0.25 * K
    ahead = 0.4 * K
    sc = Sculpt((-8.6 * K + ahead, -6.6 * K, -2.0 * K + rise), (5.9 * K + ahead, 6.6 * K, 2.8 * K + rise), vs, 23 if old else 3)
    M = sc.M

    def P(*v):
        return np.array([v[0] * K + ahead, v[1] * K, v[2] * K + rise], np.float32)

    if old:
        bands = ["#c8bca4", "#9c7a58", "#6e6c6a", "#b4a080"]
        belly, memb, memb2 = "#d4c8b8", "#b87868", "#c89868"
    else:
        bands = ["#e2d2ac", "#b07a46", "#706c68", "#c8a878"]
        belly, memb, memb2 = "#e8d6c4", "#d68068", "#eca85c"
    bands = [shades(c) for c in bands]
    belly, memb, memb2 = shades(belly, 0.05), shades(memb, 0.08), shades(memb2, 0.08)
    dark, bone, horn = shades("#4a403c", 0.05), shades("#786050", 0.04), shades("#ece2cc", 0.04)
    plate, moss = shades("#a8703e"), shades("#56823a", 0.12)
    eye = "*#ffba3c"

    spine = [P(*p) for p in ((-8.0, 0, 0.5), (-6.0, 0, 0.1), (-4.0, 0, -0.1), (-2.0, 0, 0.0), (-0.4, 0, 0.1),
                             (0.9, 0, 0.3), (1.9, 0, 0.75), (2.8, 0, 1.0), (3.4, 0, 1.0))]
    S = spline(spine, 40)
    rad = K * np.interp(np.linspace(0, 1, 40), [0, 0.25, 0.5, 0.64, 0.74, 0.86, 1.0],
                        [0.13, 0.24, 0.5, 0.72, 0.62, 0.34, 0.33])
    sh = S[29] + np.array([0, 0, 0.3 * K])
    hip = S[17]

    sc.part("body", S[22])
    sc.part("head", S[31], "body")
    sc.part("tail1", S[14], "body")
    sc.part("tail2", S[9], "tail1")
    sc.part("tail3", S[4], "tail2")

    # a neck a little longer than the vision's, for a finer line against the sky
    neck = [S[-1], P(3.95, 0, 1.12), P(4.4, 0, 1.18)]
    # the head: a long wedge with a jaw, eyes, two pairs of swept horns
    c0 = neck[-1].copy()
    fwd = neck[-1] - neck[-2]
    fwd /= np.linalg.norm(fwd)
    up = np.array([-fwd[2], 0, fwd[0]])
    long = 1.35 if old else 1.0
    for s in (1, -1):
        e = c0 + (fwd * 0.45 + up * 0.17 + np.array([0, s * 0.27, 0])) * K
        sc.put("head", M.ellipsoid(e, (0.13 * K, 0.09 * K, 0.1 * K)), eye)
        h0 = c0 + (up * 0.3 + np.array([0, s * 0.18, 0])) * K
        sc.put("head", sc.tube([h0, h0 + (-fwd * 0.6 + up * 0.35 + np.array([0, s * 0.2, 0])) * K * long,
                               h0 + (-fwd * 1.3 + up * 0.45 + np.array([0, s * 0.32, 0])) * K * long],
                              [0.12 * K, 0.08 * K, 0.045 * K]), horn)
        h1 = c0 + (np.array([0, s * 0.3, 0]) - fwd * 0.1) * K
        sc.put("head", sc.tube([h1, h1 + (-fwd * 0.6 + np.array([0, s * 0.35, 0]) - up * 0.1) * K * long,
                               h1 + (-fwd * 1.0 + np.array([0, s * 0.5, 0]) + up * 0.1) * K * long],
                              [0.08 * K, 0.05 * K, 0.035 * K]), horn)
    sc.put("head", sc.capsule(c0, c0 + (fwd * 1.15 - up * 0.05) * K, 0.36 * K, 0.17 * K), bands[0])
    sc.put("head", sc.capsule(c0 - up * 0.2 * K, c0 + (fwd * 1.05 - up * 0.25) * K, 0.25 * K, 0.12 * K), belly)
    sc.put("head", sc.tube(neck, [rad[-1], 0.3 * K, 0.3 * K]) & (M.Z > np.interp(M.X, [n[0] for n in neck], [n[2] for n in neck]) - 0.05 * K), bands[0])
    sc.put("head", sc.tube(neck, [rad[-1], 0.3 * K, 0.3 * K]), belly)

    # the body: belly below, the bands of the strata on its upper half
    upper = M.Z > np.interp(M.X, S[:, 0], S[:, 2]) - np.interp(M.X, S[:, 0], rad) * 0.15
    band = np.floor((M.X + 0.25 * M.Z) / (0.55 * K)).astype(int) % 4
    for name, a, b in (("head", 31, 39), ("body", 14, 31), ("tail1", 9, 14), ("tail2", 4, 9), ("tail3", 0, 4)):
        tube = sc.tube(S[a:b + 1], rad[a:b + 1])
        for k in range(4):
            sc.put(name, tube & upper & (band == k), bands[k])
        sc.put(name, tube, belly)
    # dorsal plates along the spine, tallest over the shoulders
    for i in range(6, 33, 2):
        p, r = S[i], rad[i]
        tall = (0.18 + 0.45 * math.exp(-((i - 26) / 9) ** 2)) * K
        a = p + np.array([0.22 * K, 0, r * 0.7])
        b = p + np.array([-0.3 * K, 0, r * 0.7])
        c = p + np.array([-0.15 * K, 0, r + tall])
        name = "body" if i >= 14 else "tail1" if i >= 9 else "tail2" if i >= 4 else "tail3"
        sc.put(name, M.tri(a, b, c, vs * 1.1), plate)
    # the tail's rudder: a diamond kite
    t0 = S[0]
    for s in (1, -1):
        sc.put("tail3", M.fan([t0 + np.array([0.9, 0, 0]) * K, t0 + np.array([0.2, s * 0.7, 0.05]) * K,
                               t0 + np.array([-0.9, 0, 0]) * K]), memb2)

    # wings, each in two halves: the arm with the membrane to the body, and the hand
    for s, side in ((1, "L"), (-1, "R")):
        J = dict(sh=(sh[0], s * 0.55 * K, sh[2]), el=P(0.3, s * 2.6, 1.15), wr=P(0.9, s * 4.1, 1.35),
                 f=[P(0.1, s * 6.1, 1.25), P(-1.3, s * 5.7, 1.0), P(-2.6, s * 4.4, 0.75), P(-3.0, s * 2.6, 0.5)],
                 hip=(hip[0], s * 0.5 * K, hip[2] + 0.1 * K))
        inner = sc.part(f"wing_{side}", J["sh"], "body")
        outer = sc.part(f"hand_{side}", J["wr"], inner)
        leg = sc.part(f"leg_{side}", J["hip"], "body")
        F, wr = J["f"], J["wr"]
        sc.put(inner, sc.tube([J["sh"], J["el"], wr], [0.2 * K, 0.15 * K, 0.11 * K]), bone)
        sc.put(inner, sc.capsule(wr, F[-1], 0.08 * K, 0.03 * K), bone)
        for f in F[:-1]:
            sc.put(outer, sc.capsule(wr, f, 0.08 * K, 0.035 * K), bone)
        far = np.hypot(M.Y, (M.X - ahead) * 0.6) > 4.3 * K
        # the hand's membrane, finger to finger, scalloped
        hand = np.zeros(M.shape, bool)
        for k in range(len(F) - 1):
            mid = lerp(lerp(F[k], F[k + 1], 0.5), wr, 0.22)
            hand |= M.tri(wr, F[k], mid) | M.tri(wr, mid, F[k + 1])
        # the arm's: shoulder to elbow to wrist, then back to the last finger and the hip
        arm = M.fan([J["sh"], J["el"], wr]) | M.fan([J["sh"], wr, F[-1], J["hip"]])
        mid = lerp(lerp(F[-1], J["hip"], 0.5), wr, 0.15)
        arm |= M.tri(wr, F[-1], mid) | M.tri(wr, mid, J["hip"])
        if old and side == "L":
            # la Vieille's torn wing: a rent from the trailing edge between two fingers, and holes
            tear = sc.tube([lerp(F[1], F[2], 0.5), lerp(lerp(F[1], F[2], 0.5), wr, 0.45)], [0.55 * K, 0.12 * K])
            hand &= ~tear
            for hole in ((-0.4, 4.9), (-1.9, 3.6), (0.4, 5.3)):
                hand &= ~M.ellipsoid(P(hole[0], hole[1], 1.0), (0.3 * K, 0.22 * K, 2.0 * K))
            arm &= ~M.ellipsoid(P(-2.0, 2.3, 0.6), (0.4 * K, 0.25 * K, 2.0 * K))
        sc.put(outer, hand & far, memb2)
        sc.put(outer, hand, memb)
        sc.put(inner, arm & far, memb2)
        sc.put(inner, arm, memb)
        # the legs, tucked back in flight, the talons dark
        hp = np.array(J["hip"])
        kn = hp + np.array([-0.3, s * 0.2, -0.7]) * K
        ft = hp + np.array([-1.3, s * 0.1, -0.8]) * K
        for t in (ft + np.array([-0.5, s * 0.15, -0.1]) * K, ft + np.array([-0.45, s * -0.1, -0.05]) * K,
                  ft + np.array([-0.4, s * 0.3, 0.0]) * K):
            sc.put(leg, sc.capsule(ft, t, 0.09 * K, 0.05 * K), dark)
        sc.put(leg, sc.tube([hp, kn, ft], [0.32 * K, 0.2 * K, 0.13 * K]), bands[1])

    if old:
        # moss on her back, and little ferns in it
        backs = ["body", "head", "tail1", "tail2"]
        top = (M.Z > np.interp(M.X, S[:, 0], S[:, 2]) + 0.2 * K) & (sc.rng.random(M.shape) < 0.5)
        sc.paint(top & (M.X > S[9][0]) & (M.X < S[33][0]), moss, of=backs)
        for x, y in ((-1.5, 0.25), (-0.3, -0.3), (0.9, 0.2), (-2.0, -0.15), (1.6, -0.25)):
            base = P(x, y, 0)
            z0 = np.interp(base[0], S[:, 0], S[:, 2]) + np.interp(base[0], S[:, 0], rad) * 0.9
            b = np.array([base[0], base[1], z0])
            for d in ((0.25, 0.2), (-0.2, 0.25), (0.05, -0.3)):
                sc.put("body", sc.capsule(b, b + np.array([d[0], d[1], 0.45]) * K, 0.07 * K, 0.04 * K), moss)
    return sc


def clips_wyvern(slow=1.0, perch=10.3):
    """Walk: a glide, wings held out with a slow wave through them, a beat every 2 s, the tail
    swaying; Idle: perched, wings folded along the flanks, the body up on its legs, the head
    turning; Attack: a dive, wings swept back, claws thrown forward. `slow` stretches them all;
    `perch` is how far it rises onto its wrists and legs when perched, in voxels."""
    def f(n):
        return round(n * slow)

    L = f(96)  # 4 s: two beats

    def both(clip, part, keyframes):
        """Keys `part`_L and, mirrored (its turns about Y and Z the other way), `part`_R."""
        clip[f"{part}_L"] = keyframes
        clip[f"{part}_R"] = [(fr, off and (-off[0], off[1], off[2]), rot and (rot[0], -rot[1], -rot[2]))
                             for fr, off, rot in keyframes]

    walk = {
        "body": [(fr, (0, 0, 0.6 * math.sin(2 * PI * fr / (L / 2))), None) for fr in range(0, L + 1, f(6))],
        "head": h.swing(5, period=L, frames=L, axis=2, steps=8),
        "tail1": h.swing(7, period=L, frames=L, axis=2, steps=8),
        "tail2": h.swing(10, period=L, frames=L, axis=2, steps=8, phase=-0.9),
        "tail3": h.swing(14, period=L, frames=L, axis=2, steps=8, phase=-1.8),
    }
    # a beat at the start of each half: up, a hard stroke down, and the glide again
    beat = []
    for start in (0, L // 2):
        beat += [(start, None, (0, 0, 0)), (start + f(7), None, (0, -28, 0)), (start + f(16), None, (0, 26, 6)),
                 (start + f(26), None, (0, 2, 0))]
    beat += [(L // 2 - f(4), None, (0, 0, 0)), (L - f(4), None, (0, 0, 0)), (L, None, (0, 0, 0))]
    beat.sort(key=lambda k: k[0])
    both(walk, "wing", beat)
    hand = []
    for start in (0, L // 2):
        hand += [(start, None, (0, 0, 0)), (start + f(9), None, (0, -20, 0)), (start + f(18), None, (0, 22, 4)),
                 (start + f(28), None, (0, 0, 0))]
    hand += [(L // 2 - f(4), None, (0, 0, 0)), (L - f(4), None, (0, 0, 0)), (L, None, (0, 0, 0))]
    hand.sort(key=lambda k: k[0])
    both(walk, "hand", hand)
    both(walk, "leg", [(0, None, (6, 0, 0)), (L, None, (6, 0, 0))])

    # perched as the vision's: the body reared a little, standing on its wrists as on front feet,
    # the wings hanging folded along the flanks, the hands folded up along the arms, the legs
    # under the hips; it rises off the bottom of its box onto them, and looks about
    I = f(120)
    held = lambda rot: [(0, None, rot), (I, None, rot)]
    idle = {"body": [(0, (0, 0, perch), (-17, 0, 0)), (I // 2, (0, 0, perch + 0.25), (-18, 0, 0)), (I, (0, 0, perch), (-17, 0, 0))],
            "head": [(0, None, (14, 0, 0)), (f(20), None, (14, 0, 34)), (f(44), None, (14, 0, 34)), (f(64), None, (8, 0, -30)),
                     (f(92), None, (8, 0, -30)), (I, None, (14, 0, 0))],
            "tail1": held((-8, 0, 8)), "tail2": held((10, 0, 14)), "tail3": held((10, 0, 20))}
    both(idle, "wing", held((0, 70, 14)))
    both(idle, "hand", held((0, -168, 35)))
    both(idle, "leg", held((-48, 0, 0)))

    # the dive: the arms raised in a steep V, the hands swept back along the tail, the claws
    # thrown forward; a shudder runs through the wings
    A = f(24)
    attack = {"head": [(0, None, (-6, 0, 0)), (A, None, (-6, 0, 0))],
              "tail1": [(0, None, (0, 0, 0)), (A // 2, None, (0, 0, 4)), (A, None, (0, 0, 0))],
              "tail2": [(0, None, (0, 0, 0)), (A // 2, None, (0, 0, 8)), (A, None, (0, 0, 0))],
              "tail3": [(0, None, (0, 0, 0)), (A // 2, None, (0, 0, 12)), (A, None, (0, 0, 0))]}
    both(attack, "wing", [(0, None, (0, -38, 10)), (A // 4, None, (0, -42, 12)), (A // 2, None, (0, -38, 10)),
                          (3 * A // 4, None, (0, -42, 12)), (A, None, (0, -38, 10))])
    both(attack, "hand", [(0, None, (0, 30, 72)), (A // 2, None, (0, 34, 76)), (A, None, (0, 30, 72))])
    both(attack, "leg", [(0, None, (-120, 0, 0)), (A // 3, None, (-140, 0, 0)), (2 * A // 3, None, (-110, 0, 0)),
                         (A, None, (-120, 0, 0))])
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ the swift

def swift():
    """The Rock Swift, after the vision's `piqueroc`: a dark cigar of a bird with long scythe
    wings, a forked tail, a rufous beak and a pale throat that glows; its wings span 0.9."""
    vs = 1 / 16
    K = 0.72
    rise = 0.15 - 0.05 * K
    sc = Sculpt((-0.6 * K, -0.75 * K, -0.15 * K + rise), (0.45 * K, 0.75 * K, 0.3 * K + rise), vs, 17)
    M = sc.M

    def P(x, y, z):
        return np.array([x * K, y * K, z * K + rise], np.float32)

    dark, wingc = shades("#28262c", 0.08), shades("#34323a", 0.08)
    throat, beak, eye = "*#f0e6d2", "#b45a32", "#0a0a0c"
    sc.part("body", P(0, 0, 0.05))
    sc.put("body", M.ellipsoid(P(0.35, 0, 0.05), (0.045, 0.05, 0.6 * vs)), beak)
    sc.put("body", M.ellipsoid(P(0.2, 0, 0.0), (0.09, 0.07, 0.05)), throat)
    sc.put("body", sc.capsule(P(-0.3, 0, 0.05), P(0.25, 0, 0.06), 0.07, 0.1), dark)
    sc.paint(M.ellipsoid(P(0.25, 0.11, 0.1), (0.03, 0.025, 0.04)) | M.ellipsoid(P(0.25, -0.11, 0.1), (0.03, 0.025, 0.04)), eye)
    sc.part("tail", P(-0.28, 0, 0.05), "body")
    for s in (1, -1):  # the fork
        sc.put("tail", sc.capsule(P(-0.3, 0, 0.05), P(-0.58, s * 0.16, 0.05), 0.03), dark)
    for s, side in ((1, "L"), (-1, "R")):
        inner = sc.part(f"wing_{side}", P(0.05, s * 0.06, 0.08), "body")
        outer = sc.part(f"hand_{side}", P(0.0, s * 0.25, 0.1), inner)
        # a scythe: the leading edge bowed forward, the tip swept far back
        # (flat, on a plane of voxel centres, so that it is one voxel thick and has no gap)
        z = (0.15625 - rise) / K
        edge = [P(0.13, s * 0.05, z), P(0.1, s * 0.24, z), P(-0.02, s * 0.42, z), P(-0.26, s * 0.58, z),
                P(-0.16, s * 0.42, z), P(-0.1, s * 0.24, z), P(-0.1, s * 0.05, z)]
        wing = M.fan(edge, vs) | sc.line(edge[:4])
        sc.put(inner, wing & (np.abs(M.Y) < 0.25 * K), wingc)
        sc.put(outer, wing, wingc)
    return sc


def clips_swift():
    """Walk and Attack: fast beats (6 a second) with a short glide; Idle: the wings folded back
    along the tail."""
    def beats(n, frames, amp):
        out = []
        for k in range(n):
            s = 4 * k
            out += [(s, None, (0, -amp, 0)), (s + 2, None, (0, amp, 0))]
        out += [(4 * n, None, (0, -amp * 0.2, 0)), (frames, None, (0, -amp * 0.2, 0))]
        return out

    def both(clip, part, keyframes):
        clip[f"{part}_L"] = keyframes
        clip[f"{part}_R"] = [(fr, None, rot and (rot[0], -rot[1], -rot[2])) for fr, _, rot in keyframes]

    walk = {"body": [(0, (0, 0, 0), None), (12, (0, 0, 0.8), None), (24, (0, 0, 0), None)],
            "tail": h.swing(8, period=24, frames=24, axis=2)}
    both(walk, "wing", beats(4, 24, 30))
    both(walk, "hand", beats(4, 24, 18))
    attack = {"tail": h.swing(10, period=8, frames=8, axis=2, steps=4)}
    both(attack, "wing", beats(2, 8, 34))
    both(attack, "hand", beats(2, 8, 20))
    idle = {"tail": [(0, None, (0, 0, 0)), (24, None, (0, 0, 6)), (48, None, (0, 0, 0))]}
    both(idle, "wing", [(0, None, (0, 0, 62)), (48, None, (0, 0, 62))])
    both(idle, "hand", [(0, None, (0, 0, 18)), (48, None, (0, 0, 18))])
    return {"Attack": attack, "Idle": idle, "Walk": walk}


# ------------------------------------------------------------------ the parasol

N_THREADS = 8
N_ARMS = 4


def parasol():
    """The Parasol, after the vision's `ombrelle`: a lobed bell 2.4 across, glowing pale blue, a
    warm heart and an amber rim of lights; eight pale threads (each in two parts, so that it
    trails in a curve) and four pink arms hang 2 to 3 blocks under it."""
    vs = 1 / 8
    r = 1.12  # with its lobes and rim lights, about 2.4 across
    rise = 0.1
    sc = Sculpt((-r - 0.4, -r - 0.4, -3.2 + rise), (r + 0.4, r + 0.4, 1.2 + rise), vs, 7)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z - rise
    bell, inner = shades("*#5c8ea4", 0.1), shades("*#ffd9a8", 0.05)
    rim, thread, arm = "*#ffaa3c", shades("#b8cad8", 0.06), shades("#d8a4b4", 0.08)

    sc.part("bell", (0, 0, rise))
    R = np.hypot(X, Y)
    ang = np.arctan2(Y, X)
    shell = (R / r) ** 2 + (Z / (r * 0.85)) ** 2
    lobe = 1 + 0.06 * np.cos(8 * ang)
    sc.put("bell", (np.abs(R - r * 0.98) < vs * 1.2) & (np.abs(Z) < vs * 1.0) & (np.cos(16 * ang) > 0.3), rim)
    # the bell is solid (no film shows through a voxel), its warm heart glowing from below
    sc.put("bell", (R < r * 0.42) & (Z >= -0.05) & (Z < 0.1), inner)
    sc.put("bell", (shell <= lobe) & (Z >= -0.05), bell)

    rng = np.random.default_rng(7)
    for k in range(N_THREADS):
        a = 2 * np.pi * k / N_THREADS + rng.uniform(-0.12, 0.12)
        ph = rng.uniform(0, 6)
        length = rng.uniform(2.5, 3.0)

        def at(t):
            return (np.cos(a) * r * (0.9 - 0.04 * t) + 0.12 * np.sin(t * 1.3 + ph),
                    np.sin(a) * r * (0.9 - 0.04 * t) + 0.12 * np.cos(t * 1.1 + ph), -t + rise)

        top = sc.part(f"thread{k}", at(0))
        tip = sc.part(f"thread{k}_tip", at(length / 2), top)
        sc.put(top, sc.line([at(t) for t in np.linspace(0, length / 2, 8)]), thread)
        sc.put(tip, sc.line([at(t) for t in np.linspace(length / 2, length, 8)]), thread)
    for k in range(N_ARMS):
        a = 2 * np.pi * k / N_ARMS + 0.4

        def at(t):
            return (np.cos(a) * 0.3 * (1 + t * 0.1) + 0.15 * np.sin(t * 2 + k),
                    np.sin(a) * 0.3 * (1 + t * 0.1), -t + rise)

        sc.part(f"arm{k}", at(0))
        sc.put(f"arm{k}", sc.tube([at(t) for t in np.linspace(0, 2.2, 10)], list(np.linspace(0.16, 0.0, 10))), arm)
    return sc


def clips_parasol():
    """The bell pulses (it widens and flattens, then shuts and draws up), the threads and arms
    trail after it; Walk at 2 s a pulse, Idle slower, Attack quicker."""
    def clip(L):
        out = {"bell": [(0, (0, 0, 0), None, (1, 1, 1)), (L * 3 // 10, (0, 0, -0.5), None, (1.1, 1.1, 0.86)),
                        (L * 6 // 10, (0, 0, 1.0), None, (0.92, 0.92, 1.1)), (L, (0, 0, 0), None, (1, 1, 1))]}
        for k in range(N_THREADS):
            ph = 2 * PI * k / N_THREADS
            out[f"thread{k}"] = [(fr, (0, 0, 1.0 * math.sin(2 * PI * (fr - L * 0.25) / L) * 0.8),
                                  (6 * math.sin(2 * PI * fr / L + ph), 6 * math.cos(2 * PI * fr / L + ph), 0))
                                 for fr in range(0, L + 1, max(1, L // 8))]
            out[f"thread{k}_tip"] = [(fr, None, (12 * math.sin(2 * PI * fr / L + ph - 1.2), 12 * math.cos(2 * PI * fr / L + ph - 1.2), 0))
                                     for fr in range(0, L + 1, max(1, L // 8))]
        for k in range(N_ARMS):
            ph = 2 * PI * k / N_ARMS
            out[f"arm{k}"] = [(fr, (0, 0, 1.0 * math.sin(2 * PI * (fr - L * 0.2) / L) * 0.8),
                               (5 * math.sin(2 * PI * fr / L + ph), 5 * math.cos(2 * PI * fr / L + ph), 0))
                              for fr in range(0, L + 1, max(1, L // 8))]
        return out

    return {"Attack": clip(24), "Idle": clip(72), "Walk": clip(48)}


# ------------------------------------------------------------------ building and exporting

# name in the game: builder, clips, the height its body is centred on (half its box's)
CREATURES = {
    "AbyssWyvern": (lambda: wyvern(), clips_wyvern, 0.7),
    "AbyssMatriarch": (lambda: wyvern(old=True), lambda: clips_wyvern(slow=1.3, perch=12.3), 0.9),
    "AbyssSwift": (swift, clips_swift, 0.15),
    "AbyssParasol": (parasol, clips_parasol, 0.6),
    "AbyssProwler": (prowler, clips_prowler, 0.55),
    "AbyssSnatcher": (snatcher, clips_snatcher, 0.8),
    "AbyssSerpent": (serpent_mod.serpent, serpent_mod.clips, 1.0),
    "AbyssTortoise": (tortoise_mod.tortoise, tortoise_mod.clips, 1.1),
    "AbyssWeaver": (weaver_mod.weaver, weaver_mod.clips, 0.5),
}


def merge_flat(obj):
    """Merges the neighbouring faces of a part that lie in one plane and are of one colour (one
    palette pixel, one material) into one polygon, which the exporter cuts into fewer triangles.
    Neighbouring polygons still share the vertices of their common edges, so no crack opens."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bmesh.ops.dissolve_limit(bm, angle_limit=math.radians(1), use_dissolve_boundaries=False,
                             verts=bm.verts, edges=bm.edges, delimit={"NORMAL", "MATERIAL", "UV"})
    bm.to_mesh(obj.data)
    bm.free()


def build(name, coll):
    """The creature as an empty holding its parts, each hanging from its parent's object."""
    sc = CREATURES[name][0]()
    parts, pivots, parents = sc.rig()
    h.VOX = sc.vs  # the hostiles' mesher and clips are in voxels of this size
    mats, index = h.materials(sorted({c for cells in parts.values() for c in cells.values()}), name)
    root = bpy.data.objects.new(name, None)
    coll.objects.link(root)
    objects = {}
    for part in parts:
        obj = h.part_object(f"{name}_{part}", parts[part], pivots[part], mats, index, coll)
        merge_flat(obj)
        parent = parents[part]
        obj.parent = objects[parent] if parent else root
        origin = pivots[parent] if parent else (0, 0, 0)
        obj.location = tuple((p - o) * sc.vs for p, o in zip(pivots[part], origin))
        objects[part] = obj
    return root, objects, sc


def key_at(keyframes, frame):
    """The offset, rotation and scale of `keyframes` at `frame`, linear between keys."""
    def full(k):
        return (k[0], k[1] or (0, 0, 0), k[2] or (0, 0, 0), k[3] if len(k) > 3 and k[3] else (1, 1, 1))
    ks = [full(k) for k in keyframes]
    for a, b in zip(ks, ks[1:]):
        if a[0] <= frame <= b[0]:
            t = (frame - a[0]) / max(b[0] - a[0], 1)
            return tuple(tuple(x + (y - x) * t for x, y in zip(a[i], b[i])) for i in (1, 2, 3))
    return ks[-1][1:]


def add_clip(obj, clip, keyframes):
    """`generate_hostiles.add_clip`, whose keys may also scale the part: (frame, offset in
    voxels, rotation in degrees[, scale])."""
    rest = obj.location.copy()
    obj.animation_data_create()
    obj.animation_data.action = None
    scaled = any(len(k) > 3 for k in keyframes)
    for k in keyframes:
        frame, offset, rotation = k[:3]
        obj.location = tuple(r + o * h.VOX for r, o in zip(rest, offset or (0, 0, 0)))
        obj.rotation_euler = tuple(math.radians(a) for a in (rotation or (0, 0, 0)))
        obj.keyframe_insert("location", frame=frame)
        obj.keyframe_insert("rotation_euler", frame=frame)
        if scaled:
            obj.scale = (k[3] if len(k) > 3 and k[3] else (1, 1, 1))
            obj.keyframe_insert("scale", frame=frame)
    obj.location = rest
    obj.rotation_euler = (0, 0, 0)
    obj.scale = (1, 1, 1)
    action = obj.animation_data.action
    action.name = f"{obj.name}_{clip}"
    track = obj.animation_data.nla_tracks.new()
    track.name = clip
    track.strips.new(clip, 0, action)
    obj.animation_data.action = None


def export(name, path):
    scene = h.empty_scene()
    root, objects, _ = build(name, scene.collection)
    clips = CREATURES[name][1]()
    for clip, per_part in sorted(clips.items()):
        unknown = set(per_part) - set(objects)
        assert not unknown, f"{name} {clip}: no part {unknown}"
        clip_len = max(k[0] for ks in per_part.values() for k in ks)
        for part, obj in objects.items():
            add_clip(obj, clip, per_part.get(part) or [(0, None, None), (clip_len, None, None)])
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
    print(f"wrote {path}: {triangles} triangles, {len(objects)} parts, clips {sorted(clips)}")


# ------------------------------------------------------------------ previews

def sky_scene():
    scene = h.set_scene()
    scene.cycles.samples = 48
    bg = next(n for n in scene.world.node_tree.nodes if n.type == "BACKGROUND")
    bg.inputs["Color"].default_value = (0.55, 0.68, 0.85, 1)
    bg.inputs["Strength"].default_value = 0.9
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3.5
    sun.rotation_euler = (math.radians(35), math.radians(20), math.radians(-30))
    scene.collection.objects.link(sun)
    return scene


def look(scene, location, target, ortho=None, lens=50):
    cam = bpy.data.objects.get("cam")
    if cam is None:
        cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
        scene.collection.objects.link(cam)
    cam.data.type = "ORTHO" if ortho else "PERSP"
    if ortho:
        cam.data.ortho_scale = ortho
    cam.data.lens = lens
    cam.data.clip_end = 500
    cam.location = location
    cam.rotation_euler = (Vector(target) - Vector(location)).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam


def pose(objects, clip, frame):
    rests = {part: obj.location.copy() for part, obj in objects.items()}
    for part, obj in objects.items():
        ks = clip.get(part)
        if not ks:
            continue
        off, rot, scale = key_at(ks, frame)
        obj.location = tuple(r + o * h.VOX for r, o in zip(rests[part], off))
        obj.rotation_euler = tuple(math.radians(a) for a in rot)
        obj.scale = scale
    return rests


def unpose(objects, rests):
    for part, obj in objects.items():
        obj.location = rests[part]
        obj.rotation_euler = (0, 0, 0)
        obj.scale = (1, 1, 1)


def box_outline(coll, size, centre_height):
    """The mob's box in the game, as a wireframe, to see the body is centred on it."""
    w, hh, d = size
    bpy.ops.mesh.primitive_cube_add(size=1)
    cube = bpy.context.active_object
    cube.scale = (w, d, hh)
    cube.location = (0, 0, hh / 2)
    mod = cube.modifiers.new("wire", "WIREFRAME")
    mod.thickness = 0.03
    mat = bpy.data.materials.new("box")
    bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (1, 0.1, 0.6, 1)
    cube.data.materials.append(mat)
    return cube


def ground_plane(coll, span):
    """A floor of stone at the bottom of the box, where a perched creature stands."""
    mesh = bpy.data.meshes.new("floor")
    r = span * 0.6
    mesh.from_pydata([(-r, -r, 0), (r, -r, 0), (r, r, 0), (-r, r, 0)], [], [(0, 1, 2, 3)])
    mat = bpy.data.materials.new("floor")
    bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (0.25, 0.22, 0.2, 1)
    mesh.materials.append(mat)
    obj = bpy.data.objects.new("floor", mesh)
    coll.objects.link(obj)
    return obj


BOXES = {"AbyssWyvern": (2.4, 1.4, 2.4), "AbyssMatriarch": (3.2, 1.8, 3.2), "AbyssSwift": (0.5, 0.3, 0.5),
         "AbyssParasol": (1.2, 1.2, 1.2),
         "AbyssProwler": (1.2, 1.1, 1.2), "AbyssSnatcher": (1.6, 1.6, 1.6),
         "AbyssSerpent": (3.0, 2.0, 3.0),
         "AbyssTortoise": (2.6, 2.2, 2.6), "AbyssWeaver": (1.4, 1.0, 1.4)}


# long creatures drawn whole: their frames (clip, frame, view) beside the usual views
LONG = {"AbyssSerpent": [("Walk", f, "top") for f in (0, 24, 48, 72)] + [("Walk", 24, "front"), ("Walk", 48, "joint"),
                                                                           ("Idle", 0, "top"), ("Idle", 72, "top")]
        + [("Attack", f, v) for f in (14, 24, 31) for v in ("side", "rear")]}


def previews_long(out, name):
    """A long creature (the serpent) from far enough to see it whole, wide pictures centred on its
    body; its head up close; against white fog; and its clips from above (the undulation) and from
    the side (the rearing)."""
    scene = sky_scene()
    root, objects, sc = build(name, scene.collection)
    box_outline(scene.collection, BOXES[name], CREATURES[name][2])
    cells = np.array([c for part in sc.rig()[0].values() for c in part], float) * sc.vs
    lo, hi = cells.min(0), cells.max(0) + sc.vs
    mid = (lo + hi) / 2
    length = hi[1] - lo[1]
    W, H = 1200, 520
    views = {"side": ((mid[0] + 60, mid[1], mid[2]), mid, length * 1.08),
             "top": ((mid[0], mid[1], mid[2] + 60), mid, length * 1.08),
             "front": ((-1.2 * length, mid[1] - 0.75 * length, 0.75 * length), mid, None),
             "below": ((0.4 * length, mid[1] - 0.3 * length, -0.5 * length), mid, None),
             "head": ((-9.0, -12.0, 4.5), (0, -1.6, 1.0), None),
             "profile": ((60, -2.0, 1.2), (0, -2.0, 1.2), 11),
             "rear": ((-13.0, -14.0, 8.0), (0, 1.5, 3.5), None),
             "joint": ((-9, mid[1] - 10, 9), (0, mid[1] - 6, 1.0), None)}

    def aim(view):
        look(scene, *views[view])
        if view == "top":  # the body across the picture
            scene.camera.rotation_euler = (0, 0, math.pi / 2)

    for view in ("side", "top", "front", "below", "head", "profile"):
        aim(view)
        h.render(scene, out / f"{name}_{view}.png", W, H)
    bg = next(n for n in scene.world.node_tree.nodes if n.type == "BACKGROUND")
    bg.inputs["Color"].default_value = (0.86, 0.88, 0.91, 1)
    aim("front")
    h.render(scene, out / f"{name}_fog.png", W, H)
    bg.inputs["Color"].default_value = (0.55, 0.68, 0.85, 1)
    clips = CREATURES[name][1]()
    for clip_name, frame, view in LONG[name]:
        rests = pose(objects, clips[clip_name], frame)
        aim(view)
        h.render(scene, out / f"{name}_{clip_name}_{frame}_{view}.png", W, H)
        unpose(objects, rests)


def previews(out, names):
    out.mkdir(parents=True, exist_ok=True)
    for name in names:
        if name in LONG:
            previews_long(out, name)
            continue
        scene = sky_scene()
        root, objects, sc = build(name, scene.collection)
        box_outline(scene.collection, BOXES[name], CREATURES[name][2])
        cells = [c for part in sc.rig()[0].values() for c in part]
        span = max(max(abs(v) for c in cells for v in c[:2]) * 2, max(c[2] for c in cells) - min(c[2] for c in cells)) * sc.vs
        c = CREATURES[name][2]
        if name == "AbyssParasol":
            c = -0.9  # the middle of the bell and its threads
        if name == "AbyssSnatcher":
            c = -0.6  # the middle of the fog and its tendrils
        d = span * (1.0 if name in ("AbyssWyvern", "AbyssMatriarch") else 1.5)
        views = {"front": ((-0.75 * d, -0.8 * d, c + 0.4 * d), None),
                 "side": ((d, 0, c), span * 1.15), "top": ((0, 0, c + d), span * 1.15),
                 "below": ((0.35 * d, -0.6 * d, c - 0.6 * d), None)}
        for view, (location, ortho) in views.items():
            look(scene, location, (0, 0, c), ortho)
            h.render(scene, out / f"{name}_{view}.png", 640, 640)
        clips = CREATURES[name][1]()
        for clip_name, clip in clips.items():
            length = max(k[0] for ks in clip.values() for k in ks)
            # its most turned pose, and its middle
            turn = lambda fr: sum(abs(a) for ks in clip.values() for a in key_at(ks, fr)[1])  # noqa: E731
            extreme = max(range(length + 1), key=turn)
            for frame in sorted({extreme, length // 2}):
                rests = pose(objects, clip, frame)
                look(scene, views["front"][0], (0, 0, c))
                h.render(scene, out / f"{name}_{clip_name}_{frame}.png", 480, 480)
                if clip_name == "Idle" and frame == length // 2:
                    floor = ground_plane(scene.collection, span)
                    bpy.context.view_layer.update()
                    lows = {part: min((o.matrix_world @ v.co).z for v in o.data.vertices) for part, o in objects.items()}
                    print(f"{name} perched: lowest points", {p: round(z, 2) for p, z in lows.items()})
                    look(scene, (d, 0, c), (0, 0, c), span * 1.15)
                    h.render(scene, out / f"{name}_{clip_name}_side.png", 480, 480)
                    look(scene, (-0.75 * d, -0.8 * d, c + 0.25 * d), (0, 0, c))
                    h.render(scene, out / f"{name}_{clip_name}_ground.png", 480, 480)
                    bpy.data.objects.remove(floor)
                unpose(objects, rests)


def main():
    args = h.ARGS
    if "--render" in args:
        previews(Path(args[args.index("--render") + 1]), args[args.index("--render") + 2:] or list(CREATURES))
        return
    for name in args or CREATURES:
        export(name, h.ROOT / "assets" / "models" / "animated" / f"{name}.glb")


if __name__ == "__main__":
    main()
