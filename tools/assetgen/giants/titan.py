"""The Cairn Titan (CairnTitan): a hunched giant of stacked boulders and slabs, 16 tall at its
native size. Enormous shoulders, long heavy arms whose fists hang at its knees, a small head sunk
forward between the shoulders with one horizontal amber eye-slit that glows, and two slabs over
its chest whose cracks and parting seam glow amber from the ember core behind them (they part
when it roars). Greys with lichen, moss and grass on every upward surface, a ridge of standing
stones along its spine and a small gnarled tree growing on its left shoulder. Voxel 1/5.

Parts: `pelvis` (the root), `torso`, `head`, `chest_L/R` (hinged at their outer edges), `arm`,
`fore`, `hand` and `thigh`, `shin`, `foot` of each side, and `boulder` (hanging from the root,
hidden, scale 0, outside `Throw`).

Positions at the native size, in blocks (forward, left, up) from the origin, the bottom-centre of
the 7 x 16 x 7 box; L is +left, R is -left:

| what | where, when |
|---|---|
| feet (soles' centres) | (0, +-2.4, 0) at rest; Walk: each plants at forward +2, slides to -2 over the stance half (2 s), lifted 1.2 in the swing; a cycle is 2 steps, 8 blocks, 4 s |
| height | 16 to the top of the hump and the stones along the spine; the tree on the left shoulder reaches 16.7 |
| fists (hands' centres) | (2.1, +-4.4, 5.1) at rest: at the knees (4.3) |
| eye slit | (3.5, 0, 12.8), 1.2 wide |
| Stomp, 1.6 s | the right foot rises to (0.9, -2.5, 4.2) at 0.75 s and slams on (0, -2.4, 0) at 1.0 s; the arms out to the sides meanwhile |
| Sweep, 1.8 s | the right fist on an arc at knee height (4.8 to 5.7 up): on the right (2.5, -5.2) at 0.71 s, in front (4.1, 0) at 0.96 s, on the left (3.5, 2.9) at 1.21 s |
| Throw, 2.4 s | the hands dig in at 0.58 s at (5.8, +-1.1, 0.5); the boulder (radius 1.3, at rest centred (5.6, 0, 1.2), half in the ground) is torn out from 0.58 to 1.21 s ((4.6, 0, 3.3)), raised behind the head at 1.71 s ((-0.6, 0, 16.4)) and let go at 1.79 s at (2.6, 0, 17.0), going forward; hidden from then on |
| Roar, 2.5 s | rears from 0.5 to 0.92 s, the fists flung out to (0.2, +-11.5, 13.0), holds and trembles to 1.92 s, the chest slabs parted 16 degrees |
| Fall, 2.5 s | topples forward about its toes; strikes the ground at 1.83 s; lies face down from 2.0 s (the last frame is held): the eye at (14.8, 0.7, 0.7), the fists at (12.7, +-11.7, 1.6), the feet at (1.1, +-2.4, 3.8) |

The exact positions are printed by `generate_giants.py --render`."""

import math

import numpy as np

PI = math.pi
VS = 1 / 5
BOX = (7.0, 16.0, 7.0)  # width, height, depth
HIDDEN = ("boulder",)
SIDES = (("L", 1), ("R", -1))

PELVIS = (-0.2, 0.0, 8.0)
WAIST = (0.0, 0.0, 9.0)
NECK = (2.0, 0.0, 12.4)
HIP = (-0.2, 2.05, 7.5)
KNEE = (1.35, 2.2, 4.3)
ANKLE = (-0.25, 2.4, 1.15)
SOLE = (0.0, 2.4, 0.0)  # the middle of the foot on the ground
SHOULDER = (0.9, 3.7, 13.4)
ELBOW = (0.75, 4.3, 9.7)
WRIST = (1.75, 4.35, 6.4)
FIST = (2.1, 4.4, 5.1)  # the middle of the hand
HINGE = (2.75, 2.4, 10.95)  # a chest slab's outer edge
BOULDER = (5.6, 0.0, 1.2)  # the boulder at rest: where it is torn out of the ground
EYE = (3.5, 0.0, 12.83)
TOES = 1.45  # how far forward the toes reach: the titan falls about them

# where `generate_giants.report` looks, and when
MARKS = {"foot_L": ("foot_L", SOLE), "foot_R": ("foot_R", (SOLE[0], -SOLE[1], SOLE[2])),
         "fist_L": ("hand_L", FIST), "fist_R": ("hand_R", (FIST[0], -FIST[1], FIST[2])),
         "eye": ("head", EYE), "boulder": ("boulder", BOULDER)}
