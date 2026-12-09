"""The Ember Wyrm (EmberWyrm): a four-legged winged dragon, 20 across the wings and 18 long from
its nose to the tip of its tail at its native size. Charcoal and deep crimson scales split by
cracks that glow ember orange; a horned head (two pairs of horns swept back, a crest of spines
down the neck), a long neck, a spined back and a long tail ending in a spade; bat wings of dark
red membrane with glowing orange veins and edges. Its throat and chest blaze while it breathes
fire: three glowing shells under them (`glow_*`, hidden, scale 0 outside `Breath`). Voxel 1/5.

Parts: `body` (the root), `neck1`, `neck2`, `head`, `jaw`, `tail1` to `tail4` (the spade on the
last), `wing_in` and `wing_out` of each side (the outer one hangs from the inner one at the
wrist), `leg`, `shin` and `foot` of each leg (FL, FR, HL, HR), and `glow_chest`, `glow_neck1`,
`glow_neck2` (hidden).

Positions at the native size, in blocks (forward, left, up) from the origin, the bottom-centre of
the 5 x 4 x 5 box (the wings, the neck and the tail reach out of it); L is +left, R is -left:

| what | where, when |
|---|---|
| mouth (between the jaws' tips) | (8.5, 0, 3.0) at rest; in Fly from 2.7 to 3.1 with the beats; (8.4, 0, 3.35) standing (Idle, Walk about 2.9) |
| wing tips | (-0.1, +-10.0, 4.1) at rest, spread: 20 across; folded along the flanks on the ground (6.3 tall at the wrists) |
| feet (soles) | front (1.85, +-1.5, 0), hind (-1.4, +-1.5, 0) at rest |
| Fly, 1.5 s loop | one beat: the wings up at 0 s, down at 0.75 s; legs tucked |
| Breath, 2 s loop | gliding, the neck stretched and the head lowered, the jaw wide: the mouth at about (8.3, 0, 1.8), pointing forward and down; the throat and chest glow |
| Walk, 2 s loop | a walk of the four legs (hind left, fore left, hind right, fore right), each foot planted 45% of the cycle; a cycle is 6 blocks; wings folded |
| Land, 1.2 s | it comes in 1.4 above its standing height, wings flared, hind legs forward; the hind feet strike the ground at 0.5 s, the fore feet at 0.67 s; folded and standing at 1.2 s |
| Bite, 0.9 s | rears the head back, lunges; the jaws shut at 0.54 s with the mouth at about (9.0, 0, 1.6) |
| Roar, 2.5 s | rears up on its hind legs, wings spread and up (tips 9.7 high), jaw wide, the mouth up at (4.6, 0, 10.4) from 0.67 to 1.92 s |
| Fall, 2.5 s | the wings crumple, it rolls onto its left side and strikes the ground at 1.4 s; lies there from 2 s (the last frame is held) |

The exact positions are printed by `generate_giants.py --render`."""

import math

import numpy as np

PI = math.pi
VS = 1 / 5
BOX = (5.0, 4.0, 5.0)  # width, height, depth
HIDDEN = ("glow_chest", "glow_neck1", "glow_neck2")
FLYING = {"Fly", "Breath"}
SIDES = (("L", 1), ("R", -1))

BODY = (0.0, 0.0, 2.8)
NECK1 = (2.3, 0.0, 3.15)
NECK2 = (4.2, 0.0, 3.4)
HEAD = (5.9, 0.0, 3.42)
JAW = (6.3, 0.0, 3.18)
MOUTH = (8.5, 0.0, 3.0)
TAILS = ((-2.4, 0.0, 2.9), (-4.3, 0.0, 2.72), (-6.1, 0.0, 2.52), (-7.7, 0.0, 2.32))
# the left legs: top, knee, ankle, sole
FRONT = ((1.5, 1.1, 2.4), (1.1, 1.5, 1.25), (1.55, 1.5, 0.38), (1.85, 1.5, 0.0))
HIND = ((-1.9, 1.15, 2.5), (-1.0, 1.5, 1.35), (-1.75, 1.5, 0.45), (-1.4, 1.5, 0.0))
LEGS = {"FL": (FRONT, 1), "FR": (FRONT, -1), "HL": (HIND, 1), "HR": (HIND, -1)}
# the left wing, spread: the shoulder, the elbow, the wrist, the fingers' tips and where the
# membrane meets the flank
WSH = (0.9, 1.0, 3.55)
ELB = (-0.5, 3.4, 3.9)
WRIST = (0.9, 5.6, 4.05)
FINGERS = ((-0.1, 10.0, 4.1), (-2.9, 9.1, 4.0), (-4.7, 6.8, 3.9), (-4.4, 4.3, 3.8))
FLANK = (-2.6, 0.95, 3.4)

MARKS = {"mouth": ("head", MOUTH), "wingtip_L": ("wing_out_L", FINGERS[0]),
         "foot_FL": ("foot_FL", FRONT[3]), "foot_HR": ("foot_HR", (HIND[3][0], -HIND[3][1], 0.0))}
