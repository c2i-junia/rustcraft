"""The Stone Behemoth (StoneBehemoth): a massive armoured quadruped, 12 tall at the hump at its
native size and about 20 long from its battering plate to its tail. A back of slate plates laid
like the stones of a roof, a carpet of moss and ferns on it, huge curled ram horns of pale stone
and a battering plate on its brow, a beard of hanging moss, short pillar legs on broad hooves, and
small eyes that glow teal. Voxel 1/5.

Parts: `body` (the root), `neck`, `head`, `jaw`, `tail1`, `tail2`, and `leg`, `shin`, `hoof` of
each leg (FL, FR front left and right, HL, HR hind).

Positions at the native size, in blocks (forward, left, up) from the origin, the bottom-centre of
the 9 x 10 x 9 box; L is +left, R is -left:

| what | where, when |
|---|---|
| hooves (soles' centres) | front (5.0, +-2.6, 0), hind (-5.0, +-2.6, 0) at rest |
| Walk (trot), 2 s | diagonal pairs together (FL with HR, then FR with HL); each hoof planted for half the cycle at its rest place + 1.25 forward, sliding to - 1.25; a cycle is 5 blocks |
| Charge (gallop), 0.75 s | hind left, hind right, front left, front right (at 0, 0.1, 0.42, 0.52 of the cycle), each planted 0.38 of it, from + 1.52 to - 1.52; a cycle is 8 blocks; head down, the battering plate's front low and forward at about (7.9, 0, 3.9) |
| battering plate's front | (9.05, 0, 6.6) at rest |
| mouth | (9.0, 0, 4.4) at rest; lowered to about (5.5, 0, 1.3), in front of the front hooves, grazing in Idle from 1.0 to 4.0 s |
| Roar, 2.5 s | rears on its hind legs (up from 0.4 to 1.0 s, the front hooves 6.3 off the ground), paws, and slams both front hooves down where they stand at 1.58 s |
| Fall, 2.5 s | the legs give (to 0.6 s), it rolls onto its right side (lying from 1.75 s, the last frame held), its legs out to its left |

The exact positions are printed by `generate_giants.py --render`."""

import math

import numpy as np

PI = math.pi
VS = 1 / 5
BOX = (9.0, 10.0, 9.0)  # width, height, depth
SIDES = (("L", 1), ("R", -1))

BODY = (0.5, 0.0, 7.5)
NECK = (5.6, 0.0, 7.6)
HEAD = (7.0, 0.0, 6.8)
JAW = (7.4, 0.0, 4.5)
TAIL1 = (-7.5, 0.0, 8.7)
TAIL2 = (-8.9, 0.0, 7.6)
# each leg's top joint, middle joint, ankle and sole (the left ones)
FRONT = ((5.0, 2.6, 6.2), (4.4, 2.65, 3.25), (5.0, 2.6, 0.95), (5.0, 2.6, 0.0))
HIND = ((-5.0, 2.6, 6.4), (-4.4, 2.65, 3.45), (-5.0, 2.6, 0.95), (-5.0, 2.6, 0.0))
LEGS = {"FL": (FRONT, 1), "FR": (FRONT, -1), "HL": (HIND, 1), "HR": (HIND, -1)}
MOUTH = (9.0, 0.0, 4.4)
PLATE = (9.05, 0.0, 6.6)
EYE = (8.15, 1.3, 5.75)

MARKS = {"hoof_FL": ("hoof_FL", FRONT[3]), "hoof_HR": ("hoof_HR", (HIND[3][0], -HIND[3][1], 0.0)),
         "mouth": ("jaw", MOUTH), "plate": ("head", PLATE)}
EVENTS = {"Walk": [0, 12, 24], "Charge": [0, 4, 9], "Idle": [0, 30, 96, 144], "Roar": [0, 24, 38, 60],
          "Stunned": [0, 12], "Fall": [0, 42, 60]}
PREVIEW = {"Walk": [0, 6, 12, 18, 24, 36], "Charge": [0, 3, 6, 9, 12, 15], "Idle": [0, 30, 60, 100, 126],
           "Roar": [0, 10, 18, 26, 34, 38, 48, 60], "Stunned": [0, 6, 12, 18, 24, 36],
           "Fall": [0, 14, 24, 32, 42, 60]}