EVENTS = {"Walk": [0, 24, 48, 72], "Idle": [0], "Stomp": [0, 18, 24, 38], "Sweep": [14, 17, 23, 29, 43],
          "Throw": [0, 14, 29, 38, 41, 43, 58], "Roar": [0, 22, 46], "Fall": [0, 30, 44, 48, 60]}
PREVIEW = {"Walk": [0, 12, 24, 36, 48, 72], "Idle": [0, 26, 50, 74, 100], "Stomp": [0, 12, 18, 24, 28, 38],
           "Sweep": [0, 14, 17, 21, 25, 29, 36], "Throw": [0, 14, 22, 29, 36, 41, 43, 50],
           "Roar": [0, 12, 22, 34, 46, 60], "Fall": [0, 16, 30, 38, 44, 48, 60]}
HERO = ("Idle", 26, (0.8, 0.62, 0.22), 36)


def mirror(p, s):
    return (p[0], s * p[1], p[2])


# ------------------------------------------------------------------ the sculpt

def sculpt():
    import generate_giants as gg
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-4.2, -5.6, 0.0), (7.4, 5.6, 17.0), VS, 16)
    Mo = sc.M
    X, Y, Z = Mo.X, Mo.Y, Mo.Z
    sc.nz = gg.noise(Mo, 1.3, 7)
    patches = gg.noise(Mo, 2.2, 11)
    rng = np.random.default_rng(16)

    greys = [shades(c, 0.07) for c in ("#7f7c75", "#8b877f", "#6f6c66", "#78746b", "#837868")]
    pale = shades("#9d998f", 0.06)
    dark = shades("#4b4844", 0.06)
    socket = "#2b2927"
    lichens = [shades(c, 0.06) for c in ("#b3aa68", "#9fa77c", "#c4b384")]
    moss, moss2 = shades("#55772e", 0.1, 4), shades("#6b9139", 0.08)
    grass = shades("#7aa646", 0.1, 4)
    eye, seam, core = "*#ffb43c", "*#e8661a", shades("*#ff8424", 0.06)
    bark, leaves, leaves2 = shades("#5a4431", 0.08), shades("#4f7f31", 0.1, 4), shades("#6e9c3c", 0.08)
    dirt = shades("#6a5038", 0.08)

    def grey():
        return greys[rng.integers(len(greys))]

    def r(*a, **k):
        return gg.rock(sc, *a, **k)

    sc.part("pelvis", PELVIS)
    sc.part("torso", WAIST, "pelvis")
    sc.part("head", NECK, "torso")
    for side, s in SIDES:
        sc.part(f"chest_{side}", mirror(HINGE, s), "torso")
    for side, s in SIDES:
        sc.part(f"arm_{side}", mirror(SHOULDER, s), "torso")
        sc.part(f"fore_{side}", mirror(ELBOW, s), f"arm_{side}")
        sc.part(f"hand_{side}", mirror(WRIST, s), f"fore_{side}")
    for side, s in SIDES:
        sc.part(f"thigh_{side}", mirror(HIP, s), "pelvis")
        sc.part(f"shin_{side}", mirror(KNEE, s), f"thigh_{side}")
        sc.part(f"foot_{side}", mirror(ANKLE, s), f"shin_{side}")
    sc.part("boulder", BOULDER)

    # the head: a squat block sunk forward between the shoulders; one slit of an eye glowing at
    # the back of a dark recess under a heavy brow
    skull = r((2.8, 0, 12.75), (1.0, 0.95, 0.82), p=3.0, rough=0.08)
    recess = Mo.box((3.45, -0.8, 12.6), (4.4, 0.8, 13.1))
    sc.put("head", Mo.box((3.25, -0.62, 12.68), (3.5, 0.62, 13.0)), eye)
    sc.put("head", skull & Mo.box((3.0, -0.8, 12.55), (3.5, 0.8, 13.15)), socket)
    sc.put("head", r((3.35, 0, 13.3), (0.66, 1.08, 0.3), p=3, rough=0.08), pale)
    sc.put("head", r((3.05, 0, 12.15), (0.76, 0.8, 0.44), p=2.6) & ~recess, greys[2])
    sc.put("head", skull & ~recess, pale)

    # the chest: two slabs over an ember core, which shows in the seam between them and through a
    # crack across each
    for side, s in SIDES:
        plate = r((2.75, s * 1.3, 10.95), (0.42, 1.1, 1.4), p=5, rot=gg.orient(yaw=s * 10), rough=0.06)
        sc.put(f"chest_{side}", plate, grey())
    sc.put("torso", r((2.45, 0, 10.95), (0.6, 1.7, 1.35), p=2.2, rough=0.03), core)
    cracks = {"L": [(0.25, 11.5), (0.75, 11.25), (1.15, 11.55), (1.8, 11.3)],
              "R": [(0.25, 10.5), (0.7, 10.8), (1.25, 10.55), (1.85, 10.8)]}
    for side, s in SIDES:
        line = np.zeros(Mo.shape, bool)
        pts = cracks[side]
        for (y0, z0), (y1, z1) in zip(pts, pts[1:]):
            a, b = np.array([s * y0, z0]), np.array([s * y1, z1])
            ab = b - a
            t = np.clip(((Y - a[0]) * ab[0] + (Z - a[1]) * ab[1]) / (ab @ ab), 0, 1)
            line |= np.hypot(Y - a[0] - t * ab[0], Z - a[1] - t * ab[1]) < 0.1
        sc.paint(line, seam, of=[f"chest_{side}"])

    # the torso: boulders stacked into a hunched mountain, the hump behind the head, the
    # shoulders higher and wider still
    torso = [((1.3, 0, 11.3), (1.75, 2.75, 1.6)), ((0.5, 0, 9.85), (1.6, 2.25, 1.25)),
             ((-0.2, 0, 13.35), (2.05, 2.6, 1.6)), ((-1.35, 0, 11.0), (1.25, 2.25, 1.6)),
             ((-1.7, 1.2, 12.4), (0.9, 0.95, 0.95)), ((-1.65, -1.25, 12.1), (0.95, 0.9, 1.0)),
             ((-1.1, 0.0, 9.4), (1.0, 1.9, 0.9))]
    for side, s in SIDES:
        torso += [((0.8, s * 3.35, 13.75), (1.75, 1.65, 1.55)), ((1.85, s * 1.65, 13.35), (0.8, 0.8, 0.65)),
                  ((0.45, s * 2.6, 11.0), (1.3, 0.75, 1.5)), ((-0.8, s * 2.35, 12.6), (1.1, 0.9, 1.1))]
        sc.put("torso", r((0.0, s * 2.0, 14.55), (1.45, 1.15, 0.65), rot=gg.orient(roll=-s * 12)), grey())
    for c, rad in torso:
        sc.put("torso", r(c, rad, p=2.3), grey())

    # the standing stones along the spine: slabs thin across, standing out of the back's curve
    # and leaning back with it, narrowing to a slanted top
    body = sc.owner == sc.names.index("torso")
    hump = np.array([-0.2, 13.35])
    for k, (angle, tall, wide) in enumerate([(-14, 1.0, 0.85), (10, 1.3, 1.1), (34, 1.6, 1.2), (57, 1.85, 1.2),
                                             (80, 1.7, 1.05), (102, 1.35, 0.9)]):
        d = np.array([-math.sin(math.radians(angle)), math.cos(math.radians(angle))])
        at = hump.copy()
        while True:
            i, k_ = (int((at[0] - Mo.lo[0]) / VS), int((at[1] - Mo.lo[2]) / VS))
            if not body[i, int((0 - Mo.lo[1]) / VS), k_]:
                break
            at = at + d * 0.1
        tg = np.array([d[1], -d[0]])
        a = (X - at[0]) * d[0] + (Z - at[1]) * d[1]  # up the stone
        b = (X - at[0]) * tg[0] + (Z - at[1]) * tg[1]  # across it
        u = np.clip(a / tall, 0, 1)
        slant = 0.3 * tall * (1 if k % 2 else -1) * b / (wide / 2)
        yc = 0.1 if k % 2 else -0.1
        stone = (a > -0.5) & (a < tall + slant) & (np.abs(b) <= wide / 2 * (1 - 0.35 * u)) & (np.abs(Y - yc) <= 0.41)
        sc.put("torso", stone, pale, over=True)

    # the tree on the left shoulder: a gnarled trunk leaning out over it, three tufts of leaves
    trunk = [(0.7, 3.9, 14.8), (0.5, 4.35, 15.35), (0.85, 4.85, 15.7), (0.6, 5.4, 16.05)]
    sc.put("torso", sc.tube(trunk, [0.34, 0.27, 0.21, 0.15]), bark)
    sc.put("torso", sc.tube([trunk[2], (1.55, 4.8, 16.0)], [0.16, 0.1]), bark)
    sc.put("torso", sc.tube([trunk[1], (-0.2, 4.8, 15.75)], [0.15, 0.09]), bark)
    for c, rad, colour in (((0.6, 5.55, 16.25), (0.95, 0.9, 0.5), leaves), ((1.65, 4.85, 16.15), (0.65, 0.6, 0.4), leaves2),
                           ((-0.3, 4.9, 15.95), (0.6, 0.55, 0.38), leaves)):
        sc.put("torso", r(c, rad, p=2, rough=0.3, field=patches), colour)

    # the pelvis
    sc.put("pelvis", r((-0.3, 0, 8.05), (1.6, 2.45, 1.2)), grey())
    sc.put("pelvis", r((-1.55, 0, 8.4), (0.65, 1.8, 1.0)), grey())
    for side, s in SIDES:
        sc.put("pelvis", r((-0.2, s * 2.0, 7.65), (1.15, 1.1, 1.05)), grey())

    for side, s in SIDES:
        # the arms: thick boulders down to the elbow, heavier forearms, mitts of stone with three
        # stubby fingers and a thumb, hanging at the knees
        arm, fore, hand = f"arm_{side}", f"fore_{side}", f"hand_{side}"
        for c, rad in (((0.85, 3.9, 12.45), (1.1, 1.0, 1.25)), ((0.78, 4.15, 10.8), (0.98, 0.92, 1.1))):
            sc.put(arm, r(mirror(c, s), rad), grey())
        for c, rad in (((0.7, 4.3, 9.65), (0.85, 0.85, 0.8)), ((1.1, 4.35, 8.55), (1.08, 1.02, 1.15)),
                       ((1.5, 4.37, 7.25), (1.12, 1.06, 1.0))):
            sc.put(fore, r(mirror(c, s), rad), grey())
        for dy in (-0.52, 0.0, 0.52):
            sc.put(hand, sc.capsule(mirror((2.3, 4.4 + dy, 5.45), s), mirror((2.6, 4.4 + dy * 1.15, 4.55), s), 0.33, 0.28), grey())
        sc.put(hand, sc.capsule(mirror((1.9, 3.65, 5.7), s), mirror((2.4, 3.5, 5.05), s), 0.3, 0.26), grey())
        sc.put(hand, r(mirror((1.9, 4.4, 5.75), s), (1.0, 0.88, 0.85), p=2.8), grey())

        # the legs: a thigh of two boulders, a knee stone, a shin of two, a foot slab with three
        # rounded toes
        thigh, shin, foot = f"thigh_{side}", f"shin_{side}", f"foot_{side}"
        for c, rad in (((0.05, 2.08, 6.95), (1.4, 1.3, 1.25)), ((0.85, 2.15, 5.45), (1.2, 1.15, 1.1))):
            sc.put(thigh, r(mirror(c, s), rad), grey())
        for c, rad in (((1.35, 2.25, 4.3), (0.95, 0.92, 0.85)), ((0.85, 2.3, 3.15), (0.98, 0.98, 1.1)),
                       ((0.15, 2.35, 1.95), (0.95, 0.95, 0.95))):
            sc.put(shin, r(mirror(c, s), rad), grey())
        for dy in (-0.55, 0.0, 0.55):
            sc.put(foot, r(mirror((1.3, 2.4 + dy, 0.35), s), (0.48, 0.38, 0.36)) & (Z > 0), grey())
        sc.put(foot, r(mirror((-0.15, 2.4, 1.0), s), (0.78, 0.78, 0.6)), grey())
        sc.put(foot, r(mirror((0.05, 2.4, 0.5), s), (1.4, 1.02, 0.55), p=3.2) & (Z > 0), grey())

    # the boulder it throws: earth still under it
    boulder = r(BOULDER, (1.35, 1.25, 1.2), p=2.2, rough=0.15)
    sc.put("boulder", boulder & (Z < BOULDER[2] - 0.55), dirt)
    sc.put("boulder", boulder, grey())

    # the gap around the head in shadow, so that it stands out of the shoulders
    head = sc.owner == sc.names.index("head")
    near = head.copy()
    for axis in range(3):
        for shift in (-2, -1, 1, 2):
            near |= np.roll(head, shift, axis)
    sc.paint(near & ~head & ~gg.glowing(sc), socket, of=["torso", "chest_L", "chest_R"])

    # weathering: lichen in patches on the stone, the cracks between the stones darker, moss over
    # the surfaces that face the sky, spilling a little over their edges, and grass in it
    stone = gg.of_colours(sc, sum(greys, []) + pale)
    skin = gg.surface(sc)
    for k, colour in enumerate(lichens):
        sc.paint(skin & stone & (patches > 0.45 + 0.15 * k) & (np.abs(sc.nz) < 0.3 + 0.1 * k), colour)
    gg.creases(sc, dark, threshold=0.6, keep=pale)
    stone = gg.of_colours(sc, sum(greys, []) + sum(lichens, []) + dark)
    top = gg.facing_up(sc, 0.62) & stone & (patches > -0.5)
    sc.paint(top & (patches > 0.25), moss2)
    sc.paint(top & (patches <= 0.25), moss)
    gg.drape(sc, top, moss, 0.4, depth=1)
    gg.tufts(sc, top & (Z > 4), grass, 0.07, height=3)
    return sc


