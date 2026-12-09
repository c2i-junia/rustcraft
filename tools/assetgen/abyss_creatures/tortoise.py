"""The Garden Tortoise (AbyssTortoise) of the Green Deep: a slow giant about 6 blocks long whose
domed shell of dark umber plates, seamed with moss, carries a small garden on its back: grass,
glowcaps glowing cyan, a tuft of pink deep blossom and a young leaning tree of pale silver bark.
Thick pillar legs, a heavy head with a hooked beak and small amber eyes. Voxel 1/6."""

import math

import numpy as np

VS = 1 / 6
SHELL = np.array([-0.3, 0.0, 0.92])  # the centre of the shell's dome, at the bottom of its rim
RADII = np.array([2.05, 1.6, 1.72])  # its half length, half width and height
NECK = (1.35, 0.0, 1.2)
HEAD = (2.18, 0.0, 1.55)
LEGS = {"FL": (0.95, 1), "FR": (0.95, -1), "BL": (-1.45, 1), "BR": (-1.45, -1)}  # x, side


def _sculpting():
    """`Sculpt` and `shades` of the generator, imported when a tortoise is built (the generator
    imports this module)."""
    import generate_abyss_creatures as gen
    return gen.Sculpt, gen.shades


def shell_top(x, y):
    """The height of the dome over (x, y) (its rim's where it is outside)."""
    u = ((np.asarray(x) - SHELL[0]) / RADII[0]) ** 2 + ((np.asarray(y) - SHELL[1]) / RADII[1]) ** 2
    return SHELL[2] + RADII[2] * np.sqrt(np.clip(1 - u, 0, 1))


def unit(v):
    v = np.asarray(v, float)
    return v / np.linalg.norm(v)