HERO = ("Walk", 6, (0.72, 0.62, 0.24), 50)


def mirror(p, s):
    return (p[0], s * p[1], p[2])


def _along(mask, Mo, pts):
    """For each voxel, how far along the polyline `pts` its nearest point is."""
    best = np.full(Mo.shape, np.inf)
    out = np.zeros(Mo.shape)
    run = 0.0
    for a, b in zip(pts, pts[1:]):
        a, b = np.asarray(a, float), np.asarray(b, float)
        ab = b - a
        t = np.clip(((Mo.X - a[0]) * ab[0] + (Mo.Y - a[1]) * ab[1] + (Mo.Z - a[2]) * ab[2]) / (ab @ ab), 0, 1)
        d = (Mo.X - a[0] - t * ab[0]) ** 2 + (Mo.Y - a[1] - t * ab[1]) ** 2 + (Mo.Z - a[2] - t * ab[2]) ** 2
        nearer = mask & (d < best)
        best[nearer] = d[nearer]
        out[nearer] = run + t[nearer] * np.linalg.norm(ab)
        run += np.linalg.norm(ab)
    return out


def sculpt():
    import generate_giants as gg
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-11.0, -4.6, 0.0), (9.8, 4.6, 12.6), VS, 12)
    Mo = sc.M
    X, Y, Z = Mo.X, Mo.Y, Mo.Z
    sc.nz = gg.noise(Mo, 1.4, 21)
    patches = gg.noise(Mo, 2.6, 23)
    rng = np.random.default_rng(12)

    hide = [shades(c, 0.07) for c in ("#7a6f62", "#6b6156", "#857a6b")]
    belly = shades("#9a8f7e", 0.06)
    slates = [shades(c, 0.06) for c in ("#59606a", "#4c535c", "#646b74")]
    rim = shades("#7d848c", 0.05)
    horn, horn2 = shades("#d8d1bd", 0.04), shades("#b8b09a", 0.04)
    plate_c, plate_crack = shades("#cbc4b0", 0.05), "#8a8372"
    hoof = shades("#3b3632", 0.06)
    dark = shades("#4a433b", 0.06)
    moss, moss2 = shades("#557a2e", 0.1, 4), shades("#6c9338", 0.08)
    beard = [shades(c, 0.08) for c in ("#5f7d39", "#7a8f4a", "#4f6b30")]
    fern, fern2 = shades("#4e8a2e", 0.08), shades("#74ad3e", 0.08)
    eye, nostril, mouth = "*#3ee8d4", "#2a2522", "#3a2a24"

    sc.part("body", BODY)
    sc.part("neck", NECK, "body")
    sc.part("head", HEAD, "neck")
    sc.part("jaw", JAW, "head")
    sc.part("tail1", TAIL1, "body")
    sc.part("tail2", TAIL2, "tail1")
    for leg, (joints, s) in LEGS.items():
        sc.part(f"leg_{leg}", mirror(joints[0], s), "body")
        sc.part(f"shin_{leg}", mirror(joints[1], s), f"leg_{leg}")
        sc.part(f"hoof_{leg}", mirror(joints[2], s), f"shin_{leg}")

    def r(*a, **k):
        return gg.rock(sc, *a, **k)

    # the head: a heavy skull behind a battering plate of pale stone, a broad muzzle, small teal
    # eyes under the roots of the horns, which curl back, down and forward round the cheeks
    for side, s in SIDES:
        sc.put("head", Mo.box((EYE[0] - 0.22, s * EYE[1] - 0.22, EYE[2] - 0.12), (EYE[0] + 0.22, s * EYE[1] + 0.22, EYE[2] + 0.12)), eye)
        pts = [mirror(p, s) for p in ((7.3, 1.05, 7.35), (6.6, 1.8, 7.95), (5.75, 2.65, 7.5), (5.5, 3.2, 6.3),
                                       (6.1, 3.45, 5.15), (7.1, 3.3, 4.75), (7.8, 2.95, 5.35))]
        tube = sc.tube(pts, [0.78, 0.68, 0.6, 0.52, 0.44, 0.34, 0.2])
        ring = np.mod(_along(tube, Mo, pts), 0.45) < 0.15
        sc.put("head", tube & ring, horn2)
        sc.put("head", tube, horn)
        sc.paint(Mo.box((9.1, s * 0.45 - 0.15, 4.75), (9.5, s * 0.45 + 0.15, 5.0)), nostril)
    battering = r((8.7, 0, 6.6), (0.38, 1.5, 1.25), p=5, rough=0.05)
    sc.put("head", battering & (np.abs(Y - 0.3 * np.sin(Z * 3)) < 0.1) & (X > 8.85), plate_crack)
    sc.put("head", battering, plate_c)
    muzzle = r((8.35, 0, 5.0), (0.9, 1.05, 0.75), p=2.4) & (Z > 4.5)
    sc.put("head", muzzle & (Z < 4.7) & (X > 7.9) & (np.abs(Y) < 0.75), mouth)
    sc.put("head", muzzle, hide[0])
    sc.put("head", r((7.35, 0, 6.3), (1.5, 1.45, 1.35), p=2.4), hide[1])
    # the jaw and its beard of hanging moss
    for k in range(26):
        y = rng.uniform(-0.8, 0.8)
        x = rng.uniform(7.3, 8.7)
        top = 4.1
        low = rng.uniform(2.3, 3.4) + 0.4 * abs(y)
        sc.put("jaw", Mo.box((x - 0.1, y - 0.1, low), (x + 0.1, y + 0.1, top)), beard[k % 3])
    jaw = r((8.05, 0, 4.15), (0.95, 0.9, 0.42), p=2.4) & (Z < 4.5)
    sc.put("jaw", jaw & (Z > 4.3) & (X > 7.9) & (np.abs(Y) < 0.7), mouth)
    sc.put("jaw", jaw, hide[2])
    # the neck
    sc.put("neck", r((6.0, 0, 7.3), (1.6, 2.2, 2.1)), hide[0])

    # the back: slate plates in rows like the stones of a roof, from the brow of the hump to the
    # rump, each laid over the next one back, its rear edge standing a little off it
    masses = [((3.0, 0, 8.3), (3.6, 3.4, 3.7)), ((-1.0, 0, 7.6), (4.2, 3.4, 3.0)), ((-5.2, 0, 7.8), (2.7, 3.1, 2.6))]
    for side, s in SIDES:
        masses += [((4.2, s * 2.55, 7.0), (1.8, 1.25, 2.2)), ((-5.0, s * 2.45, 7.3), (1.9, 1.25, 2.2))]
    flesh = np.zeros(Mo.shape, bool)
    for c, rad in masses:
        flesh |= r(c, rad, p=2.3)
    axis_z = np.interp
    for row, x in enumerate(np.arange(5.6, -8.0, -1.12)):
        zc = float(axis_z(x, [-8, -5, 0, 3, 6], [7.6, 7.8, 7.6, 8.3, 8.0]))
        offs = 0.5 if row % 2 else 0.0
        for k in np.arange(-3.5, 3.6, 1.0):
            phi = math.radians((k + offs) * 21)
            if abs(phi) > math.radians(78):
                continue
            d = np.array([0.0, math.sin(phi), math.cos(phi)])
            at = np.array([x, 0.0, zc])
            for _ in range(80):
                i, j, kk = ((at - Mo.lo) / VS).astype(int)
                if not (0 <= kk < Mo.shape[2]) or not flesh[i, j, kk]:
                    break
                at = at + d * 0.1
            n = gg.unit(d + np.array([-0.22, 0, 0]))
            a2 = gg.unit(np.cross(n, [1.0, 0, 0]))
            axes = np.stack([np.cross(a2, n), a2, n], 1)
            c = at + n * 0.02
            slab = r(c, (0.72, 0.68, 0.24), p=4, rot=axes, rough=0.05)
            inner = r(c, (0.52, 0.5, 0.4), p=4, rot=axes, rough=0.0)
            colour = slates[(row + int(k)) % 3][int(rng.integers(3))]  # one tone a plate
            sc.put("body", slab & ~inner, rim[1])
            sc.put("body", slab, colour)
    # the body under the plates: hide above, paler underneath
    sc.put("body", flesh & (Z < 5.6), belly)
    # (a tone per patch, not per voxel: the faces of a patch merge into few polygons)
    sc.put("body", flesh, hide[0][1])
    mottle = gg.noise(Mo, 1.6, 5)
    sc.paint(gg.of_colours(sc, [hide[0][1]]) & (mottle > 0.3), hide[2][1])
    sc.paint(gg.of_colours(sc, [hide[0][1]]) & (mottle < -0.35), hide[1][1])

    # the tail: short and thick, plated, a tuft of moss at its end
    pts = [(-7.3, 0, 8.8), (-8.6, 0, 7.9), (-9.6, 0, 6.7), (-10.4, 0, 5.4)]
    tail = sc.tube(pts, [1.0, 0.78, 0.55, 0.35])
    sc.put("tail2", tail & (X < TAIL2[0]) & (X < -9.9), moss)
    sc.put("tail2", tail & (X < TAIL2[0]) & (Z > 6.4 - (X + 9) * 0.9), slates[0])
    sc.put("tail2", tail & (X < TAIL2[0]), hide[1])
    sc.put("tail1", tail & (Z > 8.0 - (X + 7.5) * 0.7), slates[1])
    sc.put("tail1", tail, hide[0])

    # the legs: pillars of stone, thick, on broad dark hooves split in two
    for leg, (joints, s) in LEGS.items():
        top, mid, ankle, sole = (np.array(mirror(j, s)) for j in joints)
        up, sh, hf = f"leg_{leg}", f"shin_{leg}", f"hoof_{leg}"
        sc.put(hf, r(sole + (0, 0, 0.45), (1.2, 1.12, 0.52), p=3) & (Z > 0) & (np.abs(Y - sole[1]) < 0.12) & (X > sole[0] + 0.3), dark)
        sc.put(hf, r(sole + (0, 0, 0.45), (1.2, 1.12, 0.52), p=3) & (Z > 0), hoof)
        sc.put(sh, r((mid + ankle) / 2 + (0, 0, 0.1), (1.05, 1.02, 1.55)), hide[1][1])
        sc.put(sh, r(mid, (1.0, 1.0, 0.85)), hide[2][1])
        sc.put(up, r((top + mid) / 2 + (0, 0, 0.2), (1.3, 1.18, 1.75)), hide[0][1])

    # weathering: moss over the back and the tops of things, spilling over the plates' edges,
    # grass and ferns standing in it; the cracks darker
    gg.creases(sc, dark, threshold=0.74, keep=horn + horn2 + rim + slates[0] + slates[1] + slates[2] + [eye])
    top = gg.facing_up(sc, 0.55) & (np.abs(Y) < 2.0 + 1.2 * patches) & (patches > -0.5) & ~gg.glowing(sc) & gg.of_colours(sc, sum(slates, []) + rim + sum(hide, []))
    # (two tones in patches rather than a jitter per voxel: fewer polygons)
    sc.paint(top & (patches > 0.2), moss2[1])
    sc.paint(top & (patches <= 0.2) & (patches > -0.15), moss[1])
    sc.paint(top & (patches <= -0.15), moss[2])
    gg.drape(sc, top, moss[1], 0.45, depth=1)
    gg.tufts(sc, top, shades("#7aa646", 0.1, 4), 0.03, height=2)
    # ferns: fronds arching out of the moss
    spots = np.argwhere(top & (Z > 9.0) & (rng.random(Mo.shape) < 0.012))
    for i, j, k in spots[rng.permutation(len(spots))][:22]:
        base = np.array([Mo.X[i, j, k], Mo.Y[i, j, k], Mo.Z[i, j, k]])
        owner = sc.names[sc.owner[i, j, k]]
        for f in range(5):
            a = 2 * PI * f / 5 + rng.uniform(0, 1)
            length = rng.uniform(0.6, 1.0)
            out = np.array([math.cos(a), math.sin(a), 0.0])
            path = [np.minimum(base + out * length * t + np.array([0, 0, length * (1.1 * t - 0.9 * t * t)]), (99, 99, 12.4))
                    for t in np.linspace(0, 1, 5)]
            sc.put(owner, sc.line(path), fern if f % 2 else fern2)
    return sc


