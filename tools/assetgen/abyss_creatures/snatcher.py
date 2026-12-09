"""The Mist Snatcher (`AbyssSnatcher`): a ragged living mass of the Veil's grey-white fog, about
2.5 across, layered and lumpy, with two pale-cyan glowing eyes over a dark hollow and six trailing
tendrils about 4 long, each in three parts; voxel 1/8."""

import math

import numpy as np

PI = math.pi
VS = 1 / 8
N_TENDRILS = 6
CENTRE = 0.8  # the middle of its box (1.6 tall), where the mass is


def _lumps(M, seed, n=7, scale=1.0):
    """A smooth noise in [-1, 1] over the grid: a sum of waves of random directions."""
    rng = np.random.default_rng(seed)
    out = np.zeros(M.shape, np.float32)
    for _ in range(n):
        d = rng.standard_normal(3)
        d = d / np.linalg.norm(d) * rng.uniform(2.5, 5.0) * scale
        out += np.sin(M.X * d[0] + M.Y * d[1] + M.Z * d[2] + rng.uniform(0, 2 * PI))
    return out / n * 1.6


def _rim(ang, seed, amp=0.18, waves=(3, 5, 8, 13)):
    """A ragged rim about the middle: 1, give or take `amp`, by angle."""
    rng = np.random.default_rng(seed)
    out = 1.0
    for k in waves:
        out = out + amp / len(waves) * 2 * np.sin(k * ang + rng.uniform(0, 2 * PI)) * rng.uniform(0.5, 1.0)
    return out


def _tendril(k):
    """The rest path of tendril `k`: from a root under the mass, flaring out, down and back,
    with a wave of its own, its tip hooked."""
    rng = np.random.default_rng(100 + k)
    a = 2 * PI * (k + 0.5) / N_TENDRILS + rng.uniform(-0.2, 0.2)
    x0, y0 = 0.55 * math.cos(a), 0.6 * math.sin(a)
    length = rng.uniform(3.6, 4.4)
    ph, back, flare = rng.uniform(0, 2 * PI), rng.uniform(0.9, 1.8), rng.uniform(1.4, 2.4)
    hook = rng.choice([-1, 1]) * rng.uniform(0.2, 0.35)

    def at(t):
        u = t / length
        return (x0 * (1 + 0.4 * u) - back * u + 0.22 * math.sin(4.0 * u + ph),
                y0 * (1 + flare * u) + 0.2 * math.sin(3.1 * u + ph + 1) + hook * max(0.0, u - 0.8) * 5 * u,
                CENTRE - 0.45 - 0.84 * t + 0.3 * u * u)
    return at, length


