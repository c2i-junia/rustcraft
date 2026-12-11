"""Draws the 16x16 textures of the parts of the space ships (docs/rfcs/space-living.md, 5.2):
the rocket nozzle, the maneuvering thruster, the ergol tank, the cockpit, the magnetic landing gear, the parachute and the
still, and the icon of the ergol, in the style of the vehicle parts (generate_vehicle_parts.py,
whose palettes and helpers it takes): crisp pixels, a few shades per texture, lit from the
top-left. Deterministic (fixed seeds).

Requirements: Pillow.
Usage (from the repository root): just assetgen run space_ship_parts
"""

import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from generate_vehicle_parts import (  # noqa: E402
    BRASS,
    CANVAS,
    COPPER,
    DARK_IRON,
    IRON,
    OUT,
    Tex,
    disc,
    hx,
    ring_shaded,
)

ITEMS = OUT.parent / "items"

# The suit of the Anciens: white and orange (docs/rfcs/space-living.md, 2)
WHITE = [hx(c) for c in ("8d8f93", "b4b7bb", "d2d4d6", "e6e7e8", "f6f6f4")]
ORANGE = [hx(c) for c in ("7a2e0c", "b1440f", "e2621a", "f58a2e", "ffb35c")]
GLASS = [hx(c) for c in ("1d3747", "2b5068", "3f7190", "6aa3c3", "b9e2f2")]
ERGOL = [hx(c) for c in ("4a1d63", "6d2a8f", "9440b8", "bd6be0", "e3a8f5")]


def plate(pal, seed, base=2):
    """A riveted metal plate of `pal`, bevelled, speckled."""
    t = Tex(pal[base])
    t.bevel(0, 0, 15, 15, base, pal)
    t.noise(base, pal, seed, 0.15)
    for (x, y) in ((1, 1), (14, 1), (1, 14), (14, 14)):
        t.set(x, y, pal[-1])
        t.set(x + (1 if x < 8 else -1), y + (1 if y < 8 else -1), pal[0])
    return t


# --- Rocket nozzle ---------------------------------------------------------
def nozzle_side():
    t = plate(DARK_IRON, 3, 2)
    # a bell widening toward the bottom of the side, the nozzle's way
    for y in range(2, 15):
        half = 3 + (y - 2) * 0.4
        for x in range(16):
            d = abs(x - 7.5)
            if d <= half:
                lit = (7.5 - x) / (half + 1e-6)
                t.set(x, y, COPPER[3 if lit > 0.4 else 2 if lit > -0.3 else 1])
    for x in range(16):
        t.set(x, 14, COPPER[0])
    t.rect(5, 0, 10, 1, IRON[3])
    return t


def nozzle_front():
    t = plate(DARK_IRON, 5, 1)
    ring_shaded(t, 7.5, 7.5, 7.4, 5.6, COPPER)
    disc(t, 7.5, 7.5, 5.5, DARK_IRON[0])
    ring_shaded(t, 7.5, 7.5, 3.6, 2.6, ORANGE)
    disc(t, 7.5, 7.5, 1.4, ORANGE[4])
    return t


# --- Maneuvering thruster --------------------------------------------------
def maneuvering_side():
    t = plate(WHITE, 29, 2)
    t.rect(1, 1, 14, 2, ORANGE[2])  # the valves' band, on the hull's side
    t.rect(1, 1, 14, 1, ORANGE[3])
    for left in (2, 9):  # two small bells open toward the bottom
        for y in range(8, 15):
            widen = (y - 8) // 3
            for x in range(left + 1 - min(widen, 1), left + 4 + min(widen, 1)):
                lit = x - left
                t.set(x, y, DARK_IRON[4 if lit < 1 else 3 if lit < 3 else 1])
        t.rect(left + 1, 6, left + 3, 7, COPPER[2])
        t.rect(left, 14, left + 4, 14, DARK_IRON[0])
    return t


def maneuvering_front():
    t = plate(WHITE, 31, 2)
    for x in (4.0, 11.0):  # four small bells
        for y in (4.0, 11.0):
            ring_shaded(t, x, y, 3.2, 2.1, IRON)
            disc(t, x, y, 2.0, DARK_IRON[0])
            t.set(int(x), int(y), GLASS[4])
    t.rect(7, 6, 8, 9, ORANGE[2])
    t.rect(6, 7, 9, 8, ORANGE[3])
    return t


# --- Ergol tank ------------------------------------------------------------
def tank_side():
    t = plate(WHITE, 7, 2)
    for y in range(3, 13):  # the gauge
        for x in range(6, 10):
            t.set(x, y, ERGOL[2 if x < 8 else 1] if y > 5 else GLASS[1])
    t.rect(5, 2, 10, 2, IRON[2])
    t.rect(5, 13, 10, 13, IRON[1])
    for x in range(16):  # orange bands
        t.set(x, 1 if x % 15 else 2, ORANGE[3])
        t.set(x, 14 if x % 15 else 13, ORANGE[1])
    return t


def tank_top():
    t = plate(WHITE, 9, 2)
    ring_shaded(t, 7.5, 7.5, 5.5, 4.2, IRON)
    disc(t, 7.5, 7.5, 4.1, ORANGE[2])
    disc(t, 7.0, 7.0, 2.0, ORANGE[3])
    t.set(7, 7, ORANGE[4])
    return t


