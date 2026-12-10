"""Draws the 16x16 block textures of the vehicle parts (helm, propeller, wheel, wing, flap,
gyroscope) in the style of Pixel Perfection: crisp pixels, a few shades per texture, lit from the
top-left. Colours are taken from the existing OakPlanks, IronBlock and CopperBlock palettes.
Deterministic (fixed seed). The core, engine, thruster and balloon textures were drawn with the
concept art of the vehicles study (docs/rfcs/vehicles.md) and are kept as they are.

Requirements: Pillow.
Usage (from the repository root): just assetgen run vehicle_parts
"""

import math
import random
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "blocks"


def hx(s):
    return tuple(int(s[i:i + 2], 16) for i in (0, 2, 4)) + (255,)


# Palettes, darkest to lightest
OAK = [hx(c) for c in ("5e4b41", "6f5446", "785a48", "85634c", "8e694d", "997252")]
DARK_OAK = [hx(c) for c in ("2b2019", "372a21", "443428", "524033", "614c3c")]
IRON = [hx(c) for c in ("54514f", "6b635e", "847e77", "938e88", "afaca5", "c9c7c1")]
DARK_IRON = [hx(c) for c in ("22201f", "34302f", "4a4240", "5a4f4c", "705f59", "80726b")]
COPPER = [hx(c) for c in ("5c3520", "8c5432", "c97848", "d9814d", "f19056")]
BRASS = [hx(c) for c in ("4d3610", "7a5a1c", "a8801f", "d1a82e", "ecd05c")]
CANVAS = [hx(c) for c in ("b8a98a", "cdbf9f", "ddd0b2", "ebe0c6", "f6eed9")]
CLEAR = (0, 0, 0, 0)


