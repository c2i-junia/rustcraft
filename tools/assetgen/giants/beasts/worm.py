"""Le Grand Ver (the Delver Worm), ~90 long: it swims through stone.

Ringed with plates of slate, it bursts from the ground in an arc, a crown of petal-jaws open
round three rings of glowing teeth, then dives again; the tunnels it leaves cut through veins
of ore, and the ground behind it caves in. Its head is the only part that sees daylight long.
"""
import numpy as np

from common import Model, spline, v


def worm(vs=0.6, seed=81, arc=1.0):
    M = Model((-48, -14, -12), (40, 14, 62), vs, seed)
    X, Y, Z = M.P()
    plate = M.color((84, 80, 90), jitter=0.07)
    plate2 = M.color((110, 104, 112), jitter=0.07)
    flesh = M.color((178, 92, 88), jitter=0.08)
    inner = M.color((96, 30, 36), jitter=0.06)
    tooth = M.color((255, 236, 180), emit=5.0, jitter=0.04)
    glow = M.color((255, 150, 60), emit=9.0, jitter=0.03)
    # an arc out of the ground: rises at x=-40, peaks, head turned down at x=+20
    pts = [v(-46, 0, -12), v(-36, 0, 14), v(-20, 0, 44 * arc), v(0, 0, 54 * arc), v(16, 0, 44 * arc), v(24, 0, 30 * arc)]
    S = spline(pts, 60)
    rad = np.interp(np.linspace(0, 1, 60), [0, 0.6, 0.9, 1], [7.5, 8.5, 8.0, 7.0])
    body = M.tube(S, rad)
    M.put(body, plate)
    # rings: every segment a band of a lighter plate and a seam of flesh
    acc = [0.0]
    for i in range(1, len(S)):
        acc.append(acc[-1] + float(np.linalg.norm(S[i] - S[i - 1])))
    # nearest spine sample per voxel of the body (coarse)
    P = np.stack([X[body], Y[body], Z[body]], 1)
    best = np.full(len(P), 1e9, np.float32)
    bi = np.zeros(len(P), np.int32)
    for i, s in enumerate(S):
        d = ((P - s) ** 2).sum(1)
        m = d < best
        best[m] = d[m]
        bi[m] = i
    along = np.asarray(acc, np.float32)[bi]
    ring = np.mod(along, 6.0)
    col = np.where(ring < 0.8, flesh, np.where(ring < 2.8, plate2, plate))
    M.m[body] = col
    # the head: the end turned down, a crown of petal-jaws round the mouth
    head = S[-1]
    d = S[-1] - S[-3]
    d /= np.linalg.norm(d)
    mouth = head + d * 2.0
    M.m[M.ellipsoid(mouth, (6.0, 6.0, 6.0))] = 0
    M.put(M.ellipsoid(head - d * 1.0, (6.6, 6.6, 6.6)) & ~M.ellipsoid(mouth, (6.0, 6.0, 6.0)), inner)
    # teeth: rings inside the throat
    for k, rr in enumerate((5.0, 3.8, 2.6)):
        c = mouth - d * (1.5 + k * 1.6)
        for j in range(14 - 3 * k):
            a = j * 6.28 / (14 - 3 * k)
            u = np.cross(d, v(0, 1, 0))
            u /= np.linalg.norm(u)
            w = np.cross(d, u)
            p = c + (u * np.cos(a) + w * np.sin(a)) * rr
            M.put(M.capsule(p, p + d * 1.4 - (u * np.cos(a) + w * np.sin(a)) * 1.2, 0.45, 0.15), tooth)
    M.put(M.ellipsoid(mouth - d * 6.5, (1.5, 1.5, 1.5)), glow)
    # petals: five plates opening round the mouth
    u = np.cross(d, v(0, 1, 0))
    u /= np.linalg.norm(u)
    w = np.cross(d, u)
    for j in range(5):
        a = j * 6.28 / 5 + 0.3
        e = u * np.cos(a) + w * np.sin(a)
        b0 = head + e * 6.5
        tip = b0 + d * 7.0 + e * 7.5
        side = np.cross(d, e)
        M.put(M.fan([b0 + side * 3.2, b0 - side * 3.2, tip], 1.0), plate2)
        M.put(M.capsule(b0, tip, 0.8, 0.3), plate)
    return M
