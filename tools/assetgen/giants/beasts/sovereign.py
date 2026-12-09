"""Le Souverain des Cimes (the Peak Sovereign): a robed titan the size of a mountain, ~96 tall.

Its robe is a mountainside of strata with ledges where trees grow and thin falls run down; its
shoulders carry glaciers; a hood of dark rock under a crown of ice hides all but two pale eyes;
it leans on a monolith carved with glowing runes. It crosses the world once in a long while.
"""
import numpy as np

from common import Model, bands, noise3, scatter, shell, spline, tops, v


def sovereign(vs=1.0, seed=11, stride=0.0):
    M = Model((-26, -34, 0), (30, 34, 104), vs, seed)
    X, Y, Z = M.P()
    sand = M.color((170, 146, 110), jitter=0.06)
    grey = M.color((112, 108, 106), jitter=0.07)
    dark = M.color((72, 68, 68), jitter=0.07)
    rust = M.color((128, 86, 60), jitter=0.07)
    hood = M.color((48, 46, 54), jitter=0.06)
    snow = M.color((242, 246, 252), jitter=0.03)
    ice = M.color((170, 220, 240), trans=0.55, rough=0.15, jitter=0.05)
    eye = M.color((170, 230, 255), emit=6.0, jitter=0.0)
    rune = M.color((90, 230, 210), emit=8.0, jitter=0.0)
    moss = M.color((86, 126, 60), jitter=0.12)
    leaf = M.color((52, 92, 54), jitter=0.12)
    fall = M.color((214, 238, 250), emit=0.6, trans=0.4, rough=0.2, jitter=0.05)
    face = M.color((14, 14, 20), jitter=0.03)

    n = noise3(M, 30, seed)
    # ---- the robe: a skirt of rock from the ground to the waist, ellipse widening downward,
    # stepped into ledges every 7 blocks
    zt = np.clip(Z / 44.0, 0, 1)
    rx = 17 - 8 * zt ** 0.8 + 1.6 * n
    ry = 19 - 9 * zt ** 0.8 + 1.6 * n
    ledge = (np.floor(Z / 7) * 7)
    step_in = 0.9 * (Z - ledge) / 7
    robe = ((X + 1) / (rx - step_in)) ** 2 + (Y / (ry - step_in)) ** 2 <= 1
    robe &= Z < 46
    # the front opens over a striding leg
    M.put(robe, grey)
    strata = noise3(M, 60, seed + 1) * 4 + Z * 0.35
    bands(M, robe, [sand, grey, rust, dark, sand, grey], np.mod(strata, 6.0), [1, 2, 3, 4, 5])
    # feet: two boulders out of the hem, one forward
    M.put(M.ellipsoid(v(15 + stride, 7, 3), (7, 5, 4)), dark)
    M.put(M.ellipsoid(v(10 - stride, -8, 3), (7, 5, 4)), dark)
    # ---- torso
    torso = M.ellipsoid(v(1, 0, 58), (11, 15, 16)) | M.ellipsoid(v(0, 0, 46), (10, 12, 8))
    M.put(torso, grey)
    bands(M, torso, [grey, dark, sand], noise3(M, 18, seed + 2), [-0.3, 0.4])
    # a mantle draped over the shoulders, into big pauldrons
    for s in (1, -1):
        M.put(M.ellipsoid(v(0, s * 15, 70), (9, 9, 7)), dark)
        M.put(M.ellipsoid(v(-1, s * 16, 74), (8, 7, 4)), grey)
    # ---- the hood and the face in its shadow
    M.put(M.ellipsoid(v(2, 0, 80), (9, 9, 11)), hood)
    cave = M.ellipsoid(v(9, 0, 78), (5, 5.5, 6.5))
    M.m[cave] = 0
    M.put(M.ellipsoid(v(4, 0, 77), (4, 4.2, 5.5)) & ~cave, face)
    M.put(M.ellipsoid(v(6.2, 0, 76), (3.4, 4.0, 4.4)), face)
    # the brim of the hood juts over the face, which stays in its shadow
    M.put(M.ellipsoid(v(7.5, 0, 84.5), (4.5, 7.5, 2.6)) & (Z > 82), hood)
    for s in (1, -1):
        M.put(M.capsule(v(7.5, s * 5.6, 84), v(9.5, s * 5.2, 72), 1.6, 1.1), hood)
    for s in (1, -1):
        M.put(M.ellipsoid(v(9.2, s * 2.3, 78.5), (0.7, 0.75, 0.6)), eye)
    # a crown of ice spires
    rng = np.random.default_rng(seed)
    for k in range(9):
        a = -1.2 + 2.4 * k / 8
        base = v(0 + 5 * np.cos(a), 7 * np.sin(a), 88)
        tip = base + v(rng.uniform(-1, 1), rng.uniform(-1, 1) + np.sin(a) * 2, rng.uniform(6, 13))
        M.put(M.capsule(base, tip, 1.6, 0.4), ice)
    # ---- arms: the right one holds the monolith, the left hangs
    sh_r, sh_l = v(1, -16, 68), v(1, 16, 68)
    M.put(M.tube(spline([sh_r, v(5, -21, 56), v(9, -22, 45)], 10), np.linspace(5.5, 4, 10)), dark)
    M.put(M.ellipsoid(v(10, -22, 42), (4, 4, 4.5)), grey)
    M.put(M.tube(spline([sh_l, v(2, 21, 54), v(4, 21, 40)], 10), np.linspace(5.5, 4, 10)), dark)
    M.put(M.ellipsoid(v(4.5, 21, 36), (4, 3.6, 4.5)), grey)
    # the monolith: a slab from the ground past the head
    mono = M.box((8.5, -26, 0), (13.5, -19, 98))
    mono &= ~(M.box((8.5, -26, 94), (13.5, -19, 98)) & ((X - 8.5) + (Z - 94) > 4))
    M.put(mono, dark)
    runes = np.zeros(M.shape, bool)
    for k in range(14):
        z0 = 10 + k * 6 + rng.uniform(-1, 1)
        y0 = -22.5 + rng.uniform(-1.6, 1.6)
        if rng.random() < 0.5:
            runes |= M.box((12.6, y0 - rng.uniform(0.5, 2.2), z0), (13.6, y0 + rng.uniform(0.5, 2.2), z0 + 1))
        else:
            runes |= M.box((12.6, y0 - 0.5, z0 - rng.uniform(1, 2.5)), (13.6, y0 + 0.5, z0 + rng.uniform(1, 2.5)))
    runes &= mono
    M.put(runes, rune)
    # ---- snow on everything that faces up above the waist, glaciers on the shoulders
    top = tops(M, 2)
    sn = top & (Z > 50 + 6 * n) & ~np.isin(M.m, [eye, rune, ice, face]) & ~((X > 5) & (Z > 70) & (np.abs(Y) < 8))
    M.put(sn, snow)
    for s in (1, -1):
        gl = M.ellipsoid(v(-1, s * 17, 76), (7, 6, 3)) & (M.m == 0)
        M.put(gl & (Z > 75), ice)
    # ---- ledges of the robe: moss, little spruces, falls
    lt = tops(M) & robe & (Z > 3) & (Z < 44)
    scatter(M, lt, moss, 0.75, seed)
    for k in range(26):
        a = rng.uniform(-2.6, 2.6)
        lvl = int(rng.integers(1, 6)) * 7
        zt_ = lvl / 44.0
        r = (17 - 8 * zt_ ** 0.8) - 0.4
        px, py = -1 + r * np.cos(a), (19 - 9 * zt_ ** 0.8) * np.sin(a) * 0.95
        h = rng.uniform(2.5, 5)
        M.put(M.capsule(v(px, py, lvl), v(px, py, lvl + h), 0.5), rust)
        M.put(M.capsule(v(px, py, lvl + 1.2), v(px, py, lvl + h + 2.2), 1.6, 0.4) & (M.m == 0), leaf)
    for k, a in enumerate((-0.5, 0.35, 0.9)):
        px = -1 + 15 * np.cos(a)
        py = 17 * np.sin(a)
        fallm = (np.abs((X - px) * np.sin(a) - (Y - py) * np.cos(a)) < 0.9) & robe & shell(M, robe) & (Z < 30 + 6 * k)
        M.put(fallm, fall)
    return M
