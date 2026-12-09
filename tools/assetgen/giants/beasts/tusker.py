"""Le Mammouth-glacier (the Glacier Tusker), ~30 tall at the hump: the matriarch of the cold.

A shaggy mountain of brown fur, snow on its back and icicles in its hair, tusks of blue ice that
plough the snow fields into roads; a herd of smaller ones follows it. It freezes the water it
wades through.
"""
import numpy as np

from common import Model, noise3, spline, tops, v


def tusker(vs=0.4, seed=51, stride=0.0, trunk_up=0.0):
    M = Model((-22, -12, 0), (26, 12, 34), vs, seed)
    X, Y, Z = M.P()
    fur = [M.color(c, jitter=0.1) for c in ((104, 70, 46), (86, 58, 40), (122, 86, 56))]
    skin = M.color((62, 52, 48), jitter=0.06)
    ice = M.color((176, 226, 246), trans=0.45, rough=0.12, jitter=0.05)
    tusk = M.color((210, 240, 252), emit=0.4, rough=0.2, jitter=0.03)
    snow = M.color((240, 246, 252), jitter=0.03)
    eye = M.color((140, 220, 255), emit=5.0, jitter=0.0)
    rng = np.random.default_rng(seed)

    body = M.ellipsoid(v(-1, 0, 19), (14, 9, 9)) | M.ellipsoid(v(4, 0, 23), (9, 8.5, 9))
    body |= M.ellipsoid(v(-9, 0, 17), (7, 8, 7.5))
    M.put(body, fur[0])
    # legs: pillars, the fur hanging to the feet
    for s in (1, -1):
        for fx, ph in ((7.0, 1), (-10.0, -1)):
            off = stride * ph * s
            top_ = v(fx, s * 5.2, 15)
            foot = v(fx + off, s * 5.6, 0)
            M.put(M.capsule(top_, foot + v(0, 0, 1.5), 3.4, 3.0), fur[1])
            M.put(M.box((foot[0] - 2.6, foot[1] - 2.6, 0), (foot[0] + 2.6, foot[1] + 2.6, 1.6)), skin)
    # head, high domed, small eyes, ears
    hd = v(14, 0, 24)
    M.put(M.ellipsoid(hd, (5.5, 5.0, 6.5)), fur[1])
    M.put(M.ellipsoid(hd + v(-1, 0, 5.5), (4.0, 3.8, 3.0)), fur[2])
    for s in (1, -1):
        M.put(M.ellipsoid(hd + v(3.4, s * 3.2, 1.0), (0.6, 0.6, 0.6)), eye)
        M.put(M.ellipsoid(hd + v(-2.0, s * 4.6, 0), (1.5, 1.0, 2.5)), fur[0])
    # the trunk, hanging and curling, raised when it calls
    tp = [hd + v(5.0, 0, -1.0), hd + v(7.5, 0, -5.0 + 4 * trunk_up), hd + v(8.5, 0, -10 + 12 * trunk_up),
          hd + v(7.0 + 3 * trunk_up, 0, -15 + 20 * trunk_up)]
    M.put(M.tube(spline(tp, 12), np.linspace(1.8, 0.8, 12)), fur[1])
    # tusks of ice, long and curved up
    for s in (1, -1):
        t = spline([hd + v(4.2, s * 2.4, -2.5), hd + v(9.0, s * 4.5, -8.0), hd + v(14.0, s * 4.0, -5.0),
                    hd + v(15.0, s * 2.0, 1.5)], 16)
        M.put(M.tube(t, np.linspace(1.3, 0.45, 16)), tusk)
    # shaggy fur: the lower skin of the body grows hanging strands
    n = noise3(M, 4, seed)
    hang = np.zeros(M.shape, bool)
    for k in range(1, 10):
        sh = np.zeros_like(body)
        sh[:, :, :-k] = body[:, :, k:]
        hang |= sh & (n > -0.2 + k * 0.08) & (Z > 3)
    M.put(hang & (M.m == 0), fur[2])
    stripes = (M.m == fur[0]) & (n > 0.3)
    M.put(stripes, fur[2])
    # snow on its back, icicles hanging from the fur
    M.put(tops(M, 2) & (Z > 22) & (M.m != tusk), snow)
    for _ in range(40):
        x0, y0 = rng.uniform(-16, 10), rng.uniform(-8.5, 8.5)
        col = np.where((np.abs(X[:, 0, 0] - x0) < 0.3))[0]
        if not len(col):
            continue
        j = int((y0 - M.lo[1]) / vs)
        i = col[0]
        solid = np.where(M.m[i, j] > 0)[0]
        if not len(solid):
            continue
        k0 = solid[0]
        z0 = M.lo[2] + k0 * vs
        if z0 < 6:
            continue
        M.put(M.capsule(v(x0, y0, z0), v(x0, y0, z0 - rng.uniform(1.2, 3.0)), 0.35, 0.12), ice)
    return M