# --- Cockpit ---------------------------------------------------------------
def cockpit():
    t = plate(WHITE, 11, 2)
    # the canopy's window, lit from the top-left
    for y in range(2, 10):
        for x in range(2, 14):
            lit = (14 - x) + (10 - y)
            t.set(x, y, GLASS[4] if lit > 16 and (x + y) % 5 == 0 else GLASS[3] if lit > 12 else GLASS[2])
    t.rect(2, 10, 13, 10, WHITE[0])
    # the panel: a few lights under the window
    t.rect(2, 11, 13, 14, DARK_IRON[1])
    for x, c in ((4, ORANGE[4]), (7, hx("6fe37a")), (10, ORANGE[3]), (12, GLASS[4])):
        t.set(x, 12, c)
    for x in range(3, 13):
        t.set(x, 14, DARK_IRON[0] if x % 2 else DARK_IRON[2])
    return t


# --- Magnetic landing gear -------------------------------------------------
def landing_gear():
    t = plate(IRON, 13, 2)
    # a strut down the middle to a magnetic foot
    t.rect(6, 0, 9, 9, IRON[1])
    t.rect(7, 0, 8, 9, IRON[4])
    t.rect(2, 10, 13, 14, hx("b3261e"))
    t.rect(2, 10, 13, 10, hx("e0473a"))
    t.rect(2, 14, 13, 14, hx("6f1712"))
    for x in (2, 3, 12, 13):  # the poles of the magnet, bare iron
        for y in range(11, 15):
            t.set(x, y, IRON[3] if y < 13 else IRON[2])
    return t


# --- Parachute -------------------------------------------------------------
def parachute():
    t = Tex(ORANGE[2])
    r = random.Random(17)
    for y in range(16):
        for x in range(16):
            seam = (x // 4) % 2 == 0
            pal = ORANGE if seam else WHITE
            t.set(x, y, pal[3] if r.random() < 0.7 else pal[2])
    for i in range(16):  # the pack's iron frame
        t.set(i, 0, IRON[4])
        t.set(0, i, IRON[4])
        t.set(i, 15, IRON[1])
        t.set(15, i, IRON[1])
    # the folded canopy's cords
    for x in (3, 7, 11):
        for y in range(4, 15, 3):
            t.set(x, y, CANVAS[0])
    return t


# --- Still -----------------------------------------------------------------
def still_side():
    t = plate(DARK_IRON, 19, 2)
    for y in range(16):
        for x in range(16):
            if (x + 2 * y) % 7 == 0:
                t.set(x, y, DARK_IRON[1])
    # the copper coil
    for k in range(4):
        y = 3 + k * 3
        for x in range(3, 13):
            t.set(x, y, COPPER[3] if x < 8 else COPPER[2])
            t.set(x, y + 1, COPPER[1])
    t.rect(12, 3, 13, 13, COPPER[2])
    return t


def still_front():
    t = still_side()
    # the window of its boiler, the ergol glowing in it
    t.rect(4, 5, 11, 12, DARK_IRON[0])
    for y in range(6, 12):
        for x in range(5, 11):
            t.set(x, y, ERGOL[3] if y > 8 else ERGOL[1])
    t.rect(4, 5, 11, 5, BRASS[3])
    t.rect(4, 12, 11, 12, BRASS[1])
    return t


def still_top():
    t = plate(DARK_IRON, 23, 1)
    ring_shaded(t, 7.5, 7.5, 7.0, 5.4, COPPER)
    disc(t, 7.5, 7.5, 5.3, DARK_IRON[0])
    disc(t, 7.5, 7.5, 2.2, BRASS[3])
    t.set(7, 7, BRASS[4])
    return t


# --- Ergol (item) ----------------------------------------------------------
def ergol():
    t = Tex()
    # a flask of violet ergol
    for y in range(5, 15):
        for x in range(3, 13):
            d = math.hypot(x - 7.5, (y - 10) * 1.1)
            if d <= 5.2:
                lit = (7.5 - x) + (10 - y)
                t.set(x, y, ERGOL[4] if lit > 5 else ERGOL[3] if lit > 1 else ERGOL[2] if lit > -3 else ERGOL[1])
                if d > 4.4:
                    t.set(x, y, GLASS[3] if lit > 0 else GLASS[1])
    t.rect(6, 1, 9, 5, GLASS[3])
    t.rect(7, 1, 8, 4, GLASS[4])
    t.rect(5, 0, 10, 1, COPPER[2])
    return t


BLOCKS = {
    "RocketNozzle.png": nozzle_side,
    "RocketNozzleFront.png": nozzle_front,
    "ManeuveringThruster.png": maneuvering_side,
    "ManeuveringThrusterFront.png": maneuvering_front,
    "ErgolTank.png": tank_side,
    "ErgolTankTop.png": tank_top,
    "VehicleCockpit.png": cockpit,
    "LandingGear.png": landing_gear,
    "VehicleParachute.png": parachute,
    "Still.png": still_side,
    "StillFront.png": still_front,
    "StillTop.png": still_top,
}

ITEM_ICONS = {
    "Ergol.png": ergol,
}


def main():
    for name, draw in BLOCKS.items():
        draw().save(name)
        print("wrote", name)
    for name, draw in ITEM_ICONS.items():
        t = draw()
        t.save(name)
        (OUT / name).replace(ITEMS / name)
        print("wrote items/" + name)


if __name__ == "__main__":
    main()