class Tex:
    def __init__(self, fill=CLEAR):
        self.p = [[fill] * 16 for _ in range(16)]

    def set(self, x, y, c):
        if 0 <= x < 16 and 0 <= y < 16:
            self.p[y][x] = c

    def get(self, x, y):
        return self.p[y][x]

    def rect(self, x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.set(x, y, c)

    def bevel(self, x0, y0, x1, y1, base, pal):
        """Filled box lit from the top-left: light top/left edge, dark bottom/right edge."""
        self.rect(x0, y0, x1, y1, pal[base])
        for x in range(x0, x1 + 1):
            self.set(x, y0, pal[min(base + 1, len(pal) - 1)])
            self.set(x, y1, pal[max(base - 1, 0)])
        for y in range(y0, y1 + 1):
            self.set(x0, y, pal[min(base + 1, len(pal) - 1)])
            self.set(x1, y, pal[max(base - 1, 0)])

    def noise(self, pal_idx, pal, seed, amount=0.25):
        """Speckle: nudges some opaque pixels by one shade of the palette."""
        r = random.Random(seed)
        for y in range(16):
            for x in range(16):
                c = self.p[y][x]
                if c in pal and r.random() < amount:
                    i = pal.index(c) + r.choice((-1, 1))
                    self.p[y][x] = pal[max(0, min(len(pal) - 1, i))]

    def save(self, name):
        im = Image.new("RGBA", (16, 16))
        for y in range(16):
            for x in range(16):
                im.putpixel((x, y), self.p[y][x])
        im.save(OUT / name)
        return im


def disc(t, cx, cy, r, c, filled=True, inner=None):
    for y in range(16):
        for x in range(16):
            d = math.hypot(x - cx, y - cy)
            if (inner if inner is not None else -1) <= d <= r:
                t.set(x, y, c)


def ring_shaded(t, cx, cy, ro, ri, pal, rx=1.0, ry=1.0):
    """Ring (possibly squashed into an ellipse), lit from the top-left."""
    for y in range(16):
        for x in range(16):
            dx, dy = (x - cx) / rx, (y - cy) / ry
            d = math.hypot(dx, dy)
            if ri <= d <= ro:
                lit = (-dx - dy) / (d + 1e-6)  # +1 on the top-left of the ring
                i = 3 if lit > 0.5 else 2 if lit > -0.3 else 1
                t.set(x, y, pal[i + (1 if lit > 0.85 else 0)])


# --- Core ------------------------------------------------------------------
# --- Helm ------------------------------------------------------------------
def helm():
    t = Tex()
    for y in range(16):
        for x in range(16):
            t.set(x, y, DARK_OAK[2 + (1 if (y // 4) % 2 else 0) - (1 if (x * 5 + y) % 9 == 0 else 0)])
    for y in (3, 7, 11):  # plank seams
        for x in range(16):
            t.set(x, y, DARK_OAK[0])
    t.bevel(0, 0, 15, 15, 3, BRASS)
    t.rect(1, 1, 14, 14, DARK_OAK[2])
    for y in range(1, 15):
        for x in range(1, 15):
            t.set(x, y, DARK_OAK[1 if (y // 4) % 2 == 0 else 2])
    for y in (4, 8, 12):
        for x in range(1, 15):
            t.set(x, y, DARK_OAK[0])
    # Ship's wheel: brass rim, 8 spokes, handles
    cx = cy = 7.5
    disc(t, cx, cy, 5.6, BRASS[0])
    ring_shaded(t, cx, cy, 5.1, 3.8, BRASS)
    for k in range(8):
        a = k * math.pi / 4
        for s in range(2, 8):
            x, y = round(cx + math.cos(a) * s * 0.9), round(cy + math.sin(a) * s * 0.9)
            if s >= 6:
                t.set(x, y, BRASS[4] if k in (3, 4, 5) else BRASS[3])
            elif 3.8 > s:
                t.set(x, y, BRASS[2])
    disc(t, cx, cy, 1.7, BRASS[3])
    t.set(7, 7, BRASS[4])
    t.set(8, 8, BRASS[1])
    return t


# --- Engine ----------------------------------------------------------------
# --- Propeller -------------------------------------------------------------
def propeller():
    t = Tex()
    cx = cy = 7.5
    for k in range(3):
        a = math.radians(-90 + k * 120 + 12)
        ux, uy = math.cos(a), math.sin(a)
        for y in range(16):
            for x in range(16):
                dx, dy = x - cx, y - cy
                along = dx * ux + dy * uy
                perp = -dx * uy + dy * ux
                if 1.0 <= along <= 7.9:
                    w = 1.2 + 1.0 * min(1, (along - 1) / 3.5) - (1.0 if along > 7.0 else 0)
                    if abs(perp) <= w:
                        edge = abs(perp) > w - 0.8 or along > 7.2
                        i = 1 if edge else (5 if perp < 0 else 3)
                        if edge and (dx + dy) < 0:
                            i = 2
                        t.set(x, y, OAK[i])
    disc(t, cx, cy, 2.2, BRASS[1])
    disc(t, cx - 0.3, cy - 0.3, 1.6, BRASS[3])
    t.set(7, 7, BRASS[4])
    t.set(8, 8, BRASS[0])
    return t


# --- Wheel -----------------------------------------------------------------
def wheel():
    t = Tex()
    cx = cy = 7.5
    rubber = [hx(c) for c in ("0c0c0d", "171718", "232325", "313134")]
    disc(t, cx, cy, 7.9, rubber[0])
    for y in range(16):
        for x in range(16):
            d = math.hypot(x - cx, y - cy)
            if 5.2 <= d <= 7.6:
                lit = (cx - x) + (cy - y)
                t.set(x, y, rubber[3 if lit > 5 else 2 if lit > -3 else 1])
                if int(math.atan2(y - cy, x - cx) * 8 / math.pi) % 2 == 0 and d > 6.4:
                    t.set(x, y, rubber[1])  # tread
            elif d < 5.2:
                t.set(x, y, DARK_IRON[1])
    ring_shaded(t, cx, cy, 5.2, 4.4, IRON)
    for k in range(4):  # wooden spokes
        a = k * math.pi / 2
        for s in range(2, 6):
            for off in (-1.0, 0.0, 1.0):
                x = round(cx + math.cos(a) * s - math.sin(a) * off)
                y = round(cy + math.sin(a) * s + math.cos(a) * off)
                t.set(x, y, OAK[5] if off < 0 else OAK[3] if off == 0 else OAK[1])
    disc(t, cx, cy, 2.0, IRON[2])
    ring_shaded(t, cx, cy, 2.0, 0, IRON)
    t.set(7, 7, IRON[5])
    t.set(8, 8, IRON[0])
    return t


# --- Wing / flap -----------------------------------------------------------
def fabric(seed):
    t = Tex()
    r = random.Random(seed)
    for y in range(16):
        for x in range(16):
            t.set(x, y, CANVAS[3 if (x + y) % 2 == 0 else 2] if r.random() < 0.8 else CANVAS[r.choice((1, 4))])
    return t


def wing():
    t = fabric(11)
    for x in (0, 5, 10, 15):  # ribs
        for y in range(16):
            t.set(x, y, OAK[3] if x < 15 else OAK[1])
            if x not in (0, 15):
                t.set(x + 1, y, CANVAS[1])  # shadow on the fabric
    for y in (0, 15):  # spars
        for x in range(16):
            t.set(x, y, OAK[4] if y == 0 else OAK[1])
    for y in range(16):
        t.set(0, y, OAK[5])
    t.set(0, 0, OAK[5])
    return t


def flap():
    t = fabric(23)
    for y in (3, 4):  # red stripe
        pass
    for y in range(7, 11):
        for x in range(16):
            t.set(x, y, hx("c7381f") if y in (7, 8) else hx("e8561f") if y == 9 else hx("a22a18"))
    for x in (0, 7, 15):
        for y in range(3, 16):
            t.set(x, y, OAK[3] if x < 15 else OAK[1])
            if x == 7:
                t.set(x, y, OAK[2])
    # hinge: dark iron bar on top with brass pins
    t.rect(0, 0, 15, 2, IRON[1])
    for x in range(16):
        t.set(x, 0, IRON[4])
        t.set(x, 2, IRON[0])
    for x in (2, 6, 10, 14):
        t.set(x, 1, BRASS[4])
        t.set(x, 2, BRASS[1])
    t.set(0, 3, OAK[4])
    return t


# --- Balloon ---------------------------------------------------------------
# --- Thruster --------------------------------------------------------------
# --- Gyroscope -------------------------------------------------------------
def gyro_side():
    t = Tex(DARK_IRON[1])
    for y in range(16):
        for x in range(16):
            t.set(x, y, DARK_IRON[1] if (x + y) % 5 else DARK_IRON[0])
    ring_shaded(t, 7.5, 7.5, 7.4, 6.2, BRASS)
    ring_shaded(t, 7.5, 7.5, 6.6, 5.6, COPPER, rx=0.55, ry=1.0)  # tilted ring
    ring_shaded(t, 7.5, 7.5, 6.6, 5.6, BRASS, rx=1.0, ry=0.5)  # horizontal ring
    disc(t, 7.5, 7.5, 1.6, BRASS[3])
    t.set(7, 7, BRASS[4])
    t.set(8, 8, BRASS[1])
    # axle pins
    for (x, y) in ((7, 0), (8, 0), (7, 15), (8, 15), (0, 7), (15, 8)):
        t.set(x, y, BRASS[3])
    return t


def gyro_top():
    t = Tex(DARK_IRON[0])
    for y in range(16):
        for x in range(16):
            t.set(x, y, DARK_IRON[1] if (x + y) % 4 else DARK_IRON[0])
    ring_shaded(t, 7.5, 7.5, 7.5, 6.3, BRASS)
    ring_shaded(t, 7.5, 7.5, 5.3, 4.3, COPPER)
    disc(t, 7.5, 7.5, 3.6, DARK_IRON[0])
    for y in range(16):  # spinning disc with a spoke pattern
        for x in range(16):
            d = math.hypot(x - 7.5, y - 7.5)
            if d <= 3.0:
                ang = int(math.atan2(y - 7.5, x - 7.5) * 3 / math.pi) % 2
                t.set(x, y, IRON[4] if ang else IRON[2])
    disc(t, 7.5, 7.5, 1.0, BRASS[4])
    return t


TEXTURES = {
    "VehicleHelm.png": helm,
    "VehiclePropeller.png": propeller,
    "VehicleWheel.png": wheel,
    "VehicleWing.png": wing,
    "VehicleFlap.png": flap,
    "VehicleGyroscope.png": gyro_side,
    "VehicleGyroscopeTop.png": gyro_top,
}


def main():
    for name, draw in TEXTURES.items():
        draw().save(name)
        print("wrote", name)


if __name__ == "__main__":
    main()
