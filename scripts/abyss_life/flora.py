"""Plants, nests and built things of the upper Abyss, as voxel models.

Plants are blocks in the game, so they are modelled at one voxel per block (vs = 1)
unless they are small decorations (seeds, fruits)."""
import math
import numpy as np
from vox import Model
from creatures import spline, explorer


# ------------------------------------------------------------ l'Amadouvier (bracket fungus)
def amadou(r=5.0, vs=1.0, seed=21):
    """A half-disc shelf growing out of a wall at x = 0, toward +X, top at z ~ 0.
    Cream cap with ochre growth rings, amber gills under it that glow faintly at night."""
    M = Model((-1, -r - 1, -2.5), (r + 1, r + 1, 1.5), vs, seed)
    cap = M.color((232, 216, 182), jitter=0.05)
    ring = M.color((196, 140, 80), jitter=0.06)
    gill = M.color((255, 186, 90), emit=0.9, jitter=0.06)
    X, Y, Z = M.P()
    d = np.hypot(X / r, Y / r)
    dome = 0.9 * (1 - d ** 2)
    shelf = (X > -0.5) & (d <= 1) & (Z <= dome) & (Z >= dome - 1.6 - 0.4 * (1 - d))
    M.put(shelf, cap)
    M.put(shelf & (np.cos(d * 14) > 0.55) & (Z > dome - 0.9), ring)
    M.put(shelf & (Z < dome - 1.1), gill)
    return M


# ------------------------------------------------------------ la Barbe-de-falaise (hanging moss)
def barbe(n=7, L=10, vs=1.0, seed=23):
    """Strands of silver-sage moss hanging from z = 0 down, spread along Y."""
    M = Model((-0.5, -n - 0.5, -L - 2.5), (0.5, n + 0.5, 0.5), vs, seed)
    c = [M.color((168, 190, 160), trans=0.3, jitter=0.1), M.color((140, 168, 140), trans=0.3, jitter=0.1)]
    rng = M.rng
    for k in range(-n, n + 1):
        if rng.random() < 0.3:
            continue
        ln = int(L * rng.uniform(0.35, 1.0) * (1 - 0.5 * abs(k) / n))
        M.put(M.box((-0.4, k - 0.4, -ln), (0.4, k + 0.4, 0)), c[k % 2])
    return M


# ------------------------------------------------------------ le Penchant (leaning parasol tree)
def penchant(h=12, lean=6, rad=6, vs=1.0, seed=25):
    """A tree of the needles' tops: a pale trunk leaning out over the void (+X), a flat
    layered parasol, roots that hang over the edge."""
    M = Model((-4, -rad - 2, -10), (lean + rad + 3, rad + 2, h + 5), vs, seed)
    bark = M.color((196, 180, 168), jitter=0.06)
    leaf = M.color((70, 128, 104), trans=0.15, jitter=0.1)
    leaf2 = M.color((96, 150, 112), trans=0.15, jitter=0.1)
    root = M.color((140, 110, 86), jitter=0.06)
    T = spline([(0, 0, 0), (lean * 0.15, 0, h * 0.4), (lean * 0.55, 0, h * 0.8), (lean, 0, h)], 20)
    M.put(M.tube(T, np.linspace(1.3, 0.7, 20)), bark)
    cx = lean
    for (dz, rr, cc) in ((h + 0.5, rad, leaf), (h + 2.0, rad * 0.7, leaf2), (h - 1.2, rad * 0.55, leaf)):
        disc = (np.hypot(M.X - cx, M.Y) <= rr) & (np.abs(M.Z - dz) < 0.6)
        M.put(disc & (M.rng.random(M.shape) < 0.92), cc, only_empty=True)
    # a side branch with its own small parasol
    M.put(M.tube([(lean * 0.5, 0, h * 0.7), (lean * 0.5 - 2, 2.5, h * 0.85)], [0.6, 0.5]), bark)
    M.put((np.hypot(M.X - (lean * 0.5 - 2), M.Y - 2.5) <= 3) & (np.abs(M.Z - (h * 0.85 + 0.6)) < 0.6), leaf2, only_empty=True)
    # hanging roots over the edge at -X... and +X
    for k in range(-3, 4):
        ln = int(M.rng.uniform(3, 9))
        M.put(M.box((2.5 + abs(k) * 0.3, k - 0.4, -ln), (3.3 + abs(k) * 0.3, k + 0.4, 0)), root)
    return M