# ------------------------------------------------------------------ posing

def _perp(a, b, c):
    """The direction from the line a-c to b, square to it."""
    u, v = np.subtract(b, a), np.subtract(c, a)
    v = v / np.linalg.norm(v)
    w = u - np.dot(u, v) * v
    return tuple(w / np.linalg.norm(w))


KNEE_POLE = _perp(HIP, KNEE, ANKLE)  # where the knees point at rest (the left one)
ELBOW_POLE = _perp(SHOULDER, ELBOW, WRIST)


def foot(p, side, target, pitch=0.0, roll=0.0):
    """Sets a leg so that its sole's middle is on `target`, turned by `pitch` in the world."""
    s = 1 if side == "L" else -1
    pole = _toward(p, "pelvis", mirror(KNEE_POLE, s))
    return p.limb(f"thigh_{side}", f"shin_{side}", f"foot_{side}", target, pole, end_rot=(pitch, roll, 0),
                  end_point=mirror(SOLE, s))


def stand(p, skip=()):
    """Both feet where they rest, flat."""
    for side, s in SIDES:
        if side not in skip:
            foot(p, side, mirror(SOLE, s))


def reach(p, side, grip, pole=ELBOW_POLE, w=1.0):
    """Sets an arm so that its fist is about on `grip` (model): its wrist a little back along the
    arm; its elbow toward `pole` (the left arm's, in the torso's axes). `w` blends from the arm
    hanging at rest (0) to that (1)."""
    import generate_giants as gg
    s = 1 if side == "L" else -1
    arm, fore, hand = f"arm_{side}", f"fore_{side}", f"hand_{side}"
    for n in (arm, fore, hand):
        p.R.pop(n, None)
    p.set(arm)
    shoulder = p.at(arm, mirror(SHOULDER, s))
    rest = p.at(hand, mirror(WRIST, s))
    grip = np.asarray(grip, float)
    wrist = grip - 1.15 * gg.unit(grip - shoulder)
    target = rest + w * (wrist - rest)
    direction = gg.unit((1 - w) * np.array(mirror(ELBOW_POLE, s)) + w * gg.unit(mirror(pole, s)))
    return p.limb(arm, fore, hand, target, _toward(p, "torso", direction))


