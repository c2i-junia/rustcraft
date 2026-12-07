"""The Root Prowler (`AbyssProwler`): the apex ambush hunter of the Green Deep's roots and
bridges, about 3.4 long with its tail and 1.1 tall at the shoulder. A heavy chest and high
shoulders over powerful clawed forelimbs, a long low back, a broad wedge head carried below the
shoulders with glowing amber eyes under a heavy brow and fangs over the lip, tall back-swept ears,
a long counterweight tail; bark brown with a darker saddle and moss-green broken stripes edged in
black, lichen hanging from its throat and belly. Voxel 1/14."""

import math

import numpy as np

PI = math.pi
VS = 1 / 14
BODY = (0.0, 0.8)  # the body's pivot, (x, z) in the model
# each leg's joints in (x, z): front, shoulder, elbow and the paw's middle; hind, hip, knee and
# the paw's middle; the legs are 0.24 off the middle line
FRONT = ((0.3, 0.86), (0.2, 0.44), (0.46, 0.07))
HIND = ((-0.55, 0.88), (-0.34, 0.48), (-0.5, 0.07))
LEG_Y = 0.24


def prowler():
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-2.2, -0.6, 0.0), (1.45, 0.6, 1.3), VS, 41)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z
    col = np.floor(X / VS).astype(int)  # the voxel columns, front to back

    bark, dark, saddle = shades("#5a412c", 0.1), shades("#2e2118", 0.08), shades("#3f2d20", 0.08)
    moss, moss2 = shades("#5e8a2c", 0.1), shades("#86a83e", 0.08)
    lichen, belly = shades("#9cae6a", 0.08), shades("#8e7a5a", 0.06)
    claw, tooth, mouth = shades("#e4dac0", 0.04), "#d8cca8", "#5a1e1a"
    eye, brow = "*#ffa81e", shades("#1c140e", 0.05)

    sc.part("body", (BODY[0], 0, BODY[1]))
    sc.part("head", (0.5, 0, 0.86), "body")
    sc.part("jaw", (0.9, 0, 0.64), "head")
    sc.part("tail1", (-0.8, 0, 0.9), "body")
    sc.part("tail2", (-1.3, 0, 0.8), "tail1")
    sc.part("tail3", (-1.75, 0, 0.72), "tail2")

    # the torso, a tube of elliptic sections: a deep heavy chest under high shoulder blades, a
    # long low back with a tucked waist, muscled haunches
    xs = [-0.84, -0.74, -0.56, -0.32, -0.1, 0.12, 0.32, 0.48, 0.6]
    zc = [0.86, 0.86, 0.85, 0.82, 0.8, 0.8, 0.8, 0.82, 0.84]
    ry = [0.1, 0.2, 0.23, 0.18, 0.17, 0.23, 0.28, 0.25, 0.14]
    top = [0.08, 0.13, 0.15, 0.12, 0.12, 0.17, 0.22, 0.19, 0.1]
    bot = [0.08, 0.18, 0.2, 0.16, 0.16, 0.3, 0.4, 0.34, 0.16]
    cz = np.interp(X, xs, zc)
    up = Z > cz
    rz = np.where(up, np.interp(X, xs, top), np.interp(X, xs, bot))
    torso = (X > xs[0]) & (X < xs[-1]) & ((Y / np.interp(X, xs, ry)) ** 2 + ((Z - cz) / rz) ** 2 <= 1)
    for s in (1, -1):
        torso |= M.ellipsoid((0.28, s * 0.14, 1.0), (0.14, 0.1, 0.1))  # the shoulder blades
        torso |= M.ellipsoid((0.3, s * 0.16, 0.78), (0.17, 0.13, 0.2))  # the shoulders' muscle
        torso |= M.ellipsoid((-0.56, s * 0.15, 0.86), (0.19, 0.1, 0.16))  # the haunches
    ztop = np.interp(X, xs, np.add(zc, top))
    # the camouflage: stripes slanting back down the flanks, two voxels of moss and one of near
    # black behind them, every sixth column; each broken once or twice, the breaks staggered
    down = np.round((ztop - Z) / VS).astype(int)  # voxels below the back's line
    phase = np.mod(col + down // 2, 6)
    dash = np.mod(col // 6 + down // 3, 4) != 3
    stripe = (phase <= 1) & dash & (down >= 1)
    edge = (phase == 5) & dash & (down >= 1)

    # bark plates along the spine, hackles tallest over the shoulders
    for x in np.arange(-0.05, 0.5, 2 * VS):
        z = float(np.interp(x, xs, np.add(zc, top))) + 0.05
        tall = 0.03 + 0.1 * math.exp(-((x - 0.22) / 0.16) ** 2)
        sc.put("body", M.tri((x + 0.06, 0, z - 0.04), (x - 0.06, 0, z - 0.04), (x - 0.08, 0, z + tall)), dark)
    # moss mats on the shoulders and the rump, lichen hanging from the chest and belly
    for x, y, r in ((0.3, 0.1, 0.1), (0.18, -0.12, 0.08), (-0.6, -0.08, 0.1), (-0.45, 0.12, 0.07)):
        z = float(np.interp(x, xs, np.add(zc, top))) + 0.07
        sc.put("body", M.ellipsoid((x, y, z), (r, r, 0.05)) & torso, moss2, over=True)
    for x, y, n in ((0.5, 0.05, 2), (0.06, 0.08, 2), (-0.14, -0.06, 2)):
        z = float(np.interp(x, xs, np.subtract(zc, bot))) + VS
        sc.put("body", M.box((x - VS / 2, y - VS / 2, z - n * VS), (x + VS / 2, y + VS / 2, z)), lichen)
    sc.put("body", torso & stripe & (Z > cz - 0.12), moss)
    sc.put("body", torso & edge & (Z > cz - 0.12), dark)
    sc.put("body", torso & (np.abs(Y) < 0.1) & (Z > cz + 0.08), saddle)
    sc.put("body", torso & (Z > cz - 0.14), bark)
    sc.put("body", torso, belly)

    # the neck and head: a thick neck reaching forward and down from the chest; a broad flat
    # wedge, wide at the cheeks, a heavy brow jutting over the eyes, fangs over the lip, tall
    # ears swept back
    hx = [0.8, 0.94, 1.1, 1.26, 1.36]
    hw = [0.19, 0.24, 0.2, 0.13, 0.1]
    ht = [0.88, 0.9, 0.84, 0.78, 0.74]
    hb = [0.66, 0.64, 0.66, 0.67, 0.67]
    w, t, b = np.interp(X, hx, hw), np.interp(X, hx, ht), np.interp(X, hx, hb)
    mid, half = (t + b) / 2, (t - b) / 2
    skull = (X >= hx[0]) & (X <= hx[-1]) & ((Y / w) ** 4 + ((Z - mid) / half) ** 4 <= 1)
    neck = sc.capsule((0.46, 0, 0.88), (0.86, 0, 0.78), 0.19, 0.15)
    for s, side in ((1, "L"), (-1, "R")):
        # the eyes, two voxels each, slanted, under the brow and in a black socket
        for x, z in ((1.04, 0.82), (1.1, 0.8)):
            ye = s * (float(np.interp(x, hx, hw)) - VS / 2)
            sc.put("head", M.box((x - VS / 2, ye - VS / 2, z - VS / 2), (x + VS / 2, ye + VS / 2, z + VS / 2)), eye)
        sc.put("head", M.box((0.96, s * 0.08 - 0.15, 0.76), (1.17, s * 0.08 + 0.15, 0.86))
               & (np.abs(Y) > 0.12) & skull, brow)
        # the brow, a heavy ridge jutting out over the eye
        sc.put("head", sc.capsule((0.93, s * 0.17, 0.89), (1.17, s * 0.19, 0.86), 0.06, 0.045), dark)
        # the upper fangs, hanging over the lower jaw's sides
        yf = s * 0.07
        sc.put("head", M.box((1.27 - VS / 2, yf - VS / 2, 0.58), (1.27 + VS / 2, yf + VS / 2, 0.66)), tooth)
        ear = sc.part(f"ear_{side}", (0.86, s * 0.15, 0.88), "head")
        # a plate two voxels thick, swept back and out, narrowing from a broad base to the tip
        f = np.clip((Z - 0.84) / 0.42, 0, 1)
        tri = ((Z > 0.84) & (Z < 1.26) & (np.abs(X - (0.88 - 0.16 * f)) <= 0.11 * (1 - f) + 0.03)
               & (np.abs(Y - s * (0.15 + 0.06 * f)) <= VS))
        sc.put(ear, tri & (Z > 1.14), brow)
        sc.put(ear, tri & (Z < 1.08) & (np.abs(X - (0.88 - 0.16 * f)) <= 0.08 * (1 - f)) & (s * Y < 0.16 + 0.06 * f), moss)
        sc.put(ear, tri, dark)
    sc.put("head", skull & (np.abs(Y) < 0.07) & (Z > 0.8), saddle)  # a dark blaze down the face
    sc.put("head", skull & (Z > b + VS), bark)
    sc.put("head", skull & (np.abs(Y) < w - VS), mouth)
    sc.put("head", skull, belly)
    for x, y, n in ((0.68, 0.04, 2), (0.76, -0.06, 3), (0.86, 0.03, 2)):  # lichen from the throat
        z = 0.64 - (x - 0.62) * 0.4
        sc.put("head", M.box((x - VS / 2, y - VS / 2, z - n * VS), (x + VS / 2, y + VS / 2, z)), lichen)
    sc.put("head", neck & stripe & (Z > 0.76), moss)
    sc.put("head", neck & edge & (Z > 0.76), dark)
    sc.put("head", neck & (Z > 0.74), bark)
    sc.put("head", neck, belly)
    # the lower jaw, a heavy one, with lower fangs at its front and a dark mouth inside
    jw = np.interp(X, [0.88, 1.1, 1.3], [0.15, 0.13, 0.08])
    jaw = (X > 0.86) & (X < 1.32) & (np.abs(Y) <= jw) & (Z > 0.52) & (Z < 0.64)
    for s in (1, -1):
        sc.put("jaw", M.box((1.24 - VS / 2, s * 0.04 - VS / 2, 0.6), (1.24 + VS / 2, s * 0.04 + VS / 2, 0.68)), tooth)
    sc.put("jaw", jaw & (Z > 0.6) & (np.abs(Y) < jw - VS), mouth)
    sc.put("jaw", jaw & (Z > 0.56), dark)
    sc.put("jaw", jaw, belly)

    # the tail: long, drooping then lifting at its end, ringed: moss edged with black
    tail = [(-0.8, 0, 0.92), (-1.15, 0, 0.84), (-1.5, 0, 0.74), (-1.8, 0, 0.71), (-2.0, 0, 0.76), (-2.08, 0, 0.82)]
    tube = sc.tube(tail, [0.15, 0.12, 0.1, 0.08, 0.065, 0.05])
    ring = np.mod(col, 5)
    for part, lo, hi in (("tail1", -1.3, 9), ("tail2", -1.75, -1.3), ("tail3", -9, -1.75)):
        seg = tube & (X > lo) & (X <= hi)
        sc.put(part, seg & (ring == 0) & (Z > 0.62), moss)
        sc.put(part, seg & (ring == 1) & (Z > 0.62), dark)
        sc.put(part, seg & (X < -1.95), dark)
        sc.put(part, seg & (np.abs(Y) < 0.06) & (Z > 0.6), saddle)
        sc.put(part, seg, bark)

    # the legs, each in two: front, shoulder to elbow and elbow to paw, thick with muscle; hind,
    # hip to knee and knee to hock to paw (digitigrade); broad dark paws with long pale claws
    for s, side in ((1, "L"), (-1, "R")):
        y = s * LEG_Y
        (sx, sz), (ex, ez), (px, pz) = FRONT
        S, E = (sx, s * 0.2, sz), (ex, y, ez)
        arm = sc.part(f"arm_{side}", S, "body")
        fore = sc.part(f"fore_{side}", E, arm)
        for dy in (-0.14, 0.0, 0.14):  # the claws, out from the paw's front and hooked down
            c = (px + 0.12, y + dy, 0.09)
            sc.put(fore, sc.capsule(c, (px + 0.27, y + dy * 1.1, 0.035), VS * 0.5), claw)
        sc.put(fore, M.ellipsoid((px + 0.02, y, pz), (0.16, 0.15, 0.08)), dark)
        sc.put(fore, sc.capsule(E, (px - 0.02, y, pz + 0.06), 0.12, 0.1) & (Z < 0.22), dark)
        sc.put(fore, sc.capsule(E, (px - 0.02, y, pz + 0.06), 0.12, 0.1), bark)
        upper = sc.capsule(S, E, 0.15, 0.12)
        sc.put(arm, upper & stripe, moss)
        sc.put(arm, upper & edge, dark)
        sc.put(arm, upper, bark)
        (hx0, hz0), (kx, kz), (qx, qz) = HIND
        H, Kn, A = (hx0, s * 0.2, hz0), (kx, y, kz), (-0.62, y, 0.2)
        thigh = sc.part(f"thigh_{side}", H, "body")
        shin = sc.part(f"shin_{side}", Kn, thigh)
        for dy in (-0.07, 0.07):
            c = (qx + 0.08, y + dy, 0.08)
            sc.put(shin, sc.capsule(c, (qx + 0.17, y + dy, 0.035), VS * 0.5), claw)
        sc.put(shin, M.ellipsoid((qx + 0.01, y, qz), (0.13, 0.12, 0.07)), dark)
        sc.put(shin, sc.tube([Kn, A, (qx - 0.02, y, qz + 0.04)], [0.11, 0.085, 0.08]) & (Z < 0.24), dark)
        sc.put(shin, sc.tube([Kn, A, (qx - 0.02, y, qz + 0.04)], [0.11, 0.085, 0.08]), bark)
        upper = sc.capsule(H, Kn, 0.18, 0.12)
        sc.put(thigh, upper & stripe, moss)
        sc.put(thigh, upper & edge, dark)
        sc.put(thigh, upper, bark)
    return sc


def _rot(v, a):
    """`v` (x, z) turned by `a` radians, from +x towards +z."""
    c, s = math.cos(a), math.sin(a)
    return np.array([v[0] * c - v[1] * s, v[0] * s + v[1] * c])


def _ang(v):
    return math.atan2(v[1], v[0])


def leg(joints, body_off, body_pitch, target):
    """The turns (degrees about Blender's X, the clips' convention) of a leg's upper and lower
    parts that set its paw on `target` (x, z in the model), the body moved by `body_off` (voxels,
    Blender's axes) and pitched by `body_pitch` (degrees about Blender's X). A turn about
    Blender's X is the opposite turn in the model's (x, z) plane."""
    top, knee, paw = (np.array(j) for j in joints)
    pivot = np.array(BODY)
    phi = -math.radians(body_pitch)
    root = pivot + np.array([-body_off[1], body_off[2]]) * VS + _rot(top - pivot, phi)
    d = _rot(np.asarray(target) - root, -phi)
    u, v = knee - top, paw - knee
    lu, lv = np.linalg.norm(u), np.linalg.norm(v)
    reach = min(max(np.linalg.norm(d), abs(lu - lv) + 1e-3), lu + lv - 1e-3)
    bend = math.acos((reach ** 2 - lu ** 2 - lv ** 2) / (2 * lu * lv))
    g0 = (_ang(v) - _ang(u) + PI) % (2 * PI) - PI  # the rest bend, whose way the joint keeps
    b = math.copysign(bend, g0) - g0
    a = _ang(d) - _ang(u + _rot(v, b))
    return -math.degrees(a), -math.degrees(b)


def legs(clip, frame, body_off, body_pitch, targets):
    """Keys at `frame` the four legs on their `targets` {"arm_L": (x, z), ...}."""
    for upper, target in targets.items():
        lower = upper.replace("arm", "fore").replace("thigh", "shin")
        a, b = leg(FRONT if upper.startswith("arm") else HIND, body_off, body_pitch, target)
        clip.setdefault(upper, []).append((frame, None, (a, 0, 0)))
        clip.setdefault(lower, []).append((frame, None, (b, 0, 0)))


def planted(front=(0, 0), hind=(0, 0)):
    """The four paws on the ground where they rest, the front ones moved by `front` (dx, dz),
    the hind ones by `hind`."""
    f = (FRONT[2][0] + front[0], FRONT[2][1] + front[1])
    h = (HIND[2][0] + hind[0], HIND[2][1] + hind[1])
    return {"arm_L": f, "arm_R": f, "thigh_L": h, "thigh_R": h}


def clips_prowler():
    """Walk: a low stalking gait, the legs in a cat's sequence (hind, fore, of one side, then
    the other), the paws set down and kept on the ground, the shoulders rolling, the head held
    low and level, the tail swaying; Idle: crouched still, the head sweeping, the tail flicking,
    an ear twitching; Attack: a crouch, a wiggle of the haunches, then a lunge forward with both
    forepaws thrown out at chest height (the shove), jaws wide, and back."""
    def b(x, y, z):
        """An offset of the body in blocks (Blender's axes: -y is forward), in voxels."""
        return (x / VS, y / VS, z / VS)

    def both(clip, part, keyframes):
        clip[f"{part}_L"] = keyframes
        clip[f"{part}_R"] = [(fr, off and (-off[0], off[1], off[2]), rot and (rot[0], -rot[1], -rot[2]))
                             for fr, off, rot in keyframes]

    # Walk: a stride of 0.9 s, each paw on the ground two thirds of it, the body carried low
    L, stride, lift, duty = 22, 0.4, 0.12, 0.66
    walk = {"head": [], "tail1": [], "tail2": [], "tail3": [], "body": []}
    for fr in range(0, L + 1, 2):
        t = fr / L
        off = b(0, 0, -0.08 + 0.025 * math.cos(4 * PI * t))
        pitch = 1.5 * math.sin(4 * PI * t)
        walk["body"].append((fr, off, (pitch, 2.5 * math.sin(2 * PI * t), 2 * math.sin(2 * PI * t))))
        walk["head"].append((fr, None, (5 - pitch, 0, -3 * math.sin(2 * PI * t))))
        walk["tail1"].append((fr, None, (-3, 0, 7 * math.sin(2 * PI * t))))
        walk["tail2"].append((fr, None, (-1, 0, 10 * math.sin(2 * PI * t - 0.9))))
        walk["tail3"].append((fr, None, (6, 0, 14 * math.sin(2 * PI * t - 1.8))))
        targets = {}
        for upper, phase in (("thigh_L", 0.0), ("arm_L", 0.25), ("thigh_R", 0.5), ("arm_R", 0.75)):
            rest = (FRONT if upper.startswith("arm") else HIND)[2]
            c = (t + phase) % 1.0
            if c < duty:  # on the ground, sliding back under the body
                x, z = stride / 2 - stride * c / duty, 0
            else:  # lifted and brought forward
                q = (c - duty) / (1 - duty)
                q = q * q * (3 - 2 * q)
                x, z = -stride / 2 + stride * q, lift * math.sin(PI * q)
            targets[upper] = (rest[0] + x, rest[1] + z)
        legs(walk, fr, off, pitch, targets)

    # Idle: 4 s crouched, the head sweeping slowly one way then the other, the tail tip flicking
    # twice, an ear twitching
    I = 96
    idle = {
        "head": [(0, None, (8, 0, 0)), (16, None, (6, 0, 30)), (34, None, (6, 0, 32)), (52, None, (10, 0, -28)),
                 (74, None, (10, 0, -30)), (I, None, (8, 0, 0))],
        "tail1": [(0, None, (-4, 0, 8)), (I // 2, None, (-3, 0, -8)), (I, None, (-4, 0, 8))],
        "tail2": [(0, None, (0, 0, 10)), (I // 2, None, (0, 0, -10)), (I, None, (0, 0, 10))],
        "tail3": [(0, None, (8, 0, 12)), (28, None, (8, 0, 12)), (31, None, (20, 0, -34)), (35, None, (10, 0, 28)),
                  (39, None, (8, 0, 4)), (70, None, (8, 0, -8)), (73, None, (22, 0, 34)), (77, None, (10, 0, -26)),
                  (81, None, (8, 0, 12)), (I, None, (8, 0, 12))],
        "ear_L": [(0, None, (0, 0, 0)), (44, None, (0, 0, 0)), (46, None, (-30, 0, 20)), (50, None, (0, 0, 0)),
                  (I, None, (0, 0, 0))],
        "body": [],
    }
    for fr in (0, I // 4, I // 2, 3 * I // 4, I):
        off = b(0, 0.04, -0.15 + (0.025 if fr in (I // 4, 3 * I // 4) else 0))
        idle["body"].append((fr, off, None))
        legs(idle, fr, off, 0, planted())

    # Attack: 1.5 s; the crouch (0-8), a wiggle of the haunches (8-15), the lunge (15-18), the
    # forepaws' shove held (18-22), the landing (28) and back (36)
    A = 36
    paws = lambda x, z: {"arm_L": (x, z), "arm_R": (x, z)}  # noqa: E731
    poses = [  # frame, body offset, body pitch, body yaw, paws
        (0, b(0, 0, 0), 0, 0, planted()),
        (8, b(0, 0.1, -0.22), 4, 0, planted()),
        (11, b(0, 0.12, -0.24), 4, 5, planted()),
        (13, b(0, 0.12, -0.24), 4, -5, planted()),
        (15, b(0, 0.15, -0.27), 3, 0, planted()),
        (18, b(0, -0.65, 0.1), -12, 0, {**planted(hind=(0.25, 0.04)), **paws(1.7, 0.9)}),
        (22, b(0, -0.72, 0.08), -9, 0, {**planted(hind=(0.28, 0.02)), **paws(1.76, 0.84)}),
        (28, b(0, -0.38, -0.08), 4, 0, planted(front=(0.42, 0), hind=(0.12, 0))),
        (A, b(0, 0, 0), 0, 0, planted()),
    ]
    attack = {"body": [(fr, off, (pitch, 0, yaw)) for fr, off, pitch, yaw, _ in poses]}
    for fr, off, pitch, _, targets in poses:
        legs(attack, fr, off, pitch, targets)
    attack.update({
        "head": [(0, None, None), (8, None, (10, 0, 0)), (15, None, (10, 0, 0)), (18, None, (4, 0, 0)),
                 (22, None, (4, 0, 0)), (28, None, (0, 0, 0)), (A, None, None)],
        "jaw": [(0, None, None), (15, None, (6, 0, 0)), (18, None, (38, 0, 0)), (22, None, (38, 0, 0)),
                (26, None, (0, 0, 0)), (A, None, None)],
        "tail1": [(0, None, None), (8, None, (-12, 0, 0)), (11, None, (-12, 0, 12)), (13, None, (-12, 0, -12)),
                  (15, None, (-10, 0, 0)), (18, None, (18, 0, 0)), (24, None, (10, 0, 0)), (A, None, None)],
        "tail2": [(0, None, None), (11, None, (0, 0, -16)), (13, None, (0, 0, 16)), (18, None, (8, 0, 0)), (A, None, None)],
        "tail3": [(0, None, None), (11, None, (0, 0, -26)), (13, None, (0, 0, 26)), (18, None, (12, 0, 0)), (A, None, None)],
    })
    both(attack, "ear", [(0, None, None), (8, None, (-45, 0, 10)), (24, None, (-55, 0, 12)), (A, None, None)])
    return {"Attack": attack, "Idle": idle, "Walk": walk}