EVENTS = {"Fly": [0, 9, 18, 27], "Breath": [0, 24], "Walk": [0, 12, 24, 36], "Idle": [0],
          "Land": [0, 12, 16, 29], "Bite": [0, 8, 13, 22], "Roar": [0, 16, 30, 46, 60],
          "Fall": [0, 10, 34, 48, 60]}
PREVIEW = {"Fly": [0, 6, 12, 18, 24, 30], "Breath": [0, 12, 24, 36], "Walk": [0, 6, 12, 18, 24, 36],
           "Idle": [0, 24, 48, 72], "Land": [0, 6, 12, 16, 22, 29], "Bite": [0, 8, 11, 13, 17, 22],
           "Roar": [0, 10, 18, 30, 46, 60], "Fall": [0, 10, 20, 30, 34, 44, 60]}
HERO = ("Roar", 30, (0.78, 0.58, 0.2), 50)


def mirror(p, s):
    return (p[0], s * p[1], p[2])


# ------------------------------------------------------------------ the sculpt

def sculpt():
    import generate_giants as gg
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-10.2, -10.6, 0.0), (9.2, 10.6, 6.2), VS, 20)
    Mo = sc.M
    X, Y, Z = Mo.X, Mo.Y, Mo.Z
    sc.nz = gg.noise(Mo, 1.0, 3)
    cracks = gg.noise(Mo, 0.9, 31)

    char, char2 = shades("#2c2626", 0.08), shades("#3a302e", 0.08)
    crimson, crimson2 = shades("#6e1a1c", 0.08), shades("#8a2622", 0.07)
    belly = shades("#4a2a24", 0.07)
    throat = shades("#8c3a1e", 0.06)
    ember, ember2 = "*#ff5a14", "*#ff8a2a"
    blaze = shades("*#ffb040", 0.05)
    membrane, membrane2 = shades("#4e1216", 0.07), shades("#64181a", 0.07)
    vein, edge = "*#d8461a", "*#ff7426"
    bone, horn, horn_tip = shades("#1e1a1a", 0.06), shades("#3a3330", 0.06), shades("#b4a68c", 0.05)
    tooth, eye, maw = "#e6dcc4", "*#ffd04a", "*#ff6a1a"

    sc.part("body", BODY)
    sc.part("neck1", NECK1, "body")
    sc.part("neck2", NECK2, "neck1")
    sc.part("head", HEAD, "neck2")
    sc.part("jaw", JAW, "head")
    parent = "body"
    for k, at in enumerate(TAILS):
        sc.part(f"tail{k + 1}", at, parent)
        parent = f"tail{k + 1}"
    for side, s in SIDES:
        sc.part(f"wing_in_{side}", mirror(WSH, s), "body")
        sc.part(f"wing_out_{side}", mirror(WRIST, s), f"wing_in_{side}")
    for leg, (joints, s) in LEGS.items():
        top, knee, ankle, _ = (mirror(j, s) for j in joints)
        sc.part(f"leg_{leg}", top, "body")
        sc.part(f"shin_{leg}", knee, f"leg_{leg}")
        sc.part(f"foot_{leg}", ankle, f"shin_{leg}")
    sc.part("glow_chest", BODY, "body")
    sc.part("glow_neck1", NECK1, "neck1")
    sc.part("glow_neck2", NECK2, "neck2")

    # the head: a long skull, the upper jaw to the nose, the lower jaw hinged under it, the mouth
    # between them glowing; two pairs of horns swept back, a brow over each eye
    mouth_z = 3.2 - (X - 6.4) * 0.1  # the line between the jaws
    for s in (1, -1):
        sc.put("head", Mo.box((6.8, s * 0.46 - 0.1, 3.48), (7.05, s * 0.46 + 0.1, 3.6)), eye)
        sc.put("head", sc.tube([mirror(p, s) for p in ((6.2, 0.4, 3.75), (5.5, 0.62, 4.25), (4.7, 0.78, 4.55),
                                                         (4.1, 0.82, 4.6))], [0.22, 0.17, 0.11, 0.05]) & (X < 4.75), horn_tip)
        sc.put("head", sc.tube([mirror(p, s) for p in ((6.2, 0.4, 3.75), (5.5, 0.62, 4.25), (4.7, 0.78, 4.55))],
                               [0.22, 0.17, 0.11]), horn)
        sc.put("head", sc.tube([mirror(p, s) for p in ((6.05, 0.6, 3.38), (5.3, 1.0, 3.42), (4.6, 1.25, 3.66))],
                               [0.17, 0.11, 0.05]) & (X < 5.0), horn_tip)
        sc.put("head", sc.tube([mirror(p, s) for p in ((6.05, 0.6, 3.38), (5.3, 1.0, 3.42))], [0.17, 0.11]), horn)
        sc.put("head", Mo.ellipsoid((6.95, s * 0.43, 3.72), (0.48, 0.22, 0.15)), char2)
        sc.put("head", Mo.box((8.25, s * 0.17 - 0.1, 3.18), (8.45, s * 0.17 + 0.1, 3.3)), bone)
    skull = Mo.ellipsoid((6.35, 0, 3.47), (0.82, 0.62, 0.5))
    snout = sc.capsule((6.6, 0, 3.4), (8.42, 0, 3.12), 0.45, 0.27)
    upper = (skull | snout) & (Z > mouth_z)
    # teeth down from the upper jaw and up from the lower one, along the mouth
    for x in np.arange(6.9, 8.4, 0.35):
        for s in (1, -1):
            w = 0.36 - (x - 6.9) * 0.08
            sc.put("head", Mo.box((x - 0.08, s * w - 0.08, 3.2 - (x - 6.4) * 0.1 - 0.17), (x + 0.08, s * w + 0.08, 3.2 - (x - 6.4) * 0.1)), tooth)
    sc.put("head", upper & (np.abs(Z - mouth_z) < 0.13) & (X > 6.7), maw)
    sc.put("head", upper & (Z > 3.45) & (X < 7.4), char)
    sc.put("head", upper, char2)
    lower = sc.capsule((6.3, 0, 3.02), (8.3, 0, 2.82), 0.4, 0.22) & (Z <= mouth_z)
    sc.put("jaw", lower & (np.abs(Z - mouth_z) < 0.13) & (X > 6.7), maw)
    sc.put("jaw", lower & (Z < mouth_z - 0.3), throat)
    sc.put("jaw", lower, char2)

    # the neck: thick at the chest, plated with crimson under it
    neck = sc.tube([(2.0, 0, 3.1), (3.3, 0, 3.3), (4.4, 0, 3.45), (5.7, 0, 3.45)], [0.85, 0.7, 0.58, 0.5])
    under = Z < 3.15 + (X - 2.0) * 0.06
    sc.put("neck2", neck & (X > NECK2[0]) & under, throat)
    sc.put("neck2", neck & (X > NECK2[0]), char)
    sc.put("neck1", neck & under, throat)
    sc.put("neck1", neck, char)

    # the body: a deep chest, the waist, the haunches; charcoal on the back, crimson on the
    # flanks, darker plates under the belly
    body = (Mo.ellipsoid((1.1, 0, 2.85), (1.6, 1.25, 1.15)) | Mo.ellipsoid((-0.6, 0, 2.8), (1.5, 1.1, 1.0))
            | Mo.ellipsoid((-2.0, 0, 2.85), (1.15, 1.05, 0.95)))
    for s in (1, -1):
        body |= Mo.ellipsoid((1.4, s * 0.85, 2.7), (0.8, 0.55, 0.8)) | Mo.ellipsoid((-1.9, s * 0.8, 2.7), (0.85, 0.5, 0.75))
    sc.put("body", body & (Z < 2.2) & (X > 0.6), throat)
    sc.put("body", body & (Z < 2.15), belly)
    sc.put("body", body & (Z > 3.05 + 0.25 * sc.nz), char)
    sc.put("body", body, crimson)

    # the tail: tapering, then a flat spade
    tail = sc.tube([(-2.2, 0, 2.9), (-4.3, 0, 2.72), (-6.1, 0, 2.52), (-7.7, 0, 2.32), (-9.0, 0, 2.15)],
                   [0.9, 0.68, 0.48, 0.3, 0.15])
    spade = Mo.fan([(-8.7, 0, 2.18), (-9.3, 0.7, 2.15), (-10.05, 0, 2.1), (-9.3, -0.7, 2.15)], thick=0.3)
    sc.put("tail4", spade & ~Mo.fan([(-9.05, 0, 2.17), (-9.35, 0.42, 2.15), (-9.75, 0, 2.12), (-9.35, -0.42, 2.15)], thick=0.3), ember)
    sc.put("tail4", spade, char)
    for k in range(4, 0, -1):
        seg = tail & (X < TAILS[k - 1][0] + 0.05) if k > 1 else tail
        sc.put(f"tail{k}", seg & (Z > TAILS[k - 1][2] + 0.1 * sc.nz), char)
        sc.put(f"tail{k}", seg, crimson2)

    # the spines along the back, from the head down the neck to the spade
    def top_at(x, part):
        idx = sc.names.index(part)
        i = int((x - Mo.lo[0]) / VS)
        j = int((0 - Mo.lo[1]) / VS)
        col = np.nonzero(sc.owner[i, j, :] == idx)[0]
        return Mo.lo[2] + (col.max() + 1) * VS if len(col) else None

    def owner_at(x):
        if x > HEAD[0]:
            return "head"
        if x > NECK2[0]:
            return "neck2"
        if x > NECK1[0]:
            return "neck1"
        for k in range(3, -1, -1):
            if x < TAILS[k][0]:
                return f"tail{k + 1}"
        return "body"

    for x in np.arange(6.8, -8.7, -0.5):
        part = owner_at(x)
        z = top_at(x, part)
        if z is None:
            continue
        tall = float(np.interp(x, [-8.6, -4, 0.5, 2.5, 5.5, 6.8], [0.2, 0.45, 0.75, 0.55, 0.4, 0.3]))
        fin = Mo.tri((x + 0.25, 0, z - 0.25), (x - 0.25, 0, z - 0.25), (x - 0.35, 0, z + tall), thick=0.32)
        sc.put(part, fin, bone)

    # the legs: thick upper legs, scaled shins, splayed feet with three claws
    for leg, (joints, s) in LEGS.items():
        top, knee, ankle, sole = (np.array(mirror(j, s)) for j in joints)
        up, sh, ft = f"leg_{leg}", f"shin_{leg}", f"foot_{leg}"
        fore = leg[0] == "F"
        heel = sole + (0.05 if fore else -0.25, 0, 0.2)
        for dy in (-0.27, 0.0, 0.27):
            sc.put(ft, sc.capsule(sole + (0.35, dy, 0.12), sole + (0.72, dy * 1.3, 0.02), 0.13, 0.06), horn_tip)
        sc.put(ft, Mo.ellipsoid(heel, (0.62 if fore else 0.7, 0.42, 0.24)) & (Z > 0), char)
        sc.put(ft, sc.capsule(ankle, heel, 0.26, 0.24) & (Z > 0), char)
        sc.put(sh, sc.capsule(knee, ankle, 0.34, 0.25), crimson2)
        sc.put(up, sc.capsule(top, knee, 0.55 if fore else 0.66, 0.38), crimson)

    # the wings: an arm of bone to the wrist, four fingers, membrane between them scalloped at
    # the trailing edge; veins and the edge glowing
    for side, s in SIDES:
        wi, wo = f"wing_in_{side}", f"wing_out_{side}"
        sh, el, wr = (np.array(mirror(p, s)) for p in (WSH, ELB, WRIST))
        tips = [np.array(mirror(p, s)) for p in FINGERS]
        flank = np.array(mirror(FLANK, s))
        sc.put(wo, sc.capsule(wr, wr + (0.7, -s * 0.1, 0.1), 0.15, 0.05), horn_tip)
        for tip, r0 in zip(tips, (0.17, 0.14, 0.13, 0.12)):
            sc.put(wo, sc.capsule(wr, tip, r0, 0.06), bone)
        sc.put(wi, sc.capsule(sh, el, 0.32, 0.24) | sc.capsule(el, wr, 0.24, 0.18), bone)

        def notch(a, b, toward, k=0.2):
            mid = (a + b) / 2
            return mid + k * (toward - mid)

        outer = np.zeros(Mo.shape, bool)
        rim = np.zeros(Mo.shape, bool)
        veins = np.zeros(Mo.shape, bool)
        for a, b in zip(tips, tips[1:]):
            m = notch(a, b, wr)
            outer |= Mo.tri(wr, a, m) | Mo.tri(wr, m, b)
            rim |= sc.capsule(a, m, 0.13) | sc.capsule(m, b, 0.13)
            veins |= sc.capsule(wr, wr + 0.85 * (m - wr), 0.07)
        m = notch(tips[3], flank, el)
        inner = Mo.fan([el, sh, wr, tips[3], m, flank, sh])
        rim_in = sc.capsule(tips[3], m, 0.13) | sc.capsule(m, flank, 0.13)
        veins_in = sc.capsule(el, el + 0.85 * (m - el), 0.07) | sc.capsule(el, el + 0.8 * (flank - el), 0.06)
        sc.put(wo, outer & rim, edge)
        sc.put(wo, outer & veins, vein)
        sc.put(wo, outer & (cracks > 0), membrane2)
        sc.put(wo, outer, membrane)
        sc.put(wi, inner & rim_in, edge)
        sc.put(wi, inner & veins_in, vein)
        sc.put(wi, inner & (cracks > 0), membrane2)
        sc.put(wi, inner, membrane)

    # the cracks between the scales glowing on the flanks and under the body, never on the
    # membranes; the throat paler with ember
    scales = gg.of_colours(sc, char + char2 + crimson + crimson2 + belly + throat)
    skin = gg.surface(sc) & scales
    centre = np.interp(X, [-9.0, -7.7, -6.1, -4.3, -2.2, 0.0, 2.0, 3.3, 4.4, 5.7],
                       [2.15, 2.32, 2.52, 2.72, 2.9, 2.8, 3.1, 3.3, 3.45, 3.45])
    seam = np.abs(Z - centre + 0.22 + 0.06 * sc.nz) < 0.09
    sc.paint(skin & seam & (X < 5.6) & (np.abs(Y) > 0.2), ember)
    sc.paint(skin & (np.abs(cracks) < 0.06) & (Z < centre - 0.3), ember)
    sc.paint(skin & gg.of_colours(sc, throat) & (np.abs(cracks) < 0.08), ember2)

    # the blaze in the throat and the chest while it breathes fire: shells just outside them
    for part, glow in (("body", "glow_chest"), ("neck1", "glow_neck1"), ("neck2", "glow_neck2")):
        own = sc.owner == sc.names.index(part)
        near = own.copy()
        for axis in range(3):
            for shift in (-1, 1):
                near |= np.roll(own, shift, axis)
        low = Z < (2.35 if part == "body" else 3.1 + (X - 2.0) * 0.06)
        if part == "body":
            low &= X > -0.2
        sc.put(glow, near & (sc.owner < 0) & low, blaze)
    return sc