def _toward(p, part, direction):
    """A direction of `part`'s axes (model) as a direction of the world (model)."""
    import generate_giants as gg
    return gg.M(p.axes(part) @ gg.B(direction))


def clips(rig):
    import generate_giants as gg
    out = {}
    for name, make in (("Walk", walk), ("Idle", idle), ("Roar", roar), ("Stomp", stomp), ("Sweep", sweep),
                       ("Throw", throw), ("Fall", fall)):
        out[name] = make(gg, rig)
    return out


def walk(gg, rig):
    """Two steps of 4 blocks in 4 s: each foot planted on the ground for half the cycle, sliding
    back under the body at the walk's speed, then lifted and carried forward; the hips swaying
    over the standing foot, the shoulders turning against them, the arms swinging."""
    L = 96
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        p = gg.Pose(rig)
        c2, s2, c4 = math.cos(2 * PI * t), math.sin(2 * PI * t), math.cos(4 * PI * t)
        p.set("pelvis", off=(0, 0.22 * s2, -0.16 * (1 + c4)), rot=(3, -1.5 * s2, -4 * c2))
        p.set("torso", rot=(5 + 1.2 * c4, 1.5 * s2, 8 * c2))
        p.set("head", rot=(-4 - 1.5 * c4, -1 * s2, -4 * c2))
        for side, s in SIDES:
            ph = 0.0 if side == "L" else 0.5
            q = (t + ph) % 1.0
            if q < 0.5:
                x, z, pitch = 2 - 8 * q, 0.0, 0.0
            else:
                u = (q - 0.5) / 0.5
                x, z, pitch = -2 + 4 * gg.smooth(u), 1.2 * math.sin(PI * u), 14 * math.sin(2 * PI * u)
            foot(p, side, (x, s * SOLE[1], z), pitch)
            sw = math.cos(2 * PI * (t + ph))
            p.side("arm", side, rot=(13 * sw, -3, 0))
            p.side("fore", side, rot=(-8 + 8 * math.cos(2 * PI * (t + ph) - 0.7), 0, 0))
            p.side("hand", side, rot=(-4 + 6 * math.cos(2 * PI * (t + ph) - 1.2), 0, 0))
        clip.add(f, p)
    return clip


