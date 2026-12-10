"""The concept art's shots: each builds its scene and returns render options."""
import math

import numpy as np

import stage
import vox
import world
from kit import R, beast, explorer, footprints, game_model

def sovereign_valley(scene):
    """A mountain valley at morning; the Sovereign strides down it toward a hamlet, through the
    forest it flattens, a cloud caught on its crown; an explorer on a knoll in front."""
    land = world.Land(-220, -170, -10, 440, 360, 140, seed=4)

    def ridge(X, Y):
        valley = np.clip(np.abs(Y + 0.15 * X) - 40, 0, None)
        return valley ** 1.25 * 0.42 + 7 * np.exp(-((X + 150) ** 2 + (Y - 30) ** 2) / 260)

    world.terrain(land, 6, 14, 70, seed=5, biome="mountain", ridge=ridge, snow_line=62)
    gx, gy = -25, 2
    trail = [(gx + 22 + 34 * k, gy - 4 + 9 * (k % 2) - 4.5 + 5 * k * 0.15, math.radians(-8)) for k in range(6)]
    footprints(land, trail, w=6, ln=10, sink=1)

    def avoid(x, y):
        if math.hypot(x + 160, y - 22) < 22 or math.hypot(x + 92, y + 6) < 22 or math.hypot(x - gx, y - gy) < 24:
            return True
        # a clear line of sight from the camera to the giant's feet
        t = max(0.0, min(1.0, ((x + 162) * (gx + 162) + (y - 34) * (gy - 34)) / ((gx + 162) ** 2 + (gy - 34) ** 2)))
        if t < 0.6 and math.hypot(x + 162 - t * (gx + 162), y - 34 - t * (gy - 34)) < 10 + 14 * t:
            return True
        return any(math.hypot(x - px, y - py) < 11 for px, py, _ in trail)

    world.forest(land, 360, (-220, -170), (220, 190), kinds=("spruce", "spruce", "oak"), seed=6, max_top=55,
                 avoid=avoid)
    for k, (x, y) in enumerate(((-100, -6), (-92, -16), (-108, -20), (-84, 4), (-114, -4), (-80, -24))):
        world.house(land, x, y, w=5 + k % 2, d=6, h=4)
    world.mesh_land(land)
    ob = beast("sovereign", stride=5.0)
    vox.place(ob, (gx, gy, land.top(gx, gy) - 3), R(186))
    explorer((-136, 24, land.top(-136, 24)), yaw=R(-15), scale=1.0)
    stage.sky(scene, sun_az=-30, sun_el=20, haze=0.0012, haze_color=(0.8, 0.86, 1.0), sun_color=(1.0, 0.84, 0.66),
              sun_energy=5.0, strength=0.55, haze_center=(0, 10, 60), haze_size=(440, 380, 160))
    stage.clouds((gx + 6, gy, 82), (34, 30, 5), density=3.0, seed=3)
    stage.clouds((60, 110, 96), (120, 40, 10), density=1.5, seed=7)
    stage.clouds((-40, -120, 104), (120, 40, 10), density=1.5, seed=9)
    stage.camera(scene, (-162, 34, land.top(-162, 34) + 4.5), (-30, 0, 46), lens=22)
    return dict(exposure=-1.1)


SCENES = {
    "sovereign_valley": sovereign_valley,
}


# ------------------------------------------------------------------ helpers of the shots

def flowers(land, x, y, r, seed=0, cols=((230, 70, 60), (250, 220, 80), (240, 240, 240), (170, 110, 220))):
    """A ring of flowers and saplings: where the Grovebearer stepped."""
    rng = np.random.default_rng(seed)
    ids = [land.named("flower%s" % (c,), c, jitter=0.05) for c in cols]
    for _ in range(int(r * r * 1.4)):
        a, d = rng.uniform(0, 6.28), r * math.sqrt(rng.random())
        px, py = x + d * math.cos(a), y + d * math.sin(a)
        z = land.top(px, py)
        if land.get(px, py, z) == 0:
            land.set(px, py, z, ids[int(rng.integers(len(ids)))])


def paint_prints(land, pts, w, ln, cols):
    """Colours the top of footprints (`cols` drawn at random): magma cooling, ice, flowers."""
    rng = np.random.default_rng(5)
    ids = [land.named("pp%s" % (c[0],), c[0], **c[1]) for c in cols]
    for (x, y, yaw) in pts:
        c, s = math.cos(yaw), math.sin(yaw)
        for i in range(-ln, ln + 1):
            for j in range(-w, w + 1):
                if (i / ln) ** 2 + (j / w) ** 2 > 1:
                    continue
                px, py = x + c * i * 0.5 - s * j * 0.5, y + s * i * 0.5 + c * j * 0.5
                ii, jj = land.ij(px, py)
                if 0 <= ii < land.shape[0] and 0 <= jj < land.shape[1]:
                    land.m[ii, jj, land.height[ii, jj] - 1] = ids[int(rng.integers(len(ids)))]


def bolt(a, b, seed=0, color=(150, 225, 255)):
    """A jagged stroke of lightning from a to b."""
    rng = np.random.default_rng(seed)
    a, b = np.asarray(a, float), np.asarray(b, float)
    n = 14
    pts = [a + (b - a) * t + np.array([rng.uniform(-3, 3), rng.uniform(-3, 3), 0]) * (0 < t < 1) for t in np.linspace(0, 1, n)]
    lo = np.min(pts, 0) - 2
    hi = np.max(pts, 0) + 2
    M = vox.Model(lo, hi, 0.5, seed)
    c = M.color(color, emit=40.0, jitter=0.0)
    for p, q in zip(pts, pts[1:]):
        M.put(M.capsule(p, q, 0.45), c)
    return M.to_blender("bolt")


