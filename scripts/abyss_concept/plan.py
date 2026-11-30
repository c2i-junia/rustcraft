"""Top-down plan of the voxel grid with hill shading, north up.

    python3 plan.py GRID.npy OUT.png
"""
import sys
import numpy as np
from PIL import Image

g = np.load(sys.argv[1])
NZ = g.shape[2]
Z0 = -74
MIST = -40
pal = np.zeros((32, 3), np.float32)
for k, c in {1: (214, 203, 176), 2: (178, 140, 92), 3: (150, 150, 143), 4: (184, 166, 132), 5: (118, 108, 96),
             6: (70, 112, 42), 7: (84, 136, 50), 8: (112, 92, 62), 9: (66, 116, 48), 10: (42, 84, 38),
             11: (104, 74, 46), 12: (52, 108, 176), 13: (205, 228, 245), 14: (58, 100, 38), 15: (150, 145, 132),
             16: (104, 99, 92), 17: (255, 190, 70), 18: (52, 52, 58), 19: (70, 70, 76), 20: (120, 210, 255),
             21: (222, 204, 150), 23: (230, 220, 120)}.items():
    pal[k] = c
top = np.full(g.shape[:2], -1, np.int32)
mat = np.zeros(g.shape[:2], np.uint8)
for k in range(NZ):
    s = np.asarray(g[:, :, k])
    m = (s != 0) & (s != 22)
    top[m] = k
    mat[m] = s[m]
h = (top + Z0).astype(np.float32)
mist = h < MIST
h = np.where(mist, MIST, h)
img = pal[mat]
gx, gy = np.gradient(h)
shade = np.clip(1 + (-gx * 0.7 + gy * 0.7) * 0.12, 0.55, 1.35)[..., None]
img = img * shade
depth = np.clip((80 - h) / 140, 0, 1)[..., None]
img = img * (1 - 0.35 * depth)
img[mist] = np.array([232, 236, 238]) * (0.94 + 0.06 * np.random.default_rng(1).random((mist.sum(), 1)))
img = np.clip(img, 0, 255).astype(np.uint8)
Image.fromarray(np.transpose(img, (1, 0, 2))[::-1]).save(sys.argv[2])