def idle(gg, rig):
    """5 s: two slow breaths (the chest slabs parting a little with each), the head turning to
    look left, then right."""
    L = 120
    yaw = gg.curve((0, 0), (26, 26), (52, 28), (74, -22), (100, -24), (L, 0), period=L)
    nod = gg.curve((0, 0), (26, -4), (52, -2), (74, 4), (100, 2), (L, 0), period=L)
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        b = math.sin(2 * PI * 2 * f / L)
        p = gg.Pose(rig)
        p.set("pelvis", off=(0, 0, -0.05 + 0.05 * b))
        p.set("torso", rot=(3 - 2 * b, 0, 0.35 * yaw(f)))
        p.set("head", rot=(nod(f) + 1.5 * b, 0, 0.65 * yaw(f)))
        for side, s in SIDES:
            p.side("chest", side, rot=(0, 0, 2.5 + 2.5 * b))
            p.side("arm", side, rot=(1.5 * b, -2 - 1.5 * b, 0))
            p.side("fore", side, rot=(-6 - 2 * b, 0, 0))
            p.side("hand", side, rot=(-3, 0, 0))
        stand(p)
        clip.add(f, p)
    return clip


def roar(gg, rig):
    """2.5 s: it gathers itself (0.5 s), rears up, the head thrown back, the arms flung wide and
    the chest slabs parted on the glowing core (0.9 s), holds it, trembling (to 1.9 s), and
    settles back."""
    L = 60
    c = gg.curve
    lift = c((0, 0), (12, -0.45), (22, 0.25), (46, 0.2), (L, 0))
    pelvis = c((0, 0), (12, 6), (22, -6), (46, -5), (L, 0))
    torso = c((0, 0), (12, 14), (22, -22), (46, -20), (L, 0))
    head = c((0, 0), (12, 16), (22, -30), (46, -26), (L, 0))
    out = c((0, 0), (12, 8), (22, -76), (46, -72), (L, 0))
    up = c((0, 0), (12, -16), (22, 14), (46, 12), (L, 0))
    elbow = c((0, 0), (12, -40), (22, -22), (46, -20), (L, 0))
    opened = c((0, 0), (12, 0), (22, 16), (46, 16), (54, 2), (L, 0))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        shake = math.sin(2 * PI * f / 3.3) * (1 if 22 <= f <= 46 else 0) * math.sin(PI * (f - 22) / 24)
        p = gg.Pose(rig)
        p.set("pelvis", off=(0, 0, lift(f)), rot=(pelvis(f), 0, 0))
        p.set("torso", rot=(torso(f), 1.5 * shake, 1.2 * shake))
        p.set("head", rot=(head(f) + 2 * shake, 0, 2.5 * shake))
        for side, s in SIDES:
            p.side("chest", side, rot=(0, 0, opened(f)))
            p.side("arm", side, rot=(up(f), out(f) + 2 * shake, 0))
            p.side("fore", side, rot=(elbow(f), 0, 0))
            p.side("hand", side, rot=(-10 * opened(f) / 16, 0, 0))
        stand(p)
        clip.add(f, p)
    return clip