def debris(land, x, y, z0, r, n, seed=0, cols=((214, 190, 130), (196, 168, 116), (150, 140, 128))):
    rng = np.random.default_rng(seed)
    ids = [land.named("deb%s" % (c,), c, jitter=0.05) for c in cols]
    for _ in range(n):
        a = rng.uniform(0, 6.28)
        d = r * rng.uniform(0.6, 1.4)
        land.set(x + d * math.cos(a), y + d * math.sin(a), z0 + rng.uniform(2, r * 1.6), ids[int(rng.integers(len(ids)))])


def flames(x, y, z, r, h, seed=0, smoke=True):
    """Fire as the game draws it: blocks of light, yellow at the root, orange, then red, thinning
    upward, with a column of smoke over them."""
    rng = np.random.default_rng(seed)
    M = vox.Model((x - r - 1, y - r - 1, z - 1), (x + r + 1, y + r + 1, z + h + 1), 1.0, seed)
    cols = [M.color((255, 226, 130), emit=14.0, jitter=0.05), M.color((255, 140, 40), emit=9.0, jitter=0.06),
            M.color((220, 64, 24), emit=5.0, jitter=0.06)]
    X, Y, Z = M.P()
    d = np.hypot(X - x, Y - y) / r
    t = (Z - z) / h
    keep = (d < 1.0 - t * 0.7) & (t >= 0) & (t <= 1) & (rng.random(M.shape) < 0.75 - 0.55 * t)
    band = np.clip((t * 3 + rng.uniform(-0.6, 0.6, M.shape)).astype(int), 0, 2)
    for k in range(3):
        M.put(keep & (band == k), cols[k])
    ob = M.to_blender("flames")
    if smoke:
        stage.clouds((x, y, z + h + 10), (r * 1.4, r * 1.4, 10), density=1.4, seed=seed, color=(0.1, 0.09, 0.09))
    return ob


def spray(p0, d, length, spread, cols, seed=0, n=700, size=0.5):
    """A breath of fire or frost: blocks of light flying from p0 along d, widening."""
    rng = np.random.default_rng(seed)
    p0 = np.asarray(p0, float)
    d = np.asarray(d, float) / np.linalg.norm(d)
    u = np.cross(d, [0, 0, 1.0])
    if np.linalg.norm(u) < 1e-3:
        u = np.array([1.0, 0, 0])
    u /= np.linalg.norm(u)
    w = np.cross(d, u)
    t = rng.random(n) ** 0.8
    rr = spread * t * np.sqrt(rng.random(n))
    a = rng.uniform(0, 6.28, n)
    P = p0 + d * (t * length)[:, None] + (u * np.cos(a)[:, None] + w * np.sin(a)[:, None]) * rr[:, None]
    lo = P.min(0) - 2
    hi = P.max(0) + 2
    M = vox.Model(lo, hi, size, seed)
    ids = [M.color(c, emit=e, trans=tr, jitter=0.05) for (c, e, tr) in cols]
    idx = np.floor((P - M.lo) / size).astype(int)
    for k, (i, j, k_) in enumerate(idx):
        if 0 <= i < M.shape[0] and 0 <= j < M.shape[1] and 0 <= k_ < M.shape[2]:
            M.m[i, j, k_] = ids[min(len(ids) - 1, int(t[k] * len(ids) + rng.uniform(-0.3, 0.3)))]
    return M.to_blender("spray")


def clear_trees_near(pts, r):
    return lambda x, y: any(math.hypot(x - px, y - py) < r for px, py in pts)


# ------------------------------------------------------------------ the concept giants' shots

def forge_night(scene):
    """Night on an ash plain: the Forge Titan walks out of the wood it set alight, its furnace
    open, magma cooling in its prints."""
    land = world.Land(-160, -140, -10, 320, 300, 90, seed=8)
    world.terrain(land, 4, 6, 50, seed=9, biome="ash")
    gx, gy = 0, 0
    trail = [(gx + 16 + 13 * k, gy + (4 if k % 2 else -4), 0.0) for k in range(9)]
    footprints(land, trail, w=3, ln=5, sink=1)
    paint_prints(land, trail, 3, 5, [((255, 110, 30), dict(emit=5.0, jitter=0.1)), ((40, 26, 44), dict(jitter=0.05)),
                                     ((255, 170, 60), dict(emit=8.0, jitter=0.05))])
    world.forest(land, 160, (40, -140), (160, 160), kinds=("oak", "spruce"), seed=10,
                 avoid=clear_trees_near([(p[0], p[1]) for p in trail], 9), leaves=(54, 92, 44))
    world.forest(land, 60, (-60, -140), (40, 160), kinds=("oak",), seed=11, avoid=clear_trees_near([(gx, gy), (-110, 18)], 24),
                 leaves=(40, 40, 36), trunk=(30, 28, 28))
    world.mesh_land(land)
    ob = beast("forge", stride=2.0)
    vox.place(ob, (gx, gy, land.top(gx, gy) - 0.5), R(180))
    for k, (fx, fy) in enumerate(((60, -30), (75, 20), (95, -10), (110, 35), (70, 55))):
        flames(fx, fy, land.top(fx, fy), 6, 14, seed=k)
        stage.point((fx, fy, land.top(fx, fy) + 6), energy=60000, color=(1.0, 0.45, 0.15), radius=6)
    stage.point((gx - 9, gy, land.top(gx, gy) + 21), energy=30000, color=(1.0, 0.6, 0.25), radius=3)
    for p in trail[:5]:
        stage.point((p[0], p[1], land.top(p[0], p[1]) + 2), energy=2500, color=(1.0, 0.4, 0.1), radius=3)
    stage.clouds((gx + 6, gy, 52), (10, 8, 12), density=2.5, seed=4, color=(0.12, 0.1, 0.1))
    stage.clouds((90, 10, 50), (60, 60, 14), density=1.2, seed=5, color=(0.15, 0.12, 0.12))
    explorer((-92, 12, land.top(-92, 12)), yaw=R(-5))
    stage.sky(scene, night=True, haze=0.00080, haze_color=(0.6, 0.5, 0.5), haze_center=(0, 0, 40), haze_size=(320, 300, 120))
    stage.moon(scene, az=120, el=35, energy=3.0)
    stage.camera(scene, (-112, 20, land.top(-112, 20) + 4), (0, 0, 19), lens=28)
    return dict(exposure=1.2)