# ------------------------------------------------------------ la Lampe-fruit (amber fruit)
def fruits(n=40, rad=9, depth=4, vs=0.5, glow=12.0, seed=27):
    """Glowing amber fruits hanging under a canopy of radius `rad`, centred at the origin."""
    M = Model((-rad - 1, -rad - 1, -depth - 2), (rad + 1, rad + 1, 1), vs, seed)
    f = M.color((255, 150, 40), emit=glow, jitter=0.05)
    stem = M.color((90, 70, 50))
    rng = M.rng
    for _ in range(n):
        a = rng.uniform(0, 2 * np.pi); r = rad * math.sqrt(rng.uniform(0.05, 1))
        x, y = r * math.cos(a), r * math.sin(a)
        L = rng.uniform(0.5, depth)
        M.put(M.box((x - 0.2, y - 0.2, -L), (x + 0.2, y + 0.2, 0)), stem)
        M.put(M.ellipsoid((x, y, -L - 0.5), (0.45, 0.45, 0.6)), f)
    return M


# ------------------------------------------------------------ the nest of a Vouivre
def nid(r=4.5, vs=0.5, seed=29):
    M = Model((-r - 1, -r - 1, -0.5), (r + 1, r + 1, 3), vs, seed)
    tw = [M.color((140, 104, 70), jitter=0.12), M.color((176, 150, 110), jitter=0.12)]
    egg = M.color((236, 222, 196), jitter=0.04)
    egg2 = M.color((214, 140, 90), jitter=0.06)
    X, Y, Z = M.P()
    R = np.hypot(X, Y)
    bowl = (R < r) & (Z < 1.6 + 0.3 * (R / r) ** 2 * 3) & (Z > (R / r) ** 2 * 1.6 - 0.2)
    rim = bowl & ((R > r - 1.6) | (Z < 0.6))
    M.put(rim, tw[0])
    M.put(rim & (M.rng.random(M.shape) < 0.45), tw[1])
    for (ex, ey, c) in ((-0.6, 0.4, egg), (0.7, -0.3, egg2), (0.2, 1.0, egg)):
        M.put(M.ellipsoid((ex, ey, 1.2), (0.55, 0.55, 0.75)), c)
    return M


# ------------------------------------------------------------ the hermit's hut on the broken arch
def cabane(vs=0.5, seed=31):
    """A hut of planks and kite-cloth on the arch's broken end (+X is the void), a crane over the
    void with a basket on a rope, kites on lines, wind chimes."""
    M = Model((-6, -6, 0), (14, 6, 14), vs, seed)
    plank = M.color((150, 112, 72), jitter=0.08)
    plank2 = M.color((120, 88, 58), jitter=0.08)
    cloth = [M.color(c, jitter=0.06) for c in ((196, 120, 60), (70, 126, 128), (160, 66, 48), (220, 190, 120))]
    rope = M.color((196, 176, 136))
    iron = M.color((70, 66, 64), rough=0.5)
    lamp = M.color((255, 186, 80), emit=8.0, jitter=0)
    glass = M.color((180, 220, 230), trans=0.6, rough=0.1)
    # walls
    M.put(M.box((-4, -3.5, 0), (2, 3.5, 4.5)) & ~M.box((-3.5, -3, 0.5), (1.5, 3, 4.5)), plank)
    M.put(M.box((-4, -3.5, 0), (2, 3.5, 4.5)) & (np.floor(M.Z / 1.0) % 2 == 0), plank2, only=plank)
    M.put(M.box((1.9, -1, 0.5), (2.1, 1, 3.5)), 0)
    M.put(M.box((-4.1, -0.8, 2), (-3.9, 0.8, 3.2)), glass)
    # roof of stretched kite-cloth panels
    for i, x in enumerate(np.arange(-5, 3.5, 1.5)):
        roof = M.box((x, -4.5, 0), (x + 1.5, 4.5, 14)) & (M.Z > 4.5 + (4.5 - np.abs(M.Y)) * 0.75) & (M.Z < 5.1 + (4.5 - np.abs(M.Y)) * 0.75)
        M.put(roof, cloth[i % 4])
    # lantern at the door
    M.put(M.box((2.2, 1.3, 3.2), (2.8, 1.9, 4.0)), lamp)
    # the crane: a post and a boom over the void, a rope and a basket
    M.put(M.box((3, 2.5, 0), (3.8, 3.3, 9)), plank2)
    M.put(M.tube([(3.4, 2.9, 8.6), (8, 2.9, 10), (12.5, 2.9, 10.5)], [0.35, 0.3, 0.25]), plank)
    M.put(M.box((12.2, 2.75, 1.5), (12.5, 3.05, 10.5)), rope)
    M.put(M.box((10.8, 1.4, -0.0), (14, 4.4, 1.6)) & ~M.box((11.2, 1.8, 0.4), (13.6, 4.0, 1.6)), plank2)
    M.put(M.box((4, 2, 1), (5, 3.8, 2.2)), iron)  # the winch
    # wind chimes under the boom
    for k in range(5):
        x = 6 + k * 0.9
        M.put(M.box((x, 2.8, 7.5 - k * 0.3 - 1.5), (x + 0.25, 3.05, 9.6)), iron)
    return M