# ------------------------------------------------------------------ posing

def _perp(a, b, c):
    """The direction from the line a-c to b, square to it."""
    u, v = np.subtract(b, a), np.subtract(c, a)
    v = v / np.linalg.norm(v)
    w = u - np.dot(u, v) * v
    return tuple(w / np.linalg.norm(w))


POLES = {"F": _perp(FRONT[0], FRONT[1], FRONT[2]), "H": _perp(HIND[0], HIND[1], HIND[2])}


def _toward(p, part, direction):
    import generate_giants as gg
    return gg.M(p.axes(part) @ gg.B(direction))


def foot(p, leg, target, pitch=0.0):
    """Sets a leg so that its sole is on `target` (model), the foot turned by `pitch` in the
    world."""
    joints, s = LEGS[leg]
    pole = _toward(p, "body", mirror(POLES[leg[0]], s))
    return p.limb(f"leg_{leg}", f"shin_{leg}", f"foot_{leg}", target, pole, end_rot=(pitch, 0, 0),
                  end_point=mirror(joints[3], s))


def sole(leg, dx=0.0, dz=0.0):
    joints, s = LEGS[leg]
    x, y, z = joints[3]
    return (x + dx, s * y, z + dz)


def stand(p, skip=()):
    for leg in LEGS:
        if leg not in skip:
            foot(p, leg, sole(leg))


