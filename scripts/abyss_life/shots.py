"""Writes the scene specs of the concept shots, placing things on the prototype's terrain.

    python3 shots.py OUTDIR
"""
import sys
import os
import json
import math
import numpy as np
import terrain as T

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
rng = np.random.default_rng(11)


def inward(theta):
    return [-math.cos(theta), -math.sin(theta), 0.0]


def on_wall(fn, theta, z, args=None, sink=0.6, **kw):
    p, r = T.wall(theta, z)
    n = inward(theta)
    loc = [p[0] - n[0] * sink, p[1] - n[1] * sink, z]
    it = {"fn": fn, "loc": loc, "fwd": n, "up": [0, 0, 1]}
    if args:
        it["args"] = args
    it.update(kw)
    return it


def gecko(theta, z, ang=0.0):
    p, r = T.wall(theta, z)
    n = np.array(inward(theta))
    tang = np.array([-math.sin(theta), math.cos(theta), 0.0])
    fwd = np.array([0, 0, 1.0]) * math.cos(ang) + tang * math.sin(ang)
    loc = [p[0] - n[0] * 0.45, p[1] - n[1] * 0.45, z]
    return {"fn": "grimpe", "loc": loc, "fwd": fwd.tolist(), "up": n.tolist(), "scale": 1.6}


def save(name, spec):
    json.dump(spec, open(os.path.join(OUT, name + ".json"), "w"), indent=1)


# ------------------------------------------------------------------ the living wall
TH = 0.95
items = []
steps = [(68 - 6 * k, 0.019 * k + 0.012 * math.sin(k * 1.7), 5.0 + 2.2 * math.sin(k * 2.3) ** 2) for k in range(19)]
for z, dth, r in steps:
    items.append(on_wall("amadou", TH + dth, z, {"r": r, "seed": int(z) + 50}))
for z, dth, n, L in ((72, -0.05, 6, 14), (52, 0.12, 5, 12), (36, -0.03, 7, 16), (24, 0.22, 4, 10), (60, 0.2, 5, 9)):
    items.append(on_wall("barbe", TH + dth, z, {"n": n, "L": L, "seed": z}, sink=0.4))
for th, z, ang in ((TH - 0.02, 57, 0.3), (TH + 0.07, 40, -0.6), (TH + 0.14, 30, 1.2)):
    items.append(gecko(th, z, ang))
items.append({"fn": "planeur", "loc": [math.cos(TH - 0.08) * 160, math.sin(TH - 0.08) * 160, 52], "yaw": math.degrees(TH - 0.08) + 70,
              "roll": -25, "pitch": 6, "scale": 1.5})
items.append({"fn": "aigrettes", "loc": [math.cos(TH + 0.06) * 182, math.sin(TH + 0.06) * 182, 6], "args": {"n": 320, "rad": 7, "height": 80}})
items.append({"fn": "vouivre", "args": {"pose": "glide"}, "loc": [math.cos(TH - 0.25) * 120, math.sin(TH - 0.25) * 120, 30],
              "yaw": math.degrees(TH) + 160, "roll": -20})
cam_th = TH - 0.5
cam = [math.cos(cam_th) * 128, math.sin(cam_th) * 128, 74]
tgt = [math.cos(TH + 0.1) * 200, math.sin(TH + 0.1) * 200, 14]
save("paroi", {"cam": cam, "target": tgt, "lens": 22, "sun": [215, 32], "haze": 1.0, "exposure": -0.9, "items": items,
               "swarms": [{"fn": "piqueroc", "n": 30, "lo": [tgt[0] - 40, tgt[1] - 40, 40], "hi": [tgt[0] + 10, tgt[1] + 10, 80],
                           "scale": [1.6, 2.0], "seed": 9, "roll": 25}]})

