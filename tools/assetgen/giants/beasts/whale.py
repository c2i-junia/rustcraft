"""La Baleine des Nues (the Cloud Whale), ~120 long: it grazes on clouds.

Pale grey-blue above, white grooved below, long pectoral fins like wings, mossy islets with
little falls riding on its back, crystals where a whale has barnacles; rain falls from its belly
where it passed and its song is heard across the world. Harmless; its back is a place.
"""
import numpy as np

from common import Model, noise3, tops, v


def whale(vs=0.9, seed=111):
    M = Model((-64, -46, -16), (62, 46, 24), vs, seed)
    X, Y, Z = M.P()
    back = M.color((78, 98, 124), jitter=0.06)
    back2 = M.color((60, 78, 102), jitter=0.06)
    belly = M.color((226, 230, 232), jitter=0.04)
    groove = M.color((180, 186, 196), jitter=0.04)
    crystal = M.color((200, 236, 255), emit=2.5, trans=0.5, rough=0.1, jitter=0.05)
    moss = M.color((96, 146, 70), jitter=0.12)
    rock = M.color((150, 144, 136), jitter=0.07)
    eye = M.color((30, 34, 40), jitter=0.0)
    fall = M.color((230, 244, 255), emit=0.5, trans=0.5, rough=0.2, jitter=0.04)
    leaf = M.color((70, 124, 56), jitter=0.12)
    rng = np.random.default_rng(seed)

    t = np.linspace(0, 1, 70)
    S = np.stack([60 - 120 * t, np.zeros_like(t), 2 * np.sin(t * 3.14) - 6 * t ** 3], 1)
    rad = np.interp(t, [0, 0.08, 0.3, 0.6, 0.85, 1], [7, 12, 13, 10, 4, 2.2])
    body = M.tube(S, rad)
    M.put(body, back)
    zc = np.interp(X[:, 0, 0], S[::-1, 0], S[::-1, 2])[:, None, None]
    lower = body & (Z < zc - 1.5)
    M.put(lower, belly)
    M.put(lower & (np.mod(Y, 2.4) < 0.8) & (Z < zc - 5), groove)
    n = noise3(M, 10, seed)
    M.put(body & ~lower & (n > 0.25), back2)
    # flukes
    tail = S[-1]
    for s in (1, -1):
        M.put(M.fan([tail + v(4, 0, 0), tail + v(-8, s * 14, 1), tail + v(-12, s * 10, 0.5), tail + v(-5, s * 2, 0)], 1.5), back2)
    # long pectoral fins, held out like wings
    for s in (1, -1):
        r0 = v(34, s * 10, -5)
        M.put(M.fan([r0, r0 + v(-6, s * 30, 2), r0 + v(-16, s * 36, 0), r0 + v(-10, s * 4, -1)], 1.8), back)
        M.put(M.fan([r0 + v(-6, s * 30, 1), r0 + v(-16, s * 36, -1), r0 + v(-13, s * 33, -1)], 1.9), belly)
        M.put(M.ellipsoid(v(48, s * 9.5, 1.5), (1.4, 0.8, 1.2)), eye)
    # crystals like barnacles on the head
    for _ in range(40):
        p = v(rng.uniform(30, 58), rng.uniform(-8, 8), rng.uniform(6, 10))
        M.put(M.ellipsoid(p, (0.9, 0.9, 1.4)) & body, crystal)
        M.put(M.capsule(p, p + v(0, 0, rng.uniform(1, 2.5)), 0.5, 0.15), crystal)
    # mossy islets riding on its back, with little trees and falls
    for (ix, iy, r) in ((10, -3, 6), (-8, 4, 5), (-24, -1, 4)):
        z0 = np.interp(ix, S[::-1, 0], S[::-1, 2]) + np.interp(ix, S[::-1, 0], rad[::-1]) - 1
        isl = M.ellipsoid(v(ix, iy, z0 + 1.5), (r, r * 0.9, 2.6))
        M.put(isl, rock)
        M.put(tops(M, 1) & isl, moss)
        for _ in range(3):
            tx, ty = ix + rng.uniform(-r * 0.6, r * 0.6), iy + rng.uniform(-r * 0.5, r * 0.5)
            M.put(M.capsule(v(tx, ty, z0 + 3), v(tx, ty, z0 + 6), 0.45), rock)
            M.put(M.ellipsoid(v(tx, ty, z0 + 6.8), (1.8, 1.8, 1.5)) & (M.m == 0), leaf)
        M.put((np.abs(X - ix) < 0.8) & (np.abs(Y - (iy + r * 0.85)) < 0.8) & (Z < z0 + 2) & (Z > z0 - 14) & (M.m == 0), fall)
    return M