def _frame(a, n):
    """Axes (columns) from a direction `a` and a normal `n` square to it, in Blender's axes."""
    import generate_giants as gg
    a = gg.unit(gg.B(a))
    n = gg.B(n)
    n = gg.unit(n - np.dot(n, a) * a)
    return np.stack([a, n, np.cross(a, n)], 1)


def _fold():
    """The turns of the left wing folded along the flank: the inner part's arm up and back along
    it, the wrist above the hips, its membrane hanging down the flank; the outer one hanging back
    and down outside it (body axes, Blender)."""
    inner = _frame((-0.85, 0.3, 0.45), (0, -1, 0)) @ _frame(np.subtract(WRIST, WSH), (0, 0, 1)).T
    outer = _frame((-0.62, 0.16, -0.76), (0, 1, 0)) @ _frame(np.subtract(FINGERS[1], WRIST), (0, 0, 1)).T
    return inner, inner.T @ outer


FOLD = None


def _slerp(R, w):
    """The turn `R` taken `w` of the way from none."""
    from mathutils import Matrix, Quaternion
    q = Matrix([list(r) for r in R]).to_quaternion()
    return np.array(Quaternion().slerp(q, w).to_matrix())


def _mirrored(R):
    """The right side's turn for a left side's turn (Blender's axes: left is +X)."""
    S = np.diag([-1.0, 1.0, 1.0])
    return S @ R @ S