# ------------------------------------------------------------------ night of the ombrelles
vire = T.cells(15, -35, 78, 170, 330)
lant = []
lights = []
for z in (72, 66, 59, 53, 47):
    s = vire[(vire[:, 2] == z)]
    th = np.arctan2(s[:, 1], s[:, 0])
    s = s[(th < 0.3) & (th > -2.0)]
    if not len(s):
        continue
    c = s[len(s) // 2]
    r = math.hypot(c[0], c[1]); a = math.atan2(c[1], c[0])
    # stand on the path, a little inward of the wall cell
    x, y = (r - 1.6) * math.cos(a), (r - 1.6) * math.sin(a)
    zt = T.top(x, y, below=z + 6) or z + 1
    yaw = math.degrees(a) - 90   # walking clockwise, down the Vire
    lant.append({"fn": "lanternier", "loc": [x, y, zt], "yaw": yaw, "scale": 1.0})
    lights.append({"loc": [x + 0.6 * math.cos(math.radians(yaw)), y + 0.6 * math.sin(math.radians(yaw)), zt + 2.7], "energy": 120, "radius": 0.3})
night_items = lant + [{"fn": "fruits", "loc": [-56.5, 97, 113.5], "args": {"n": 46, "rad": 9, "glow": 30}}]
lights.append({"loc": [-56.5, 97, 111], "energy": 6000, "radius": 4})
clusters = [((40, -40), 60), ((-60, 20), 45), ((60, 90), 40), ((-20, -110), 35), ((110, -20), 40)]
swarms = []
for k, ((cx, cy), n) in enumerate(clusters):
    tint = [(210, 236, 244), (236, 210, 236), (220, 244, 226), (210, 236, 244), (244, 226, 200)][k]
    swarms.append({"fn": "ombrelle", "args": {"seed": 7 + k, "tint": tint}, "n": int(n * 0.45), "lo": [cx - 45, cy - 45, -38], "hi": [cx + 45, cy + 45, 10 + 14 * k],
                   "rmax": 185, "scale": [0.5, 2.0], "seed": 4 + k, "yaw_jitter": 180, "roll": 10, "pitch": 10})
night = {"night": True, "moon": [150, 32, 0.1], "mist_glow": 0.0003, "mist_albedo": [0.4, 0.45, 0.6], "haze": 0.5, "exposure": 0.9}
glow_under = [{"loc": [x, y, -62], "energy": 4.0e4, "radius": 12, "color": [1.0, 0.42, 0.1]}
              for x, y in ((20, -30), (-70, 30), (90, 60), (-20, -130), (130, -40), (-120, -60), (40, 130))]
save("nuit", dict(night, exposure=1.3, cam=[-140, 0, 84], target=[120, -40, -12], lens=19, sun=[200, -8], items=night_items, lights=lights + glow_under,
                  swarms=swarms))

# ------------------------------------------------------------------ the procession on the Vire
proc, plights = [], []
for k, z in enumerate((63, 61, 59, 57, 55)):
    s_ = vire[(vire[:, 2] == z)]
    th = np.arctan2(s_[:, 1], s_[:, 0]); s_ = s_[(th < -0.6) & (th > -1.4)]
    c = s_[len(s_) // 2]
    r = math.hypot(c[0], c[1]); a_ = math.atan2(c[1], c[0])
    x, y = (r - 1.8) * math.cos(a_), (r - 1.8) * math.sin(a_)
    zt = T.top(x, y, below=z + 6) or z + 1
    yaw = math.degrees(a_) - 90
    proc.append({"fn": "lanternier", "loc": [x, y, zt], "yaw": yaw, "scale": 1.0})
    plights.append({"loc": [x + 0.75 * math.cos(math.radians(yaw)) + 0.45 * math.sin(math.radians(yaw)),
                            y + 0.75 * math.sin(math.radians(yaw)) - 0.45 * math.cos(math.radians(yaw)), zt + 2.65],
                    "energy": 320, "radius": 0.2})
mid = proc[2]["loc"]
am = math.atan2(mid[1], mid[0]); rm = math.hypot(mid[0], mid[1])
pcam = [(rm - 26) * math.cos(am - 0.05), (rm - 26) * math.sin(am - 0.05), mid[2] + 5]
ptgt = [mid[0], mid[1], mid[2] + 0.5]
save("procession", dict(night, cam=pcam, target=ptgt, lens=34, sun=[200, -8], exposure=1.1, items=proc, lights=plights,
                        swarms=[{"fn": "ombrelle", "args": {"seed": 3}, "n": 60, "lo": [-40, -200, -38], "hi": [140, -60, 70],
                                 "rmax": 180, "scale": [0.6, 2.0], "seed": 12, "roll": 10, "pitch": 10}]))

# ------------------------------------------------------------------ le Fendeur de brume
path = [(40, -50, -50), (14, -84, -45), (-12, -62, -51), (-40, -92, -45), (-66, -70, -51), (-92, -98, -46),
        (-110, -84, -44), (-118, -100, -30), (-120, -118, -16)]
cam = np.array([-118.0, -188.0])
save("fendeur", {"cam": [cam[0], cam[1], 13], "target": [-60, -80, -42], "lens": 24,
                 "sun": [225, 24], "haze": 1.1, "exposure": -0.8, "items": [{"fn": "fendeur", "args": {"path": path, "girth": 2.0, "vs": 0.75}, "loc": [0, 0, 0]}],
                 "swarms": [{"fn": "piqueroc", "n": 16, "lo": [-100, -120, -25], "hi": [-60, -90, 0],
                             "scale": [1.5, 2], "seed": 2, "roll": 20}]})

# ------------------------------------------------------------------ l'Arche et l'Ermite
A = np.array([-190.0, 150.0]); B = np.array([-60.0, 95.0])
d = (B - A) / np.linalg.norm(B - A)
yaw = math.degrees(math.atan2(d[1], d[0]))
edge = A + (B - A) * 0.44
hut = edge - d * 9.5
deck = 51
side = np.array([-d[1], d[0]])
herm = edge - d * 1.2 - side * 3.0
kites = []
for k, (up, lat, back) in enumerate(((22, 6, 4), (30, -4, 10), (16, -9, -2))):
    p = edge + d * back + side * lat
    kites.append({"fn": "cerf_volant", "loc": [p[0], p[1], deck + up], "yaw": yaw + 180 + 20 * (k - 1), "roll": 10 * (k - 1), "pitch": -15})
cam_p = edge + d * 34 - side * 24
save("arche", {"cam": [cam_p[0], cam_p[1], deck - 4], "target": [edge[0] - d[0] * 6, edge[1] - d[1] * 6, deck + 7], "lens": 28,
               "sun": [235, 26], "haze": 1.0, "exposure": -0.8,
               "items": [{"fn": "cabane", "loc": [hut[0], hut[1], deck], "yaw": yaw},
                         {"fn": "ermite", "loc": [herm[0], herm[1], deck], "yaw": yaw + 30, "scale": 1.0}] + kites
               + [{"fn": "vouivre", "args": {"pose": "glide"}, "loc": [edge[0] + d[0] * 40 - side[0] * 20, edge[1] + d[1] * 40 - side[1] * 20, deck + 18],
                   "yaw": yaw + 150, "roll": -25}],
               "swarms": [{"fn": "ombrelle", "args": {"glow": 0.3}, "n": 10, "lo": [edge[0] - 40, edge[1] - 60, 0], "hi": [edge[0] + 40, edge[1] - 20, 40],
                           "scale": [0.8, 1.4], "seed": 8, "roll": 8, "pitch": 8}]})
print("ok", len(items), len(lant))