def grove_forest(scene):
    """Golden hour in an old forest: the Grovebearer wades through it; where it stepped,
    flowers and saplings."""
    land = world.Land(-150, -150, -10, 300, 300, 100, seed=12)
    world.terrain(land, 6, 10, 60, seed=13, biome="forest")
    gx, gy = 10, 0
    trail = [(gx + 18 + 16 * k, gy + (6 if k % 2 else -6), 0.0) for k in range(7)]
    for k, (px, py, _) in enumerate(trail):
        flowers(land, px, py, 6, seed=k)
    path = [(-150 + 4 * k, -6 + 3 * math.sin(k * 0.2)) for k in range(45)]
    world.forest(land, 700, (-150, -150), (150, 150), kinds=("oak", "oak", "spruce"), seed=14,
                 avoid=clear_trees_near([(p[0], p[1]) for p in trail] + [(gx, gy)] + path, 8))
    world.mesh_land(land)
    ob = beast("grove", stride=3.0)
    vox.place(ob, (gx, gy, land.top(gx, gy) - 0.5), R(180))
    explorer((-62, -5, land.top(-62, -5)), yaw=R(0))
    stage.sky(scene, sun_az=25, sun_el=9, haze=0.00112, haze_color=(1.0, 0.86, 0.66), sun_color=(1.0, 0.72, 0.42),
              sun_energy=5.0, strength=0.6, haze_center=(0, 0, 50), haze_size=(300, 300, 120))
    stage.camera(scene, (-92, -12, land.top(-92, -12) + 5), (10, 0, 30), lens=26)
    return dict(exposure=-0.8)


def hillcrab_coast(scene):
    """A beach under a cliff: the hill everybody knew walks into the sea."""
    land = world.Land(-130, -130, -20, 260, 260, 80, seed=15)
    world.terrain(land, 1, 3, 40, seed=16, biome="coast", sea=0,
                  shape=lambda X, Y, H: H + np.clip(-(Y - 20) * 0.16, -14, 16))
    world.forest(land, 120, (-130, -130), (130, -10), kinds=("oak",), seed=17, min_top=4,
                 avoid=clear_trees_near([(0, 10), (-40, -30), (-58, -44), (-45, -30), (-30, -18)], 20))
    world.mesh_land(land)
    world.water(land, 0)
    ob = beast("hillcrab", raise_claw=0.7)
    vox.place(ob, (0, 10, land.top(0, 10) - 2.0), R(215))
    explorer((-32, -22, land.top(-32, -22)), yaw=R(30))
    stage.sky(scene, sun_az=70, sun_el=32, haze=0.00048, strength=0.6, haze_center=(0, 0, 40), haze_size=(260, 260, 100))
    stage.camera(scene, (-58, -44, land.top(-58, -44) + 3), (0, 8, 9), lens=30)
    return dict(exposure=-1.1)


def tusker_tundra(scene):
    """A pale morning on the tundra: the matriarch leads her herd over a frozen river."""
    land = world.Land(-140, -120, -10, 300, 240, 80, seed=18)
    world.terrain(land, 6, 6, 60, seed=19, biome="tundra",
                  shape=lambda X, Y, H: H - 5 * np.exp(-((Y - 22 + 6 * np.sin(X / 30)) ** 2) / 40))
    ice = land.named("ice", (170, 214, 236), trans=0.3, rough=0.1, jitter=0.04)
    riv = np.abs(np.arange(land.shape[1])[None, :] + land.lo[1] - 22 + 6 * np.sin((np.arange(land.shape[0])[:, None] + land.lo[0]) / 30)) < 4
    for i, j in np.argwhere(riv):
        land.m[i, j, land.height[i, j] - 1] = ice
    world.forest(land, 150, (-140, -120), (160, 120), kinds=("spruce",), seed=20, leaves=(200, 216, 214),
                 avoid=clear_trees_near([(10, -5), (45, -12), (62, 2), (78, -10), (-60, 10)], 16))
    world.mesh_land(land)
    ob = beast("tusker", stride=2.5, trunk_up=0.7)
    vox.place(ob, (10, -5, land.top(10, -5) - 0.5), R(190))
    for k, (x, y) in enumerate(((45, -12), (62, 2), (78, -10))):
        o = beast("tusker", stride=(-2.0 if k % 2 else 2.0))
        vox.place(o, (x, y, land.top(x, y) - 0.3), R(186 + 6 * k), scale=0.42 + 0.06 * k)
    explorer((-58, 12, land.top(-58, 12)), yaw=R(-10))
    stage.sky(scene, sun_az=-70, sun_el=9, haze=0.00080, haze_color=(0.86, 0.92, 1.0), sun_color=(1.0, 0.86, 0.74),
              strength=0.7, haze_center=(0, 0, 40), haze_size=(300, 240, 100))
    stage.camera(scene, (-82, 22, land.top(-82, 22) + 3.5), (12, -4, 16), lens=30)
    return dict(exposure=-1.0)


