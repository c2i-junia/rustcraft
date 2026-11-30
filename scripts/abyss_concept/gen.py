"""Concept voxel model of the Abyss first layer, v2 ("le précipice").

Builds a block grid (1 cell = 1 block, z up) and writes the visible faces, run-length merged,
for render.py. Throwaway prototype: the shape is meant to be read and argued about, not shipped.

    python3 gen.py OUT.npz
"""
import sys
import numpy as np
from scipy import ndimage

rng = np.random.default_rng(7)

# ---------------------------------------------------------------- domain
HALF = 330
X0, X1 = -HALF, HALF
Z0, Z1 = -74, 140          # heights (block y)
NX = X1 - X0
NZ = Z1 - Z0
SEA = 62

# ---------------------------------------------------------------- materials
AIR, STONE_CREAM, STONE_OCHRE, STONE_GREY, STONE_ROSE, STONE_DARK, MOSS, GRASS, DIRT, \
    LEAVES, LEAVES_DARK, TRUNK, WATER, FALL, VINE, BRICK, BRICK_DARK, AMBER, CHAIN, MENHIR, \
    GLYPH, SAND, BIRD, FLOWER = range(24)
SOLIDISH = None  # everything non-air occludes in this prototype (good enough at this scale)

# ---------------------------------------------------------------- noise
_tab = rng.random((512, 512)).astype(np.float32)


def vnoise(x, y, scale, seed=0):
    x = np.asarray(x, np.float32) / scale + seed * 37.1
    y = np.asarray(y, np.float32) / scale + seed * 91.7
    xi = np.floor(x).astype(np.int64)
    yi = np.floor(y).astype(np.int64)
    xf = x - xi
    yf = y - yi
    xf = xf * xf * (3 - 2 * xf)
    yf = yf * yf * (3 - 2 * yf)
    def t(a, b):
        return _tab[a & 511, b & 511]
    a = t(xi, yi) * (1 - xf) + t(xi + 1, yi) * xf
    b = t(xi, yi + 1) * (1 - xf) + t(xi + 1, yi + 1) * xf
    return (a * (1 - yf) + b * yf) * 2 - 1


def fbm(x, y, scale, octaves=4, seed=0):
    total = 0
    amp = 1
    norm = 0
    for o in range(octaves):
        total = total + amp * vnoise(x, y, scale / 2 ** o, seed + o * 13)
        norm += amp
        amp *= 0.5
    return total / norm


# ---------------------------------------------------------------- plan view
xs = np.arange(X0, X1, dtype=np.float32) + 0.5
X, Y = np.meshgrid(xs, xs, indexing="ij")     # Y is the block z (north-south)
R = np.hypot(X, Y)
TH = np.arctan2(Y, X)
U = np.cos(TH) * 200
V = np.sin(TH) * 200


def ang_d(a, b):
    return np.abs((a - b + np.pi) % (2 * np.pi) - np.pi)


# The mouth: an irregular outline, not a circle. Bays, a long spur (the Belvedere).
R0 = 196 + 16 * fbm(U, V, 90, 3, 1) + 6 * fbm(U, V, 22, 2, 2)
BAYS = [(0.6, 0.20, 26), (2.35, 0.16, 20), (4.3, 0.24, 30), (5.5, 0.12, 14)]
for a, w, d in BAYS:
    R0 += d * np.exp(-(ang_d(TH, a) / w) ** 2)
BELV = np.pi * 1.0          # the Belvedere spur, west
SPURS = [(BELV, 0.055, 46), (1.45, 0.07, 22), (3.75, 0.05, 18)]

# Rivers falling in: angle at the lip, width.
RIVERS = [(0.6, 11), (2.35, 8), (4.3, 14)]