# ------------------------------------------------------------------ posing

def _perp(a, b, c):
    u, v = np.subtract(b, a), np.subtract(c, a)
    v = v / np.linalg.norm(v)
    w = u - np.dot(u, v) * v
    return tuple(w / np.linalg.norm(w))


POLES = {"F": _perp(*FRONT[:3]), "H": _perp(*HIND[:3])}


def _toward(p, part, direction):
    import generate_giants as gg
    return gg.M(p.axes(part) @ gg.B(direction))


def hoof(p, leg, target, pitch=0.0):
    """Sets a leg so that its sole's middle is on `target`, flat but for `pitch`."""
    joints, s = LEGS[leg]
    pole = _toward(p, "body", mirror(POLES[leg[0]], s))
    return p.limb(f"leg_{leg}", f"shin_{leg}", f"hoof_{leg}", target, pole, end_rot=(pitch, 0, 0),
                  end_point=mirror(joints[3], s))


def rest(leg, dx=0.0, dz=0.0, dy=0.0):
    joints, s = LEGS[leg]
    return (joints[3][0] + dx, s * (joints[3][1] + dy), joints[3][2] + dz)


def stand(p):
    for leg in LEGS:
        hoof(p, leg, rest(leg))


def clips(rig):
    import generate_giants as gg
    return {"Walk": walk(gg, rig), "Charge": charge(gg, rig), "Idle": idle(gg, rig), "Roar": roar(gg, rig),
            "Stunned": stunned(gg, rig), "Fall": fall(gg, rig)}


