"""Queries on the prototype's voxel grid (v4_grid.npy): world x, y (north), z (height)."""
import os
import numpy as np

X0, Z0 = -330, -74
GRID = os.environ.get("ABYSS_GRID", os.path.join(os.path.dirname(__file__), "../../../target/abyss-life/v4_grid.npy"))
_g = None


def grid():
    global _g
    if _g is None:
        _g = np.load(GRID, mmap_mode="r")
    return _g


def solid_at(x, y, z):
    g = grid()
    i, j, k = int(np.floor(x)) - X0, int(np.floor(y)) - X0, int(np.floor(z)) - Z0
    if not (0 <= i < g.shape[0] and 0 <= j < g.shape[1] and 0 <= k < g.shape[2]):
        return False
    return g[i, j, k] != 0


def top(x, y, below=140):
    """Height of the top of the highest solid cell of column (x, y) under `below`."""
    g = grid()
    col = np.asarray(g[int(np.floor(x)) - X0, int(np.floor(y)) - X0, : int(below) - Z0])
    nz = np.nonzero(col)[0]
    return None if not len(nz) else int(nz[-1]) + Z0 + 1


def wall(theta, z, r_out=325, r_in=120):
    """Point of the cliff face seen from the void along angle theta at height z (marching inward
    from the outside), and the radius there."""
    for r in np.arange(r_out, r_in, -0.5):
        x, y = r * np.cos(theta), r * np.sin(theta)
        if not solid_at(x, y, z):
            return (x, y, z), r
    return None, None


def cells(mat, zlo, zhi, rmin=0, rmax=400):
    g = grid()
    sub = np.asarray(g[:, :, zlo - Z0: zhi - Z0])
    idx = np.argwhere(sub == mat)
    xy = idx[:, :2] + X0
    r = np.hypot(xy[:, 0], xy[:, 1])
    keep = (r >= rmin) & (r <= rmax)
    out = idx[keep].copy()
    out[:, :2] += X0
    out[:, 2] += zlo
    return out
