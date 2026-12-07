"""The Weaver (AbyssWeaver) of the Green Deep: a harvestman-like spinner, a small dark body slung
low between eight very long jointed legs whose knees rise high above it (they span about 4
blocks), and behind it an amber abdomen that glows through dark ribs like a lantern. Each leg is
in two parts, the femur hanging from the body and the tibia from the femur. Voxel 1/10."""

import math

import numpy as np

VS = 1 / 10
CEPH = np.array([0.24, 0.0, 0.55])  # the head and thorax, where the legs grow
ABDOMEN = np.array([-0.3, 0.0, 0.66])
ABDOMEN_R = (0.46, 0.38, 0.36)
# each leg of a side: its angle from ahead, the reach of its foot, the reach and height of its knee
LEGS = ((36, 1.85, 0.8, 1.42), (74, 2.15, 0.95, 1.62), (113, 1.8, 0.85, 1.45), (150, 2.0, 0.9, 1.5))
SIDES = (("L", 1), ("R", -1))


def _sculpting():
    """`Sculpt` and `shades` of the generator, imported when a weaver is built (the generator
    imports this module)."""
    import generate_abyss_creatures as gen
    return gen.Sculpt, gen.shades


def joints(k, s):
    """The hip, knee and foot of leg `k` (0 in front) of side `s` (1 left, -1 right)."""
    a, foot, knee, height = LEGS[k]
    d = np.array([math.cos(math.radians(a)), s * math.sin(math.radians(a)), 0.0])
    hip = CEPH + d * 0.13 + (0, 0, 0.02)
    centre = np.array([0.0, 0.0, 0.0])
    return hip, centre + d * knee + (0, 0, height), centre + d * foot + (0, 0, 0.04)


def weaver():
    Sculpt, shades = _sculpting()
    sc = Sculpt((-2.4, -2.4, 0.0), (2.4, 2.4, 1.9), VS, 41)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z

    shell, shell_dark = shades("#2d2733", 0.08), shades("#1d1922", 0.06)
    leg, leg_pale, tip = shades("#3a3242", 0.08), shades("#b6a690", 0.05), shades("#d9ccb4", 0.04)
    lantern, lantern_hot = shades("*#f2801c", 0.06), shades("*#ffb54a", 0.04)
    rib = shades("#3b2a22", 0.06)
    eye = "*#fff0c0"

    sc.part("body", CEPH)
    sc.part("abdomen", CEPH + (-0.2, 0, 0.04), "body")
    for side, s in SIDES:
        for k in range(4):
            hip, knee, _ = joints(k, s)
            sc.part(f"femur{k + 1}_{side}", hip, "body")
            sc.part(f"tibia{k + 1}_{side}", knee, f"femur{k + 1}_{side}")

    # the body: a low dark shield, a turret of two eyes on top, little palps in front
    sc.put("body", M.ellipsoid(CEPH + (0.06, 0, 0.15), (0.07, 0.07, 0.09)) & (Z > CEPH[2] + 0.17), shell_dark)
    for s in (1, -1):
        sc.put("body", M.ellipsoid(CEPH + (0.1, s * 0.07, 0.24), (0.05, 0.05, 0.05)) | sc.capsule(CEPH + (0.1, s * 0.07, 0.24), CEPH + (0.1, s * 0.07, 0.24), 0.04), eye)
        sc.put("body", sc.tube([CEPH + (0.2, s * 0.06, -0.02), CEPH + (0.34, s * 0.1, 0.08), CEPH + (0.42, s * 0.08, -0.12)],
                               [0.04, 0.04, 0.03]), leg)
        sc.put("body", sc.capsule(CEPH + (0.42, s * 0.08, -0.12), CEPH + (0.45, s * 0.08, -0.2), 0.03), tip)
    sc.put("body", M.ellipsoid(CEPH + (0.12, 0, 0.12), (0.18, 0.15, 0.06)) & (Z > CEPH[2] + 0.12), shell_dark)
    sc.put("body", M.ellipsoid(CEPH, (0.27, 0.23, 0.16)), shell)

    # the lantern: an amber globe glowing through dark ribs, a hot band down its middle
    ax, ay, az = ABDOMEN
    rx, ry, rz = ABDOMEN_R
    globe = M.ellipsoid(ABDOMEN, ABDOMEN_R)
    u = (X - ax) / rx
    # dark ribs from end to end, as a paper lantern's, a dark crown in front and a dark tip
    # behind; it glows between them, and all along its belly
    ribs = np.zeros(M.shape, bool)
    for k in range(4):
        t = math.pi * (k + 0.5) / 4
        ribs |= np.abs(-math.sin(t) * (Y - ay) + math.cos(t) * (Z - az)) < 0.055
    ribs &= Z > az - 0.16
    caps = ((u > 0.62) & (Z > az - 0.2)) | (u < -0.8)
    sc.put("abdomen", globe & (caps | ribs), rib)
    sc.put("abdomen", globe & (np.abs(u) < 0.5) & (Z < az + 0.05), lantern_hot)
    sc.put("abdomen", globe, lantern)
    sc.put("abdomen", sc.capsule(ABDOMEN + (-rx + 0.02, 0, -0.04), ABDOMEN + (-rx - 0.08, 0, -0.12), 0.05, 0.03), shell_dark)
    sc.put("abdomen", sc.capsule(CEPH + (-0.15, 0, 0.02), ABDOMEN + (rx * 0.5, 0, 0), 0.12), shell_dark)

    # the legs: a femur arching up to the high knee, a long thin tibia falling to the foot
    for side, s in SIDES:
        for k in range(4):
            hip, knee, foot = joints(k, s)
            femur, tibia = f"femur{k + 1}_{side}", f"tibia{k + 1}_{side}"
            lift = hip + (knee - hip) * 0.45 + (0, 0, 0.18)
            sc.put(femur, sc.line([knee, knee + (0, 0, 0.05)]), leg_pale)
            sc.put(femur, sc.capsule(hip, hip + (lift - hip) * 0.35, 0.07, 0.05), leg)
            sc.put(femur, sc.line([hip, lift, knee]), leg)
            bend = knee + (foot - knee) * 0.62 + np.array([foot[0] - knee[0], foot[1] - knee[1], 0]) * 0.06
            sc.put(tibia, sc.line([bend, bend + (foot - bend) * 0.04]), leg_pale)
            sc.put(tibia, sc.line([knee + (foot - knee) * 0.92, foot]), tip)
            sc.put(tibia, sc.line([knee, bend, foot]), leg)
    return sc