def gait(gg, rig, L, travel, phases, duty, lift, body, head, tail_amp):
    """A loop of `L` frames carrying the body `travel` blocks: each hoof (`phases`: leg -> start of
    its stance in the cycle) planted for `duty` of it, sliding back under the body at the speed of
    the walk, then lifted `lift` and carried forward. `body(t)` and `head(t)` give the body's
    offset and turn and the neck's and head's turns."""
    stroke = travel * duty
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        p = gg.Pose(rig)
        off, rot = body(t)
        p.set("body", off=off, rot=rot)
        neck, hd = head(t)
        p.set("neck", rot=neck)
        p.set("head", rot=hd)
        p.set("tail1", rot=(-4, 0, tail_amp * math.sin(2 * PI * t)))
        p.set("tail2", rot=(4, 0, tail_amp * 1.4 * math.sin(2 * PI * t - 0.9)))
        for leg, ph in phases.items():
            q = (t - ph) % 1.0
            if q < duty:
                dx, dz, pitch = stroke / 2 - travel * q, 0.0, 0.0
            else:
                u = (q - duty) / (1 - duty)
                dx = -stroke / 2 + stroke * gg.smooth(u)
                dz, pitch = lift * math.sin(PI * u), 18 * math.sin(2 * PI * u)
            hoof(p, leg, rest(leg, dx, dz), pitch)
        clip.add(f, p)
    return clip