# Surface of the plateau around: rolling grass, rising a little toward the lip.
H = 74 + 5 * fbm(X, Y, 160, 3, 3) + 3 * fbm(X, Y, 40, 2, 4) + 5 * np.exp(-((R - R0 - 18) / 45) ** 2)
H += np.clip((R - 290) / 40, 0, 1) * 10 * (fbm(X, Y, 90, 3, 5) + 0.6)
river_mask = np.zeros_like(R, bool)
river_bed = np.full_like(R, 999.0)
for a, w in RIVERS:
    # A meandering channel from the outside to the lip.
    path = a + 0.10 * np.sin(R / 37 + a * 3) + 0.05 * np.sin(R / 13)
    lateral = ang_d(TH, path) * R
    inside = (lateral < w / 2) & (R > R0 - 2)
    river_mask |= inside
    bank = np.clip(1 - lateral / (w * 1.6), 0, 1)
    H -= 4 * bank * (R > R0 - 2)
river_surface = np.where(river_mask, np.floor(H) + 2, -999)
H = np.floor(H)

# ---------------------------------------------------------------- the wall profile
# Strata: horizontal beds of 5..15 blocks, dipping gently, each set in or out a little.
bed_tops = []
z = Z1
while z > Z0 - 40:
    bed_tops.append(z)
    z -= int(rng.integers(5, 16))
bed_tops = np.array(bed_tops[::-1], np.float32)
bed_off = rng.uniform(-3.5, 4.0, len(bed_tops)).astype(np.float32)
bed_col = rng.choice([STONE_CREAM, STONE_CREAM, STONE_CREAM, STONE_ROSE, STONE_ROSE, STONE_OCHRE, STONE_GREY, STONE_GREY, STONE_DARK],
                     len(bed_tops))
DIP = 5 * np.sin(TH - 0.9) + 2 * fbm(U, V, 60, 2, 8)

# Vertical flutes (rain-cut grooves), the texture of a real cliff.
FLUTE = 2.2 * np.maximum(0, np.sin(TH * 200 / 6.5 + 3 * fbm(U, V, 30, 2, 9))) \
    + 1.5 * np.maximum(0, np.sin(TH * 200 / 17 + 2 * fbm(U, V, 50, 2, 10)))
WALL_NOISE = 2.5 * fbm(U, V, 25, 3, 11)

MIST_TOP = -40

# ---------------------------------------------------------------- the needles
# (x, y, base radius, top, has pool, has giant tree)
NEEDLES = [
    (-60, 95, 26, 104, True, True),     # le Doigt, the great one
    (70, -40, 13, 46, False, False),
    (-118, -30, 17, 66, True, False),
    (25, 150, 11, 28, False, True),
    (120, 75, 15, 58, True, False),
    (-30, -120, 10, 12, False, False),
    (150, -60, 9, 34, False, False),
    (-150, 60, 12, 80, False, True),
    (0, 10, 7, -6, False, False),
    (90, 140, 8, 20, False, False),
    (-95, 150, 7, 40, False, False),
]

# The broken arch: from the wall (west, above the Belvedere's south) to le Doigt.
ARCH_FROM = (-205 * np.cos(0.55), 205 * np.sin(0.55) + 40)   # placeholder, recomputed below
ARCH_A = np.array([-190.0, 150.0])
ARCH_B = np.array([-60.0, 95.0])
ARCH_DECK = 50
ARCH_GAP = (0.42, 0.62)    # the missing span, as a fraction along A->B

# The Vire: a path cut in the wall, from the lip down past the mist, south-east side.
VIRE_TH0 = -0.55           # start angle
VIRE_SLOPE = 1 / 5.0       # one block down for five along

grid = np.zeros((NX, NX, NZ), np.uint8)
print("grid", grid.shape, grid.nbytes / 1e6, "MB", flush=True)

NEEDLE_LEAN = {(n[0], n[1]): tuple(rng.uniform(-9, 9, 2)) for n in NEEDLES}
np_needles = []
for (nx, ny, rb, top, pool, tree) in NEEDLES:
    d = np.hypot(X - nx, Y - ny)
    a = np.arctan2(Y - ny, X - nx)
    np_needles.append((d, a, nx, ny, rb, top, pool, tree))

arch_vec = ARCH_B - ARCH_A
arch_len = np.linalg.norm(arch_vec)
arch_dir = arch_vec / arch_len
arch_t = ((X - ARCH_A[0]) * arch_dir[0] + (Y - ARCH_A[1]) * arch_dir[1]) / arch_len
arch_lat = np.abs((X - ARCH_A[0]) * -arch_dir[1] + (Y - ARCH_A[1]) * arch_dir[0])

