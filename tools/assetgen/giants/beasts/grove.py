"""Le Porte-Bois (the Grovebearer), ~48 tall: a walking forest-hill.

Legs of braided roots, a trunk of a body, arms that branch into fingers, a knot of a head with
two green lights in its hollow and antlers of branches; on its shoulders and back a whole wood
grows, with a spring that falls from its shoulder. Saplings sprout where it steps; cut its
woods and it wakes.
"""
import numpy as np

from common import Model, scatter, shell, spline, tops, v


def grove(vs=0.5, seed=31, stride=0.0):
    M = Model((-16, -22, 0), (16, 22, 60), vs, seed)
    X, Y, Z = M.P()
    bark = M.color((92, 66, 46), jitter=0.08)
    bark2 = M.color((70, 52, 38), jitter=0.08)
    pale = M.color((128, 104, 76), jitter=0.08)
    moss = M.color((82, 124, 52), jitter=0.12)
    grass = M.color((104, 150, 60), jitter=0.12)
    leaf = [M.color(c, jitter=0.12) for c in ((56, 104, 46), (70, 122, 52), (46, 88, 44), (198, 120, 48), (226, 150, 170))]
    glow = M.color((190, 255, 120), emit=8.0, jitter=0.05)
    spore = M.color((220, 255, 150), emit=5.0, jitter=0.05)
    water = M.color((200, 232, 248), emit=0.5, trans=0.4, rough=0.15, jitter=0.05)
    rng = np.random.default_rng(seed)

    # legs: three roots twisted round each other, splaying into feet
    for s, fwd in ((1, stride), (-1, -stride)):
        hip = v(0, s * 6, 20)
        foot = v(fwd, s * 7, 0.5)
        for k in range(3):
            a = k * 2.09
            pts = []
            for t in np.linspace(0, 1, 7):
                c = hip * (1 - t) + foot * t
                tw = a + t * 3.0
                pts.append(c + v(1.3 * np.cos(tw), 1.3 * np.sin(tw), 0))
            M.put(M.tube(pts, np.linspace(2.1, 1.6, 7)), bark if k else bark2)
        for k in range(6):
            a = k * 1.05 + 0.3
            M.put(M.tube([foot + v(0, 0, 1.2), foot + v(3.5 * np.cos(a), 3.5 * np.sin(a), 0.2),
                          foot + v(5.5 * np.cos(a), 5.5 * np.sin(a), -0.4)], [1.1, 0.7, 0.4]), bark2)
    # the trunk of a body, grooved
    body = M.tube(spline([v(-1, 0, 18), v(0, 0, 26), v(1.5, 0, 34), v(0.5, 0, 40)], 12),
                  np.interp(np.linspace(0, 1, 12), [0, 0.4, 0.8, 1], [6.5, 7.5, 9.0, 8.0]))
    M.put(body, bark)
    groove = body & (np.mod(np.arctan2(Y, X - 0.5) * 7 + Z * 0.05, 1.0) < 0.22)
    M.put(groove & shell(M, body), bark2)
    # a hollow in the chest where spores glow
    hol = M.ellipsoid(v(7.5, 0, 31), (3.0, 3.2, 4.2))
    M.m[hol] = 0
    M.put(M.ellipsoid(v(5.0, 0, 31), (2.4, 2.8, 3.8)) & ~hol, bark2)
    for _ in range(18):
        p = v(6.0, 0, 31) + v(rng.uniform(-1, 1.6), rng.uniform(-2.4, 2.4), rng.uniform(-3.4, 3.4))
        M.put(M.ellipsoid(p, (0.35, 0.35, 0.35)), spore)
    # the head: a knot, a hollow face with two lights, antlers of branches
    head = M.ellipsoid(v(2.5, 0, 44.5), (4.5, 4.2, 5.0))
    M.put(head, pale)
    M.m[M.ellipsoid(v(6.4, 0, 44), (1.6, 2.9, 2.0))] = 0
    for s in (1, -1):
        M.put(M.ellipsoid(v(5.0, s * 1.4, 44.2), (0.8, 0.7, 0.8)), glow)
        a0 = v(1.5, s * 2.5, 48)
        M.put(M.tube([a0, a0 + v(-1, s * 3, 4), a0 + v(-2, s * 6, 7), a0 + v(-1, s * 8, 11)], [1.0, 0.7, 0.5, 0.3]), bark2)
        M.put(M.tube([a0 + v(-1, s * 3, 4), a0 + v(1, s * 4.5, 8)], [0.6, 0.3]), bark2)
    # arms that branch into fingers: the right reaches forward, the left hangs low
    for s, reach in ((1, 0.0), (-1, 1.0)):
        sh = v(0.5, s * 9.5, 38)
        el = v(2.0 + 4 * reach, s * 13.5, 28 + 4 * reach)
        wr = v(4.0 + 8 * reach, s * 14.0, 17 + 9 * reach)
        M.put(M.tube([sh, el, wr], [3.0, 2.2, 1.7]), bark)
        for k in range(5):
            a = -0.9 + 0.45 * k
            tip = wr + v(4.5 * np.cos(a) * (0.5 + reach * 0.5) + 1.2, s * (1.5 * np.sin(a) + 1.0), -5.0 + 3 * reach + abs(a))
            M.put(M.tube([wr, (wr + tip) / 2 + v(0.5, 0, 0.6), tip], [0.9, 0.6, 0.3]), bark2)
    # the wood on its shoulders and back: a carpet of moss and grass, and trees
    canopy = M.ellipsoid(v(-2.5, 0, 40.5), (9.5, 19, 6.5)) & (Z > 38)
    M.put(canopy & (M.m == 0), bark2)
    top = tops(M, 2) & (Z > 35) & ~np.isin(M.m, [glow, spore])
    M.put(top, moss)
    scatter(M, tops(M) & (Z > 36), grass, 0.4, seed)
    spots = []
    for k in range(22):
        ty = rng.uniform(-17, 17)
        tx = rng.uniform(-9, 4)
        if ((tx + 2.5) / 9.5) ** 2 + (ty / 19) ** 2 > 0.85 or (abs(ty) < 4.5 and tx > -1):
            continue
        tz = 40.5 + 6.5 * np.sqrt(max(0.0, 1 - ((tx + 2.5) / 9.5) ** 2 - (ty / 19) ** 2)) - 0.5
        spots.append((tx, ty, tz))
    for k, (tx, ty, tz) in enumerate(spots):
        tall = rng.random() < 0.35
        h = rng.uniform(7, 11) if tall else rng.uniform(3.5, 6.5)
        M.put(M.capsule(v(tx, ty, tz - 1), v(tx, ty, tz + h), 0.55, 0.4), bark)
        lc = leaf[int(rng.choice([0, 1, 2, 0, 1, 2, 3, 4]))]
        if tall:  # a spruce
            for j in range(int(h)):
                r = (h - j) * 0.42 + 0.6
                M.put(M.ellipsoid(v(tx, ty, tz + 2 + j), (r, r, 0.6)) & (M.m == 0), leaf[2])
        else:
            r = rng.uniform(2.4, 3.6)
            M.put(M.ellipsoid(v(tx, ty, tz + h + 0.5), (r, r, r * 0.8)) & (rng.random(M.shape) > 0.06) & (M.m == 0), lc)
    # a spring falling from the left shoulder down its arm
    fallm = (np.abs(Y - 11.5) < 0.7) & (np.abs(X + 1.0) < 1.2) & (Z > 6) & (Z < 41)
    M.put(fallm & (M.m == 0), water)
    return M