def walk(gg, rig):
    """A heavy trot: the diagonal pairs together, 5 blocks a cycle of 2 s, the body bobbing twice
    a cycle and rolling a little, the head nodding."""
    def body(t):
        return (0, 0, -0.12 + 0.12 * math.cos(4 * PI * t)), (1.2 * math.sin(4 * PI * t), 1.5 * math.sin(2 * PI * t), 0)

    def head(t):
        return (3 * math.sin(4 * PI * t - 0.6), 0, 0), (-2 * math.sin(4 * PI * t - 1.0), 0, 3 * math.sin(2 * PI * t))

    return gait(gg, rig, 48, 5.0, {"FL": 0.0, "HR": 0.0, "FR": 0.5, "HL": 0.5}, 0.5, 0.9, body, head, 8)


def charge(gg, rig):
    """A gallop of 0.75 s, 8 blocks a cycle: the hind hooves then the front ones, the body rocking
    and low, the head down and the horns and the battering plate thrust forward."""
    def body(t):
        return (0, 0, -0.45 + 0.3 * math.cos(2 * PI * t - 0.6)), (4 + 5 * math.sin(2 * PI * t + 0.4), 0, 0)

    def head(t):
        return (22 - 4 * math.sin(2 * PI * t + 0.4), 0, 0), (16 - 3 * math.sin(2 * PI * t), 0, 0)

    return gait(gg, rig, 18, 8.0, {"HL": 0.0, "HR": 0.1, "FL": 0.42, "FR": 0.52}, 0.38, 1.3, body, head, 5)