def wings(p, fold, rot_in=(0, 0, 0), rot_out=(0, 0, 0), fold_out=None, right=None):
    """Both wings `fold` of the way folded (0 spread, 1 folded along the flanks; the outer part
    `fold_out`, else as much), then turned by `rot_in` and `rot_out` (pitch, roll, yaw, given for
    the left wing: the right one is mirrored); `right` overrides the right wing's
    (fold, rot_in, rot_out, fold_out)."""
    import generate_giants as gg
    global FOLD
    if FOLD is None:
        FOLD = _fold()
    for side in ("L", "R"):
        f, ri, ro, fo = (fold, rot_in, rot_out, fold_out) if side == "L" or right is None else right
        fo = f if fo is None else fo
        Ri = gg.rmat(ri) @ _slerp(FOLD[0], f)
        Ro = gg.rmat(ro) @ _slerp(FOLD[1], fo)
        if side == "R":
            Ri, Ro = _mirrored(Ri), _mirrored(Ro)
        p.set(f"wing_in_{side}", rot=Ri)
        p.set(f"wing_out_{side}", rot=Ro)


def tuck(p, w=1.0):
    """The legs folded under the body in flight, `w` of the way from hanging straight."""
    for side in ("L", "R"):
        p.set(f"leg_F{side}", rot=(55 * w, (8 if side == "L" else -8) * w, 0))
        p.set(f"shin_F{side}", rot=(-105 * w, 0, 0))
        p.set(f"foot_F{side}", rot=(40 * w, 0, 0))
        p.set(f"leg_H{side}", rot=(70 * w, (-6 if side == "L" else 6) * w, 0))
        p.set(f"shin_H{side}", rot=(30 * w, 0, 0))
        p.set(f"foot_H{side}", rot=(50 * w, 0, 0))


def tail(p, t, amp=6.0, lift=0.0, pitch_amp=0.0, phase=0.0):
    for k in range(4):
        w = 2 * PI * t - 0.9 * k + phase
        p.set(f"tail{k + 1}", rot=(-lift * (1 if k == 0 else 0.4) + pitch_amp * math.sin(w), 0, amp * math.sin(w)))


