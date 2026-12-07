"""The Root Prowler (`AbyssProwler`): a lean, low feline-reptilian hunter of the Green Deep's roots
and bridges, bark-brown with moss-green stripes that break its outline, a long counterweight
tail, tall tufted ears and glowing amber eyes; about 2.6 long with its tail, voxel 1/10."""

import math

import numpy as np

PI = math.pi
VS = 1 / 10
BODY = (0.0, 0.52)  # the body's pivot, (x, z) in the model
# each leg's joints in (x, z): front, shoulder, elbow and the paw's middle; hind, hip, knee and
# the paw's middle; the legs are 0.15 off the middle line
FRONT = ((0.3, 0.48), (0.2, 0.25), (0.37, 0.04))
HIND = ((-0.42, 0.52), (-0.25, 0.3), (-0.41, 0.04))


def prowler():
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-1.8, -0.5, 0.0), (1.15, 0.5, 1.05), VS, 41)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z

    def cell(x, y, z):
        """The one voxel whose centre is (x, y, z)."""
        return (np.abs(X - x) < VS / 2) & (np.abs(Y - y) < VS / 2) & (np.abs(Z - z) < VS / 2)

    bark, dark = shades("#543c2a", 0.1), shades("#34261c", 0.08)
    moss, moss2 = shades("#5e8a2c", 0.1), shades("#86a83e", 0.08)
    belly, claw = shades("#8e7a5a", 0.06), "#dcd0b4"
    eye, brow, tooth = "*#ffae28", "#22180f", "#c8bb98"

    sc.part("body", (BODY[0], 0, BODY[1]))
    sc.part("head", (0.4, 0, 0.56), "body")
    sc.part("jaw", (0.72, 0, 0.5), "head")
    sc.part("tail1", (-0.58, 0, 0.55), "body")
    sc.part("tail2", (-0.98, 0, 0.5), "tail1")
    sc.part("tail3", (-1.32, 0, 0.47), "tail2")

    # the torso, a tube of elliptic sections: heavy haunches, a tucked waist, a deep narrow
    # chest, the shoulder blades riding high, as a stalking cat's
    xs = [-0.66, -0.56, -0.42, -0.24, -0.06, 0.12, 0.28, 0.4, 0.48]
    zc = [0.54, 0.54, 0.54, 0.55, 0.55, 0.53, 0.52, 0.54, 0.56]
    ry = [0.06, 0.15, 0.18, 0.14, 0.13, 0.16, 0.17, 0.15, 0.08]
    top = [0.06, 0.15, 0.17, 0.12, 0.11, 0.15, 0.19, 0.16, 0.08]
    bot = [0.06, 0.14, 0.15, 0.1, 0.09, 0.19, 0.22, 0.17, 0.08]
    cz = np.interp(X, xs, zc)
    rz = np.where(Z > cz, np.interp(X, xs, top), np.interp(X, xs, bot))
    torso = (X > xs[0]) & (X < xs[-1]) & ((Y / np.interp(X, xs, ry)) ** 2 + ((Z - cz) / rz) ** 2 <= 1)
    for s in (1, -1):
        torso |= M.ellipsoid((0.27, s * 0.1, 0.66), (0.09, 0.07, 0.07))  # shoulder blades
    # the stripes: bands across the back and down the flanks, broken by noise
    wob = 0.05 * np.sin(Y * 23 + X * 7) + 0.05 * sc.rng.standard_normal(M.shape)
    stripe = np.mod(X * 3.2 + 1.1 * (Z - 0.5) + wob, 1.0) < 0.42

    sc.put("body", torso & stripe & (Z > 0.42), moss)
    sc.put("body", torso & (Z > 0.56), bark)
    sc.put("body", torso & (Z > 0.42), dark + bark)
    sc.put("body", torso, belly)
    # bark plates along the spine, one every other voxel
    for x in np.arange(-0.5, 0.36, 0.2):
        z = float(np.interp(x, xs, zc) + np.interp(x, xs, top))
        sc.put("body", M.box((x - 0.04, -0.06, z), (x + 0.04, 0.06, z + 0.08)), dark)
    # moss tufts on the shoulders and the haunches
    for x, y, z in ((0.25, 0.15, 0.72), (0.15, -0.05, 0.7), (-0.45, -0.15, 0.7), (-0.35, 0.05, 0.72)):
        sc.put("body", M.box((x - 0.05, y - 0.05, z - 0.01), (x + 0.05, y + 0.05, z + 0.08)), moss2)

    # the neck and head: a long low wedge, the snout narrow, a heavy brow over amber eyes, tall
    # ears swept back
    neck = sc.capsule((0.36, 0, 0.57), (0.62, 0, 0.6), 0.14, 0.11)
    skull = M.ellipsoid((0.72, 0, 0.61), (0.15, 0.16, 0.12))
    snout = sc.capsule((0.8, 0, 0.57), (1.0, 0, 0.54), 0.09, 0.06)
    for s, side in ((1, "L"), (-1, "R")):
        sc.put("head", cell(0.85, s * 0.15, 0.55), eye)
        sc.put("head", cell(0.75, s * 0.15, 0.65) | cell(0.85, s * 0.15, 0.65) | cell(0.95, s * 0.05, 0.65), brow)
        ear = sc.part(f"ear_{side}", (0.66, s * 0.15, 0.7), "head")
        tri = M.tri((0.57, s * 0.15, 0.7), (0.77, s * 0.15, 0.7), (0.56, s * 0.17, 1.0))
        sc.put(ear, tri & (Z > 0.92), brow)
        sc.put(ear, tri & (X > 0.68), moss)
        sc.put(ear, tri, dark)
    sc.put("head", (skull | snout) & (Z > 0.64), dark)
    sc.put("head", neck & (Z > 0.5) & stripe, moss)
    sc.put("head", skull | snout | neck, bark)
    # the lower jaw, two fangs at its front
    for s in (1, -1):
        sc.put("jaw", cell(0.95, s * 0.05, 0.45), tooth)
    sc.put("jaw", sc.capsule((0.66, 0, 0.47), (0.94, 0, 0.46), 0.08, 0.06) & (Z < 0.5), dark)

    # the tail: long, level, tapering, ringed with moss, a mossy tuft at its tip
    tail = [(-0.58, 0, 0.56), (-0.86, 0, 0.52), (-1.14, 0, 0.47), (-1.42, 0, 0.46), (-1.66, 0, 0.53)]
    tube = sc.tube(tail, [0.13, 0.11, 0.09, 0.08, 0.075])
    ring = np.mod(X * 3.0, 1.0) < 0.4
    for part, lo, hi in (("tail1", -0.98, 9), ("tail2", -1.32, -0.98), ("tail3", -9, -1.32)):
        seg = tube & (X > lo) & (X <= hi)
        sc.put(part, seg & ring, moss)
        sc.put(part, seg, bark)
    sc.put("tail3", M.ellipsoid((-1.7, 0, 0.55), (0.1, 0.1, 0.09)), moss2)

    # the legs, each in two: front, shoulder to elbow and elbow to paw; hind, hip to knee and
    # knee to hock to paw (digitigrade), the paws dark with pale claws
    for s, side in ((1, "L"), (-1, "R")):
        (sx, sz), (ex, ez), _ = FRONT
        S, E, W = (sx, s * 0.15, sz), (ex, s * 0.17, ez), (0.32, s * 0.16, 0.07)
        arm = sc.part(f"arm_{side}", S, "body")
        fore = sc.part(f"fore_{side}", E, arm)
        sc.put(fore, M.box((0.44, s * 0.15 - 0.05, 0.0), (0.48, s * 0.15 + 0.05, 0.04)), claw)
        sc.put(fore, M.ellipsoid((0.37, s * 0.16, 0.04), (0.1, 0.07, 0.05)), dark)
        sc.put(fore, sc.capsule(E, W, 0.075, 0.06), bark)
        sc.put(arm, sc.capsule(S, E, 0.11, 0.08) & stripe, moss)
        sc.put(arm, sc.capsule(S, E, 0.11, 0.08), bark)
        (hx, hz), (kx, kz), _ = HIND
        H, K, A = (hx, s * 0.15, hz), (kx, s * 0.17, kz), (-0.5, s * 0.16, 0.13)
        thigh = sc.part(f"thigh_{side}", H, "body")
        shin = sc.part(f"shin_{side}", K, thigh)
        sc.put(shin, M.box((-0.33, s * 0.15 - 0.05, 0.0), (-0.29, s * 0.15 + 0.05, 0.04)), claw)
        sc.put(shin, M.ellipsoid((-0.41, s * 0.16, 0.04), (0.1, 0.07, 0.05)), dark)
        sc.put(shin, sc.tube([K, A, (-0.44, s * 0.16, 0.05)], [0.075, 0.06, 0.06]), bark)
        sc.put(thigh, sc.capsule(H, K, 0.15, 0.09) & stripe, moss)
        sc.put(thigh, sc.capsule(H, K, 0.15, 0.09), bark)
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
    the other), the paws set down and kept on the ground, the head held low and level, the tail
    swaying; Idle: crouched still, the head sweeping, the tail flicking, an ear twitching;
    Attack: a crouch, a wiggle of the haunches, then a lunge forward with both forepaws thrown out
    at chest height (the shove), and back."""
    def both(clip, part, keyframes):
        clip[f"{part}_L"] = keyframes
        clip[f"{part}_R"] = [(fr, off and (-off[0], off[1], off[2]), rot and (rot[0], -rot[1], -rot[2]))
                             for fr, off, rot in keyframes]

    # Walk: a stride of 0.8 s, each paw on the ground two thirds of it
    L, stride, lift, duty = 20, 0.34, 0.09, 0.66
    walk = {"head": [], "tail1": [], "tail2": [], "tail3": [], "body": []}
    for fr in range(0, L + 1, 2):
        t = fr / L
        off = (0, 0, -0.6 + 0.2 * math.cos(4 * PI * t))
        pitch = 1.5 * math.sin(4 * PI * t)
        walk["body"].append((fr, off, (pitch, 0, 1.5 * math.sin(2 * PI * t))))
        walk["head"].append((fr, None, (3 - pitch, 0, -2.5 * math.sin(2 * PI * t))))
        walk["tail1"].append((fr, None, (-2, 0, 7 * math.sin(2 * PI * t))))
        walk["tail2"].append((fr, None, (-1, 0, 10 * math.sin(2 * PI * t - 0.9))))
        walk["tail3"].append((fr, None, (5, 0, 14 * math.sin(2 * PI * t - 1.8))))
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
        off = (0, 0.3, -1.2 + (0.2 if fr in (I // 4, 3 * I // 4) else 0))
        idle["body"].append((fr, off, None))
        legs(idle, fr, off, 0, planted())

    # Attack: 1.5 s; the crouch (0-8), a wiggle of the haunches (8-15), the lunge (15-18), the
    # forepaws' shove held (18-22), the landing (28) and back (36)
    A = 36
    poses = [  # frame, body offset, body pitch, body yaw, paws
        (0, (0, 0, 0), 0, 0, planted()),
        (8, (0, 0.8, -1.8), 4, 0, planted()),
        (11, (0, 1.0, -1.9), 4, 4, planted()),
        (13, (0, 1.0, -1.9), 4, -4, planted()),
        (15, (0, 1.2, -2.1), 3, 0, planted()),
        (18, (0, -5.0, 0.8), -12, 0, {**planted(hind=(-0.05, 0.04)), "arm_L": (1.2, 0.62), "arm_R": (1.2, 0.62)}),
        (22, (0, -5.5, 0.6), -9, 0, {**planted(hind=(-0.05, 0.02)), "arm_L": (1.25, 0.58), "arm_R": (1.25, 0.58)}),
        (28, (0, -3.0, -0.6), 4, 0, planted(front=(0.32, 0))),
        (A, (0, 0, 0), 0, 0, planted()),
    ]
    attack = {"body": [(fr, off, (pitch, 0, yaw)) for fr, off, pitch, yaw, _ in poses]}
    for fr, off, pitch, _, paws in poses:
        legs(attack, fr, off, pitch, paws)
    attack.update({
        "head": [(0, None, None), (8, None, (10, 0, 0)), (15, None, (10, 0, 0)), (18, None, (8, 0, 0)),
                 (22, None, (6, 0, 0)), (28, None, (0, 0, 0)), (A, None, None)],
        "jaw": [(0, None, None), (15, None, (6, 0, 0)), (18, None, (40, 0, 0)), (22, None, (40, 0, 0)),
                (26, None, (0, 0, 0)), (A, None, None)],
        "tail1": [(0, None, None), (8, None, (-12, 0, 0)), (11, None, (-12, 0, 12)), (13, None, (-12, 0, -12)),
                  (15, None, (-10, 0, 0)), (18, None, (18, 0, 0)), (24, None, (10, 0, 0)), (A, None, None)],
        "tail2": [(0, None, None), (11, None, (0, 0, -16)), (13, None, (0, 0, 16)), (18, None, (8, 0, 0)), (A, None, None)],
        "tail3": [(0, None, None), (11, None, (0, 0, -26)), (13, None, (0, 0, 26)), (18, None, (12, 0, 0)), (A, None, None)],
    })
    both(attack, "ear", [(0, None, None), (8, None, (-45, 0, 10)), (24, None, (-55, 0, 12)), (A, None, None)])
    return {"Attack": attack, "Idle": idle, "Walk": walk}
