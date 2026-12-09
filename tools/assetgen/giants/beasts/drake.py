"""Le Drac de givre (the Rime Drake), ~40 wingspan: a slender wyvern of the high cold.

Pale blue and white, a ridge of ice crystals down its back, wing membranes like frosted glass,
a breath that freezes: lakes become bridges, waterfalls stand still, snow falls where it passed.
Two legs, the wings are its arms.
"""
import numpy as np

from common import Model, lerp, spline, v


def drake(vs=0.4, seed=91, pose="glide"):
    M = Model((-24, -22, -8), (16, 22, 12), vs, seed)
    X, Y, Z = M.P()
    pale = M.color((206, 222, 236), jitter=0.05)
    blue = M.color((120, 160, 200), jitter=0.06)
    deep = M.color((62, 88, 128), jitter=0.06)
    crystal = M.color((180, 236, 255), emit=1.5, trans=0.5, rough=0.1, jitter=0.05)
    memb = M.color((190, 226, 246), trans=0.75, rough=0.3, jitter=0.08)
    memb2 = M.color((150, 200, 236), trans=0.75, rough=0.3, jitter=0.08)
    eye = M.color((140, 240, 255), emit=8.0, jitter=0.0)
    M.color((220, 250, 255), emit=3.0, trans=0.6, jitter=0.05)

    spine = [v(-22, 0, 1.0), v(-16, 0, 0.2), v(-10, 0, -0.2), v(-4, 0, 0), v(1, 0, 0.4), v(5, 0, 1.4),
             v(9, 0, 2.2), v(12, 0, 2.0)]
    S = spline(spine, 50)
    rad = np.interp(np.linspace(0, 1, 50), [0, 0.3, 0.55, 0.68, 0.8, 0.9, 1], [0.25, 0.7, 1.9, 2.1, 1.0, 0.9, 1.0])
    body = M.tube(S, rad)
    M.put(body, pale)
    M.put(body & (Z > np.interp(X[:, 0, 0], S[:, 0], S[:, 2])[:, None, None] + 0.3), blue)
    # head: long, a crest of crystal, jaw open breathing
    h = S[-1]
    M.put(M.capsule(h, h + v(3.4, 0, -0.6), 1.0, 0.45), blue)
    M.put(M.capsule(h + v(0, 0, -0.7), h + v(3.0, 0, -2.0), 0.6, 0.3), pale)
    for s in (1, -1):
        M.put(M.ellipsoid(h + v(1.0, s * 0.75, 0.4), (0.35, 0.2, 0.25)), eye)
        M.put(M.tube([h + v(-0.4, s * 0.5, 0.7), h + v(-2.4, s * 1.2, 2.2), h + v(-4.4, s * 1.6, 2.6)], [0.4, 0.25, 0.1]), crystal)
    # the ridge of crystals down the back
    for i in range(8, 46, 3):
        p = S[i]
        hgt = 0.6 + 1.6 * np.exp(-((i - 30) / 10) ** 2)
        M.put(M.capsule(p + v(0, 0, rad[i] * 0.6), p + v(-0.6, 0, rad[i] + hgt), 0.35, 0.08), crystal)
    # wings: the arms, a long hand of four fingers
    sh = S[33] + v(0, 0, 0.6)
    for s in (1, -1):
        if pose == "glide":
            J = dict(sh=sh + v(0, s * 1.2, 0), el=v(-1.5, s * 7, 3.0), wr=v(1.0, s * 12, 3.6),
                     f=[v(-1.0, s * 20, 2.4), v(-5.0, s * 18.5, 1.4), v(-9.0, s * 15, 0.6), v(-11.0, s * 9, 0.4)])
        else:  # downstroke
            J = dict(sh=sh + v(0, s * 1.2, 0), el=v(-0.5, s * 6.5, -1.0), wr=v(1.5, s * 10.5, -4.0),
                     f=[v(-0.5, s * 15, -9.0), v(-4.5, s * 14, -8.0), v(-8.0, s * 12, -5.5), v(-10.0, s * 8, -2.5)])
        M.put(M.tube([J["sh"], J["el"], J["wr"]], [0.6, 0.45, 0.35]), deep)
        hip = S[16] + v(0, s * 0.8, 0)
        mem = M.fan([J["sh"], J["el"], J["wr"]])
        F = J["f"]
        for k in range(len(F)):
            M.put(M.capsule(J["wr"], F[k], 0.22, 0.08), deep)
        for k in range(len(F) - 1):
            mid = lerp(lerp(F[k], F[k + 1], 0.5), J["wr"], 0.2)
            mem |= M.tri(J["wr"], F[k], mid) | M.tri(J["wr"], mid, F[k + 1])
        mem |= M.fan([J["sh"], J["wr"], F[-1], hip])
        M.put(mem & (np.abs(Y) > 12), memb2, only_empty=True)
        M.put(mem, memb, only_empty=True)
        # legs tucked under
        kn = S[18] + v(-1.0, s * 1.2, -1.6)
        ft = kn + v(-2.4, 0, -0.6)
        M.put(M.tube([S[18] + v(0, s * 0.8, -0.6), kn, ft], [0.8, 0.5, 0.3]), blue)
    # the tail's end: a fan of crystal
    t0 = S[0]
    for s in (1, -1):
        M.put(M.fan([t0 + v(1.2, 0, 0), t0 + v(-0.5, s * 2.0, 0.2), t0 + v(-1.8, 0, 0)]), crystal)
    return M
