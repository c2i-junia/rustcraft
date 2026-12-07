"""The Veil Serpent (AbyssSerpent, "le Fendeur"), after the vision's `fendeur`: a cloud serpent
about 37 blocks long and 2.5 thick that swims in the Veil. A pale blue-grey back with darker
chevrons, a mother-of-pearl belly, a white ragged sail of a fin along its back that becomes a
spear-shaped fin at the tip of its tail, a row of pale lights along each flank, two small white
fins behind the head, and a long narrow head with small pale glowing eyes, a jaw, two swept white
feelers and two long trailing barbels (each in two parts). Voxel 1/3.

The body is a chain of rigid segments, each hanging from the one ahead: the neck (the root, at
the box), then `body1` to `body12` to the tail; the head and its jaw hang from the neck. Each
joint is a ball and socket: the segment behind a joint owns a ball of the body's radius round the
joint, which the segment ahead is hollowed around, so that a bend shows the ball, never a gap. The
clips turn the segments so that their chain follows a travelling wave, head to tail.

The box in the game (3 x 2 x 3) is centred on the joint of the head and the neck: the origin is
under that joint, so that the box covers the back of the head and the front of the neck, the
body's axis at its middle height (1); the snout is 4 ahead of the origin, the tail's tip 33.4
behind it."""

import math

import numpy as np

PI = math.pi
VS = 1 / 3
ZC = 1.0  # the body's axis: the middle of the box's height
J0 = 0.0  # the joint of the head and the neck (model x; the box spans x -1.5 to 1.5)
SNOUT = J0 + 4.0
# the segments behind the head, front to back, and their lengths
SEGMENTS = ["neck"] + [f"body{k}" for k in range(1, 13)]
LENGTHS = (2.5, 2.6, 2.7, 2.7, 2.7, 2.6, 2.5, 2.4, 2.3, 2.2, 2.1, 2.0, 1.9)
JOINTS = J0 - np.concatenate([[0.0], np.cumsum(LENGTHS)])  # each segment's front joint (model x), and the end
END = float(JOINTS[-1])  # where the body ends; its fin goes on
TIP = END - 2.2  # the tip of the tail's fin
SIDES = (("L", 1), ("R", -1))
# from the joint of the head (x), the left side: a barbel, from beside the snout trailing back
# under the jaw and out (split at its third point), and the root of a fin behind the head
BARBEL = ((3.4, 0.3, -0.45), (2.5, 0.55, -0.95), (1.2, 0.9, -1.3), (-0.2, 1.2, -1.45), (-1.6, 1.35, -1.35))
PECTORAL = (-3.3, 0.85, -0.35)
EYE = (1.67, 0.6, 0.2)


def _sculpting():
    """`Sculpt` and `shades` of the generator, imported when a serpent is built (the generator
    imports this module)."""
    import generate_abyss_creatures as gen
    return gen.Sculpt, gen.shades


def radius(x):
    """The body's radius at model `x` (round in section), thickest a third of the way back."""
    s = J0 - np.asarray(x, float)
    return np.interp(s, [0, 3, 8, 13.5, 19, 25, 29, 31.2], [0.98, 1.05, 1.24, 1.26, 1.08, 0.74, 0.42, 0.26])


def head_radius(x):
    """The head's height (half) at model `x`, and its width as a share of it: long and narrow."""
    rh = np.interp(x, J0 + np.array([0, 0.9, 2.0, 3.0, 3.6, 4.0]), [1.0, 0.98, 0.76, 0.52, 0.38, 0.24])
    return rh, np.interp(x, J0 + np.array([0, 1.5, 4.0]), [1.0, 0.82, 0.78])