for k in range(NZ):
    z = Z0 + k + 0.5
    # bed index per column (dipping beds)
    zz = z + DIP
    bi = np.clip(np.searchsorted(bed_tops, zz), 0, len(bed_tops) - 1)
    off = bed_off[bi]
    depth_below_lip = np.clip(R0 * 0 + 78 - z, 0, None)
    bell = 11 * (1 - np.exp(-depth_below_lip / 45))        # widens downward: the lip overhangs
    rv = R0 + bell + off + FLUTE + WALL_NOISE
    # spurs jut in near the top, undercut beneath
    for a, w, d in SPURS:
        prof = np.exp(-(ang_d(TH, a) / w) ** 2)
        undercut = np.clip((z - 20) / 50, 0, 1) ** 0.7
        rv -= d * prof * undercut * (1 - 0.35 * np.clip((R0 - R) / d, 0, 1))
    solid = (R >= rv) & (z <= H)
    mat = bed_col[bi].astype(np.uint8)
    layer = np.where(solid, mat, AIR).astype(np.uint8)
    # the plateau: dirt and grass over stone
    soil = solid & (z > H - 4) & (R > rv + 3)
    layer[soil] = DIRT
    layer[solid & (z > H - 1)] = GRASS
    sand = solid & river_mask & (z > H - 2)
    layer[sand] = SAND
    wet = river_mask & (z > H) & (z <= river_surface) & (R >= rv)
    layer[wet] = WATER

    # needles: tapered, leaning, lumpy spires; wide skirts into the mist
    for (d, a, nx, ny, rb, top, pool, tree) in np_needles:
        if z > top + 1:
            continue
        h = top - z
        lean_x, lean_y = NEEDLE_LEAN[(nx, ny)]
        cx, cy = nx + lean_x * h / 100, ny + lean_y * h / 100
        dd = np.hypot(X - cx, Y - cy)
        aa = np.arctan2(Y - cy, X - cx)
        frac = np.clip(h / (top + 80), 0, 1)
        rad = rb * (0.34 + 0.66 * frac ** 0.55) + rb * 0.9 * np.clip((MIST_TOP + 10 - z) / 60, 0, 1) ** 2
        lump = vnoise(np.cos(aa) * rb * 1.3 + z * 0.55 + nx, np.sin(aa) * rb * 1.3 - z * 0.35 + ny, 5.5, 21)
        big = vnoise(np.cos(aa) * 3 + z / 23 + nx * 0.1, np.sin(aa) * 3 + ny * 0.1, 1.0, 22)
        rad = rad * (1 + 0.16 * lump + 0.22 * big) + off * 0.4 \
            + 1.4 * np.maximum(0, np.sin(aa * max(5, rb // 2) + nx))
        if z > top - 5:
            rad = rad * np.sqrt(max(0.0, 1 - ((z - (top - 5)) / 6.5) ** 2))
        inn = dd < rad
        nl = np.where(inn, bed_col[bi], 0).astype(np.uint8)
        nl[inn & (z > top - 2)] = GRASS
        nl[inn & (z > top - 4) & (z <= top - 2)] = DIRT
        if pool and z > top - 4:
            basin = inn & (dd < rad - 3) & (z > top - 3)
            nl[basin] = WATER
        layer = np.where(inn, nl, layer)

    # the broken arch (cut stone): thick at the abutments, thin at the crown, broken in the middle
    if ARCH_DECK - 34 <= z <= ARCH_DECK + 3:
        t = arch_t
        under = ARCH_DECK - 4 - 26 * (1 - np.sin(np.clip(t, 0, 1) * np.pi)) ** 1.5
        band = (t > -0.05) & (t < 1.0) & (arch_lat < 6.5)
        deck = band & (z <= ARCH_DECK) & (z >= under)
        rail = band & (arch_lat > 5.5) & (z > ARCH_DECK) & (z <= ARCH_DECK + 2) & \
            (np.floor(t * arch_len) % 6 < 1)
        gap_lo, gap_hi = ARCH_GAP
        jag = 0.04 * fbm(X, Y + z * 3, 4, 2, 30)
        broken = (t > gap_lo + jag) & (t < gap_hi + jag)
        arch = (deck | rail) & ~broken
        edge = (arch_lat > 5.5) | (z > ARCH_DECK - 1)
        layer[arch] = np.where(edge[arch], BRICK_DARK, BRICK)

    grid[:, :, k] = layer
    if k % 20 == 0:
        print("z", int(z), flush=True)

# ---------------------------------------------------------------- the Vire (path in the wall)
print("vire", flush=True)
th = VIRE_TH0
zpath = 0.0
start = None
pts = []
while True:
    # find the wall at this angle near the top to anchor
    th -= 1.0 / 205.0
    zpath_now = None
    pts.append(th)
    if len(pts) > 1400:
        break
for n, th in enumerate(pts):
    zf = 76 - n * VIRE_SLOPE
    if zf < MIST_TOP - 20:
        break
    zi = int(np.floor(zf)) - Z0
    # walk outward from the void to the first solid cell at this height
    c, s = np.cos(th), np.sin(th)
    for rr in np.arange(150, 260, 0.5):
        ix = int(np.floor(rr * c)) - X0
        iy = int(np.floor(rr * s)) - X0
        if grid[ix, iy, zi] != AIR:
            break
    # carve 3 deep, 4 high, floor of brick sticking out 1
    for dr in np.arange(-1.5, 3.0, 0.5):
        ix = int(np.floor((rr + dr) * c)) - X0
        iy = int(np.floor((rr + dr) * s)) - X0
        grid[ix, iy, zi:zi + 4] = AIR
        grid[ix, iy, zi - 1] = BRICK if dr < 0 else BRICK_DARK
    if n % 9 == 0:
        ix = int(np.floor((rr - 1.5) * c)) - X0
        iy = int(np.floor((rr - 1.5) * s)) - X0
        grid[ix, iy, zi:zi + 2] = BRICK_DARK
        if n % 27 == 0:
            grid[ix, iy, zi + 2] = AMBER

# chains hanging from the broken ends of the arch into the mist
for tt in (ARCH_GAP[0] - 0.015, ARCH_GAP[1] + 0.015):
    for lat in (-4, -1.5, 2, 4.5):
        px = ARCH_A[0] + arch_dir[0] * tt * arch_len - arch_dir[1] * lat
        py = ARCH_A[1] + arch_dir[1] * tt * arch_len + arch_dir[0] * lat
        ix, iy = int(np.floor(px)) - X0, int(np.floor(py)) - X0
        col = grid[ix, iy]
        solid = np.nonzero(col[:ARCH_DECK - Z0 + 1] != AIR)[0]
        if not len(solid):
            continue
        bottom = solid.min()
        length = int(rng.integers(30, 80))
        lo = max(0, bottom - length)
        col[lo:bottom] = np.where(col[lo:bottom] == AIR, CHAIN, col[lo:bottom])

# ---------------------------------------------------------------- waterfalls off the lip
print("falls", flush=True)
for a, w in RIVERS:
    for dth in np.linspace(-w / 2 / 200, w / 2 / 200, int(w * 3)):
        th = a + dth
        c, s = np.cos(th), np.sin(th)
        # the river reaches the lip: find the innermost water cell along this ray
        for rr in np.arange(160, 300, 0.5):
            ix = int(np.floor(rr * c)) - X0
            iy = int(np.floor(rr * s)) - X0
            col = grid[ix, iy]
            wz = np.nonzero(col == WATER)[0]
            if len(wz):
                break
        if not len(wz):
            continue
        top = wz.max()
        # fall freely, a little out from the lip, sheet thickness 2
        for k in range(top, 0, -1):
            zz = Z0 + k
            if zz < MIST_TOP - 6:
                break
            drift = 1.5 + (top - k) * 0.02
            for d2 in (drift, drift + 1):
                jx = int(np.floor((rr - d2) * c)) - X0
                jy = int(np.floor((rr - d2) * s)) - X0
                if grid[jx, jy, k] == AIR:
                    grid[jx, jy, k] = FALL

# falls from the needles' pools: from the rim of the basin down one side
for (d, a, nx, ny, rb, top, pool, tree) in np_needles:
    if not pool:
        continue
    ang = np.arctan2(-ny, -nx) + 0.3     # toward the centre of the shaft
    c, s = np.cos(ang), np.sin(ang)
    k_top = top - Z0
    for wdx in range(-2, 3):
        px, py = -s * wdx * 0.8, c * wdx * 0.8
        # find the outside of the needle along the ray at the top
        for rr in np.arange(0, 40, 0.5):
            ix = int(np.floor(nx + px + rr * c)) - X0
            iy = int(np.floor(ny + py + rr * s)) - X0
            if grid[ix, iy, k_top - 3] == AIR:
                break
        # notch the basin edge
        for rr2 in np.arange(0, rr, 0.5):
            ix2 = int(np.floor(nx + px + rr2 * c)) - X0
            iy2 = int(np.floor(ny + py + rr2 * s)) - X0
            if grid[ix2, iy2, k_top - 2] != WATER and rr2 > rr - 5:
                grid[ix2, iy2, k_top - 2] = WATER
                grid[ix2, iy2, k_top - 1:k_top + 2] = AIR
        for k in range(k_top - 2, 0, -1):
            if Z0 + k < MIST_TOP - 6:
                break
            off = 1 + (k_top - k) * 0.03
            jx = int(np.floor(nx + px + (rr + off) * c)) - X0
            jy = int(np.floor(ny + py + (rr + off) * s)) - X0
            if grid[jx, jy, k] == AIR:
                grid[jx, jy, k] = FALL

# ---------------------------------------------------------------- moss, vines, menhirs, trees
print("moss", flush=True)
stone = (grid >= STONE_CREAM) & (grid <= STONE_DARK)
air = grid == AIR
air_above = np.zeros_like(air)
air_above[:, :, :-1] = air[:, :, 1:]
# moss on every ledge top in the wall, and in patches on the face
ledge = stone & air_above
mossn = fbm(X, Y, 14, 2, 40)[:, :, None]
grid[ledge & (mossn > -0.35)] = MOSS
# a green beard on faces just under ledges and near the lip
air_side = np.zeros_like(air)
air_side[1:] |= air[:-1]
air_side[:-1] |= air[1:]
air_side[:, 1:] |= air[:, :-1]
air_side[:, :-1] |= air[:, 1:]
zcoord = (np.arange(NZ) + Z0)[None, None, :]
face = stone & air_side
patch = fbm(X, Y, 9, 3, 41)[:, :, None] + 0.25 * np.sin(zcoord / 3.0)
grid[face & (patch > 0.55)] = MOSS
grid[face & (zcoord > 68) & (patch > 0.15)] = MOSS
for (_d, _a, nx, ny, rb, top, pool, tr) in np_needles:
    sl = (slice(max(0, nx - X0 - 3 * rb), nx - X0 + 3 * rb), slice(max(0, ny - X0 - 3 * rb), ny - X0 + 3 * rb), slice(max(0, top - 18 - Z0), max(0, top - Z0 + 2)))
    sub = grid[sl]
    sub[face[sl] & (patch[sl] > -0.2) & (sub >= STONE_CREAM) & (sub <= STONE_DARK)] = MOSS
del air_side, face, stone, ledge, air_above

# vines: from undersides of overhangs and ledges, hanging into the air
print("vines", flush=True)
air = grid == AIR
solid_above = np.zeros_like(air)
solid_above[:, :, :-1] = (grid[:, :, 1:] != AIR) & (grid[:, :, 1:] != FALL) & (grid[:, :, 1:] != WATER)
cand = air & solid_above & (zcoord > MIST_TOP - 10)
# only near walls: some solid within 1 horizontally
near = ndimage.binary_dilation(grid != AIR, structure=np.ones((3, 3, 1), bool), iterations=1)
cand &= near
ci = np.nonzero(cand)
keep = rng.random(len(ci[0])) < 0.10
cand[:] = False
cand[tuple(c[keep] for c in ci)] = True
left = np.zeros(cand.shape, np.int16)
left[tuple(c[keep] for c in ci)] = rng.integers(3, 20, keep.sum())
cur = cand.copy()
pick = lengths = None
z = NZ - 1
for step in range(26):
    grid[cur] = VINE
    nxt = np.zeros_like(cur)
    nxt[:, :, :-1] = cur[:, :, 1:]
    nleft = np.zeros_like(left)
    nleft[:, :, :-1] = left[:, :, 1:] - 1
    cur = nxt & (nleft > 0) & (grid == AIR)
    left = np.where(cur, nleft, 0)
del cand, pick, lengths, cur, left, near, solid_above, air

# menhirs ("les Bornes") around the lip
print("bornes", flush=True)
for i in range(9):
    a = i * 2 * np.pi / 9 + 0.17
    rr = None
    for r_ in np.arange(200, 300, 1.0):
        ix = int(np.floor(r_ * np.cos(a))) - X0
        iy = int(np.floor(r_ * np.sin(a))) - X0
        col = grid[ix, iy]
        if col[60 - Z0] != AIR:   # solid ground at y 60: we are past the void
            rr = r_ + 9
            break
    ix = int(np.floor(rr * np.cos(a))) - X0
    iy = int(np.floor(rr * np.sin(a))) - X0
    top = np.nonzero(grid[ix, iy] != AIR)[0].max()
    hgt = 7 + (i % 3) * 2
    grid[ix:ix + 2, iy:iy + 2, top + 1:top + 1 + hgt] = MENHIR
    grid[ix, iy, top + hgt - 2] = GLYPH

# trees
print("trees", flush=True)


def tree(ix, iy, base, h, rad, dark=False):
    if not (rad + 2 < ix < NX - rad - 2 and rad + 2 < iy < NX - rad - 2):
        return
    if base + h + rad + 1 >= NZ:
        return
    t = int(max(1, rad // 4))
    grid[ix - t // 2: ix - t // 2 + t, iy - t // 2: iy - t // 2 + t, base:base + h] = TRUNK
    cz = base + h
    r = int(np.ceil(rad))
    lo, hi = -(r // 2) - 1, r // 2 + 2
    gx, gy, gz = np.mgrid[-r:r + 1, -r:r + 1, lo:hi]
    blob = (gx ** 2 + gy ** 2) / rad ** 2 + (gz ** 2) / (rad * 0.55) ** 2 < 1 + 0.25 * rng.random(gx.shape)
    sub = grid[ix - r:ix + r + 1, iy - r:iy + r + 1, cz + lo:cz + hi]
    m = blob & (sub == AIR)
    sub[m] = LEAVES_DARK if dark else LEAVES


surf = np.zeros((NX, NX), np.int32) - 1
nz_mask = (grid != AIR) & (grid != VINE) & (grid != FALL)
anyc = nz_mask.any(axis=2)
surf[anyc] = NZ - 1 - np.argmax(nz_mask[:, :, ::-1], axis=2)[anyc]
del nz_mask
dens = fbm(X, Y, 70, 3, 50)
for _ in range(1600):
    ix, iy = rng.integers(8, NX - 8, 2)
    if R[ix, iy] < R0[ix, iy] + 14 or dens[ix, iy] < 0.05:
        continue
    k = surf[ix, iy]
    if k < 0 or grid[ix, iy, k] != GRASS:
        continue
    tree(ix, iy, k + 1, int(rng.integers(4, 7)), rng.uniform(2.2, 3.4), rng.random() < 0.3)
# needle tops
for (d, a, nx, ny, rb, top, pool, tr) in np_needles:
    ix0, iy0 = nx - X0, ny - X0
    if tr:
        k = surf[ix0 + 6, iy0 + 4]
        tree(ix0 + 6, iy0 + 4, k + 1, 14 if rb > 20 else 9, 9.5 if rb > 20 else 6, True)
    for _ in range(int(rb * 0.8)):
        ox, oy = rng.integers(-rb // 2, rb // 2 + 1, 2)
        k = surf[ix0 + ox, iy0 + oy]
        if k >= 0 and grid[ix0 + ox, iy0 + oy, k] == GRASS:
            tree(ix0 + ox, iy0 + oy, k + 1, int(rng.integers(3, 6)), rng.uniform(1.6, 2.8),
                 rng.random() < 0.5)
# shrubs on ledges in the wall (moss tops)
mk = (grid == MOSS)
ledge_xyz = np.argwhere(mk[:, :, :-1] & (grid[:, :, 1:] == AIR))
sel = ledge_xyz[rng.random(len(ledge_xyz)) < 0.012]
for ix, iy, k in sel:
    if Z0 + k > MIST_TOP:
        tree(ix, iy, k + 1, int(rng.integers(1, 3)), rng.uniform(1.2, 2.2), True)
del mk

# birds: a slow ring of swifts in the void
for i in range(70):
    a = rng.uniform(0, 2 * np.pi)
    rr = rng.uniform(60, 170)
    zb = int(rng.uniform(10, 60))
    ix = int(rr * np.cos(a)) - X0
    iy = int(rr * np.sin(a)) - X0
    if grid[ix, iy, zb - Z0] == AIR:
        grid[ix, iy, zb - Z0] = BIRD

np.save(sys.argv[1].replace(".npz", "_grid.npy"), grid)
print("grid saved", flush=True)

# ---------------------------------------------------------------- faces, run-length merged
print("faces", flush=True)
transparent = np.zeros(32, bool)
transparent[[AIR, WATER, FALL, VINE, LEAVES, LEAVES_DARK]] = True
quads = []  # (axis, sign, i, j, k, len_along) in cell coords


def emit(mask_mat, axis, sign):
    """mask_mat: (A,B,C) array of material ids for faces on this direction, 0 = none.
    Faces are merged along the 2nd axis (j) of the slice plane."""
    out = []
    a, b, c = mask_mat.shape
    m = mask_mat
    # runs along axis 1 (j)
    prev = np.concatenate([np.zeros((a, 1, c), m.dtype), m[:, :-1, :]], axis=1)
    starts = (m != 0) & (m != prev)
    idx = np.argwhere(starts)
    # run length: count while same value
    lens = np.ones(len(idx), np.int32)
    vals = m[idx[:, 0], idx[:, 1], idx[:, 2]]
    active = np.ones(len(idx), bool)
    jj = idx[:, 1].copy()
    while active.any():
        nj = jj + lens
        ok = active & (nj < b)
        ok[ok] = m[idx[ok, 0], nj[ok], idx[ok, 2]] == vals[ok]
        lens[ok] += 1
        active = ok
    return idx, lens, vals


for axis in range(3):
    for sign in (1, -1):
        # neighbour in direction
        nb = np.roll(grid, -sign, axis=axis)
        sl = [slice(None)] * 3
        sl[axis] = -1 if sign == 1 else 0
        nb[tuple(sl)] = AIR
        g = grid
        show = (g != AIR) & transparent[nb] & ~((g == nb))
        # water next to water hides; leaves next to leaves hide
        mm = np.where(show, g, 0).astype(np.uint8)
        # merge along an in-plane axis: put the face axis first, then merge along the next
        perm = [axis, (axis + 1) % 3, (axis + 2) % 3]
        mt = np.transpose(mm, perm)
        idx, lens, vals = emit(mt, axis, sign)
        # back to xyz
        cells = np.zeros_like(idx)
        for p, ax in enumerate(perm):
            cells[:, ax] = idx[:, p]
        along = perm[1]
        q = np.zeros((len(idx), 7), np.int32)
        q[:, 0] = axis
        q[:, 1] = sign
        q[:, 2:5] = cells
        q[:, 5] = lens
        q[:, 6] = vals
        quads.append(q)
        print("dir", axis, sign, len(idx), flush=True)
        del nb, show, mm, mt

quads = np.concatenate(quads)
np.savez_compressed(sys.argv[1], quads=quads, origin=np.array([X0, X0, Z0]),
                    mist_top=MIST_TOP)
print("quads", len(quads))
