"""Placeholder 16x16 textures of the proposed blocks (concept only: the real ones are looked
for in Pixel Perfection first, as the repository's CLAUDE.md asks).

    python3 textures.py OUTDIR
"""
import sys
import os
import math
import numpy as np
from PIL import Image

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
rng = np.random.default_rng(5)
Y, X = np.mgrid[0:16, 0:16]


def save(name, rgb, alpha=None):
    a = np.clip(rgb, 0, 255).astype(np.uint8)
    if alpha is None:
        alpha = np.full((16, 16), 255, np.uint8)
    Image.fromarray(np.dstack([a, alpha.astype(np.uint8)]), "RGBA").save(os.path.join(OUT, name + ".png"))


def base(c, j=10):
    return np.array(c, float)[None, None, :] + rng.normal(0, j, (16, 16, 1))


# bark of the Penchant: pale silver-pink, twisted dark grooves
b = base((196, 178, 168), 6)
groove = (np.sin((X + Y * 0.35) * 1.3) > 0.75)
b[groove] -= 50
save("penchant_log", b)
t = base((214, 196, 170), 5)
R = np.hypot(X - 7.5, Y - 7.5)
t[(np.sin(R * 1.6) > 0.6)] -= 30
t[R > 7] = np.array([180, 160, 150])
save("penchant_log_top", t)
p = base((206, 182, 170), 5)
p[(Y % 4) == 3] -= 40
p[((X + (Y // 4) * 5) % 8 == 0) & ((Y % 4) != 3)] -= 22
save("penchant_planks", p)
# amadou: cap with growth rings, gills under
a = base((232, 216, 182), 5)
a[np.sin(Y * 1.3 + np.sin(X * 0.6)) > 0.7] = (196, 140, 80)
save("amadou", a)
g = base((255, 176, 80), 8)
g[(X % 3) == 0] = (150, 96, 50)
save("amadou_gills", g)
# scales of the Vouivre, in strata bands
s = np.zeros((16, 16, 3))
band = [(226, 210, 172), (176, 122, 70), (112, 108, 104), (200, 168, 120)]
for yy in range(16):
    s[yy] = band[(yy // 4) % 4]
s += rng.normal(0, 6, (16, 16, 1))
cell = ((Y % 4) == 0) | (((X + 2 * ((Y // 4) % 2)) % 4) == 0) & ((Y % 4) < 2)
s[cell] *= 0.72
save("vouivre_scales", s)
# silk of the Ombrelles: pale, woven, translucent
k = base((214, 236, 244), 4)
k[((X + Y) % 4 == 0) | ((X - Y) % 4 == 0)] = (240, 250, 255)
save("ombrelle_silk", k, np.full((16, 16), 170))
# mist glass: frosted white with a swirl
m = base((236, 240, 244), 3)
sw = np.sin(np.hypot(X - 8, Y - 8) * 0.9 + np.arctan2(Y - 8, X - 8) * 2) > 0.6
m[sw] = (250, 252, 255)
m[(X == 0) | (Y == 0) | (X == 15) | (Y == 15)] = (200, 208, 216)
save("brume_glass", m, np.where(sw, 220, 150))
# woven nest
n = base((140, 104, 70), 10)
w = (np.sin(X * 1.2 + Y * 0.4) > 0.3) ^ (np.sin(Y * 1.1 - X * 0.5) > 0.4)
n[w] = (180, 150, 110)
save("nid_tresse", n)
# lamp-fruit block: amber pulp with seeds
f = base((255, 160, 50), 8)
f[np.hypot(X - 7.5, Y - 7.5) > 7.2] = (130, 90, 50)
f[(rng.random((16, 16)) < 0.06)] = (120, 60, 20)
save("lampe_fruit", f)
# cliff beard: hanging strands, transparent between
cb = np.zeros((16, 16, 3)); al = np.zeros((16, 16))
for xx in range(0, 16, 2):
    L = rng.integers(8, 16)
    cb[:L, xx] = (168 + rng.integers(-15, 15), 190, 160)
    al[:L, xx] = 255
save("barbe", cb, al)
print("ok")