def serpent():
    Sculpt, shades = _sculpting()
    sc = Sculpt((TIP - 0.6, -3.4, -1.0), (SNOUT + 0.4, 3.4, 4.6), VS, 59)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z
    rng = np.random.default_rng(59)

    back, dorsal, chevron = shades("#8595ad", 0.05), shades("#6e7f99", 0.05), shades("#6a7b94", 0.04)
    flank, light = shades("#a6b5c8", 0.05), shades("#c3cedb", 0.04)
    pearls = [shades(c, 0.03) for c in ("#ebe4f0", "#dde9f0", "#f0e9dc", "#e2ecea")]
    fin, fin_base, fin_ray, fin_edge = shades("#eef2f7", 0.02), shades("#c5d0de", 0.03), shades("#aebdd0", 0.03), "#fbfcfe"
    mouth, ring, eye, lamp = "#5f5a70", "#46536a", "*#d2f2fa", "*#8cc6d8"
    barbel = shades("#e6ebf1", 0.03)

    sc.part("neck", (J0, 0, ZC))
    sc.part("head", (J0, 0, ZC), "neck")
    sc.part("jaw", (J0 + 0.6, 0, ZC - 0.35), "head")
    for k in range(1, len(SEGMENTS)):
        sc.part(SEGMENTS[k], (JOINTS[k], 0, ZC), SEGMENTS[k - 1])
    for side, s in SIDES:
        sc.part(f"barbel_{side}", (J0 + BARBEL[0][0], s * BARBEL[0][1], ZC + BARBEL[0][2]), "head")
        sc.part(f"barbel_{side}_tip", (J0 + BARBEL[2][0], s * BARBEL[2][1], ZC + BARBEL[2][2]), f"barbel_{side}")
        sc.part(f"fin_{side}", (J0 + PECTORAL[0], s * PECTORAL[1], ZC + PECTORAL[2]), "body1")

    r = radius(X)
    rho = np.hypot(Y, Z - ZC)
    body = (rho <= np.maximum(r, 0.26)) & (X <= J0) & (X >= END)

    def slab(k):
        return (X <= JOINTS[k]) & (X > (JOINTS[k + 1] if k + 1 < len(SEGMENTS) else -1e9))

    # the balls of the joints, each the segment's behind it
    flesh = body.copy()
    for k, name in enumerate(SEGMENTS):
        jx = JOINTS[k]
        ball = (np.hypot(X - jx, rho) <= radius(jx)) & (body | (X >= jx))
        sc.put(name, ball, flank)
        flesh |= ball

    # the head: long and narrow, a brow over each eye, the jaw under it
    rh, wf = head_radius(X)
    zh = ZC + np.interp(X, J0 + np.array([0, 1.7, 4.0]), [0.0, 0.08, -0.06])
    head = ((Y / (rh * wf)) ** 2 + ((Z - zh) / rh) ** 2 <= 1) & (X >= J0 - 0.2) & (X <= SNOUT)
    lip = ZC - 0.3
    for side, s in SIDES:
        sc.put("head", M.ellipsoid((J0 + EYE[0], s * EYE[1], ZC + EYE[2]), (0.36, 0.2, 0.2)), eye)
        sc.put("head", M.ellipsoid((J0 + 1.5, s * 0.45, ZC + 0.7), (0.8, 0.24, 0.2)), back)
    sc.put("jaw", head & (Z < lip) & (X > J0 + 0.6), pearls[0])
    sc.put("head", head, back)

    # the body, cut at the joints
    for k, name in enumerate(SEGMENTS):
        sc.put(name, body & slab(k), flank)

    # the white sail along the back and, on the last third, under the tail: one voxel thick, its
    # edge scalloped between rays that lean back, a little torn
    s = J0 - X
    plane = np.abs(Y - VS / 2) < 0.01
    up = np.interp(s, [0.6, 2.0, 6, 11, 16, 22, 27, 30, 31.6, 32.8, J0 - TIP],
                   [0, 0.6, 1.3, 1.7, 1.6, 1.2, 0.9, 1.1, 1.4, 0.9, 0])
    down = np.interp(s, [20, 25, 29, 31.6, 32.8, J0 - TIP], [0, 0.35, 0.65, 1.1, 0.7, 0])
    rb = np.where(X >= END, r, 0.0)
    lift = np.abs(Z - ZC) - rb  # height over the body
    pitch = 1.3
    cell = np.floor(s / pitch).astype(int)
    f = s / pitch - cell
    jitter = rng.uniform(0.88, 1.08, cell.max() + 2)[np.clip(cell, 0, None)]
    scallop = (0.8 + 0.2 * np.cos(2 * PI * (f - 0.2))) * jitter
    notch = np.ones_like(s)
    for jx in JOINTS[1:-1]:
        notch *= 1 - 0.25 * np.exp(-(((X - jx) / 0.4) ** 2))
    torn = rng.uniform(-0.25, 0.2, M.shape[0])[:, None, None]
    for x in rng.uniform(J0 - 27, J0 - 4, 6):  # a few deep tears from the edge
        notch *= 1 - 0.45 * (np.abs(X - x) < 0.25)
    top = ZC + rb + up * scallop * notch + torn * (up > 0.4)
    bottom = ZC - rb - down * scallop * notch - torn * (down > 0.4)
    sail = plane & ~flesh & (X < J0 - 0.5) & (X >= TIP) & (((Z <= top) & (Z > ZC)) | ((Z >= bottom) & (Z <= ZC)))
    for k, name in enumerate(SEGMENTS):
        sc.put(name, sail & slab(k), fin)
    rays = np.mod((s + 0.55 * lift) / pitch, 1) < 0.2
    sc.paint(sail & rays, fin_ray)
    sc.paint(sail & (lift < 0.3), fin_base)
    sc.paint(sail & ((Z > top - 0.3) & (Z > ZC) | (Z < bottom + 0.3) & (Z < ZC)), fin_edge)

    # the fins behind the head, swept back and a little down
    for side, sgn in SIDES:
        root = np.array([J0 + PECTORAL[0], sgn * PECTORAL[1], ZC + PECTORAL[2]])
        pts = [root + d for d in ((0.35, 0, 0.05), (0.1, sgn * 1.2, -0.12), (-0.8, sgn * 2.1, -0.35),
                                  (-1.7, sgn * 2.3, -0.5), (-1.5, sgn * 1.4, -0.35), (-1.0, sgn * 0.2, -0.15))]
        wing = M.fan(pts, VS * 1.05)
        sc.put(f"fin_{side}", wing, fin)
        sc.paint(wing & (np.hypot(X - root[0], Y - root[1]) < 0.7), fin_base, of=[f"fin_{side}"])

    # the barbels, trailing; the white feelers swept back from the brow
    for side, sgn in SIDES:
        pts = [np.array([J0 + x, sgn * y, ZC + z]) for x, y, z in BARBEL]
        sc.put(f"barbel_{side}", sc.line(pts[:3]), barbel)
        sc.put(f"barbel_{side}_tip", sc.line(pts[2:]), barbel)
        sc.put("head", sc.line([(J0 + 1.4, sgn * 0.45, ZC + 0.8), (J0 + 0.4, sgn * 0.6, ZC + 1.3),
                                (J0 - 0.9, sgn * 0.75, ZC + 1.65), (J0 - 2.3, sgn * 0.85, ZC + 1.8)]), fin)

    # colours: a darker back with chevrons, a dorsal stripe, paler flanks, a pearl belly
    segs = SEGMENTS
    dz = (Z - ZC) / np.maximum(r, 0.3)
    sc.paint(flesh & (dz < -0.05), light, of=segs)
    sc.paint(flesh & (dz > 0.28), back, of=segs)
    sc.paint(flesh & (dz > 0.2) & (np.mod(X + 1.3 * np.abs(Y), 1.6) < 0.4), chevron, of=segs)
    sc.paint(flesh & (dz > 0.74), dorsal, of=segs)
    sheen = np.sin(X * 0.7 + Y * 1.9 + Z * 0.8)
    for k, colour in enumerate(pearls):
        band = (sheen >= -1 + k * 0.5) & (sheen < -0.5 + k * 0.5) if k < 3 else sheen >= 0.5
        sc.paint(flesh & (dz < -0.3) & band, colour, of=segs)
    # the head: the dorsal stripe running onto it, paler sides, pearl under it and the jaw, the
    # mouth's line, a dark ring round each small eye
    hz = (Z - zh) / rh
    cheek = (hz > -0.4) & (hz < 0.25) & (X > J0 + 0.4)
    sc.paint(cheek | (X > SNOUT - 0.5) & (hz < 0.4), light, of=["head"])
    sc.paint((hz < -0.4) & ~(Z < lip), pearls[1], of=["head"])
    sc.paint((np.abs(Y) < 0.2) & (hz > 0.6) & (X < SNOUT - 0.8), dorsal, of=["head"])
    sc.paint((Z >= lip - VS) & (X > J0 + 0.9), mouth, of=["jaw"])
    for side, sgn in SIDES:
        e = (J0 + EYE[0], sgn * EYE[1], ZC + EYE[2])
        sc.paint(M.ellipsoid(e, (0.6, 0.22, 0.42)), ring, of=["head"])
        sc.paint(M.ellipsoid(e, (0.36, 0.2, 0.2)), eye, of=["head"])
    # a row of small pale lights along each flank
    for x in np.arange(J0 - 3.0, END + 4, -1.9):
        rr = float(radius(x))
        for sgn in (1, -1):
            sc.paint(M.ellipsoid((x, sgn * rr, ZC - 0.25), (0.17, 0.3, 0.17)), lamp, of=segs)
    return sc


