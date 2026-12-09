"""The creatures of the upper Abyss, as voxel models (units: blocks; +X forward, +Z up)."""
import math
import numpy as np
from vox import Model


def lerp(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def spline(pts, n=24):
    """Catmull-Rom through pts, n samples."""
    P = np.asarray(pts, np.float32)
    P = np.vstack([P[0] * 2 - P[1], P, P[-1] * 2 - P[-2]])
    out = []
    segs = len(P) - 3
    for i in range(n):
        u = i / (n - 1) * segs
        k = min(int(u), segs - 1)
        t = u - k
        p0, p1, p2, p3 = P[k], P[k + 1], P[k + 2], P[k + 3]
        out.append(0.5 * ((2 * p1) + (-p0 + p2) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t * t
                          + (-p0 + 3 * p1 - 3 * p2 + p3) * t ** 3))
    return np.array(out)


# ============================================================== la Vouivre (stone wyvern)
def vouivre(pose="glide", vs=0.2, old=False, seed=3):
    """A wyvern of the strata: banded back like the cliff, rose membranes, amber eyes.
    pose: glide (wings spread), perch (wings folded, standing), dive (wings swept back)."""
    M = Model((-8.5, -6.4, -2.4), (4.6, 6.4, 4.2), vs, seed)
    bands = [M.color(c, jitter=0.06) for c in ((226, 210, 172), (176, 122, 70), (112, 108, 104), (200, 168, 120))]
    belly = M.color((232, 214, 196), jitter=0.05)
    dark = M.color((74, 64, 60), jitter=0.05)
    bone = M.color((120, 96, 80), jitter=0.04)
    memb = M.color((214, 128, 104), trans=0.75, rough=0.6, jitter=0.1)
    memb2 = M.color((236, 168, 92), trans=0.75, rough=0.6, jitter=0.1)
    eye = M.color((255, 186, 60), emit=7.0, jitter=0.0)
    horn = M.color((236, 226, 204), jitter=0.04)
    moss = M.color((86, 130, 52), jitter=0.12)
    plate = M.color((168, 112, 62), jitter=0.06)

    if pose in ("perch", "display"):
        spine = [(-7.6, 0, 0.25), (-5.8, 0, 0.3), (-4.0, 0, 0.8), (-2.2, 0, 1.45), (-0.6, 0, 1.75),
                 (0.8, 0, 2.0), (1.6, 0, 2.9), (2.2, 0, 3.7), (3.0, 0, 3.9)]
    else:
        spine = [(-8.0, 0, 0.5), (-6.0, 0, 0.1), (-4.0, 0, -0.1), (-2.0, 0, 0.0), (-0.4, 0, 0.1),
                 (0.9, 0, 0.3), (1.9, 0, 0.75), (2.8, 0, 1.0), (3.4, 0, 1.0)]
    S = spline(spine, 40)
    rad = np.interp(np.linspace(0, 1, 40), [0, 0.25, 0.5, 0.64, 0.74, 0.86, 1.0],
                    [0.13, 0.24, 0.5, 0.72, 0.62, 0.34, 0.33])
    body = M.tube(S, rad)
    M.put(body, belly)
    # back colour: bands across the length, only on the upper half of the tube
    upper = np.zeros(M.shape, bool)
    for i in range(len(S) - 1):
        c = M.capsule(S[i], S[i + 1], rad[i], rad[i + 1])
        upper |= c & (M.Z > S[i][2] - rad[i] * 0.15)
    band_id = np.floor((M.X + 0.25 * M.Z) / 0.55).astype(int) % 4
    for k, b in enumerate(bands):
        M.put(upper & body & (band_id == k), b)

    # head: a long wedge with a jaw, two pairs of swept horns
    hx, hz = spine[-1][0], spine[-1][2]
    head_dir = np.array(spine[-1]) - np.array(spine[-2]); head_dir /= np.linalg.norm(head_dir)
    fwd = np.array([head_dir[0], 0, head_dir[2]])
    up = np.array([-fwd[2], 0, fwd[0]])
    c0 = np.array([hx, 0, hz])
    M.put(M.capsule(c0, c0 + fwd * 1.15 - up * 0.05, 0.36, 0.17), bands[0])
    M.put(M.capsule(c0 - up * 0.2, c0 + fwd * 1.05 - up * 0.25, 0.25, 0.12), belly)
    for s in (1, -1):
        e = c0 + fwd * 0.45 + up * 0.17 + np.array([0, s * 0.27, 0])
        M.put(M.ellipsoid(e, (0.13, 0.08, 0.1)), eye)
        h0 = c0 + up * 0.3 + np.array([0, s * 0.18, 0])
        M.put(M.tube([h0, h0 - fwd * 0.6 + up * 0.35 + np.array([0, s * 0.2, 0]),
                      h0 - fwd * 1.3 + up * 0.45 + np.array([0, s * 0.32, 0])], [0.12, 0.08, 0.04]), horn)
        h1 = c0 + np.array([0, s * 0.3, 0]) - fwd * 0.1
        M.put(M.tube([h1, h1 - fwd * 0.6 + np.array([0, s * 0.35, 0]) - up * 0.1,
                      h1 - fwd * 1.0 + np.array([0, s * 0.5, 0]) + up * 0.1], [0.08, 0.05, 0.03]), horn)

    # dorsal plates along the spine, tallest over the shoulders
    for i in range(6, 33, 2):
        p = S[i]; r = rad[i]
        h = 0.18 + 0.45 * math.exp(-((i - 26) / 9) ** 2)
        a = p + np.array([0.22, 0, r * 0.7]); b = p + np.array([-0.3, 0, r * 0.7]); c = p + np.array([-0.15, 0, r + h])
        M.put(M.tri(a, b, c, vs * 1.1), plate)
    # tail rudder: a diamond kite
    t0 = S[0]
    for s in (1, -1):
        M.put(M.fan([t0 + np.array([0.9, 0, 0]), t0 + np.array([0.2, s * 0.7, 0.05]), t0 + np.array([-0.9, 0, 0])]), memb2)

    # wings
    sh = S[29] + np.array([0, 0, 0.3])
    hip = S[17]
    for s in (1, -1):
        if pose == "glide":
            J = dict(sh=(sh[0], s * 0.55, sh[2]), el=(0.3, s * 2.6, 1.15), wr=(0.9, s * 4.1, 1.35),
                     f=[(0.1, s * 6.1, 1.25), (-1.3, s * 5.7, 1.0), (-2.6, s * 4.4, 0.75), (-3.0, s * 2.6, 0.5)],
                     hip=(hip[0], s * 0.5, hip[2] + 0.1))
        elif pose == "dive":
            J = dict(sh=(sh[0], s * 0.55, sh[2]), el=(-0.4, s * 1.8, 1.0), wr=(-0.6, s * 2.9, 1.1),
                     f=[(-2.4, s * 3.8, 0.9), (-3.4, s * 3.1, 0.7), (-3.9, s * 2.1, 0.5), (-3.8, s * 1.2, 0.35)],
                     hip=(hip[0], s * 0.5, hip[2] + 0.1))
        elif pose == "display":  # standing, wings raised and spread
            J = dict(sh=(sh[0], s * 0.6, sh[2]), el=(-0.2, s * 2.3, 3.3), wr=(0.5, s * 3.7, 4.8),
                     f=[(-0.4, s * 5.8, 5.6), (-1.8, s * 5.6, 4.0), (-2.7, s * 4.3, 2.5), (-2.9, s * 2.5, 1.5)],
                     hip=(hip[0], s * 0.55, hip[2]))
        else:  # perch: on the wrists, as on front feet, the hand folded up along the arm
            J = dict(sh=(sh[0], s * 0.6, sh[2]), el=(-0.5, s * 1.25, 2.9), wr=(1.1, s * 1.15, 0.1),
                     f=[(-0.7, s * 1.35, 3.3), (-1.7, s * 1.3, 2.7), (-2.3, s * 1.15, 2.0), (-2.5, s * 0.9, 1.4)],
                     hip=(hip[0], s * 0.55, hip[2]))
        M.put(M.tube([J["sh"], J["el"], J["wr"]], [0.2, 0.15, 0.11]), bone)
        for f in J["f"]:
            M.put(M.capsule(J["wr"], f, 0.08, 0.03), bone)
        if pose == "perch":
            w = np.array(J["wr"])
            for d in ((0.45, 0.1), (0.4, -0.2), (0.3, 0.35)):
                M.put(M.capsule(w, w + np.array([d[0], s * d[1], -0.05]), 0.08, 0.05), dark)
        # membrane: from the arm, finger to finger, scalloped, back to the hip
        poly = [J["sh"], J["el"], J["wr"]] + J["f"] + [J["hip"]]
        prev = None
        mem = np.zeros(M.shape, bool)
        mem |= M.fan([J["sh"], J["el"], J["wr"]])
        F = J["f"]
        for k in range(len(F) - 1):
            mid = lerp(lerp(F[k], F[k + 1], 0.5), J["wr"], 0.22)
            mem |= M.tri(J["wr"], F[k], mid) | M.tri(J["wr"], mid, F[k + 1])
        mem |= M.fan([J["sh"], J["wr"], F[-1], J["hip"]])
        mid = lerp(lerp(F[-1], J["hip"], 0.5), J["wr"], 0.15)
        mem |= M.tri(J["wr"], F[-1], mid) | M.tri(J["wr"], mid, J["hip"])
        dist_tip = np.hypot(M.Y, M.X * 0.6)
        M.put(mem & (dist_tip > 4.3), memb2, only_empty=True)
        M.put(mem, memb, only_empty=True)
        # legs: tucked back in flight, standing when perched
        h = np.array(J["hip"])
        if pose in ("perch", "display"):
            kn = h + np.array([0.5, s * 0.3, -0.7]); ft = h + np.array([-0.2, s * 0.15, -1.35])
            toes = [ft + np.array([0.6, s * 0.1, -0.1]), ft + np.array([0.5, s * 0.4, -0.1]), ft + np.array([-0.4, 0, -0.1])]
        else:
            kn = h + np.array([-0.3, s * 0.2, -0.7]); ft = h + np.array([-1.3, s * 0.1, -0.8])
            toes = [ft + np.array([-0.5, s * 0.15, -0.1]), ft + np.array([-0.45, s * -0.1, -0.05])]
        M.put(M.tube([h, kn, ft], [0.32, 0.2, 0.13]), bands[1])
        for t in toes:
            M.put(M.capsule(ft, t, 0.09, 0.05), dark)
    if old:
        # the matriarch: moss and little ferns on the back plates
        top = M.solid() & (M.Z > np.interp(M.X, S[:, 0], S[:, 2]) + 0.2)
        n = M.rng.random(M.shape) < 0.45
        M.put(top & n & ~np.isin(M.m, [memb, memb2, eye]), moss)
    return M


# ============================================================== a person, for scale
def explorer(vs=1 / 8):
    """A generic blocky explorer (2 blocks tall) with a pack and a scarf."""
    M = Model((-0.6, -0.6, 0), (0.6, 0.6, 2.05), vs)
    skin = M.color((214, 170, 130)); cloth = M.color((60, 96, 120)); pants = M.color((70, 60, 52))
    bag = M.color((140, 100, 60)); scarf = M.color((200, 90, 50)); boot = M.color((50, 40, 34))
    M.put(M.box((-0.12, -0.25, 0.0), (0.12, 0.25, 0.75)), pants)
    M.put(M.box((-0.12, -0.25, 0.0), (0.12, 0.25, 0.12)), boot)
    M.put(M.box((-0.13, -0.25, 0.75), (0.13, 0.25, 1.5)), cloth)
    M.put(M.box((-0.13, -0.5, 0.75), (0.13, -0.25, 1.5)), cloth)
    M.put(M.box((-0.13, 0.25, 0.75), (0.13, 0.5, 1.5)), cloth)
    M.put(M.box((-0.13, -0.5, 0.75), (0.13, -0.25, 0.9)), skin)
    M.put(M.box((-0.13, 0.25, 0.75), (0.13, 0.5, 0.9)), skin)
    M.put(M.box((-0.25, -0.25, 1.5), (0.25, 0.25, 2.0)), skin)
    M.put(M.box((-0.26, -0.26, 1.82), (0.26, 0.26, 2.04)), pants)
    M.put(M.box((-0.45, -0.22, 0.85), (-0.13, 0.22, 1.45)), bag)
    M.put(M.box((-0.15, -0.27, 1.38), (0.15, 0.27, 1.52)), scarf)
    return M


def inside_poly(x, y, poly):
    """Even-odd test of points (arrays) against a 2D polygon."""
    poly = np.asarray(poly, np.float32)
    ins = np.zeros(np.shape(x), bool)
    n = len(poly)
    for i in range(n):
        x1, y1 = poly[i]; x2, y2 = poly[(i + 1) % n]
        cond = (y1 > y) != (y2 > y)
        xi = (x2 - x1) * (y - y1) / ((y2 - y1) if y2 != y1 else 1e-9) + x1
        ins ^= cond & (x < xi)
    return ins


# ============================================================== le Dériveur (sky ray, a living island)
def deriveur(vs=0.5, night=False, seed=5):
    """A ray 64 blocks across that glides over the Veil, a meadow and a copse on its back."""
    M = Model((-56, -34, -6), (22, 34, 12), vs, seed)
    top_a = M.color((112, 122, 130), jitter=0.08)
    top_b = M.color((88, 100, 112), jitter=0.08)
    rim = M.color((214, 196, 170), jitter=0.05)
    under = M.color((236, 226, 210), jitter=0.04)
    spot = M.color((255, 182, 70), emit=(9.0 if night else 2.2), jitter=0.0)
    moss = M.color((92, 140, 56), jitter=0.14)
    grass = M.color((110, 160, 62), jitter=0.12)
    trunk = M.color((112, 82, 56), jitter=0.06)
    leaf = M.color((58, 110, 46), jitter=0.12)
    rock = M.color((168, 160, 146), jitter=0.07)
    eye = M.color((255, 200, 90), emit=6.0, jitter=0)
    fin = M.color((150, 176, 196), trans=0.7, rough=0.5, jitter=0.08)
    X, Y, Z = M.P()
    ay = np.abs(Y)
    # planform: a broad swept diamond, wingtips back, a notch at the tail
    half = [(20, 0), (16, 6), (8, 18), (-2, 30), (-7, 32), (-10, 28), (-14, 14), (-17, 6), (-15, 0)]
    poly = half + [(x, -y) for x, y in reversed(half[1:-1])]
    ins = inside_poly(X, Y, poly)
    # thickness and camber
    yy = ay / 32.0
    core = np.exp(-((X + 2) / 13) ** 2) * np.exp(-(Y / 9) ** 2)
    th = 0.8 + 6.0 * core + 1.2 * (1 - yy) ** 2
    curl = 7.0 * np.clip(yy - 0.45, 0, None) ** 2 * 3.2 - 1.2 * np.exp(-((X - 14) / 5) ** 2) * (yy < 0.3)
    zc = curl + 0.6 * np.sin(X / 7.0)
    body = ins & (Z > zc - th * 0.42) & (Z < zc + th * 0.58)
    M.put(body, under)
    topmask = body & (Z > zc + th * 0.05)
    mott = (np.sin(X * 0.7 + Y * 0.3) + np.sin(Y * 0.9 - X * 0.2)) > 0.4
    M.put(topmask, top_a); M.put(topmask & mott, top_b)
    # pale rim along the leading edge and tips
    edge = body & ~inside_poly(X * 1.06 + 0.6, Y * 1.06, poly)
    M.put(edge, rim)
    # amber spots on the underside, rows along the wings
    rng = M.rng
    for _ in range(70):
        sx = rng.uniform(-14, 14); sy = rng.uniform(-28, 28)
        if not inside_poly(np.array([sx]), np.array([sy]), poly)[0]:
            continue
        M.put(M.ellipsoid((sx, sy, 0), (0.7, 0.7, 30)) & body & (Z < zc - th * 0.25), spot)
    # cephalic lobes curling down in front
    for s in (1, -1):
        M.put(M.tube([(16, s * 5, 0.8), (21, s * 6.5, 0.4), (23, s * 6, -1.8), (21.5, s * 5, -3.2)],
                     [1.4, 1.1, 0.8, 0.5]), top_a)
        M.put(M.ellipsoid((16.5, s * 7.0, 1.2), (0.6, 0.45, 0.5)), eye)
    # tail: a long whip with two streamer fins
    T = spline([(-15, 0, 0.5), (-24, 0, 1.5), (-34, 0, 0.5), (-44, 0, -1.5), (-55, 0, -2.0)], 40)
    M.put(M.tube(T, np.linspace(1.6, 0.3, 40)), top_b)
    for s in (1, -1):
        M.put(M.fan([(-38, 0, -0.8), (-44, s * 3.5, -1.0), (-49, s * 1.0, -1.8), (-44, 0, -1.6)]), fin)
    # the back garden: moss, grass, rocks, a copse of small trees
    surf_top = np.zeros(M.shape, bool)
    s_ = M.m > 0
    surf_top[:, :, :-1] = s_[:, :, :-1] & ~s_[:, :, 1:]
    garden = surf_top & (np.hypot((X + 2) / 13, Y / 15) < 1) & ~edge
    n1 = rng.random(M.shape)
    M.put(garden & (n1 < 0.75), moss)
    M.put(garden & (np.hypot((X + 4) / 7, Y / 8) < 1), grass)
    zs = lambda x, y: float(Z[int((x - M.lo[0]) / vs), int((y - M.lo[1]) / vs)][s_[int((x - M.lo[0]) / vs), int((y - M.lo[1]) / vs)]].max())
    for (tx, ty, h) in ((-3, 2, 6), (-6, -3, 5), (0, -5, 4), (-8, 4, 4), (2, 3, 3)):
        z0 = zs(tx, ty)
        M.put(M.box((tx - 0.5, ty - 0.5, z0), (tx + 0.5, ty + 0.5, z0 + h)), trunk)
        M.put(M.ellipsoid((tx, ty, z0 + h + 0.5), (2.6, 2.6, 1.8)) & (M.m == 0), leaf)
    for (rx, ry) in ((4, -2), (-10, -1), (6, 6)):
        z0 = zs(rx, ry)
        M.put(M.ellipsoid((rx, ry, z0), (1.8, 1.5, 1.4)), rock)
    return M


# ============================================================== l'Ombrelle (air jelly)
def ombrelle(vs=1 / 10, r=1.4, glow=1.0, tint=(210, 236, 244), rim=(255, 170, 60), seed=7):
    """A drifting bell of the Veil's upper air, pale, with an amber rim and trailing threads."""
    M = Model((-r - 0.6, -r - 0.6, -9.5), (r + 0.6, r + 0.6, 1.6), vs, seed)
    bell = M.color(tint, trans=0.85, rough=0.3, jitter=0.06)
    inner = M.color((255, 230, 190), emit=1.5 * glow, trans=0.6, jitter=0.05)
    rimc = M.color(rim, emit=6.0 * glow, jitter=0.0)
    thread = M.color((200, 220, 236), trans=0.6, emit=0.4 * glow, jitter=0.05)
    arm = M.color((236, 190, 200), trans=0.7, emit=0.5 * glow, jitter=0.08)
    X, Y, Z = M.P()
    R = np.hypot(X, Y)
    shell = (R / r) ** 2 + (Z / (r * 0.85)) ** 2
    lobe = 1 + 0.06 * np.cos(8 * np.arctan2(Y, X))
    M.put((shell <= lobe) & (shell >= lobe * 0.62) & (Z >= -0.05), bell)
    M.put(M.ellipsoid((0, 0, 0.3), (r * 0.45, r * 0.45, r * 0.4)), inner)
    ang = np.arctan2(Y, X)
    M.put((np.abs(R - r * 0.98) < vs * 1.2) & (np.abs(Z) < vs * 1.2) & (np.cos(16 * ang) > 0.3), rimc)
    rng = M.rng
    for k in range(10):
        a = 2 * np.pi * k / 10 + rng.uniform(-0.1, 0.1)
        L = rng.uniform(5, 9)
        ph = rng.uniform(0, 6)
        pts = [(np.cos(a) * r * (0.95 - 0.05 * t) + 0.25 * np.sin(t * 1.3 + ph),
                np.sin(a) * r * (0.95 - 0.05 * t) + 0.25 * np.cos(t * 1.1 + ph), -t) for t in np.linspace(0, L, 14)]
        M.put(M.tube(pts, [vs * 0.6] * 14), thread)
    for k in range(4):
        a = 2 * np.pi * k / 4 + 0.4
        pts = [(np.cos(a) * 0.3 * (1 + t * 0.1) + 0.2 * np.sin(t * 2 + k), np.sin(a) * 0.3 * (1 + t * 0.1), -t)
               for t in np.linspace(0, 3.5, 10)]
        M.put(M.tube(pts, list(np.linspace(0.22, 0.08, 10))), arm)
    return M


# ============================================================== le Grimpe-strate (cliff gecko)
def grimpe(vs=1 / 16, seed=9):
    """A flat gecko of the cliff, banded like the strata; its amber frill opens when alarmed.
    Belly on the plane z = 0, head toward +X (rotate it onto a wall)."""
    M = Model((-1.6, -0.7, -0.05), (0.9, 0.7, 0.45), vs, seed)
    b = [M.color(c, jitter=0.06) for c in ((222, 206, 170), (172, 124, 76), (118, 112, 106))]
    belly = M.color((236, 222, 200))
    frill = M.color((255, 170, 60), emit=1.2, trans=0.4, jitter=0.05)
    eye = M.color((30, 24, 20))
    pad = M.color((90, 80, 70))
    S = spline([(-1.55, 0.25, 0.06), (-1.1, -0.1, 0.08), (-0.6, 0.0, 0.12), (-0.1, 0.05, 0.14),
                (0.35, 0.0, 0.14), (0.75, 0.0, 0.12)], 30)
    rad = np.interp(np.linspace(0, 1, 30), [0, 0.4, 0.6, 0.85, 1], [0.03, 0.09, 0.14, 0.12, 0.07])
    body = M.tube(S, rad) | M.ellipsoid((0.55, 0, 0.13), (0.22, 0.13, 0.1))
    M.put(body, belly)
    band = np.floor(M.X / 0.16).astype(int) % 3
    for k in range(3):
        M.put(body & (M.Z > 0.1) & (band == k), b[k])
    for s in (1, -1):
        M.put(M.ellipsoid((0.6, s * 0.11, 0.18), (0.04, 0.03, 0.03)), eye)
        M.put(M.fan([(0.38, s * 0.08, 0.18), (0.32, s * 0.42, 0.34), (0.18, s * 0.45, 0.2), (0.2, s * 0.1, 0.14)], vs * 1.2), frill)
        for (hx, hy, fx, fy) in ((0.2, 0.1, 0.45, 0.42), (-0.55, 0.1, -0.75, 0.45)):
            kx = (hx + fx) / 2
            M.put(M.tube([(hx, s * hy, 0.1), (kx, s * (fy * 0.8), 0.12), (fx, s * fy, 0.03)], [0.05, 0.04, 0.03]), b[2])
            M.put(M.ellipsoid((fx, s * fy, 0.02), (0.07, 0.07, 0.025)), pad)
    return M


# ============================================================== le Lanternier (spectral wizard)
def lanternier(vs=1 / 16, glow=1.0, seed=11):
    """A tall robed shape with no face, walking down the Vire at night with a lantern on a staff.
    The hem of its robe frays into mist."""
    M = Model((-0.9, -0.9, -0.2), (0.9, 0.9, 3.3), vs, seed)
    robe = M.color((58, 62, 82), jitter=0.06)
    robe2 = M.color((84, 88, 108), jitter=0.06)
    glyph = M.color((255, 176, 70), emit=1.6 * glow, jitter=0.0)
    void = M.color((6, 6, 10), jitter=0.0)
    eyes = M.color((255, 210, 140), emit=5.0 * glow, jitter=0.0)
    staff = M.color((90, 70, 54))
    metal = M.color((150, 130, 96), rough=0.4)
    lamp = M.color((255, 190, 80), emit=7.0 * glow, jitter=0.0)
    mist = M.color((110, 120, 150), trans=0.8, emit=0.06 * glow, jitter=0.1)
    X, Y, Z = M.P()
    R = np.hypot(X, Y * 1.15)
    rr = 0.2 + 0.34 * (1 - np.clip(Z / 2.4, 0, 1)) ** 0.8
    cone = (R < rr) & (Z > 0.0) & (Z < 2.45)
    M.put(cone, robe)
    folds = np.cos(np.arctan2(Y, X) * 7) > 0.55
    M.put(cone & folds, robe2)
    # hood, a deep cowl facing +X with nothing in it
    hood = M.ellipsoid((0.02, 0, 2.62), (0.3, 0.27, 0.36))
    M.put(hood, robe)
    M.put(M.ellipsoid((0.2, 0, 2.58), (0.2, 0.17, 0.24)), void)
    M.put(M.box((0.33, -0.12, 2.6), (0.4, -0.06, 2.64)) | M.box((0.33, 0.06, 2.6), (0.4, 0.12, 2.64)), eyes)
    M.put(M.tube([(-0.02, 0, 2.75), (-0.2, 0, 3.05), (-0.5, 0, 3.25)], [0.2, 0.1, 0.03]), robe)
    # glyph band down the front
    gl = cone & (X > 0.1) & (np.abs(Y) < 0.035) & (np.sin(Z * 22) > 0.5) & (Z > 0.9) & (Z < 2.2)
    M.put(gl, glyph)
    M.put(cone & (np.abs(Z - 0.75) < 0.04) & (np.cos(np.arctan2(Y, X) * 12) > 0), glyph)
    # sleeves and staff
    M.put(M.capsule((0.05, -0.25, 2.1), (0.35, -0.42, 1.55), 0.12, 0.22), robe)
    M.put(M.capsule((0.05, 0.25, 2.1), (0.2, 0.3, 1.45), 0.12, 0.2), robe2)
    M.put(M.capsule((0.42, -0.45, 0.0), (0.48, -0.45, 3.2), 0.035), staff)
    M.put(M.capsule((0.48, -0.45, 3.15), (0.75, -0.45, 3.05), 0.03), metal)
    M.put(M.capsule((0.75, -0.45, 3.05), (0.75, -0.45, 2.8), 0.015), metal)
    M.put(M.box((0.66, -0.54, 2.55), (0.84, -0.36, 2.8)), metal)
    M.put(M.box((0.68, -0.52, 2.58), (0.82, -0.38, 2.77)), lamp)
    # hem dissolving into mist
    rng = M.rng
    fray = (R < rr + 0.12) & (Z < 0.55) & (Z > -0.2)
    M.put(fray & (rng.random(M.shape) > (0.25 + Z * 1.2)) & (M.m == 0), mist)
    M.m[(Z < 0.4) & (M.m == robe) & (rng.random(M.shape) < 0.5 - Z)] = 0
    return M


# ============================================================== l'Ermite de l'Arche (the hermit)
def ermite(vs=1 / 16, seed=13):
    """The old hermit of the broken arch: kite-cloth cloak, beard, brass goggles, a staff of chimes."""
    M = Model((-0.8, -0.8, 0), (0.8, 0.8, 2.3), vs, seed)
    cloak = [M.color(c, jitter=0.06) for c in ((176, 112, 60), (70, 120, 120), (150, 60, 44), (200, 170, 110))]
    skin = M.color((214, 170, 132))
    beard = M.color((236, 232, 222), jitter=0.04)
    hat = M.color((96, 78, 60))
    brass = M.color((210, 160, 70), rough=0.35)
    lens = M.color((150, 220, 230), emit=0.8, rough=0.1)
    boot = M.color((60, 46, 36))
    wood = M.color((120, 90, 60))
    chime = M.color((190, 196, 200), rough=0.3)
    X, Y, Z = M.P()
    # a hunched body: the torso leans forward
    lean = np.clip((Z - 0.8) * 0.25, 0, None)
    R = np.hypot(X - lean, Y)
    rr = 0.28 + 0.18 * (1 - np.clip(Z / 1.4, 0, 1))
    body = (R < rr) & (Z > 0.1) & (Z < 1.45)
    patch = (np.floor(X / 0.22).astype(int) + 3 * np.floor(Z / 0.25).astype(int) + 2 * np.floor(Y / 0.2).astype(int)) % 4
    for k in range(4):
        M.put(body & (patch == k), cloak[k])
    M.put(M.box((-0.15, -0.22, 0), (0.15, -0.05, 0.12)) | M.box((-0.15, 0.05, 0), (0.15, 0.22, 0.12)), boot)
    hx = 0.36
    M.put(M.ellipsoid((hx, 0, 1.62), (0.22, 0.2, 0.22)), skin)
    M.put(M.ellipsoid((hx + 0.12, 0, 1.38), (0.14, 0.17, 0.3)) & (M.Z < 1.58), beard)
    M.put(M.box((hx + 0.12, -0.17, 1.45), (hx + 0.2, 0.17, 1.6)) & (M.m == 0), beard)
    M.put(M.ellipsoid((hx, 0, 1.82), (0.5, 0.5, 0.05)), hat)
    M.put(M.ellipsoid((hx - 0.02, 0, 1.92), (0.2, 0.19, 0.16)), hat)
    M.put(M.box((hx + 0.12, -0.2, 1.88), (hx + 0.2, 0.2, 1.95)), brass)
    for s in (1, -1):
        M.put(M.ellipsoid((hx + 0.2, s * 0.09, 1.92), (0.04, 0.07, 0.07)), lens)
    # cloak tails flapping back like a kite
    for s in (1, -1):
        M.put(M.fan([(-0.1, s * 0.3, 1.4), (-0.7, s * 0.6, 1.0), (-0.75, s * 0.35, 0.35), (-0.2, s * 0.32, 0.4)], vs * 1.3), cloak[2 if s > 0 else 1])
    # staff with chimes
    M.put(M.capsule((0.62, -0.35, 0.0), (0.68, -0.35, 2.2), 0.04), wood)
    M.put(M.capsule((0.45, -0.35, 1.2), (0.62, -0.35, 1.05), 0.07), skin)
    for k, dz in enumerate((0.25, 0.35, 0.3, 0.42)):
        cx = 0.72 + 0.07 * k
        M.put(M.capsule((cx, -0.35 + 0.04 * (k - 1.5), 2.05), (cx, -0.35 + 0.04 * (k - 1.5), 2.05 - dz), 0.025), chime)
    M.put(M.capsule((0.66, -0.35, 2.12), (0.98, -0.35, 2.1), 0.025), wood)
    return M


# ============================================================== le Fendeur de brume (cloud serpent)
def fendeur(vs=0.5, length=96, seed=15, path=None, girth=1.0):
    """A serpent that swims in the cloud sea; only its sail of fins and its head break the surface.
    `path`: optional list of (x, y, z) control points (model space)."""
    if path is None:
        path = [(-length, -6, -3.0), (-0.8 * length, 6, -1.0), (-0.6 * length, -5, -3.5), (-0.4 * length, 5, -0.5),
                (-0.2 * length, -4, -3.0), (-0.05 * length, 2, 0.5), (0, 0, 3.0), (4, 0, 5.5)]
    P = np.asarray(path, np.float32)
    lo = P.min(0) - 6 * girth; hi = P.max(0) + 9 * girth
    M = Model(lo, hi, vs, seed)
    skin = M.color((214, 218, 226), jitter=0.05)
    skin2 = M.color((176, 182, 198), jitter=0.06)
    sail = M.color((176, 168, 226), trans=0.85, rough=0.4, jitter=0.12)
    spine = M.color((92, 86, 120))
    eye = M.color((255, 190, 80), emit=7.0, jitter=0)
    barb = M.color((240, 226, 200), jitter=0.04)
    n = 120
    S = spline(P, n)
    rad = girth * np.interp(np.linspace(0, 1, n), [0, 0.1, 0.5, 0.9, 0.97, 1], [0.4, 1.4, 2.4, 2.2, 1.8, 1.4])
    body = M.tube(S, rad)
    M.put(body, skin)
    stripe = np.zeros(M.shape, bool)
    for i in range(0, n - 1):
        stripe |= M.capsule(S[i], S[i + 1], rad[i] * 1.01) & (M.Z > S[i][2] + rad[i] * 0.4)
    M.put(stripe & body, skin2)
    # the sail: a row of spines with membrane between, tallest mid-body
    tips = []
    for i in range(6, n - 10, 4):
        h = girth * (2.0 + 4.5 * math.sin(math.pi * i / n) ** 1.5)
        base = S[i] + np.array([0, 0, rad[i] * 0.8])
        tip = base + np.array([-0.8, 0, h])
        tips.append((base, tip))
        M.put(M.capsule(base, tip, 0.25, 0.1), spine)
    for (b0, t0), (b1, t1) in zip(tips, tips[1:]):
        mid = (t0 + t1) / 2 - np.array([0, 0, 0.9 * girth])
        M.put(M.tri(b0, t0, mid, vs * 1.1) | M.tri(b0, mid, b1, vs * 1.1) | M.tri(b1, mid, t1, vs * 1.1), sail, only_empty=True)
    # head: long, with barbels that trail
    h = S[-1]; d = S[-1] - S[-4]; d /= np.linalg.norm(d)
    g = girth
    M.put(M.capsule(h - d * 1.0 * g, h + d * 5.0 * g, 2.2 * girth, 1.1 * girth), skin)
    M.put(M.capsule(h + d * 0.5 * g - np.array([0, 0, 0.9 * girth]), h + d * 4.6 * g - np.array([0, 0, 0.9 * girth]), 1.5 * girth, 0.8 * girth), skin2)
    side = np.array([-d[1], d[0], 0]); side /= (np.linalg.norm(side) or 1)
    up = np.cross(d, side)
    for s in (1, -1):
        M.put(M.ellipsoid(h + d * 2.2 * g + side * s * 1.75 * g + up * 0.7 * g, (0.55 * g, 0.55 * g, 0.45 * g)), eye)
        M.put(M.tube([h + d * 3.6 * g + side * s * 0.6 * g, h + d * 2 * g + side * s * 2.4 * g - up * 1.0 * g,
                      h - d * 2 * g + side * s * 3.2 * g - up * 2.4 * g, h - d * 6 * g + side * s * 3.0 * g - up * 2.0 * g],
                     [0.3 * g, 0.25 * g, 0.18 * g, 0.12 * g]), barb)
        M.put(M.tube([h + d * 0.5 * g + up * 1.0 * g + side * s * 0.5 * g, h - d * 2.5 * g + up * 3.0 * g + side * s * 1.4 * g,
                      h - d * 5.0 * g + up * 3.4 * g + side * s * 1.6 * g], [0.35 * g, 0.22 * g, 0.1 * g]), spine)
    return M


# ============================================================== le Martinet / Pique-roc (cliff swift)
def piqueroc(vs=1 / 16, seed=17):
    M = Model((-0.5, -0.7, -0.1), (0.4, 0.7, 0.2), vs, seed)
    dark = M.color((40, 38, 44)); throat = M.color((230, 222, 210)); tip = M.color((180, 90, 50))
    M.put(M.capsule((-0.3, 0, 0.05), (0.25, 0, 0.05), 0.06, 0.08), dark)
    M.put(M.ellipsoid((0.22, 0, 0.02), (0.06, 0.05, 0.04)), throat)
    for s in (1, -1):
        M.put(M.fan([(0.1, s * 0.05, 0.05), (-0.15, s * 0.65, 0.12), (-0.25, s * 0.6, 0.1), (-0.12, s * 0.05, 0.05)], vs), dark)
        M.put(M.fan([(-0.25, 0, 0.05), (-0.5, s * 0.15, 0.05), (-0.42, 0, 0.05)], vs), dark)
    M.put(M.ellipsoid((0.3, 0, 0.05), (0.03, 0.02, 0.02)), tip)
    return M