def clips():
    """Walk: the legs step in alternating fours (left 1 and 3 with right 2 and 4, then the
    others), each lifted and carried forward while the others push; Idle: the lantern breathes
    (it swells and shrinks), the front legs lift and test the air; Attack: the body rears, the
    front legs rise high and strike down ahead."""
    PI = math.pi

    def lift_axis(k, s, deg):
        """The rotation (degrees, Blender's axes) that raises leg `k` of side `s` by `deg`."""
        a = math.radians(LEGS[k][0])
        return (-deg * math.cos(a), -deg * s * math.sin(a))

    def leg_keys(k, s, frames, step, fn):
        out = []
        for fr in range(0, frames + 1, step):
            lift, back = fn(fr)
            rx, ry = lift_axis(k, s, lift)
            out.append((fr, None, (rx, ry, s * back)))
        return out

    W = 24  # 1 s a stride
    walk = {}
    for side, s in SIDES:
        for k in range(4):
            group = (k + (0 if s == 1 else 1)) % 2
            phase = 0.5 * group

            def femur(fr, phase=phase):
                p = (fr / W - phase) % 1.0
                if p < 0.5:  # the stance: pushed back
                    return 0.0, -14 + 28 * p / 0.5
                q = (p - 0.5) / 0.5  # the swing: lifted and carried forward
                return 16 * math.sin(PI * q), 14 * math.cos(PI * q)

            def tibia(fr, phase=phase):
                p = (fr / W - phase) % 1.0
                return (10 * math.sin(PI * (p - 0.5) / 0.5) if p >= 0.5 else 0.0), 0.0

            walk[f"femur{k + 1}_{side}"] = leg_keys(k, s, W, 2, femur)
            walk[f"tibia{k + 1}_{side}"] = leg_keys(k, s, W, 2, tibia)
    walk["body"] = [(fr, (0, 0, 0.4 * math.cos(4 * PI * fr / W)), (0, 0, 2 * math.sin(2 * PI * fr / W)))
                    for fr in range(0, W + 1, 3)]
    walk["abdomen"] = [(fr, None, (0, 0, -4 * math.sin(2 * PI * fr / W - 0.8)), (1, 1, 1)) for fr in range(0, W + 1, 3)]

    # the lantern breathes twice; the front legs lift and feel the air, one after the other
    I = 96
    idle = {"abdomen": [(fr, None, (2 * math.sin(2 * PI * fr / I), 0, 0),
                         tuple(1 + a * (0.5 - 0.5 * math.cos(4 * PI * fr / I)) for a in (0.1, 0.12, 0.14)))
                        for fr in range(0, I + 1, 6)],
            "body": [(fr, (0, 0, -0.5 + 0.5 * math.cos(2 * PI * fr / I)), None) for fr in range(0, I + 1, 12)]}
    for side, s in SIDES:
        ph = 0 if s == 1 else PI
        idle[f"femur1_{side}"] = leg_keys(0, s, I, 6, lambda fr, ph=ph: (
            22 + 10 * math.sin(4 * PI * fr / I + ph), 6 * math.sin(2 * PI * fr / I + ph)))
        idle[f"tibia1_{side}"] = leg_keys(0, s, I, 6, lambda fr, ph=ph: (18 + 14 * math.sin(6 * PI * fr / I + ph), 0))
        idle[f"femur2_{side}"] = leg_keys(1, s, I, 12, lambda fr, ph=ph: (5 + 5 * math.sin(2 * PI * fr / I + ph), 0))

    # the front legs rise high, then strike down ahead; the body leans back a little
    A = 24
    # frame, front femur's lift, front tibia's lift, front femur's swing forward, the body's lean
    keys = ((0, 0, 0, 0, 0), (9, 58, 34, -8, -3), (13, 60, 36, -10, -3), (16, -4, -18, -26, 2), (A, 0, 0, 0, 0))
    attack = {"body": [(fr, None, (lean, 0, 0)) for fr, _, _, _, lean in keys],
              "abdomen": [(fr, None, (-lean * 0.6, 0, 0), (1, 1, 1)) for fr, _, _, _, lean in keys]}
    for side, s in SIDES:
        attack[f"femur1_{side}"] = [(fr, None, (*lift_axis(0, s, fl), s * fwd)) for fr, fl, _, fwd, _ in keys]
        attack[f"tibia1_{side}"] = [(fr, None, (*lift_axis(0, s, tl), 0)) for fr, _, tl, _, _ in keys]
        attack[f"femur2_{side}"] = [(fr, None, (*lift_axis(1, s, fl * 0.25), 0)) for fr, fl, _, _, _ in keys]
    return {"Attack": attack, "Idle": idle, "Walk": walk}