def wanderer_sunset(scene):
    """Sunset over the plains: the Wanderer crosses the old road, its lanterns lit."""
    land = world.Land(-170, -150, -10, 340, 300, 80, seed=21)
    world.terrain(land, 4, 7, 70, seed=22, biome="meadow")
    road = land.named("road", (150, 132, 104), jitter=0.12)
    for i in range(land.shape[0]):
        x = land.lo[0] + i
        y = 10 * math.sin(x / 45)
        for dy in range(-2, 3):
            ii, jj = land.ij(x, y + dy)
            land.m[ii, jj, land.height[ii, jj] - 1] = road
    world.forest(land, 90, (-170, -150), (170, 150), kinds=("oak",), seed=23,
                 avoid=clear_trees_near([(20, 0), (-105, 16), (36, 17), (36, -17), (4, 17), (4, -17)], 16))
    world.mesh_land(land)
    ob = beast("wanderer", stride=5.0)
    vox.place(ob, (20, 0, land.top(20, 0) - 0.5), R(170))
    explorer((-88, 14, land.top(-88, 14)), yaw=R(-5))
    stage.sky(scene, sun_az=150, sun_el=5, haze=0.00104, haze_color=(1.0, 0.8, 0.62), sun_color=(1.0, 0.6, 0.34),
              sun_energy=5.0, strength=0.65, haze_center=(0, 0, 60), haze_size=(340, 300, 140))
    stage.camera(scene, (-132, 24, land.top(-132, 24) + 6), (18, 0, 48), lens=22)
    return dict(exposure=-0.6)


def turtle_sea(scene):
    """From the beach of a little island: an island rises to look back."""
    land = world.Land(-170, -150, -40, 340, 300, 90, seed=24)
    world.terrain(land, -14, 4, 50, seed=25, biome="coast", sea=0,
                  shape=lambda X, Y, H: H + 26 * np.exp(-((X + 120) ** 2 + (Y + 20) ** 2) / 900))
    world.forest(land, 30, (-170, -60), (-80, 30), kinds=("oak",), seed=26, min_top=3,
                 avoid=clear_trees_near([(-98, -14), (-118, -22), (-108, -18), (-128, -26)], 24))
    world.mesh_land(land)
    world.water(land, 0)
    ob = beast("turtle", head_up=0.35)
    vox.place(ob, (40, 10, -1.5), R(235))
    explorer((-96, -12, land.top(-96, -12)), yaw=R(10))
    stage.sky(scene, sun_az=40, sun_el=26, haze=0.00048, strength=0.6, haze_center=(0, 0, 40), haze_size=(340, 300, 100))
    stage.camera(scene, (-118, -22, land.top(-118, -22) + 3.5), (40, 10, 9), lens=28)
    return dict(exposure=-1.1)


def worm_desert(scene):
    """Noon in the dunes: the Delver Worm bursts out, the sand raining from it."""
    land = world.Land(-130, -120, -20, 260, 240, 80, seed=27)
    world.terrain(land, 4, 9, 34, seed=28, biome="desert")
    gx, gy = 25, 0
    # a crater where it rose, and debris in the air
    for i in range(land.shape[0]):
        for j in range(land.shape[1]):
            x, y = land.lo[0] + i, land.lo[1] + j
            d = math.hypot(x - (gx - 40), y - gy)
            if d < 13:
                h = land.height[i, j]
                land.m[i, j, max(1, h - int(6 * (1 - d / 13))):h] = 0
                land.height[i, j] = max(1, h - int(6 * (1 - d / 13)))
    debris(land, gx - 40, gy, land.top(gx - 40, gy), 12, 160, seed=3)
    debris(land, gx + 22, gy, land.top(gx + 22, gy), 10, 90, seed=4)
    world.mesh_land(land)
    ob = beast("worm")
    vox.place(ob, (gx, gy, land.top(gx, gy) - 4), R(180))
    explorer((-52, -14, land.top(-52, -14)), yaw=R(160))
    stage.sky(scene, sun_az=-50, sun_el=48, haze=0.00072, haze_color=(1.0, 0.92, 0.78), strength=0.6,
              haze_center=(0, 0, 40), haze_size=(260, 240, 100))
    stage.clouds((gx - 40, gy, 14), (16, 16, 12), density=0.8, seed=2, color=(0.86, 0.76, 0.6))
    stage.camera(scene, (-78, -26, land.top(-78, -26) + 2.5), (8, 0, 28), lens=24)
    return dict(exposure=-1.2)