def stomp(gg, rig):
    """1.6 s: the weight onto the left foot, the right foot raised high (its knee to the chest),
    the arms flung out to the sides for balance (0.75 s), then the foot slammed down where it
    stood at 1.0 s, the whole body crouching into the blow; and up again."""
    L = 38
    c = gg.curve
    shift = c((0, 0), (12, 0.6), (22, 0.5), (24, 0.25), (28, 0.1), (L, 0))
    lift = c((0, 0), (12, 0.25), (20, 0.35), (24, -0.45), (27, -0.75), (L, 0))
    pelvis = c((0, 0), (14, -6), (21, -4), (24, 8), (28, 10), (L, 0))
    torso = c((0, 0), (14, -12), (21, -8), (24, 16), (28, 18), (L, 0))
    head = c((0, 0), (14, -10), (24, 18), (30, 14), (L, 0))
    foot_r = c((0, (0, -2.4, 0)), (5, (0.1, -2.42, 0.6)), (12, (0.6, -2.5, 2.8)), (18, (0.9, -2.5, 4.2)),
               (22, (0.35, -2.45, 2.6)), (24, (0, -2.4, 0)), (L, (0, -2.4, 0)))
    toe = c((0, 0), (5, 10), (12, -12), (18, -18), (22, -6), (24, 0), (L, 0))
    arm = c((0, 0), (14, -12), (21, -10), (24, 16), (28, 20), (L, 0))
    out = c((0, 0), (14, -50), (21, -46), (24, -10), (L, 0))
    elbow = c((0, -10), (14, -38), (21, -34), (24, -6), (L, -10))
    opened = c((0, 0), (22, 0), (24, 9), (30, 3), (L, 0))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = gg.Pose(rig)
        p.set("pelvis", off=(0, shift(f), lift(f)), rot=(pelvis(f), -2 * shift(f), 0))
        p.set("torso", rot=(torso(f), 3 * shift(f), 0))
        p.set("head", rot=(head(f), 0, 0))
        for side, s in SIDES:
            p.side("chest", side, rot=(0, 0, opened(f)))
            p.side("arm", side, rot=(arm(f), out(f), 0))
            p.side("fore", side, rot=(elbow(f), 0, 0))
        foot(p, "L", mirror(SOLE, 1))
        foot(p, "R", foot_r(f), toe(f))
        clip.add(f, p)
    return clip


