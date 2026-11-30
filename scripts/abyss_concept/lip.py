"""Prints the lip along given angles: radius of the first ground at y 60 and the ground top there.

    python3 lip.py GRID.npy deg [deg...]
"""
import sys
import numpy as np

g = np.load(sys.argv[1], mmap_mode="r")
X0, Z0 = -330, -74
for a in map(float, sys.argv[2:]):
    t = np.radians(a)
    for r in np.arange(120, 320, 0.5):
        ix = int(np.floor(r * np.cos(t))) - X0
        iy = int(np.floor(r * np.sin(t))) - X0
        col = np.asarray(g[ix, iy])
        if col[60 - Z0] != 0:
            top = np.nonzero((col != 0) & (col != 14))[0].max() + Z0
            print(f"{a:7.1f} deg: lip r={r:.1f} at ({r*np.cos(t):.0f}, {r*np.sin(t):.0f}) top y={top}")
            break