def drake_glacier(scene):
    """Blue hour over a mountain lake: the Rime Drake breathes and the water turns to a bridge
    of ice."""
    land = world.Land(-140, -130, -20, 280, 260, 110, seed=29)
    world.terrain(land, 4, 10, 50, seed=30, biome="tundra", sea=0,
                  shape=lambda X, Y, H: H - 14 * np.exp(-((X - 10) ** 2 / 2400 + Y ** 2 / 900))
                  + np.clip(np.abs(Y) - 50, 0, None) * 0.7)
    ice = land.named("ice", (186, 226, 244), trans=0.3, rough=0.1, jitter=0.04)
    for i in range(land.shape[0]):
        for j in range(land.shape[1]):
            x, y = land.lo[0] + i, land.lo[1] + j
            if abs(y + 0.25 * (x - 10)) < 6 + 0.1 * abs(x - 10) and land.height[i, j] + land.lo[2] <= 0 and x < 30:
                land.m[i, j, int(-land.lo[2])] = ice
    world.forest(land, 160, (-140, -130), (140, 130), kinds=("spruce",), seed=31, min_top=2, leaves=(196, 214, 214),
                 avoid=clear_trees_near([(-80, 32), (-70, 28), (-60, 22), (-50, 18)], 16))
    world.mesh_land(land)
    world.water(land, 0)
    ob = beast("drake", pose="glide")
    vox.place(ob, (-2, 8, 26), R(200), pitch=R(-14))
    spray((-14.5, 4.5, 21.5), (-0.55, -0.15, -0.82), 30, 7, [((235, 250, 255), 4.0, 0.0), ((180, 230, 255), 2.0, 0.3),
                                                          ((150, 210, 250), 1.0, 0.5)], seed=3, n=1500)
    explorer((-62, 18, land.top(-62, 18)), yaw=R(-10))
    stage.sky(scene, sun_az=-120, sun_el=3, haze=0.00100, haze_color=(0.7, 0.8, 1.0), sun_color=(0.8, 0.86, 1.0),
              sun_energy=2.0, strength=0.45, haze_center=(0, 0, 50), haze_size=(280, 260, 140))
    stage.camera(scene, (-80, 32, land.top(-80, 32) + 4), (-10, 4, 20), lens=30)
    return dict(exposure=-0.4)


def tempest_storm(scene):
    """A summer storm over the plains: the Tempest Wyrm swims in it, lightning following."""
    land = world.Land(-150, -140, -10, 300, 280, 80, seed=32)
    world.terrain(land, 4, 8, 60, seed=33, biome="meadow")
    world.forest(land, 160, (-150, -140), (150, 140), kinds=("oak",), seed=34, avoid=clear_trees_near([(-70, 10)], 14))
    world.mesh_land(land)
    ob = beast("tempest")
    vox.place(ob, (10, 0, 60), R(165), pitch=R(-6))
    for k, (bx, by) in enumerate(((30, -30), (-10, 40))):
        bolt((bx, by, 56), (bx + 6, by - 4, land.top(bx + 6, by - 4)), seed=k)
        stage.point((bx + 6, by - 4, land.top(bx + 6, by - 4) + 6), energy=80000, color=(0.6, 0.85, 1.0), radius=4)
    for k in range(5):
        stage.clouds((-60 + 50 * k, (-1) ** k * 30, 88), (60, 50, 10), density=2.0, seed=10 + k, color=(0.42, 0.44, 0.5))
    stage.clouds((60, 0, 104), (420, 420, 10), density=2.5, seed=19, color=(0.3, 0.32, 0.38))  # the storm's ceiling
    explorer((-66, 12, land.top(-66, 12)), yaw=R(10))
    stage.sky(scene, sun_az=60, sun_el=20, haze=0.00160, haze_color=(0.55, 0.6, 0.68), sun_energy=0.9, strength=0.25,
              tint=(0.45, 0.48, 0.55),
              haze_center=(0, 0, 40), haze_size=(300, 280, 100))
    stage.camera(scene, (-92, 22, land.top(-92, 22) + 3), (4, 0, 52), lens=24)
    return dict(exposure=-0.9)


def whale_clouds(scene):
    """Sunrise from a peak above the cloud sea: the Cloud Whale glides past, rain under it."""
    land = world.Land(-130, -100, 0, 200, 200, 120, seed=35)
    world.terrain(land, 10, 6, 40, seed=36, biome="tundra", snow_line=70,
                  shape=lambda X, Y, H: H + 90 * np.exp(-((X + 70) ** 2 + (Y + 5) ** 2) / 700))
    world.mesh_land(land)
    for k in range(9):
        stage.clouds((-160 + 55 * k, 0, 66), (60, 160, 9), density=9.0, seed=20 + k, color=(1.0, 0.99, 0.98))
    stage.clouds((60, 0, 58), (300, 200, 6), density=10.0, seed=29, color=(1.0, 0.99, 0.98))
    for k in range(5):  # the far cloud sea, to the horizon
        stage.clouds((400 + 260 * k, 0, 64), (180, 900, 9), density=4.0, seed=40 + k, color=(1.0, 0.99, 0.98))
    for s_ in (1, -1):
        stage.clouds((200, s_ * 600, 64), (500, 300, 9), density=4.0, seed=50 + s_, color=(1.0, 0.99, 0.98))
    ob = beast("whale")
    vox.place(ob, (60, 30, 102), R(265), pitch=R(3))
    stage.clouds((80, 35, 82), (40, 14, 16), density=0.25, seed=9, color=(0.7, 0.75, 0.8))
    px, py = -72, -6
    explorer((px, py, land.top(px, py)), yaw=R(20))
    stage.sky(scene, sun_az=205, sun_el=24, haze=0.0003, haze_color=(0.9, 0.9, 1.0), sun_color=(1.0, 0.78, 0.55),
              sun_energy=4.5, strength=0.7, haze_center=(0, 0, 100), haze_size=(400, 400, 160))
    stage.camera(scene, (px - 16, py - 10, land.top(px, py) + 5), (50, 20, 98), lens=30)
    return dict(exposure=-0.9)