# ------------------------------------------------------------------ clips

def _eased(keys, fr):
    """The value of (frame, value) `keys` at `fr`, eased in and out between keys."""
    for (f0, v0), (f1, v1) in zip(keys, keys[1:]):
        if f0 <= fr <= f1:
            t = (fr - f0) / max(f1 - f0, 1)
            return v0 + (v1 - v0) * (0.5 - 0.5 * math.cos(PI * t))
    return keys[-1][1]


def _wave(fr, period, amp=1.0, rise=1.0, lam=26.0):
    """The headings of the head and of each segment (yaw, pitch, in radians, absolute) when the
    body follows a wave travelling head to tail: across, `amp` times 0.3 blocks at the head
    growing to 2.6 at the tail, one wave every `lam` blocks; and up and down, gentler and longer."""
    S = J0 - END
    joints = np.concatenate([[-(SNOUT - J0)], J0 - JOINTS])  # arc length from the head's joint

    def y(s):
        return amp * (0.3 + 2.3 * (max(s, 0) / S) ** 1.4) * math.sin(2 * PI * (s / lam - fr / period))

    def z(s):
        return rise * (0.12 + 0.5 * max(s, 0) / S) * math.sin(2 * PI * (s / (1.6 * lam) - fr / period) + 1.2)

    head = (math.atan2(y(joints[0]) - y(0), SNOUT - J0), -math.atan2(z(joints[0]) - z(0), SNOUT - J0))
    segs = [(-math.atan2(y(b) - y(a), b - a), math.atan2(z(b) - z(a), b - a)) for a, b in zip(joints[1:], joints[2:])]
    return head, segs


