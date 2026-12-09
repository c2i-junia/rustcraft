"""L'Arpenteur (the Wanderer), ~72 tall: a hamlet on stilts that walks.

Four endless legs, a shell like a mesa on top with terraces, houses, a lantern tower and a fall
that pours off its edge; a small grave head hangs on a long neck in front, nearly to the ground,
smelling its way. It migrates along the same roads each year; its people trade with the land.
"""
import numpy as np

from common import Model, noise3, tops, v


def wanderer(vs=0.6, seed=61, stride=0.0):
    M = Model((-30, -26, 0), (40, 26, 84), vs, seed)
    X, Y, Z = M.P()
    hide = M.color((132, 118, 102), jitter=0.07)
    hide2 = M.color((104, 92, 82), jitter=0.07)
    knee = M.color((78, 70, 66), jitter=0.06)
    rock = M.color((150, 132, 108), jitter=0.07)
    rock2 = M.color((172, 150, 118), jitter=0.07)
    grass = M.color((104, 150, 64), jitter=0.12)
    wall = M.color((220, 204, 170), jitter=0.05)
    roof = M.color((162, 72, 52), jitter=0.06)
    roof2 = M.color((70, 110, 140), jitter=0.06)
    wood = M.color((104, 76, 50), jitter=0.06)
    lamp = M.color((255, 200, 110), emit=7.0, jitter=0.0)
    water = M.color((200, 232, 248), emit=0.4, trans=0.4, rough=0.15, jitter=0.05)
    eye = M.color((255, 230, 160), emit=4.0, jitter=0.0)
    leaf = M.color((62, 112, 48), jitter=0.12)
    rng = np.random.default_rng(seed)

    # four stilt legs with backward knees, feet like stone pads
    for s in (1, -1):
        for fx, ph in ((14, 1), (-14, -1)):
            off = stride * ph * s
            hip = v(fx * 0.8, s * 12, 58)
            kn = v(fx * 1.25 + off * 0.5, s * 19, 34)
            ft = v(fx * 1.1 + off, s * 17, 0.5)
            M.put(M.tube([hip, kn, ft], [3.6, 2.4, 2.0]), hide2)
            M.put(M.ellipsoid(kn, (3.0, 3.0, 3.0)), knee)
            M.put(M.ellipsoid(ft + v(0, 0, 0.8), (3.6, 3.2, 1.6)), knee)
    # the shell: a mesa, stepped, its underside the hide
    r = np.hypot(X / 1.25, Y)
    under = (r < 20) & (Z > 54) & (Z < 60 + (20 - r) * 0.25)
    M.put(under, hide)
    mesa = (r < 18.5 - np.clip(Z - 62, 0, None) * 0.35) & (Z >= 58) & (Z < 70)
    n = noise3(M, 10, seed)
    mesa &= (Z < 66 + 3 * n) | (r < 9)
    M.put(mesa, rock)
    M.put(mesa & (np.mod(Z, 3) < 1), rock2)
    M.put(tops(M, 1) & mesa, grass)
    # houses on the terraces, a lantern tower in the middle
    for k in range(9):
        a = k * 0.7 + rng.uniform(-0.2, 0.2)
        rr = rng.uniform(7, 14)
        hx, hy = rr * np.cos(a) * 1.25, rr * np.sin(a)
        col = (np.abs(X - hx) < 1) & (np.abs(Y - hy) < 1) & (M.m > 0)
        zs = np.where(col.any(axis=(0, 1)))[0]
        if not len(zs):
            continue
        z0 = M.lo[2] + (zs.max() + 1) * vs
        w, d, h = rng.uniform(2.0, 3.0), rng.uniform(2.0, 2.8), rng.uniform(2.4, 3.6)
        M.put(M.box((hx - w, hy - d, z0), (hx + w, hy + d, z0 + h)), wall)
        rc = roof if k % 3 else roof2
        for j in range(4):
            M.put(M.box((hx - w - 0.6 + j * 0.6, hy - d - 0.4, z0 + h + j * 0.6),
                        (hx + w + 0.6 - j * 0.6, hy + d + 0.4, z0 + h + j * 0.6 + 0.6)), rc)
        M.put(M.box((hx + w - 0.1, hy - 0.5, z0 + 1.0), (hx + w + 0.2, hy + 0.5, z0 + 2.0)), lamp)
    M.put(M.box((-1.5, -1.5, 66), (1.5, 1.5, 80)), wall)
    M.put(M.box((-2.2, -2.2, 78), (2.2, 2.2, 80.5)), wood)
    M.put(M.box((-1.0, -1.0, 80.5), (1.0, 1.0, 82.5)), lamp)
    for _ in range(10):
        a = rng.uniform(0, 6.28)
        rr = rng.uniform(4, 15)
        tx, ty = rr * np.cos(a) * 1.25, rr * np.sin(a)
        M.put(M.ellipsoid(v(tx, ty, 70), (2.0, 2.0, 2.4)) & (M.m == 0) & (Z > 66), leaf)
    # a fall off the back edge
    M.put((np.abs(Y - 4) < 1.2) & (X < -21) & (X > -23.5) & (Z > 8) & (Z < 62), water)
    # the neck, hanging forward and low, the small grave head near the ground
    neck = [v(22, 0, 58), v(32, 0, 52), v(36, 0, 36), v(35, 0, 18), v(33, 0, 10)]
    from common import spline
    M.put(M.tube(spline(neck, 16), np.linspace(4.0, 1.8, 16)), hide2)
    M.put(M.ellipsoid(v(34, 0, 7), (4.2, 3.0, 3.0)), hide)
    for s in (1, -1):
        M.put(M.ellipsoid(v(37.5, s * 1.8, 8), (0.6, 0.6, 0.6)), eye)
    return M