def idle(gg, rig):
    """6 s: it lowers its head to the ground and grazes, chewing, raises it chewing still, and
    looks about."""
    L = 144
    c = gg.curve
    neck = c((0, 0), (24, 28), (96, 28), (118, 0), (L, 0), period=L)
    head = c((0, 0), (24, 10), (60, 14), (96, 10), (118, 0), (L, 0), period=L)
    yaw = c((0, 0), (118, 0), (128, 20), (138, 18), (L, 0), period=L)
    body = c((0, 0), (24, 9), (96, 9), (118, 0), (L, 0), period=L)
    drop = c((0, 0), (24, -0.9), (96, -0.9), (118, 0), (L, 0), period=L)
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        chew = 0.5 - 0.5 * math.cos(2 * PI * f / 12) if 28 <= f <= 124 else 0.0
        b = math.sin(2 * PI * f / 72)
        p = gg.Pose(rig)
        p.set("body", off=(0, 0, drop(f) + 0.04 * b), rot=(body(f), 0, 0))
        p.set("neck", rot=(neck(f), 0, 0.4 * yaw(f)))
        p.set("head", rot=(head(f) + 2.5 * chew * (1 if f < 96 else 0), 0, 0.6 * yaw(f)))
        p.set("jaw", rot=(12 * chew, 0, 0))
        p.set("tail1", rot=(-4, 0, 6 * math.sin(2 * PI * f / 72)))
        p.set("tail2", rot=(4, 0, 9 * math.sin(2 * PI * f / 72 - 0.9)))
        stand(p)
        clip.add(f, p)
    return clip


def roar(gg, rig):
    """2.5 s: it settles back on its haunches, rears up on its hind legs (the front ones pawing the
    air, the head thrown up, bellowing), and slams down on both front hooves at 1.58 s, shaking
    its head."""
    L = 60
    c = gg.curve
    tip = c((0, 0), (10, -3), (18, -26), (24, -32), (32, -30), (36, -14), (38, 2), (41, 3), (48, 0), (L, 0))
    sink = c((0, 0), (10, -0.45), (24, -0.6), (34, -0.5), (38, -0.35), (41, -0.5), (L, 0))
    neck = c((0, 0), (10, 6), (20, -24), (32, -22), (38, 12), (42, 10), (L, 0))
    head = c((0, 0), (10, 8), (20, -20), (32, -18), (38, 10), (L, 0))
    jaw = c((0, 0), (14, 4), (20, 26), (34, 26), (40, 12), (52, 4), (L, 0))
    shake = c((0, 0), (40, 0), (43, 16), (46, -14), (49, 10), (52, -6), (56, 0), (L, 0))
    hips = np.array([HIND[0][0], 0, HIND[0][2]])
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        th = math.radians(tip(f))
        rel = np.array(BODY) - hips
        x = rel[0] * math.cos(th) + rel[2] * math.sin(th)
        z = -rel[0] * math.sin(th) + rel[2] * math.cos(th)
        p = gg.Pose(rig)
        p.set("body", off=tuple(hips + np.array([x, 0, z + sink(f)]) - np.array(BODY)), rot=(tip(f), 0, 0))
        p.set("neck", rot=(neck(f), 0, 0.4 * shake(f)))
        p.set("head", rot=(head(f), 0.3 * shake(f), 0.8 * shake(f)))
        p.set("jaw", rot=(jaw(f), 0, 0))
        p.set("tail1", rot=(-tip(f) * 0.6 - 4, 0, 0))
        p.set("tail2", rot=(-tip(f) * 0.3 + 4, 0, 0))
        for leg in ("HL", "HR"):
            hoof(p, leg, rest(leg))
        up = gg.smooth(max(0.0, -tip(f) - 3) / 10)
        for leg, ph in (("FL", 0.0), ("FR", PI)):
            hoof(p, leg, rest(leg))
            paw = math.sin(2 * PI * f / 14 + ph)
            pawing = ((-30 + 12 * paw, 0, 0), (55 - 15 * paw, 0, 0), (-10, 0, 0))
            for part, angles in zip((f"leg_{leg}", f"shin_{leg}", f"hoof_{leg}"), pawing):
                e = gg.euler(p.R.get(part, np.eye(3)))
                p.set(part, rot=tuple((1 - up) * a + up * b for a, b in zip(e, angles)))
        clip.add(f, p)
    return clip


