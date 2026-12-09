"""Le Crabe-Colline (the Hill Crab), ~24 tall with its hill: a hermit crab that wears a hill.

The hill on its back has grass, two trees, a fallen watchtower: from afar it is a hill, until it
walks. Its legs are red-brown with barnacles, one claw is a crusher as big as a house, its eyes
glow on their stalks. It digs into beaches and fields to sleep, the hill left showing.
"""
import numpy as np

from common import Model, noise3, scatter, tops, v


def hillcrab(vs=0.3, seed=41, raise_claw=0.0):
    M = Model((-16, -18, 0), (28, 18, 28), vs, seed)
    X, Y, Z = M.P()
    shell_c = M.color((150, 72, 52), jitter=0.08)
    dark = M.color((96, 44, 36), jitter=0.07)
    barn = M.color((214, 204, 184), jitter=0.06)
    eye = M.color((255, 220, 90), emit=6.0, jitter=0.0)
    dirt = M.color((116, 86, 60), jitter=0.1)
    grass = M.color((100, 152, 58), jitter=0.12)
    stone = M.color((150, 146, 140), jitter=0.08)
    mossy = M.color((104, 120, 86), jitter=0.1)
    trunk = M.color((104, 78, 52), jitter=0.06)
    leaf = M.color((62, 116, 46), jitter=0.12)
    rng = np.random.default_rng(seed)

    # the body under the hill
    M.put(M.ellipsoid(v(4, 0, 7), (8, 9, 4.5)), shell_c)
    M.put(M.ellipsoid(v(10, 0, 7.5), (4, 6.5, 3.4)), shell_c)
    # the hill: a dome of soil with a grass cap, rock outcrops, two trees, a ruined tower
    hill = M.ellipsoid(v(-2, 0, 9), (13, 14, 11)) & (Z > 8)
    M.put(hill, dirt)
    n = noise3(M, 8, seed)
    M.put(hill & (n > 0.35), stone)
    top = tops(M, 2) & hill
    M.put(top, grass)
    scatter(M, top & (n > 0.1), mossy, 0.3, seed)
    for (tx, ty, h) in ((-6, 6, 6), (-1, -7, 5)):
        z0 = 9 + 11 * np.sqrt(max(0.0, 1 - ((tx + 2) / 13) ** 2 - (ty / 14) ** 2)) - 0.6
        M.put(M.capsule(v(tx, ty, z0), v(tx, ty, z0 + h), 0.5, 0.4), trunk)
        M.put(M.ellipsoid(v(tx, ty, z0 + h + 0.5), (2.8, 2.8, 2.2)) & (M.m == 0), leaf)
    # the ruined watchtower: a ring of stone bricks, broken at the top
    tx, ty = 2.5, 2.0
    z0 = 9 + 11 * np.sqrt(1 - ((tx + 2) / 13) ** 2 - (ty / 14) ** 2) - 1.5
    r = np.hypot(X - tx, Y - ty)
    wall = (r < 2.6) & (r > 1.7) & (Z > z0) & (Z < z0 + 7.5 - 3.0 * ((np.arctan2(Y - ty, X - tx) + 3.14) / 6.28))
    M.put(wall, stone)
    M.put(wall & (rng.random(M.shape) < 0.3), mossy)
    # eyes on stalks
    for s in (1, -1):
        b0 = v(12.5, s * 2.2, 9.5)
        M.put(M.capsule(b0, b0 + v(1.0, s * 0.6, 3.5), 0.45, 0.35), dark)
        M.put(M.ellipsoid(b0 + v(1.0, s * 0.6, 4.0), (0.8, 0.8, 0.8)), eye)
    # six walking legs, two segments each
    for s in (1, -1):
        for k, fx in enumerate((7.0, 2.5, -2.0)):
            hip = v(fx, s * 7.5, 6.5)
            knee = hip + v(1.0 - k, s * 5.0, 4.0)
            foot = hip + v(2.0 - 1.6 * k, s * 9.5, -6.4)
            M.put(M.tube([hip, knee, foot], [1.3, 1.1, 0.5]), shell_c)
            M.put(M.ellipsoid(knee, (1.2, 1.2, 1.2)), dark)
            for _ in range(3):
                p = hip + (knee - hip) * rng.uniform(0.2, 0.9) + v(0, 0, 1.0)
                M.put(M.ellipsoid(p, (0.5, 0.5, 0.4)), barn)
    # the claws: the left a crusher as big as a house, the right a picker
    c0 = v(12, 7.5, 6)
    cm = v(17, 10, 8 + 6 * raise_claw)
    M.put(M.tube([c0, cm], [1.6, 2.0]), shell_c)
    M.put(M.ellipsoid(cm + v(1.5, 0.5, 0.6), (3.6, 2.6, 2.8)), shell_c)
    # the crusher's two fingers, open
    M.put(M.tube([cm + v(3.5, 0.5, 1.8), cm + v(6.5, 0.4, 3.8), cm + v(9.0, 0.2, 3.2)], [1.6, 1.2, 0.5]), dark)
    M.put(M.tube([cm + v(3.5, 0.5, -0.5), cm + v(6.5, 0.4, -1.6), cm + v(8.6, 0.3, -0.6)], [1.3, 1.0, 0.4]), dark)
    for _ in range(6):
        p = cm + v(rng.uniform(-1, 2.5), rng.uniform(-1.2, 1.6), rng.uniform(1.0, 2.6))
        M.put(M.ellipsoid(p, (0.55, 0.55, 0.45)), barn)
    c1 = v(12, -6.5, 6)
    M.put(M.tube([c1, v(15, -8, 7), v(17.5, -7.5, 5)], [1.0, 0.9, 0.5]), shell_c)
    M.put(M.capsule(v(17.5, -7.5, 5), v(19.3, -7.2, 5.4), 0.6, 0.3), dark)
    return M