def tortoise():
    Sculpt, shades = _sculpting()
    sc = Sculpt((-3.0, -2.1, 0.0), (3.2, 2.1, 4.9), VS, 31)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z

    umber = [shades("#4f3423", 0.05), shades("#603f28", 0.05), shades("#71492d", 0.05)]
    areola, rim, seam_dark = shades("#9a7144", 0.05), shades("#57392a", 0.06), shades("#2e1f16", 0.05)
    moss = shades("#5c8c36", 0.1)
    grass = shades("#6ea83f", 0.1, 4)
    blade = shades("#86c450", 0.1)
    skin, skin_dark = shades("#8e8060", 0.07, 4), shades("#6a5e44", 0.06)
    belly = shades("#c4ac80", 0.05)
    beak, nail = shades("#33302c", 0.05), shades("#d8ccae", 0.04)
    eye = "*#ffb02e"
    cap, gill, stem = shades("*#4ff0e2", 0.06), "*#2aa6b4", shades("#dcebe2", 0.03)
    blossom, blossom_light = shades("#f2649f", 0.08), shades("#ff9cc6", 0.06)
    leafstem = shades("#3e7434", 0.06)
    bark, bark_dark = shades("#d6d4cb", 0.04), shades("#a9a69c", 0.04)
    leaf, leaf_light = shades("#8cc48a", 0.08, 4), shades("#bfe3a8", 0.05)

    top = float(shell_top(SHELL[0], 0))
    sc.part("body", SHELL)
    sc.part("garden", (SHELL[0], 0, top), "body")
    tree_base = np.array([-0.85, 0.42, 0.0])
    tree_base[2] = float(shell_top(tree_base[0], tree_base[1])) - 0.1
    sc.part("tree", tree_base, "body")
    sc.part("neck", NECK, "body")
    sc.part("head", HEAD, "neck")
    sc.part("tail", (-2.1, 0, 1.0), "body")
    for name, (x, s) in LEGS.items():
        sc.part(f"leg_{name}", (x, s * 1.15, 1.25), "body")

    # ---------------------------------------------------------------- the garden
    # the tree: a young trunk leaning back and to the left, one branch, a light crown
    lean = [tree_base, tree_base + (-0.15, 0.2, 0.65), tree_base + (-0.4, 0.55, 1.25), tree_base + (-0.55, 0.85, 1.6)]
    sc.put("tree", sc.tube(lean[:3], [0.2, 0.14, 0.1]) & (((X * 6).astype(int) + (Z * 3).astype(int)) % 5 == 0), bark_dark)
    sc.put("tree", sc.tube(lean, [0.2, 0.14, 0.1, 0.07]), bark)
    branch = lean[1] + (0.05, -0.05, 0.25)
    sc.put("tree", sc.tube([branch, branch + (0.35, -0.2, 0.55), branch + (0.45, -0.35, 0.85)], [0.08, 0.07, 0.05]), bark)
    crowns = [(lean[3] + (0.0, 0.05, 0.15), (0.7, 0.62, 0.4)), (lean[2] + (-0.3, 0.25, 0.2), (0.45, 0.42, 0.3)),
              (branch + (0.45, -0.35, 0.95), (0.48, 0.45, 0.32)), (lean[3] + (0.4, -0.3, 0.3), (0.42, 0.4, 0.28))]
    crown = np.zeros(M.shape, bool)
    for c, r in crowns:
        crown |= M.ellipsoid(c, r)
    ragged = sc.rng.random(M.shape) < 0.82
    lit = Z > lean[3][2] + 0.2
    sc.put("tree", crown & ragged & lit & (sc.rng.random(M.shape) < 0.5), leaf_light)
    sc.put("tree", crown & ragged, leaf)

    # three glowcaps on pale stems, the biggest near the front
    for (x, y, tall, r) in ((0.45, -0.55, 0.55, 0.3), (0.85, -0.05, 0.32, 0.19), (-0.15, -0.85, 0.4, 0.22)):
        z0 = float(shell_top(x, y)) - 0.1
        head = np.array([x, y, z0 + tall])
        sc.put("garden", M.ellipsoid(head + (0, 0, -0.02), (r, r, r * 0.62)) & (Z >= head[2]), cap)
        sc.put("garden", M.ellipsoid(head, (r * 0.95, r * 0.95, 0.2)) & (Z < head[2]) & (Z > head[2] - 0.12), gill)
        sc.put("garden", sc.capsule((x, y, z0), head, 0.07 + r * 0.15, 0.06 + r * 0.1), stem)
    # a tuft of deep blossom: little pink heads on short dark stems
    bx, by = 0.3, 0.62
    bz = float(shell_top(bx, by)) - 0.1
    rng = np.random.default_rng(5)
    for k in range(12):
        a = 2 * math.pi * k / 12 + rng.uniform(-0.3, 0.3)
        d = rng.uniform(0.05, 0.4)
        tip = np.array([bx + d * math.cos(a), by + d * math.sin(a), bz + rng.uniform(0.3, 0.65)])
        sc.put("garden", M.ellipsoid(tip, (0.16, 0.16, 0.13)) & (Z > tip[2]), blossom_light)
        sc.put("garden", M.ellipsoid(tip, (0.17, 0.17, 0.14)), blossom)
        sc.put("garden", sc.capsule((bx + d * 0.4 * math.cos(a), by + d * 0.4 * math.sin(a), bz), tip, 0.05), leafstem)

    # grass blades over the meadow on top
    dx, dy = (X - SHELL[0]) / RADII[0], (Y - SHELL[1]) / RADII[1]
    zt = shell_top(X, Y)
    ang = np.arctan2(dy, dx)
    rho = np.hypot(dx, dy)
    meadow = rho < 0.5 + 0.07 * np.sin(5 * ang + 1) + 0.05 * np.sin(9 * ang + 2)
    # a blade is a column of one to three voxels standing on the shell
    column = sc.rng.random(M.shape[:2])[:, :, None]
    bladed = meadow & (rho < 0.45) & (column < 0.2)
    sc.put("body", bladed & (Z > zt) & (Z < zt + VS * (1 + 10 * column)), blade)

    # ---------------------------------------------------------------- the shell
    dome = (dx ** 2 + dy ** 2 + ((Z - SHELL[2]) / RADII[2]) ** 2 <= 1) & (Z >= SHELL[2] - 0.12)
    n = np.stack([dx, dy, (Z - SHELL[2]) / RADII[2]], -1)
    n /= np.maximum(np.linalg.norm(n, axis=-1, keepdims=True), 1e-6)
    # the scutes: a row of five along the spine, four on each flank, a ring of plates at the rim
    centres = [unit((math.sin(math.radians(t)), 0, math.cos(math.radians(t)))) for t in (-62, -30, 0, 30, 60)]
    for s in (1, -1):
        for t in (-48, -12, 24, 56):
            tt = math.radians(t)
            centres.append(unit((math.sin(tt) * 0.8, s * 0.95, math.cos(tt) * 0.55)))
    C = np.array(centres)
    dots = np.tensordot(n, C, axes=([3], [1]))
    order = np.sort(dots, axis=-1)
    gap = np.arccos(np.clip(order[..., -2], -1, 1)) - np.arccos(np.clip(order[..., -1], -1, 1))
    dist = np.arccos(np.clip(order[..., -1], -1, 1))
    marginal = n[..., 2] < 0.36
    az = np.arctan2(n[..., 1], n[..., 0])
    seg = (az / (2 * math.pi) * 24) % 1.0
    seam = np.where(marginal, (np.minimum(seg, 1 - seg) < 0.1) | (n[..., 2] > 0.3), gap < 0.11)
    # the lowest edge of the rim flares a little
    flare = M.ellipsoid((SHELL[0], 0, SHELL[2] + 0.02), (RADII[0] + 0.12, RADII[1] + 0.12, 0.2)) & (Z >= SHELL[2] - 0.1)
    shell = dome | flare
    sc.put("body", shell & meadow & (Z > zt - VS * 1.5), grass)
    creep = sc.rng.random(M.shape) < np.clip(1.6 - 2.2 * rho, 0.1, 0.9)
    sc.put("body", shell & seam & creep & ((Z - SHELL[2]) > 0.2), moss)
    sc.put("body", shell & seam, seam_dark)
    sc.put("body", shell & (marginal | flare), rim)
    sc.put("body", shell & (dist < 0.13), areola)
    ring = np.clip(2 - np.floor((dist - 0.13) / 0.11).astype(int), 0, 2)
    for k in range(3):
        sc.put("body", shell & (ring == k), umber[k])
    # the plastron under it, pale
    sc.put("body", M.ellipsoid((SHELL[0] + 0.1, 0, SHELL[2] - 0.05), (RADII[0] * 0.92, RADII[1] * 0.85, 0.2)), belly)
    # the soft body inside the rim, seen between the legs
    sc.put("body", M.ellipsoid((SHELL[0] + 0.1, 0, SHELL[2] + 0.15), (RADII[0] * 0.85, RADII[1] * 0.82, 0.4)), skin_dark)

    # ---------------------------------------------------------------- head, neck and tail
    hx, hy, hz = HEAD
    snout = np.array([hx + 0.68, 0, hz - 0.05])
    for s in (1, -1):
        sc.put("head", M.ellipsoid((hx + 0.36, s * 0.29, hz + 0.14), (0.07, 0.07, 0.07)) | sc.capsule((hx + 0.36, s * 0.3, hz + 0.14), (hx + 0.36, s * 0.31, hz + 0.14), 0.05), eye)
        sc.put("head", sc.capsule((hx + 0.2, s * 0.28, hz + 0.3), (hx + 0.5, s * 0.22, hz + 0.26), 0.07), skin_dark)
    sc.put("head", M.ellipsoid(snout + (0.0, 0, 0.02), (0.24, 0.22, 0.2)) & (Z > snout[2] - 0.17), beak)
    sc.put("head", sc.capsule(snout + (0.12, 0, 0.0), snout + (0.2, 0, -0.16), 0.08), beak)
    sc.put("head", M.ellipsoid(snout + (-0.05, 0, -0.2), (0.22, 0.2, 0.1)), beak)
    head = M.ellipsoid((hx + 0.3, 0, hz + 0.05), (0.52, 0.38, 0.36))
    sc.put("head", head & (Z > hz + 0.22) & (((X * 6).astype(int) + (Y * 6).astype(int)) % 3 == 0), skin_dark)
    sc.put("head", head, skin)
    sc.put("head", sc.capsule((hx - 0.15, 0, hz), (hx + 0.2, 0, hz + 0.02), 0.33), skin)
    neck = sc.capsule((NECK[0] - 0.2, 0, NECK[2] - 0.05), (hx, 0, hz), 0.38, 0.32)
    sc.put("neck", neck & ((np.floor((X - NECK[0]) * 3.2).astype(int) % 2) == 0) & (Z > hz - 0.15), skin_dark)
    sc.put("neck", neck & (Z < np.interp(X, [NECK[0], hx], [NECK[2], hz]) - 0.18), belly)
    sc.put("neck", neck, skin)
    sc.put("tail", sc.capsule((-2.0, 0, 1.0), (-2.75, 0, 0.62), 0.22, 0.05), skin)

    # ---------------------------------------------------------------- the legs: pillars on round feet
    for name, (x, s) in LEGS.items():
        part = f"leg_{name}"
        foot = np.array([x + 0.05, s * 1.28, 0.2])
        for k, dy_ in enumerate((-0.2, 0.0, 0.2)):
            sc.put(part, M.ellipsoid(foot + (0.38, dy_, -0.1), (0.1, 0.08, 0.1)), nail)
        sc.put(part, M.ellipsoid(foot, (0.5, 0.47, 0.21)), skin_dark)
        pillar = sc.capsule((x, s * 1.12, 1.3), foot + (0, 0, 0.1), 0.4, 0.43)
        scales = ((np.floor(Z * 4.5).astype(int) + np.floor((X + Y) * 4.5).astype(int)) % 2 == 0)
        sc.put(part, pillar & scales, skin_dark)
        sc.put(part, pillar, skin)
    return sc


