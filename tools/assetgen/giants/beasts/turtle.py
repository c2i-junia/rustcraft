"""La Tortue-Archipel (the Archipelago Turtle), ~100 long: an island that is an animal.

Its shell is an island with a beach, palms, a ruined arch and a spring; barnacle reefs on its
flanks; a head the size of a ship rises from the sea. It sleeps a season, surfaces, and swims to
the next sea; when it dives, a whirlpool.
"""
import numpy as np

from common import Model, noise3, tops, v


def turtle(vs=0.8, seed=71, head_up=1.0):
    M = Model((-52, -40, -10), (62, 40, 34), vs, seed)
    X, Y, Z = M.P()
    shell1 = M.color((96, 110, 82), jitter=0.08)
    shell2 = M.color((70, 86, 66), jitter=0.08)
    skin = M.color((92, 110, 86), jitter=0.07)
    skin2 = M.color((66, 80, 64), jitter=0.07)
    sand = M.color((226, 208, 150), jitter=0.06)
    grass = M.color((104, 156, 62), jitter=0.12)
    rock = M.color((150, 144, 134), jitter=0.08)
    barn = M.color((214, 206, 188), jitter=0.06)
    coral = M.color((232, 120, 100), jitter=0.1)
    trunk = M.color((132, 100, 66), jitter=0.06)
    frond = M.color((70, 140, 58), jitter=0.12)
    eye = M.color((255, 224, 120), emit=5.0, jitter=0.0)
    rng = np.random.default_rng(seed)

    # the shell: a low dome, plates outlined
    sh = ((X + 2) / 46) ** 2 + (Y / 34) ** 2 + (Z / 20) ** 2 <= 1
    M.put(sh, shell1)
    plates = (np.abs(np.sin(X * 0.16 + np.sin(Y * 0.12) * 1.6)) < 0.12) | (np.abs(np.sin(Y * 0.18)) < 0.1)
    M.put(sh & plates, shell2)
    # the island on top: sand rim, grass, rocks
    top = tops(M, 2) & sh & (Z > 4)
    n = noise3(M, 12, seed)
    M.put(top & (Z < 9), sand)
    M.put(top & (Z >= 9), grass)
    M.put(top & (Z >= 9) & (n > 0.35), rock)
    # barnacles and coral on the flanks, at the waterline
    flank = sh & (Z > -2) & (Z < 4) & (rng.random(M.shape) < 0.12)
    M.put(flank, barn)
    M.put(sh & (Z > -1) & (Z < 2.5) & (n > 0.25) & (rng.random(M.shape) < 0.5), coral)
    # palms
    for _ in range(9):
        a = rng.uniform(0, 6.28)
        rr = rng.uniform(0.2, 0.7)
        px, py = -2 + 46 * rr * np.cos(a), 34 * rr * np.sin(a)
        pz = 20 * np.sqrt(max(0.0, 1 - rr ** 2)) - 1
        h = rng.uniform(7, 11)
        lean = v(rng.uniform(-2, 2), rng.uniform(-2, 2), 0)
        tip = v(px, py, pz + h) + lean
        M.put(M.tube([v(px, py, pz), v(px, py, pz + h * 0.5) + lean * 0.3, tip], [0.6, 0.5, 0.4]), trunk)
        for k in range(6):
            b = k * 1.05
            M.put(M.tube([tip, tip + v(2.8 * np.cos(b), 2.8 * np.sin(b), 0.6), tip + v(5 * np.cos(b), 5 * np.sin(b), -1.6)],
                         [0.5, 0.4, 0.2]), frond)
    # a ruined arch
    for s in (1, -1):
        M.put(M.box((8, s * 5 - 1, 17), (10, s * 5 + 1, 26)), rock)
    M.put(M.box((8, -6, 25), (10, 2, 27)), rock)
    # the head, out of the water, on a thick neck
    neck = [v(40, 0, 0), v(48, 0, 4 + 4 * head_up), v(54, 0, 8 + 8 * head_up)]
    from common import spline
    M.put(M.tube(spline(neck, 10), np.linspace(8, 6.5, 10)), skin)
    hd = neck[-1] + v(4, 0, 2)
    M.put(M.ellipsoid(hd, (8, 6.5, 5.5)), skin)
    M.put(M.ellipsoid(hd + v(5.0, 0, -2.2), (3.5, 5.2, 2.4)), skin2)
    for s in (1, -1):
        M.put(M.ellipsoid(hd + v(3.5, s * 5.2, 1.4), (1.2, 0.8, 1.0)), eye)
    scale_spots = (M.m == skin) & (n > 0.3)
    M.put(scale_spots, skin2)
    # flippers, the front one sweeping
    for s in (1, -1):
        M.put(M.tube([v(24, s * 26, -2), v(34, s * 40, -4), v(30, s * 46, -6)], [5, 3.5, 2]), skin2)
        M.put(M.tube([v(-30, s * 24, -3), v(-40, s * 32, -5)], [4, 2.5]), skin2)
    return M