def stunned(gg, rig):
    """A loop of 2 s, dazed: the body wobbling and swaying over its planted hooves, the head
    shaking and hanging, the jaw slack."""
    L = 48
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        t = f / L
        p = gg.Pose(rig)
        p.set("body", off=(0, 0.25 * math.sin(2 * PI * t), -0.3 + 0.08 * math.sin(4 * PI * t)),
              rot=(2 + 1.5 * math.sin(4 * PI * t + 1), 4 * math.sin(2 * PI * t + 0.5), 3 * math.sin(2 * PI * t)))
        p.set("neck", rot=(16 + 4 * math.sin(4 * PI * t), 0, -6 * math.sin(2 * PI * t + 0.8)))
        p.set("head", rot=(14 + 5 * math.sin(4 * PI * t + 0.5), 8 * math.sin(4 * PI * t), 18 * math.sin(4 * PI * t + 1.2)))
        p.set("jaw", rot=(10 + 4 * math.sin(4 * PI * t), 0, 0))
        p.set("tail1", rot=(8, 0, 4 * math.sin(2 * PI * t)))
        p.set("tail2", rot=(10, 0, 6 * math.sin(2 * PI * t - 0.9)))
        stand(p)
        clip.add(f, p)
    return clip


def fall(gg, rig):
    """2.5 s: its legs give, it sinks, and rolls over onto its right side, its legs out to its left,
    its head dropping to the ground (the last frame, held)."""
    L = 60
    c = gg.curve
    roll = c((0, 0), (12, -4), (24, -30), (36, -82), (42, -92), (47, -86), (52, -90), (L, -90))
    sink = c((0, 0), (14, -1.3), (24, -1.6), (L, -1.6))
    neck = c((0, 0), (12, 18), (30, 10), (42, -6), (L, -10))
    head = c((0, 0), (12, 14), (42, 6), (L, 4))
    jaw = c((0, 0), (30, 6), (44, 14), (L, 12))
    limp = c((0, 0), (14, 0.0), (30, 1.0), (L, 1.0))
    pivot = np.array([0.0, -3.4, 0.0])
    held = {}  # the legs' turns when they let go, frame 20

    def body(f, rise):
        th = math.radians(roll(f))
        rel = np.array(BODY) + np.array([0, 0, sink(f)]) - pivot
        y = rel[1] * math.cos(th) - rel[2] * math.sin(th)
        z = rel[1] * math.sin(th) + rel[2] * math.cos(th)
        p = gg.Pose(rig)
        p.set("body", off=tuple(pivot + np.array([rel[0], y, z + rise]) - np.array(BODY)), rot=(0, roll(f), 0))
        p.set("neck", rot=(neck(f), 0, -12 * limp(f)))
        p.set("head", rot=(head(f), -8 * limp(f), -10 * limp(f)))
        p.set("jaw", rot=(jaw(f), 0, 0))
        p.set("tail1", rot=(6, 0, 14 * limp(f)))
        p.set("tail2", rot=(8, 0, 10 * limp(f)))
        w = gg.smooth((f - 20) / 14)
        for leg, (joints, s) in LEGS.items():
            hoof(p, leg, rest(leg))
            if f <= 20:
                continue
            front = leg[0] == "F"
            limp_angles = ((-28 if front else 26, -s * 8, 0), (30 if front else -34, 0, 0), (14 if front else -10, 0, 0))
            for part, angles in zip((f"leg_{leg}", f"shin_{leg}", f"hoof_{leg}"), limp_angles):
                e = held[leg][part] if leg in held else gg.euler(p.R.get(part, np.eye(3)))
                p.set(part, rot=tuple((1 - w) * a + w * b for a, b in zip(e, angles)))
        return p

    at20 = body(20, 0.0)
    for leg in LEGS:
        held[leg] = {part: gg.euler(at20.R[part]) for part in (f"leg_{leg}", f"shin_{leg}", f"hoof_{leg}")}
    rise_end = VS / 2 - body(L, 0.0).lowest()  # the lowest voxels' centres half a voxel up
    rise = c((0, 0), (14, 0), (36, rise_end), (L, rise_end))
    clip = gg.Clip(rig, L)
    for f in range(L + 1):
        r = rise(f)
        if f >= 14:
            r = max(r, VS / 2 - body(f, 0.0).lowest()) if f < 42 else r
        clip.add(f, body(f, r))
    return clip