# ------------------------------------------------------------ an explorer under a glider
def planeur(vs=1 / 8, seed=33):
    """The Aile de toile: a kite of ombrelle silk on a wooden frame, an explorer hanging under it.
    Faces +X."""
    M = explorer(vs)
    # re-home it in a larger box
    B = Model((-1.6, -3.0, -0.2), (1.8, 3.0, 3.4), vs, seed)
    ox = int(round((M.lo[0] - B.lo[0]) / vs)); oy = int(round((M.lo[1] - B.lo[1]) / vs)); oz = int(round((M.lo[2] - B.lo[2]) / vs))
    sx, sy, sz = M.shape
    B.pal = list(M.pal)
    B.m[ox:ox + sx, oy:oy + sy, oz:oz + sz] = M.m
    silk = B.color((236, 226, 210), trans=0.5, jitter=0.05)
    band = B.color((200, 96, 56), jitter=0.05)
    wood = B.color((120, 90, 60))
    a = (1.5, 0, 2.9); l = (-0.6, 2.8, 2.6); r = (-0.6, -2.8, 2.6); t = (-1.0, 0, 2.95)
    B.put(B.fan([a, l, t, r, a]), silk)
    B.put(B.tri(a, l, t) & (B.Y > 2.0), band); B.put(B.tri(a, t, r) & (B.Y < -2.0), band)
    B.put(B.tube([a, t], [0.06, 0.06]) | B.tube([l, r], [0.06, 0.06]), wood)
    B.put(B.capsule((0.1, 0.4, 1.5), (0.3, 0.3, 2.7), 0.04) | B.capsule((0.1, -0.4, 1.5), (0.3, -0.3, 2.7), 0.04), wood)
    return B


# ------------------------------------------------------------ aigrette seeds in a thermal
def aigrettes(n=260, rad=6, height=60, vs=0.25, seed=35):
    """Dandelion-like seeds rising in a spiral column: they show where the air goes up."""
    M = Model((-rad - 2, -rad - 2, 0), (rad + 2, rad + 2, height), vs, seed)
    s = M.color((250, 248, 240), emit=0.6, trans=0.3, jitter=0.03)
    rng = M.rng
    pts = []
    for _ in range(n):
        z = height * rng.random() ** 0.8
        a = rng.uniform(0, 2 * np.pi) + z * 0.08
        r = rad * math.sqrt(rng.random()) * (0.6 + 0.4 * z / height)
        pts.append((r * math.cos(a), r * math.sin(a), z))
    for p in pts:
        M.put(M.box((p[0] - 0.12, p[1] - 0.12, p[2] - 0.12), (p[0] + 0.12, p[1] + 0.12, p[2] + 0.12)), s)
    return M


# ------------------------------------------------------------ a kite of the hermit
def cerf_volant(vs=0.25, seed=37):
    """A diamond kite of patched cloth with a ribbon tail, facing +X (its face is the YZ plane)."""
    M = Model((-0.5, -2.2, -9), (0.5, 2.2, 3.2), vs, seed)
    c = [M.color(x, jitter=0.05) for x in ((200, 96, 56), (236, 210, 150), (70, 126, 128))]
    wood = M.color((110, 84, 56))
    top, l, r, bot = (0, 0, 3.0), (0, 2.0, 0.8), (0, -2.0, 0.8), (0, 0, -1.8)
    M.put(M.fan([top, l, bot, r, top]), c[1])
    M.put(M.tri(top, l, (0, 0, 0.8)) | M.tri(bot, r, (0, 0, 0.8)), c[0])
    M.put(M.capsule(top, bot, 0.07) | M.capsule(l, r, 0.07), wood)
    pts = [(0, 0.6 * math.sin(k * 0.9), -1.8 - k * 0.8) for k in range(9)]
    for i, p in enumerate(pts[:-1]):
        M.put(M.capsule(p, pts[i + 1], 0.12), c[2 if i % 2 else 0])
    return M


# ------------------------------------------------------------ a piece of the banded cliff, for the sheets
def falaise(w=10, h=12, d=3, vs=1.0, seed=39):
    """A slab of the strata wall: its face is the plane x = 0, the rock behind it (-X)."""
    M = Model((-d, -w / 2, 0), (0.0, w / 2, h), vs, seed)
    bands = [M.color(c, jitter=0.05) for c in ((214, 203, 176), (178, 140, 92), (150, 150, 143), (184, 166, 132), (118, 108, 96))]
    moss = M.color((70, 112, 42), jitter=0.12)
    X, Y, Z = M.P()
    rough = (X < -0.5 - 0.9 * (np.sin(Y * 1.7 + Z * 0.6) > 0.6)) | (X < -1.5)
    M.put(rough, bands[0])
    for k in range(5):
        M.put(rough & (np.floor((Z + 0.3 * Y) / 2.4).astype(int) % 5 == k), bands[k])
    top = rough & (Z > h - 1.2)
    M.put(top, moss)
    return M