def snatcher():
    from generate_abyss_creatures import Sculpt, shades

    sc = Sculpt((-3.0, -2.0, -3.0), (1.7, 2.0, 2.3), VS, 53)
    M = sc.M
    X, Y, Z = M.X, M.Y, M.Z - CENTRE

    top, mid = shades("#f2f4f5", 0.03, 2), shades("#dce1e5", 0.04, 2)
    low, deep = shades("#bcc4cc", 0.05, 2), shades("#99a3ae", 0.05, 2)
    hollow, eye, tip = shades("#323c48", 0.08), "*#46d6ee", "#a6d2da"

    sc.part("body", (0, 0, CENTRE))
    sc.part("crown", (0, 0, CENTRE + 0.3), "body")
    sc.part("shelf", (0, 0, CENTRE), "body")
    sc.part("skirt", (0, 0, CENTRE - 0.35), "body")

    patch = _lumps(M, 3, 6, 2.0) > 0  # where the fog is a shade lighter, in clumps

    def tone(mask):
        """Fog coloured by height, bright billows on top, greyer down to its blue-grey belly, each
        band a shade lighter in clumps (not voxel by voxel, so that flat faces still merge)."""
        out = []
        for band, (dark, light) in ((Z > 0.3, top), (Z > -0.12, mid), (Z > -0.5, low), (Z > -9, deep)):
            out += [(mask & band & patch, light), (mask & band, dark)]
        return out

    noise = _lumps(M, 1)
    # tears in clumps, in [0, 1]: a finer noise than the lumps
    fray = np.clip(0.5 + 0.5 * _lumps(M, 54, 9, 2.6), 0, 1)
    ang = np.arctan2(Y, X)

    # the core, and the face pushed out at its front
    core = ((X / 0.85) ** 2 + (Y / 0.75) ** 2 + (Z / 0.5) ** 2 + 0.2 * noise) <= 1.0
    core |= ((X - 0.55) / 0.42) ** 2 + (Y / 0.62) ** 2 + ((Z - 0.05) / 0.42) ** 2 <= 1.0
    # the face, on the core's front surface: two pale eyes, each in a dark socket, over a
    # hollow maw carved one voxel deep
    ahead = np.zeros_like(core)
    ahead[:-1] = core[1:]
    front = core & ~ahead
    eyes = np.zeros_like(core)
    sockets = np.zeros_like(core)
    for s in (1, -1):
        eyes |= front & (np.abs(Y - s * 0.3) < 0.13) & (np.abs(Z - 0.2) < 0.13)
        sockets |= front & (np.abs(Y - s * 0.32) < 0.2) & (np.abs(Z - 0.17) < 0.2)
    maw = front & (np.abs(Y) < 0.3) & (Z > -0.36) & (Z < -0.08)
    maw_in = np.zeros_like(core)
    maw_in[:-1] = maw[1:]
    sc.put("body", eyes, eye)
    sc.put("body", (sockets | maw_in) & ~maw, hollow)
    for mask, colour in tone(core & ~maw):
        sc.put("body", mask, colour)
    clear = (X > 0.45) & (np.abs(Y) < 0.62) & (Z < 0.42)  # the face stays clear of fog

    # the crown: billows piled over its head and back, smaller towards the back
    rng = np.random.default_rng(5)
    crown = np.zeros(M.shape, bool)
    for _ in range(12):
        x = rng.uniform(-0.95, 0.5)
        r = rng.uniform(0.24, 0.48) * (0.75 + 0.25 * (x + 0.95) / 1.45)
        c = (x, rng.uniform(-0.75, 0.75), CENTRE + rng.uniform(0.28, 0.55) + 0.12 * (x > -0.2))
        crown |= M.ellipsoid(c, (r * 1.3, r, r * 0.85))
    crown &= (noise + 0.6 * fray) > -0.35
    # the strata: sheets of fog streaming back from it as it flies, at three heights, ragged at
    # the edges, tapering and tattered towards their ends
    shelf = np.zeros(M.shape, bool)
    for z0, half, back, rise, thick, seed in ((0.32, 1.05, -2.1, 0.25, 0.2, 11), (0.02, 1.45, -2.5, 0.2, 0.26, 12),
                                              (-0.26, 1.0, -1.9, 0.1, 0.18, 13)):
        front_x = 0.35
        u = np.clip((front_x - X) / (front_x - back), 0, 1)  # 0 at the front, 1 at the end
        w = half * np.sqrt(np.clip(1 - u, 0, 1)) * (1 + 0.25 * _lumps(M, seed, 5, 1.5))
        w = np.where(X > 0, half * np.sqrt(np.clip(1 - (X / 0.75) ** 2, 0, 1)), w)  # rounded at the front
        zc = z0 + rise * u + 0.06 * np.sin(X * 4 + seed)
        sheet = (X > back) & (X < 0.75) & (np.abs(Y) < w) & (np.abs(Z - zc) < thick * (1 - 0.5 * u) / 2 + 0.04 * noise)
        shelf |= sheet & (fray > 0.65 * u ** 1.5)
    # the skirt: a narrower sheet under it, hanging in tatters
    rim2 = _rim(ang, 9, amp=0.25)
    drip = 0.15 + 0.3 * np.clip(np.sin(ang * 7 + 0.8) * np.sin(ang * 4 + 2.1), 0, 1)
    rr = np.hypot(X / 0.95, Y / 0.9)
    skirt = (rr <= rim2) & (Z <= -0.18) & (Z > -0.42 - drip * (rr > 0.5)) & (noise + 0.5 * fray > -0.5)
    # loose wisps torn off behind and puffs adrift
    wisps = np.zeros(M.shape, bool)
    for k in range(6):
        r = np.random.default_rng(70 + k)
        a = r.uniform(PI * 0.6, PI * 1.4)
        p0 = np.array([math.cos(a) * 1.0, math.sin(a) * 1.0, CENTRE + r.uniform(-0.2, 0.4)])
        p1 = p0 + np.array([-r.uniform(0.9, 1.6), math.sin(a) * r.uniform(0.2, 0.5), r.uniform(0.0, 0.3)])
        wisps |= sc.capsule(p0, p1, r.uniform(0.15, 0.22), r.uniform(0.07, 0.1))
    for k in range(5):
        r = np.random.default_rng(90 + k)
        a = r.uniform(0, 2 * PI)
        c = (math.cos(a) * 1.3 - 0.9, math.sin(a) * 1.4, CENTRE + r.uniform(-0.1, 0.55))
        wisps |= M.ellipsoid(c, (0.14, 0.12, 0.1))
    for mask, colour in tone(crown & ~clear):
        sc.put("crown", mask, colour)
    for mask, colour in tone((shelf | wisps) & ~clear):
        sc.put("shelf", mask, colour)
    for mask, colour in tone(skirt & ~clear):
        sc.put("skirt", mask, colour)

    # the tendrils, each in three parts hanging from one another, pale, fraying to a thread,
    # their tips a pale blue
    for k in range(N_TENDRILS):
        at, length = _tendril(k)
        ts = np.linspace(0, length, 25)
        pts = [np.array(at(t)) for t in ts]
        rad = np.interp(ts / length, [0, 0.15, 0.55, 1], [0.22, 0.15, 0.1, 0.06])
        names = []
        for j, (t0, t1) in enumerate(((0, 8), (8, 16), (16, 24))):
            names.append(sc.part(f"tendril{k}_{j + 1}", pts[t0], names[-1] if names else "body"))
        for j, (t0, t1) in enumerate(((0, 8), (8, 16), (16, 24))):
            seg = sc.tube(pts[t0:t1 + 1], rad[t0:t1 + 1])
            if j == 2:
                sc.put(names[j], sc.capsule(pts[-1], pts[-2], 0.08), tip)
            sc.put(names[j], seg & (fray < 0.35), deep)
            sc.put(names[j], seg, (mid, low, low)[j])
    return sc