def _chain(fr, period, **wave):
    """The rotations (degrees, relative to the parent) of the head and the segments at `fr`, a
    little roll leaning the sail into each bend."""
    head, segs = _wave(fr, period, **wave)
    out, last, last_roll = {}, (0.0, 0.0), 0.0
    for k, (yaw, pitch) in enumerate(segs):
        bend = math.degrees(yaw - (segs[k - 1][0] if k else head[0]))
        roll = max(-9.0, min(9.0, 0.6 * bend))
        out[SEGMENTS[k]] = (math.degrees(pitch - last[1]), roll - last_roll, math.degrees(yaw - last[0]))
        last, last_roll = (yaw, pitch), roll
    out["head"] = (math.degrees(head[1] - segs[0][1]), 0.0, math.degrees(head[0] - segs[0][0]))
    return out


def _swim(period, step, amp, rise, flap):
    clip = {}
    for fr in range(0, period + 1, step):
        rot = _chain(fr, period, amp=amp, rise=rise)
        for part, r in rot.items():
            clip.setdefault(part, []).append((fr, None, r))
        ph = 2 * PI * fr / period
        for side, sgn in SIDES:
            # the barbels trail, a beat behind the head, their tips further behind
            clip.setdefault(f"barbel_{side}", []).append((fr, None, (6 * amp * math.sin(ph - 1.0), 0, sgn * 4 + 9 * amp * math.sin(ph - 0.8))))
            clip.setdefault(f"barbel_{side}_tip", []).append((fr, None, (8 * amp * math.sin(ph - 2.0), 0, 16 * amp * math.sin(ph - 1.9))))
            clip.setdefault(f"fin_{side}", []).append((fr, None, (0, sgn * flap * math.sin(2 * ph), sgn * 6 * math.sin(2 * ph - 0.6))))
    return clip