SCENES.update({
    "forge_night": forge_night,
    "grove_forest": grove_forest,
    "hillcrab_coast": hillcrab_coast,
    "tusker_tundra": tusker_tundra,
    "wanderer_sunset": wanderer_sunset,
    "turtle_sea": turtle_sea,
    "worm_desert": worm_desert,
    "drake_glacier": drake_glacier,
    "tempest_storm": tempest_storm,
    "whale_clouds": whale_clouds,
})


# ------------------------------------------------------------------ the size ladder

# The proof of concept's giants in the size ladder: (game model, clip, frame, size, native size).
GAME_GIANTS = {
    "behemoth48": ("StoneBehemoth", "Walk", 0, 48, 12),
    "titan64": ("CairnTitan", "Walk", 0, 64, 16),
    "wyrm70": ("EmberWyrm", "Fly", 9, 70, 20),
}


def _game_bounds(piv):
    """The world bounds of the meshes under an imported game model's pivot."""
    import bpy
    from mathutils import Vector
    bpy.context.view_layer.update()
    pts = []
    for o in piv.children_recursive:
        if o.type == "MESH":
            pts += [o.matrix_world @ Vector(c) for c in o.bound_box]
    return (min(p.x for p in pts), max(p.x for p in pts), min(p.z for p in pts))