def clips(rig):
    import generate_giants as gg
    out = {}
    for name, make in (("Fly", fly), ("Breath", breath), ("Walk", walk), ("Idle", idle), ("Land", land),
                       ("Bite", bite), ("Roar", roar), ("Fall", fall)):
        out[name] = make(gg, rig)
    return out


def fly(gg, rig):
    """1.5 s, one slow beat: the wings high at the start, swept down hard (the body lifting), the
    outer wings trailing behind the inner ones and folding a little on the way up; the legs
    tucked, the neck and the tail undulating."""
    L = 36
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        c, sn = math.cos(2 * PI * t), math.sin(2 * PI * t)
        p = gg.Pose(rig)
        p.set("body", off=(0, 0, -0.15 + 0.2 * sn), rot=(-1 + c, 0, 0))
        p.set("neck1", rot=(-2 * sn, 0, 0))
        p.set("neck2", rot=(2 * sn, 0, 0))
        p.set("head", rot=(2 + 1.5 * sn - 2 * c, 0, 0))
        up = math.cos(2 * PI * t - 0.7)
        wings(p, 0.0, rot_in=(-4, -34 * c - 2, 0), rot_out=(0, -24 * up, 10 * (1 + c) / 2 + 4 * max(0, -math.sin(2 * PI * t))))
        tuck(p)
        tail(p, t, amp=3, pitch_amp=4, phase=1.2)
        clip.add(f, p)
    return clip


def breath(gg, rig):
    """2 s, a glide breathing fire: the wings held out and a little up, their tips fluttering;
    the neck stretched, the head lowered and shaking, the jaw wide; the throat and chest
    ablaze."""
    L = 48
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        sn = math.sin(2 * PI * t)
        p = gg.Pose(rig)
        p.set("body", off=(0, 0, 0.08 * math.sin(4 * PI * t)), rot=(2, 2 * sn, 0))
        p.set("neck1", rot=(2, 0, 2 * sn))
        p.set("neck2", rot=(3, 0, 2 * sn))
        p.set("head", rot=(10 + 2 * math.sin(6 * PI * t), 0, 3 * math.sin(2 * PI * t + 0.6)))
        p.set("jaw", rot=(38 + 3 * math.sin(8 * PI * t), 0, 0))
        wings(p, 0.0, rot_in=(-6, -8 + 1.5 * sn, 0), rot_out=(0, -4 + 4 * math.sin(4 * PI * t), 0))
        tuck(p)
        tail(p, t, amp=4, pitch_amp=2)
        for glow in HIDDEN:
            p.set(glow, scale=(1, 1, 1))
        clip.add(f, p)
    return clip


def walk(gg, rig):
    """2 s, a cycle of 6 blocks: the four feet in turn (hind left, fore left, hind right, fore
    right), each planted 45% of the cycle and sliding back under the body at its speed, then
    lifted and carried forward; the body low and swaying, the wings folded, the tail swinging."""
    L = 48
    duty = 0.45
    phases = {"HL": 0.0, "FL": 0.25, "HR": 0.5, "FR": 0.75}
    reach = {"F": (1.3, -1.4), "H": (1.35, -1.35)}
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        sn, c = math.sin(2 * PI * t), math.cos(2 * PI * t)
        p = gg.Pose(rig)
        p.set("body", off=(0, 0, -0.32 + 0.05 * math.cos(4 * PI * t)), rot=(1, 2 * sn, 4 * c))
        p.set("neck1", rot=(-4, 0, -4 * c))
        p.set("neck2", rot=(-3, 0, -2 * c))
        p.set("head", rot=(6, 0, 2 * c))
        wings(p, 1.0, rot_in=(0, 1.5 * sn, 0))
        tail(p, t, amp=7, phase=PI / 2)
        for leg, ph in phases.items():
            q = (t - ph) % 1.0
            front, back = reach[leg[0]]
            if q < duty:
                dx, dz, pitch = front + (back - front) * q / duty, 0.0, 0.0
            else:
                u = (q - duty) / (1 - duty)
                dx = back + (front - back) * gg.smooth(u)
                dz, pitch = 0.6 * math.sin(PI * u), 25 * math.sin(2 * PI * u)
            foot(p, leg, sole(leg, dx, dz), pitch)
        clip.add(f, p)
    return clip


def ground(p, t=0.0):
    """Standing at rest: wings folded, breathing, the tail swaying (the pose Idle starts from and
    Land ends on)."""
    b = math.sin(2 * PI * t)
    p.set("body", off=(0, 0, 0.04 * b), rot=(-1.5 * b, 0, 0))
    p.set("neck1", rot=(-8, 0, 0))
    p.set("neck2", rot=(2, 0, 0))
    p.set("head", rot=(8 + 1.5 * b, 0, 0))
    wings(p, 1.0, rot_in=(0, -1.5 * b, 0))
    tail(p, t, amp=5)
    stand(p)