def sweep(gg, rig):
    """1.8 s: it turns right and crouches, the right arm drawn back and out (0.6 s), then sweeps
    it through a level arc in front of it at the height of its knees, right to left (the fist on
    its arc from 0.7 to 1.2 s), turning with it, and comes back."""
    L = 43
    c = gg.curve
    yaw = c((0, 0), (14, -36), (17, -32), (23, 0), (29, 32), (36, 38), (L, 0))
    torso = c((0, 0), (14, 16), (17, 26), (23, 30), (29, 26), (36, 14), (L, 0))
    drop = c((0, 0), (14, -1.1), (29, -1.2), (36, -0.6), (L, 0))
    hips = c((0, 0), (14, -12), (23, 0), (29, 12), (36, 10), (L, 0))
    rest = np.array(mirror((FIST[0], FIST[1], FIST[2]), -1))
    path = c((0, tuple(rest)), (14, (-1.3, -5.9, 6.6)), (17, (1.7, -6.2, 5.2)), (20, (4.1, -4.4, 4.9)),
             (23, (5.2, -0.4, 4.8)), (26, (4.7, 2.3, 4.9)), (29, (3.3, 3.6, 5.3)), (36, (1.6, 3.0, 8.0)),
             (L, tuple(rest)))
    left = c((0, 0), (14, -28), (29, 12), (36, 6), (L, 0))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = gg.Pose(rig)
        p.set("pelvis", off=(0, 0, drop(f)), rot=(6 * torso(f) / 30, 0, hips(f)))
        p.set("torso", rot=(torso(f), 0, yaw(f) - hips(f)))
        p.set("head", rot=(-0.6 * torso(f), 0, -0.3 * yaw(f)))
        p.side("arm", "L", rot=(left(f), -14, 0))
        p.side("fore", "L", rot=(-20, 0, 0))
        stand(p)
        reach(p, "R", path(f), pole=(-0.6, 0.5, 0.6), w=gg.smooth(min(f / 4, (L - f) / 5)))
        p.set("hand_R", rot=(-25 * math.sin(PI * f / L), 0, 0))
        clip.add(f, p)
    return clip