def clips():
    """Walk: a slow four-beat gait (back left, front left, back right, front right), the body
    rocking, the head bobbing, the garden swaying after it; Idle: the head lowers to graze, nibbles
    and rises, the garden swaying a little; Attack: the head lifts."""
    PI = math.pi
    L = 48  # 2 s a stride

    def leg(phase, amp=18):
        keys = []
        for fr in range(0, L + 1, 3):
            p = (fr / L - phase) % 1.0
            if p < 0.25:  # the swing: lifted and carried forward
                rot = amp * math.cos(PI * p / 0.25)
                lift = 1.5 * math.sin(PI * p / 0.25)
            else:  # the stance: the foot on the ground, pushed back
                rot = -amp + 2 * amp * (p - 0.25) / 0.75
                lift = 0.0
            keys.append((fr, (0, 0, lift), (rot, 0, 0)))
        return keys

    def wave(amp, axis, period=L, phase=0.0, frames=L, step=4, offset=0.0):
        out = []
        for fr in range(0, frames + 1, step):
            r = [0.0, 0.0, 0.0]
            r[axis] = offset + amp * math.sin(2 * PI * fr / period + phase)
            out.append((fr, None, tuple(r)))
        return out

    walk = {"leg_BL": leg(0.0), "leg_FL": leg(0.25), "leg_BR": leg(0.5), "leg_FR": leg(0.75),
            "body": [(fr, (0, 0, 0.5 * math.sin(4 * PI * fr / L)), (0, 2.0 * math.sin(2 * PI * fr / L), 0))
                     for fr in range(0, L + 1, 4)],
            "neck": wave(5, 0, period=L / 2), "head": wave(-4, 0, period=L / 2, phase=-0.8),
            "garden": wave(-2.5, 1, phase=-0.9), "tree": wave(-4.5, 1, phase=-1.4),
            "tail": wave(10, 2)}

    # grazing: down, three nibbles, up, and a look about
    I = 144
    idle = {"neck": [(0, None, (0, 0, 0)), (28, None, (40, 0, 0)), (100, None, (40, 0, 0)), (124, None, (0, 0, 0)),
                     (132, None, (0, 0, 8)), (I, None, (0, 0, 0))],
            "head": [(0, None, (0, 0, 0)), (28, None, (22, 0, 0))]
            + [(fr, None, (22 + (8 if k % 2 else 0), 0, 0)) for k, fr in enumerate(range(40, 100, 10))]
            + [(100, None, (22, 0, 0)), (124, None, (0, 0, 0)), (I, None, (0, 0, 0))],
            "body": [(0, None, (0, 0, 0)), (28, (0, 0, -0.5), (2.5, 0, 0)), (100, (0, 0, -0.5), (2.5, 0, 0)),
                     (124, None, (0, 0, 0)), (I, None, (0, 0, 0))],
            "garden": wave(2.0, 1, period=I / 2, frames=I, step=8), "tree": wave(3.0, 1, period=I / 2, phase=-1.0, frames=I, step=8),
            "tail": wave(6, 2, period=I / 3, frames=I, step=8)}

    # the head lifts sharply, a snap of the beak, and settles
    A = 36
    attack = {"neck": [(0, None, (0, 0, 0)), (8, None, (-32, 0, 0)), (20, None, (-30, 0, 0)), (A, None, (0, 0, 0))],
              "head": [(0, None, (0, 0, 0)), (8, None, (-14, 0, 0)), (12, None, (6, 0, 0)), (20, None, (-10, 0, 0)), (A, None, (0, 0, 0))],
              "body": [(0, None, (0, 0, 0)), (8, None, (-4, 0, 0)), (20, None, (-4, 0, 0)), (A, None, (0, 0, 0))],
              "tree": [(0, None, (0, 0, 0)), (10, None, (6, 0, 0)), (22, None, (-3, 0, 0)), (A, None, (0, 0, 0))]}
    return {"Attack": attack, "Idle": idle, "Walk": walk}