def tendril_keys(k, L, amp, speed=1, curl=None):
    """A wave travelling down tendril `k`, `speed` waves per clip of `L` frames: each part swings
    (about X, back and forth, and about Z, sideways) a little later and further than the one
    above it. `curl`, when given, adds (frame, [three X angles]) keys bent forward."""
    ph = 2 * PI * k / N_TENDRILS
    out = {}
    for j in range(3):
        keys = []
        for fr in range(0, L + 1, max(1, L // 12)):
            w = 2 * PI * speed * fr / L + ph - 1.1 * j
            rx, rz = amp * (1 + 0.5 * j) * math.sin(w), amp * 0.7 * (1 + 0.4 * j) * math.cos(w + 0.6)
            if curl:
                c = np.interp(fr, [f for f, _ in curl], [cs[j] for _, cs in curl])
                rx += c
            keys.append((fr, None, (rx, 0, rz)))
        out[f"tendril{k}_{j + 1}"] = keys
    return out


def clips_snatcher():
    """Walk: the tendrils trail and undulate, a wave running down each, the fog churning; Idle:
    the mass breathes (its billows swell and settle out of step), the tendrils sway slowly;
    Attack: the tendrils swing forward and curl, closing under the mass, and let go."""
    def billows(L, amp):
        """The fog's layers swelling and settling out of step: the crown rolls and widens while
        the shelf draws in, then the other way."""
        q = L // 4
        rest = (0, 0, 0)
        swell = ((0, 3 * amp, 4 * amp), (1 + 0.07 * amp, 1 + 0.07 * amp, 1 - 0.05 * amp))
        settle = ((0, -2 * amp, -3 * amp), (1 - 0.04 * amp, 1 - 0.04 * amp, 1 + 0.06 * amp))
        settle_shelf = (settle[0], (settle[1][0], settle[1][1], 1 + 0.05 * amp))
        return {
            "body": [(0, rest, None), (2 * q, (0, 0, 0.8 * amp), None), (L, rest, None)],
            "crown": [(0, None, rest, (1, 1, 1)), (q, None, *swell), (3 * q, None, *settle), (L, None, rest, (1, 1, 1))],
            "shelf": [(0, None, rest, (1, 1, 1)), (q, None, *settle_shelf), (3 * q, None, *swell),
                      (L, None, rest, (1, 1, 1))],
            "skirt": [(0, None, None, (1, 1, 1)), (2 * q, None, (0, 0, 6 * amp), (1 + 0.05 * amp, 1 + 0.05 * amp, 1 + 0.12 * amp)),
                      (L, None, None, (1, 1, 1))],
        }

    walk = billows(48, 1.0)
    for k in range(N_TENDRILS):
        walk.update(tendril_keys(k, 48, 9))
    idle = billows(72, 1.4)
    for k in range(N_TENDRILS):
        idle.update(tendril_keys(k, 72, 5))

    # Attack, 1.25 s: the mass rears (5), the tendrils fling forward under it (12), curl and
    # close (18), hold (22), and fall back (30)
    A = 30
    attack = billows(A, 0.6)
    attack["body"] = [(0, None, None), (5, (0, 1.5, 1.0), (-8, 0, 0)), (12, (0, -2.5, -0.5), (10, 0, 0)),
                      (22, (0, -2.0, -0.5), (8, 0, 0)), (A, None, None)]
    for k in range(N_TENDRILS):
        attack.update(tendril_keys(k, A, 4, speed=2,
                                   curl=[(0, (0, 0, 0)), (5, (12, 10, 6)), (12, (-58, -28, -16)),
                                         (18, (-60, -62, -72)), (22, (-58, -64, -76)), (A, (0, 0, 0))]))
        # the side tendrils also close inwards, towards the middle
        y = math.sin(2 * PI * (k + 0.5) / N_TENDRILS)
        for j in range(3):
            keys = attack[f"tendril{k}_{j + 1}"]
            closing = lambda fr: np.interp(fr, [0, 12, 18, 22, A], [0, 0.4, 1, 1, 0])  # noqa: E731
            attack[f"tendril{k}_{j + 1}"] = [(fr, None, (r[0], r[1] - 18 * y * closing(fr) * (j + 1) / 2, r[2]))
                                             for fr, _, r in keys]
    return {"Attack": attack, "Idle": idle, "Walk": walk}