def clips():
    """Walk: swimming, a wave travelling head to tail every 4 s; Idle: hanging in the fog, the
    wave slower (6 s) and smaller; Attack: the head and neck rear up out of the body, the jaw
    opens, then it lunges down and settles, the tail still swaying."""
    walk = _swim(96, 2, 1.0, 1.0, 14)
    idle = _swim(144, 3, 0.45, 0.6, 7)

    A = 48
    attack = {}
    # the neck, body1 and body2 rise in an arc (nose-up angles, degrees); the rest keeps its place
    lifts = ([(0, 0), (14, 44), (24, 50), (31, 30), (38, 34), (A, 0)],
             [(0, 0), (14, 28), (24, 32), (31, 19), (38, 21), (A, 0)],
             [(0, 0), (14, 12), (24, 14), (31, 8), (38, 9), (A, 0)])
    look = [(0, 0), (14, 30), (24, 22), (31, -10), (38, 4), (A, 0)]  # the head's, nose up
    jaw = [(0, 0), (12, 6), (20, 36), (28, 40), (33, 14), (40, 4), (A, 0)]
    for fr in range(0, A + 1, 2):
        a = [math.radians(_eased(k, fr)) for k in lifts]
        # each turns about its front joint: the neck moves so that body3's front joint stays put
        # (in voxels, Blender's frame: +Y behind, +Z up)
        back = sum(L * (1 - math.cos(x)) for L, x in zip(LENGTHS, a))
        rise = sum(L * math.sin(x) for L, x in zip(LENGTHS, a))
        sway = _chain(fr, A, amp=0.35, rise=0.0)
        attack.setdefault("neck", []).append((fr, (0, back / VS, rise / VS), (-math.degrees(a[0]), 0, 0)))
        for k in (1, 2, 3):
            ahead, own = a[k - 1], (a[k] if k < 3 else 0.0)
            rot = (math.degrees(ahead - own), 0, 0) if k < 3 else (math.degrees(ahead) + sway["body3"][0], *sway["body3"][1:])
            attack.setdefault(SEGMENTS[k], []).append((fr, None, rot))
        attack.setdefault("head", []).append((fr, None, (math.degrees(a[0]) - _eased(look, fr), 0, 0)))
        attack.setdefault("jaw", []).append((fr, None, (_eased(jaw, fr), 0, 0)))
        for name in SEGMENTS[4:]:
            attack.setdefault(name, []).append((fr, None, sway[name]))
        ph = 2 * PI * fr / A
        for side, sgn in SIDES:
            attack.setdefault(f"barbel_{side}", []).append((fr, None, (10 * math.sin(ph), 0, sgn * 10 * math.sin(ph / 2))))
            attack.setdefault(f"barbel_{side}_tip", []).append((fr, None, (14 * math.sin(ph - 1), 0, sgn * 14 * math.sin(ph / 2))))
            attack.setdefault(f"fin_{side}", []).append((fr, None, (0, sgn * -24 * math.sin(ph / 2), 0)))
    return {"Attack": attack, "Idle": idle, "Walk": walk}