def idle(gg, rig):
    """4 s: perched, breathing twice, the tail swaying; it looks to the left, then the right."""
    L = 96
    look = gg.curve((0, 0), (20, 0), (34, 24), (50, 22), (64, -20), (80, -18), (L, 0), period=L)
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        p = gg.Pose(rig)
        ground(p, 2 * t)
        p.set("neck2", rot=(2, 0, 0.5 * look(f)))
        p.set("head", rot=(8 + 1.5 * math.sin(4 * PI * t), 0, 0.5 * look(f)))
        tail(p, t, amp=6)
        clip.add(f, p)
    return clip


def land(gg, rig):
    """1.2 s: it comes down from gliding 1.4 above its stance, nose up, wings flared forward to
    brake and hind legs reaching down; the hind feet strike at 0.5 s, the fore feet at 0.67 s, the
    body sinking into it; the wings fold and it stands."""
    L = 29
    c = gg.curve
    rise = c((0, 1.4), (8, 0.8), (12, 0.35), (16, -0.25), (21, 0.06), (L, 0))
    pitch = c((0, -6), (8, -20), (12, -18), (16, 2), (21, -1), (L, 0))
    flare = c((0, 0), (6, 1), (12, 1), (16, 0.6), (L, 0))
    fold = c((0, 0), (12, 0), (16, 0.35), (24, 0.9), (L, 1))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = gg.Pose(rig)
        p.set("body", off=(0, 0, rise(f)), rot=(pitch(f), 0, 0))
        p.set("neck1", rot=(-8 * flare(f) + 6 * fold(f), 0, 0))
        p.set("neck2", rot=(2, 0, 0))
        p.set("head", rot=(10 * flare(f), 0, 0))
        fl = flare(f) * (1 - fold(f))
        wings(p, fold(f), rot_in=(-30 * fl, -22 * fl, -14 * fl), rot_out=(-10 * fl, -10 * fl, 0))
        tail(p, f / L, amp=3, lift=-12 * flare(f))
        # the legs out of their tuck, reaching down ahead of where the feet strike
        w = gg.smooth(f / 12)
        tucked = gg.Pose(rig)
        tuck(tucked)
        for leg in LEGS:
            strike = 12 if leg[0] == "H" else 16
            if f >= strike:
                foot(p, leg, sole(leg))
            else:
                dz = (strike - f) * (0.12 if leg[0] == "H" else 0.18)
                foot(p, leg, sole(leg, 0.6 * (strike - f) / strike, dz), -10)
            if w < 1:
                for n in (f"leg_{leg}", f"shin_{leg}", f"foot_{leg}"):
                    p.R[n] = _slerp_between(tucked.R[n], p.R[n], w)
                p._world = None
        clip.add(f, p)
    return clip


def _slerp_between(A, B, w):
    from mathutils import Matrix
    qa = Matrix([list(r) for r in A]).to_quaternion()
    qb = Matrix([list(r) for r in B]).to_quaternion()
    return np.array(qa.slerp(qb, w).to_matrix())


def bite(gg, rig):
    """0.9 s: the head drawn back and up, the jaw opening; the lunge, the jaws snapping shut at
    0.54 s at the end of it; back."""
    L = 22
    c = gg.curve
    lunge = c((0, 0), (8, -0.35), (13, 0.75), (17, 0.5), (L, 0))
    n1 = c((0, -8), (8, -24), (13, 2), (17, -2), (L, -8))
    n2 = c((0, 2), (8, -10), (13, 6), (17, 4), (L, 2))
    hd = c((0, 8), (8, -6), (13, 6), (17, 6), (L, 8))
    jaw = c((0, 0), (5, 10), (10, 42), (12, 38), (13, 0), (L, 0))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = gg.Pose(rig)
        p.set("body", off=(lunge(f), 0, -0.1 * max(0, lunge(f))), rot=(4 * max(0, lunge(f)), 0, 0))
        p.set("neck1", rot=(n1(f), 0, 0))
        p.set("neck2", rot=(n2(f), 0, 0))
        p.set("head", rot=(hd(f), 0, 0))
        p.set("jaw", rot=(jaw(f), 0, 0))
        wings(p, 1.0, rot_in=(0, -6 * max(0, lunge(f)), 0))
        tail(p, f / L, amp=6)
        stand(p)
        clip.add(f, p)
    return clip