def lineup(scene, names=("hillcrab", "tusker", "forge", "drake", "behemoth48", "grove", "titan64", "wyrm70",
                         "wanderer", "worm", "sovereign", "turtle", "tempest", "whale"), gap=10, extra=None):
    """Every concept giant side by side, seen from the side with no perspective, against a wall
    ruled every 10 blocks; an explorer, an oak and a house first, for scale. Writes the x span
    of each into lineup.json beside the picture, for the page's labels."""
    import bpy
    import json
    from mathutils import Vector
    cursor = 0.0
    spans = {}
    # the references: a house, an oak, an explorer
    land = world.Land(-30, -12, -1, 30, 24, 16, seed=1)
    land.height = np.ones(land.shape[:2], int)
    land.m[:, :, 0] = land.named("g", (96, 150, 58))
    world.house(land, -24, -3, w=6, d=6, h=4)
    world.oak(land, -10, 0, h=5)
    world.mesh_land(land)
    explorer((-3, 0, 0), yaw=R(-90))
    spans["refs"] = [-30, 0]
    flyers = {"drake": 18, "tempest": 30, "whale": 46, "wyrm70": 24}
    for name in names:
        if name in GAME_GIANTS:
            model, clip, frame, size, native = GAME_GIANTS[name]
            ob = game_model(model, clip=clip, frame=frame, scale=size / native)
            lo, hi, zlo = _game_bounds(ob)
        else:
            ob = beast(name)
            bb = [ob.matrix_world @ Vector(c) for c in ob.bound_box]
            lo = min(c.x for c in bb)
            hi = max(c.x for c in bb)
            zlo = min(c.z for c in bb)
        ob.location.x = cursor + gap - lo
        z = flyers.get(name, 0.0)
        if name in flyers:
            ob.location.z = z - zlo
        elif name == "worm":
            ob.location.z = 0
        elif name == "turtle":
            ob.location.z = -zlo - 8
        spans[name] = [cursor + gap, cursor + gap + hi - lo]
        cursor += gap + (hi - lo)
    width = cursor + gap + 30
    # ground and wall
    bpy.ops.mesh.primitive_plane_add(size=1)
    g = bpy.context.active_object
    g.scale = (width + 200, 200, 1)
    g.location = (width / 2 - 30, 0, 0)
    gm = bpy.data.materials.new("ground")
    gm.use_nodes = True
    b = next(n for n in gm.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (0.42, 0.44, 0.38, 1)
    g.data.materials.append(gm)
    wm = bpy.data.materials.new("wall")
    wm.use_nodes = True
    b = next(n for n in wm.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (0.86, 0.87, 0.88, 1)
    lm = bpy.data.materials.new("rule")
    lm.use_nodes = True
    b = next(n for n in lm.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (0.55, 0.57, 0.6, 1)
    bpy.ops.mesh.primitive_plane_add(size=1)
    w = bpy.context.active_object
    w.rotation_euler = (R(90), 0, 0)
    w.scale = (width + 200, 160, 1)
    w.location = (width / 2 - 30, 70, 70)
    w.data.materials.append(wm)
    for zz in range(10, 141, 10):
        bpy.ops.mesh.primitive_cube_add(size=1)
        r = bpy.context.active_object
        t = 0.5 if zz % 50 else 1.0
        r.scale = (width + 200, 0.2, t)
        r.location = (width / 2 - 30, 69.8, zz)
        r.data.materials.append(lm)
    stage.sky(scene, sun_az=-110, sun_el=40, haze=0.00000, strength=0.6)
    cam = bpy.data.cameras.new("cam")
    cam.type = "ORTHO"
    cam.ortho_scale = width + 10
    cam.clip_end = 5000
    co = bpy.data.objects.new("cam", cam)
    scene.collection.objects.link(co)
    co.location = (width / 2 - 30, -1500, 62)
    co.rotation_euler = (R(90), 0, 0)
    scene.camera = co
    scene["spans"] = json.dumps({"width": width, "left": -35, "spans": spans})
    print("SPANS", scene["spans"])
    return dict(exposure=-1.0)


SCENES["lineup"] = lineup


def keyart(scene):
    """The age of giants: from a ridge at the golden hour, a river valley where the Wanderer
    walks the bank, a herd of Glacier Tuskers fords the river, the Cloud Whale passes high, and
    the Sovereign stands on the far horizon."""
    land = world.Land(-150, -230, -14, 560, 460, 130, seed=60)

    def shape(X, Y, H):
        river = 12 * np.sin(X / 70.0)
        bed = np.exp(-((Y - river) ** 2) / 260.0)
        hills = 0.0006 * np.clip(np.abs(Y - river) - 30, 0, None) ** 2
        knoll = 30 * np.exp(-((X + 128) ** 2 + (Y - 40) ** 2) / 500.0)
        return H - 9 * bed + hills + knoll

    world.terrain(land, 3, 8, 80, seed=61, biome="meadow", shape=shape)
    herd = [(30, 4, 1.0), (52, -14, 0.5), (8, -10, 0.55), (60, 16, 0.42), (-10, 10, 0.45)]
    keep = [(x, y) for x, y, _ in herd] + [(140, 40), (-128, 40), (-100, 30), (330, -150)]
    world.forest(land, 520, (-150, -230), (410, 230), kinds=("oak", "oak", "spruce"), seed=62,
                 avoid=clear_trees_near(keep, 26), min_top=2)
    world.mesh_land(land)
    world.water(land, -1)
    for k, (x, y, s) in enumerate(herd):
        ob = beast("tusker", stride=1.5 * (k % 2), seed=51 + k)
        vox.place(ob, (x, y, land.top(x, y) - 1.5), R(205 + 9 * k), scale=s)
    wd = beast("wanderer", stride=4.0)
    vox.place(wd, (140, 40, land.top(140, 40) - 0.5), R(195))
    sv = beast("sovereign", stride=3.0)
    vox.place(sv, (330, -150, land.top(330, -150) - 3), R(150))
    wh = beast("whale")
    vox.place(wh, (210, -40, 112), R(250), pitch=R(3))
    explorer((-128, 40, land.top(-128, 40)), yaw=R(-10))
    stage.sky(scene, sun_az=30, sun_el=12, haze=0.0007, haze_color=(1.0, 0.86, 0.7), sun_color=(1.0, 0.72, 0.46),
              sun_energy=5.0, strength=0.6, haze_center=(130, 0, 70), haze_size=(560, 460, 170))
    stage.clouds((300, 60, 150), (160, 60, 10), density=1.0, seed=63, color=(1.0, 1.0, 1.0))
    stage.clouds((120, -200, 160), (160, 50, 10), density=0.9, seed=64, color=(1.0, 1.0, 1.0))
    stage.camera(scene, (-143, 47, land.top(-128, 40) + 7), (120, -10, 36), lens=20)
    return dict(exposure=-0.9)


SCENES["keyart"] = keyart


# ------------------------------------------------------------------ the proof of concept's giants
# These use the game's own models (assets/models/animated/*.glb), posed at a frame of a clip and
# scaled from their native size to the size of one of their eggs.

def fallen_logs(land, x0, y0, x1, y1, n, seed=0, trunk=(106, 80, 52), leaves=(64, 116, 44)):
    """Trees knocked flat: trunks lying on the ground with a tuft of leaves, scattered along the
    two edges of the line from (x0, y0) to (x1, y1)."""
    rng = np.random.default_rng(seed)
    wood = land.named("log", trunk, jitter=0.08)
    leaf = land.named("leaves_fallen", leaves, jitter=0.12)
    dx, dy = x1 - x0, y1 - y0
    L = math.hypot(dx, dy)
    ux, uy = dx / L, dy / L
    for _ in range(n):
        t = rng.uniform(0, 1)
        side = rng.choice((-1, 1)) * rng.uniform(0.6, 1.3)
        a = math.atan2(uy, ux) + side * rng.uniform(0.6, 1.4)
        bx, by = x0 + dx * t - uy * side * 14, y0 + dy * t + ux * side * 14
        z = land.top(bx, by)
        ln = rng.integers(5, 9)
        for s_ in range(ln):
            land.set(bx + math.cos(a) * s_, by + math.sin(a) * s_, z, wood)
        tx, ty = bx + math.cos(a) * ln, by + math.sin(a) * ln
        land.fill_box((tx - 2, ty - 2, z), (tx + 2, ty + 2, z + 2), leaf, only_empty=True)


def titan_forest(scene):
    """Morning: a Cairn Titan of 64 blocks walks out of the forest it is flattening, its prints
    sunk a block deep behind it; an explorer on a knoll in front."""
    land = world.Land(-170, -140, -10, 360, 280, 90, seed=70)
    world.terrain(land, 4, 7, 60, seed=71, biome="forest",
                  shape=lambda X, Y, H: H + 14 * np.exp(-((X + 60) ** 2 + (Y - 110) ** 2) / 300))
    s = 64 / 16
    gx, gy = 0, 0
    trail = [(gx + 8 + 16 * k, gy + (9.6 if k % 2 else -9.6), 0.0) for k in range(1, 9)]
    footprints(land, trail, w=12, ln=16, sink=1)
    world.forest(land, 380, (-170, -140), (190, 140), kinds=("oak", "spruce", "spruce"), seed=72,
                 avoid=lambda x, y: (abs(y - gy) < 22 and x > gx - 18) or math.hypot(x + 60, y - 110) < 18
                 or math.hypot(x - gx, y - gy) < 20)
    fallen_logs(land, gx + 10, gy, gx + 150, gy, 26, seed=73)
    world.mesh_land(land)
    game_model("CairnTitan", clip="Walk", frame=30, scale=s, loc=(gx, gy, land.top(gx, gy) - 1), yaw=R(185))
    explorer((-58, 106, land.top(-58, 106)), yaw=R(-50))
    stage.sky(scene, sun_az=-60, sun_el=22, haze=0.0005, haze_color=(0.84, 0.9, 1.0), sun_color=(1.0, 0.86, 0.7),
              sun_energy=5.0, strength=0.6, haze_center=(0, 0, 50), haze_size=(360, 280, 120))
    stage.clouds((30, 60, 96), (120, 40, 8), density=1.2, seed=74)
    stage.camera(scene, (-76, 128, land.top(-60, 110) + 6), (24, 0, 28), lens=24)
    return dict(exposure=-1.0)


def wyrm_fire(scene):
    """Dusk: an Ember Wyrm of 70 blocks' span makes its run over the forest, breathing; behind it
    the wood it has already lit burns on its own."""
    land = world.Land(-160, -150, -10, 320, 300, 90, seed=75)
    world.terrain(land, 4, 8, 60, seed=76, biome="forest")
    world.forest(land, 420, (-160, -150), (160, 150), kinds=("spruce", "oak", "spruce"), seed=77,
                 avoid=lambda x, y: math.hypot(x + 96, y + 30) < 30)
    world.mesh_land(land)
    s = 70 / 20
    wx, wy, wz = 0, -10, 46
    game_model("EmberWyrm", clip="Breath", frame=26, scale=s, loc=(wx, wy, wz), yaw=R(90))
    mouth = (wx, wy + 8.3 * s, wz + 1.8 * s)
    spray(mouth, (0.05, 0.75, -1.0), 62, 13, [((255, 244, 190), 18.0, 0.0), ((255, 160, 50), 12.0, 0.0),
                                              ((236, 80, 24), 7.0, 0.0), ((120, 40, 20), 2.0, 0.0)],
          seed=78, n=2600, size=0.7)
    for k, (fx, fy) in enumerate(((8, -120), (18, -100), (0, -84), (14, -66), (4, -48), (20, -40), (-6, -28),
                                  (10, 30), (16, 44))):
        z = land.top(fx, fy)
        flames(fx, fy, z, 5 + k % 3, 12 + 3 * (k % 2), seed=80 + k)
        stage.point((fx, fy, z + 5), energy=45000, color=(1.0, 0.45, 0.15), radius=5)
    stage.point(mouth, energy=150000, color=(1.0, 0.55, 0.2), radius=4)
    explorer((-90, -28, land.top(-90, -28)), yaw=R(20))
    stage.sky(scene, sun_az=150, sun_el=3, haze=0.0006, haze_color=(1.0, 0.7, 0.55), sun_color=(1.0, 0.5, 0.3),
              sun_energy=3.0, strength=0.4, haze_center=(0, 0, 50), haze_size=(320, 300, 140))
    stage.camera(scene, (-108, -40, land.top(-96, -30) + 9), (0, -10, 30), lens=22)
    return dict(exposure=-0.5)


def behemoth_charge(scene):
    """Noon on the plain: a Stone Behemoth of 48 blocks charges, the road it cut through the wood
    straight behind it, trunks and earth flying off its plate; an explorer leaps aside."""
    land = world.Land(-150, -140, -10, 380, 280, 80, seed=85)
    world.terrain(land, 4, 6, 70, seed=86, biome="meadow")
    s = 48 / 12
    gx, gy = 0, 0
    road = land.named("road_cut", (112, 88, 62), jitter=0.14)
    for x in range(gx - 4, 230):
        for y in range(-17, 18):
            ii, jj = land.ij(x, gy + y + 0.5)
            if 0 <= ii < land.shape[0] and 0 <= jj < land.shape[1]:
                h = land.height[ii, jj]
                land.m[ii, jj, h - 1:] = 0
                land.m[ii, jj, h - 2] = road
                land.height[ii, jj] = h - 1
    world.forest(land, 360, (-150, -140), (230, 140), kinds=("oak", "oak", "spruce"), seed=87,
                 avoid=lambda x, y: (abs(y - gy) < 20 and x > gx - 40) or math.hypot(x + 84, y - 30) < 30)
    fallen_logs(land, gx + 20, gy, gx + 220, gy, 34, seed=88)
    hx = gx - 7.9 * s
    debris(land, hx - 6, gy, land.top(hx, gy) + 6, 12, 70, seed=89,
           cols=((112, 88, 62), (106, 80, 52), (64, 116, 44), (130, 128, 126)))
    world.mesh_land(land)
    game_model("StoneBehemoth", clip="Charge", frame=6, scale=s, loc=(gx, gy, land.top(gx, gy)), yaw=R(180))
    explorer((-66, 20, land.top(-66, 20) + 1.5), yaw=R(70))
    stage.sky(scene, sun_az=-120, sun_el=38, haze=0.0003, strength=0.6, sun_energy=5.0,
              haze_center=(0, 0, 40), haze_size=(380, 280, 100))
    stage.camera(scene, (-96, 44, land.top(-96, 44) + 4), (10, -4, 22), lens=22)
    return dict(exposure=-1.1)


SCENES.update({"titan_forest": titan_forest, "wyrm_fire": wyrm_fire, "behemoth_charge": behemoth_charge})