def throw(gg, rig):
    """2.4 s: it bends down and digs both hands into the ground ahead (0.6 s), tears a boulder out
    of it (to 1.2 s), heaves it up past its chest and over its head, leaning back (1.7 s), and
    throws it forward, letting go at 1.8 s; the boulder shows only while it is held."""
    L = 58
    c = gg.curve
    pelvis_off = c((0, (0, 0, 0)), (14, (-0.7, 0, -1.7)), (22, (-0.7, 0, -1.6)), (29, (-0.5, 0, -1.0)),
                   (36, (-0.3, 0, 0.0)), (41, (-0.6, 0, 0.1)), (43, (0.3, 0, -0.2)), (48, (0.6, 0, -0.7)),
                   (L, (0, 0, 0)))
    pelvis = c((0, 0), (14, 16), (22, 14), (29, 8), (36, -2), (41, -8), (43, 8), (48, 12), (L, 0))
    torso = c((0, 0), (14, 56), (22, 50), (29, 30), (36, -4), (41, -16), (43, 16), (48, 26), (L, 0))
    head = c((0, 0), (14, -34), (29, -22), (36, -14), (41, -8), (43, -6), (48, 6), (L, 0))
    rock_at = c((14, (5.6, 0, 0.2)), (22, (5.35, 0, 1.4)), (29, (4.6, 0, 3.3)), (34, (3.2, 0, 8.6)),
                (38, (1.1, 0, 14.4)), (41, (-0.6, 0, 16.4)), (43, (2.6, 0, 17.0)))
    spin = c((14, 0), (29, -20), (41, -40), (43, -75))
    after = c((43, (2.4, 1.6, 16.85)), (46, (5.6, 2.2, 8.4)), (50, (4.0, 3.4, 6.6)), (L, tuple(mirror(FIST, 1))))
    after_pole = c((43, (-0.2, 1.0, 0.3)), (48, (-1.0, 0.8, 0.0)), (L, ELBOW_POLE))
    before = c((0, tuple(mirror(FIST, 1))), (6, (3.8, 3.6, 4.0)), (14, (5.6, 1.6, 0.45)))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = gg.Pose(rig)
        p.set("pelvis", off=pelvis_off(f), rot=(pelvis(f), 0, 0))
        p.set("torso", rot=(torso(f), 0, 0))
        p.set("head", rot=(head(f), 0, 0))
        stand(p)
        held = 14 <= f <= 43
        centre = np.array(rock_at(f)) if held else np.array(BOULDER)
        p.set("boulder", off=tuple(centre - np.array(BOULDER)), rot=(spin(f) if held else 0, 0, 0),
              scale=(1, 1, 1) if held else (0, 0, 0))
        for side, s in SIDES:
            if held:
                high = gg.smooth((centre[2] - 3.0) / 10.0)
                grip = centre + np.array([-0.2 * high, s * 1.6, 0.25 - 0.4 * high])
                reach(p, side, grip, pole=(-0.8 + 0.6 * high, 1.0, -0.3 + 0.6 * high))
            elif f < 14:
                reach(p, side, mirror(before(f), s), pole=(-0.8, 1.0, -0.3), w=gg.smooth(f / 5))
            else:
                reach(p, side, mirror(after(f), s), pole=after_pole(f), w=gg.smooth((L - f) / 6))
        clip.add(f, p)
    return clip


def fall(gg, rig):
    """2.5 s: it staggers back, then topples forward about its toes like a falling tower, slowly,
    then faster, its arms flung out; strikes the ground at 1.83 s, bounces a little and lies on
    its face, its head turned aside (the last frame, held)."""
    L = 60
    c = gg.curve
    tip = c((0, 0), (8, -4), (16, 3), (26, 14), (34, 32), (40, 58), (44, 88), (47, 84), (51, 88.5), (L, 88))
    legs = c((0, 0), (10, -4), (26, 4), (44, 10), (L, 10))
    knees = c((0, 0), (10, 6), (26, -6), (44, -14), (L, -12))
    torso = c((0, 0), (8, -6), (16, 10), (30, 6), (44, -6), (48, 2), (L, 0))
    head = c((0, 0), (8, -12), (16, 20), (34, -10), (44, -26), (50, -18), (L, -18))
    turn = c((0, 0), (44, 0), (52, 32), (L, 34))
    up = c((0, 0), (10, -16), (26, -38), (38, -45), (44, -8), (L, 0))
    out = c((0, 0), (10, -14), (26, -26), (38, -40), (44, -66), (L, -70))
    elbow = c((0, -4), (26, -26), (40, -20), (46, 0), (L, 0))
    toes = np.array([TOES, 0.0, 0.0])
    rest = np.array(PELVIS)

    def body(f, rise):
        th = math.radians(tip(f))
        rel = rest - toes
        x = rel[0] * math.cos(th) + rel[2] * math.sin(th)
        z = -rel[0] * math.sin(th) + rel[2] * math.cos(th)
        p = gg.Pose(rig)
        p.set("pelvis", off=tuple(toes + np.array([x, 0, z + rise]) - rest), rot=(tip(f), 0, 0))
        p.set("torso", rot=(torso(f), 0, 0))
        p.set("head", rot=(head(f), 0, turn(f)))
        for side, s in SIDES:
            p.side("thigh", side, rot=(legs(f), 0, 0))
            p.side("shin", side, rot=(knees(f), 0, 0))
            p.side("foot", side, rot=(-legs(f) - knees(f), 0, 0))
            p.side("arm", side, rot=(up(f), out(f), 0))
            p.side("fore", side, rot=(elbow(f), 0, 0))
        return p

    # how high the body must lie, its last pose resting on the ground
    rise_end = VS / 2 - body(L, 0.0).lowest()  # the lowest voxels' centres half a voxel up
    rise = c((0, 0), (38, 0), (44, rise_end), (L, rise_end))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        p = body(f, 0.0)
        low = p.lowest()
        r = rise(f)
        r = max(r, VS / 2 - low)  # never under the ground
        clip.add(f, body(f, r))
    return clip