def roar(gg, rig):
    """2.5 s on the ground: it rears up on its hind legs, the fore legs curled, the wings flung
    open and up, the neck arched back and the jaw wide (0.6 s), roars, trembling, to 1.9 s, and
    comes down on its fore feet again."""
    L = 60
    c = gg.curve
    rear = c((0, 0), (6, 4), (16, -32), (46, -28), (54, 2), (L, 0))
    opened = c((0, 1), (6, 1), (16, 0), (46, 0), (56, 1), (L, 1))
    spread = c((0, 0), (6, 0), (16, 1), (46, 1), (56, 0), (L, 0))
    n1 = c((0, -8), (6, 4), (16, -30), (46, -26), (54, -6), (L, -8))
    hd = c((0, 8), (6, 14), (16, 18), (46, 14), (54, 10), (L, 8))
    jaw = c((0, 0), (12, 6), (18, 44), (44, 40), (50, 4), (L, 0))
    clip = gg.Clip(rig, L)
    hip = np.array(HIND[0][::2])  # (forward, up)
    centre = np.array(BODY[::2])
    for f in range(L + 1):
        shake = math.sin(2 * PI * f / 3.1) * math.sin(PI * min(1, max(0, (f - 16) / 30)))
        a = math.radians(-rear(f))
        # turn about the hips: where the body's pivot goes
        d = centre - hip
        moved = hip + np.array([d[0] * math.cos(a) - d[1] * math.sin(a), d[0] * math.sin(a) + d[1] * math.cos(a)])
        off = moved - centre
        p = gg.Pose(rig)
        p.set("body", off=(off[0], 0, off[1]), rot=(rear(f), 0, 0))
        p.set("neck1", rot=(n1(f) + 1.5 * shake, 0, 0))
        p.set("neck2", rot=(-6 * spread(f), 0, 2 * shake))
        p.set("head", rot=(hd(f) + 2 * shake, 0, 3 * shake))
        p.set("jaw", rot=(jaw(f), 0, 0))
        s = spread(f)
        wings(p, opened(f), rot_in=(-10 * s, -30 * s + 2 * shake, -8 * s), rot_out=(0, -14 * s, 0))
        tail(p, f / L, amp=8 * s + 3, lift=-30 * s)
        for leg in ("HL", "HR"):
            foot(p, leg, sole(leg))
        up = gg.smooth(-rear(f) / 12)
        for leg in ("FL", "FR"):
            foot(p, leg, sole(leg))
            if up > 0:
                held = {n: p.R[n].copy() for n in (f"leg_{leg}", f"shin_{leg}", f"foot_{leg}")}
                curled = {f"leg_{leg}": gg.rmat((-35, 0, 0)), f"shin_{leg}": gg.rmat((-70, 0, 0)),
                          f"foot_{leg}": gg.rmat((50, 0, 0))}
                for n in held:
                    p.R[n] = _slerp_between(held[n], curled[n], up)
                p._world = None
        clip.add(f, p)
    return clip


def fall(gg, rig):
    """2.5 s: struck, the head thrown back and the wings jerked open, then crumpling; it rolls
    onto its left side and strikes the ground at 1.4 s, the right wing falling over it; it lies
    there, the tail twitching once."""
    L = 60
    c = gg.curve
    roll = c((0, 0), (10, -6), (34, 90), (40, 84), (48, 90), (L, 90))
    head = c((0, 8), (10, -18), (34, 30), (40, 20), (L, 24))
    neck = c((0, -8), (10, -20), (34, 18), (L, 12))
    spread = c((0, 0), (10, 1), (20, 0.6), (L, 0))
    crumple = c((0, 0), (10, 0), (34, 1), (L, 1))
    jaw = c((0, 0), (10, 30), (34, 12), (L, 8))
    limp = c((0, 0), (14, 0), (34, 1), (L, 1))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = gg.Pose(rig)
        p.set("body", rot=(0, roll(f), 0))
        p.set("neck1", rot=(neck(f), 0, -10 * crumple(f)))
        p.set("neck2", rot=(4, 0, -12 * crumple(f)))
        p.set("head", rot=(head(f), 0, -10 * crumple(f)))
        p.set("jaw", rot=(jaw(f), 0, 0))
        s, k = spread(f), crumple(f)
        fold = (1 - s) * (1 - k)
        # the left wing (under it) laid flat on the ground, the right one fallen over it
        wings(p, fold, rot_in=(-10 * s, -26 * s - 92 * k, 0), rot_out=(0, -12 * s + 10 * k, 30 * k),
              right=(0.3 * k + fold, (-10 * s, -26 * s + 62 * k, 20 * k), (0, -12 * s + 50 * k, 40 * k), 0.6 * k + fold))
        tail(p, f / L, amp=4 * (1 - k) + 8 * max(0, math.sin(PI * (f - 46) / 10)) * (46 <= f <= 56))
        stand(p)
        w = limp(f)
        if w > 0:
            for leg in LEGS:
                held = {n: p.R[n].copy() for n in (f"leg_{leg}", f"shin_{leg}", f"foot_{leg}")}
                loose = {f"leg_{leg}": gg.rmat((20 if leg[0] == "F" else -15, 10 if leg[1] == "L" else -10, 0)),
                         f"shin_{leg}": gg.rmat((-30 if leg[0] == "F" else 35, 0, 0)),
                         f"foot_{leg}": gg.rmat((30, 0, 0))}
                for n in held:
                    p.R[n] = _slerp_between(held[n], loose[n], w)
            p._world = None
        # it tips over on the ground: its lowest point stays on it
        p.set("body", off=(0, 0, VS / 2 - p.lowest()), rot=(0, roll(f), 0))
        clip.add(f, p)
    return clip
