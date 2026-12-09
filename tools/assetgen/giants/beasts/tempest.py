"""Le Ciel-Serpent (the Tempest Wyrm), ~110 long: a wingless serpent that swims in storms.

Slate-dark, banded with lines of storm-blue light, sails of membrane along its back that catch
the wind, long whiskers and antlers of horn; it comes with the storm, and lightning follows it
down to the ground. It never lands.
"""
import numpy as np

from common import Model, spline, v


def tempest(vs=0.7, seed=101):
    M = Model((-70, -40, -18), (52, 40, 26), vs, seed)
    X, Y, Z = M.P()
    slate = M.color((52, 58, 70), jitter=0.07)
    slate2 = M.color((74, 82, 98), jitter=0.07)
    belly = M.color((150, 160, 170), jitter=0.05)
    bolt = M.color((120, 220, 255), emit=9.0, jitter=0.03)
    sail = M.color((96, 140, 190), trans=0.7, rough=0.3, jitter=0.08)
    horn = M.color((214, 206, 190), jitter=0.04)
    eye = M.color((190, 245, 255), emit=12.0, jitter=0.0)
    # a sinuous body in 3D: two S-curves, the head ahead
    t = np.linspace(0, 1, 90)
    xs = -66 + 108 * t
    ys = 22 * np.sin(t * 9.0) * (0.4 + 0.6 * t)
    zs = 8 * np.sin(t * 6.0 + 1.0) * (1 - t * 0.6)
    S = np.stack([xs, ys, zs], 1)
    rad = np.interp(t, [0, 0.15, 0.7, 0.92, 1], [0.6, 2.6, 4.2, 3.6, 3.2])
    body = M.tube(S, rad)
    M.put(body, slate)
    # bands of light along it
    acc = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(S, axis=0), axis=1))])
    P = np.stack([X[body], Y[body], Z[body]], 1)
    best = np.full(len(P), 1e9, np.float32)
    bi = np.zeros(len(P), np.int32)
    for i, s in enumerate(S):
        d = ((P - s) ** 2).sum(1)
        m = d < best
        best[m] = d[m]
        bi[m] = i
    along = acc[bi]
    rel = Z[body] - S[bi, 2]
    col = np.where(rel < -rad[bi] * 0.45, belly, np.where(np.mod(along, 7.0) < 0.7, bolt,
                   np.where(np.mod(along, 7.0) < 2.5, slate2, slate)))
    M.m[body] = col
    # sails along the back: fans every few samples
    for i in range(8, 80, 4):
        p = S[i]
        d = S[i + 1] - S[i - 1]
        d /= np.linalg.norm(d)
        up = v(0, 0, 1)
        hgt = rad[i] + 3.0 + 3.0 * np.sin(i * 0.3) ** 2
        M.put(M.fan([p + up * rad[i] * 0.7 + d * 1.6, p + up * hgt - d * 1.0, p + up * rad[i] * 0.7 - d * 2.2]), sail)
    # the head: a long muzzle, whiskers, antlers
    h = S[-1]
    d = S[-1] - S[-4]
    d /= np.linalg.norm(d)
    side = np.cross(d, v(0, 0, 1))
    side /= np.linalg.norm(side)
    M.put(M.capsule(h, h + d * 8.0, 3.4, 1.6), slate2)
    M.put(M.capsule(h + v(0, 0, -1.5), h + d * 7.0 + v(0, 0, -2.4), 2.2, 1.0), belly)
    for s in (1, -1):
        M.put(M.ellipsoid(h + d * 2.5 + side * s * 2.4 + v(0, 0, 1.3), (0.7, 0.7, 0.5)), eye)
        a0 = h + side * s * 1.6 + v(0, 0, 2.4)
        M.put(M.tube([a0, a0 - d * 3 + side * s * 2 + v(0, 0, 3), a0 - d * 7 + side * s * 3.5 + v(0, 0, 4.5)],
                     [0.7, 0.45, 0.2]), horn)
        M.put(M.tube([a0 - d * 3 + side * s * 2 + v(0, 0, 3), a0 - d * 4 + side * s * 1 + v(0, 0, 6.5)], [0.35, 0.15]), horn)
        w0 = h + d * 6.5 + side * s * 1.2
        M.put(M.tube(spline([w0, w0 + d * 3 + side * s * 4 + v(0, 0, -2), w0 + d * 1 + side * s * 9 + v(0, 0, -5),
                             w0 - d * 4 + side * s * 12 + v(0, 0, -6)], 14), np.linspace(0.35, 0.12, 14)), slate2)
    return M
