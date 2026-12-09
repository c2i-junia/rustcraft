"""Le Fondeur (the Forge Titan), ~32 tall: a walking foundry of basalt and iron.

An anvil for a head with a burning visor, a furnace in its chest whose door glows white-hot,
chimneys on its back that smoke, seams of magma between its plates, a hammer for a right fist.
Its steps leave magma that cools to obsidian; sand it walks on turns to glass.
"""
import numpy as np

from common import Model, noise3, shell, spline, v


def forge(vs=0.4, seed=21, stride=0.0, lift_fist=0.0):
    M = Model((-11, -16, 0), (12, 16, 38), vs, seed)
    X, Y, Z = M.P()
    bas1 = M.color((54, 50, 54), jitter=0.07)
    bas2 = M.color((72, 66, 66), jitter=0.07)
    iron = M.color((96, 70, 56), rough=0.6, jitter=0.08)
    dark = M.color((34, 32, 36), jitter=0.05)
    magma = M.color((255, 112, 26), emit=7.0, jitter=0.06)
    hot = M.color((255, 214, 120), emit=16.0, jitter=0.03)
    soot = M.color((40, 36, 36), jitter=0.05)

    # legs: basalt columns, slightly bowed, knees forward
    for s, fwd in ((1, stride), (-1, -stride)):
        hip, knee, ank = v(-0.5, s * 4.2, 13), v(1.5 + fwd * 0.5, s * 4.6, 7), v(0.2 + fwd, s * 4.6, 2.2)
        M.put(M.tube([hip, knee, ank], [3.0, 2.6, 2.3]), bas1)
        M.put(M.box((ank[0] - 3.4, ank[1] - 2.8, 0), (ank[0] + 3.8, ank[1] + 2.8, 2.6)), bas2)
        # a glowing sole
        M.put(M.box((ank[0] - 3.4, ank[1] - 2.8, 0), (ank[0] + 3.8, ank[1] + 2.8, 0.45)), magma)
        M.put(M.ellipsoid(knee + v(1.4, 0, 0), (1.6, 2.2, 1.8)), iron)
    # pelvis and the great barrel of the chest
    M.put(M.ellipsoid(v(0, 0, 14), (5, 7.5, 3.5)), bas2)
    chest = M.ellipsoid(v(0.5, 0, 21.5), (6.5, 9.5, 8.0)) | M.ellipsoid(v(-0.5, 0, 26), (6.0, 11, 4.5))
    M.put(chest, bas1)
    # iron bands round the chest
    for z0 in (17.5, 20.5):
        M.put(chest & shell(M, chest) & (np.abs(Z - z0) < 0.5), iron)
    # the furnace: a door in the chest, its bars and the fire behind
    door = M.box((5.2, -3.2, 18.5), (8.0, 3.2, 24.5))
    M.m[door] = 0
    M.put(M.box((3.6, -3.2, 18.5), (5.2, 3.2, 24.5)), hot)
    for y0 in (-2.2, -0.6, 1.0, 2.6):
        M.put(M.box((5.0, y0 - 0.25, 18.3), (6.4, y0 + 0.25, 24.7)), dark)
    M.put(M.box((4.8, -3.8, 18.0), (6.8, 3.8, 18.6)) | M.box((4.8, -3.8, 24.4), (6.8, 3.8, 25.0)), iron)
    # shoulders: huge pauldrons, chimneys behind them
    for s in (1, -1):
        M.put(M.ellipsoid(v(-0.5, s * 10.5, 27.5), (5.0, 4.8, 4.0)), bas2)
        M.put(M.ellipsoid(v(-0.5, s * 10.5, 29.2), (4.2, 4.0, 1.6)), iron)
    for (cy, h) in ((-4.0, 8.5), (0.5, 10.5), (4.5, 7.0)):
        c0 = v(-5.0, cy, 25)
        M.put(M.capsule(c0, c0 + v(-1.0, 0, h), 1.3, 1.1), iron)
        M.put(M.capsule(c0 + v(-1.0, 0, h - 0.4), c0 + v(-1.0, 0, h + 0.3), 0.8), hot)
    # the head: an anvil on a short neck, a burning visor, a horn forward
    M.put(M.box((-2.5, -2.0, 29.5), (2.0, 2.0, 31.5)), dark)
    M.put(M.box((-2.4, -2.6, 31.2), (2.2, 2.6, 34.5)), iron)
    M.put(M.box((-4.6, -3.4, 34.5), (4.0, 3.4, 36.4)), dark)
    M.put(M.capsule(v(3.8, 0, 35.5), v(9.0, 0, 36.0), 1.2, 0.25), dark)
    M.put(M.box((-6.0, -2.0, 35.2), (-4.4, 2.0, 36.4)), dark)
    M.put(M.box((2.0, -2.2, 32.4), (2.4, 2.2, 33.2)), hot)
    # arms: the left hangs, dripping; the right ends in a hammer of iron
    shl, shr = v(-0.5, 11, 26.5), v(-0.5, -11, 26.5)
    M.put(M.tube(spline([shl, v(1.5, 13.5, 19), v(3.0, 13.0, 12)], 10), np.linspace(2.6, 2.2, 10)), bas1)
    M.put(M.ellipsoid(v(3.4, 13.0, 10.5), (2.4, 2.1, 2.6)), bas2)
    for k, (dy, dz) in enumerate(((-0.6, 7.6), (0.7, 6.0), (0.1, 3.0))):
        M.put(M.capsule(v(3.6, 13.0 + dy, 9), v(3.8, 13.0 + dy, dz), 0.45, 0.3), magma)
    elbow = v(2.5, -14.0, 19 + lift_fist * 6)
    fist = v(4.5, -14.0, 11 + lift_fist * 16)
    M.put(M.tube([shr, elbow, fist], [2.8, 2.6, 2.4]), bas1)
    M.put(M.box((fist[0] - 3.2, fist[1] - 3.0, fist[2] - 3.6), (fist[0] + 3.2, fist[1] + 3.0, fist[2] + 1.4)), iron)
    M.put(M.box((fist[0] - 3.3, fist[1] - 3.1, fist[2] - 3.7), (fist[0] + 3.3, fist[1] + 3.1, fist[2] - 3.1)), hot)
    # seams of magma between the plates: thin bands of a noise on the skin of the basalt
    n = noise3(M, 16, seed)
    skin = shell(M) & np.isin(M.m, [bas1, bas2])
    M.put(skin & (np.abs(n) < 0.035), magma)
    # soot round the chimneys and the furnace
    M.put(skin & (X < -4) & (Z > 22) & (noise3(M, 3, seed + 1) > 0.2), soot)
    return M
