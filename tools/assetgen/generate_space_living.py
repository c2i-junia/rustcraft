"""Draws what living in space needs (docs/rfcs/space-living.md): the space suit, white and orange
as a suit of the Anciens (its four 16x16 icons and its 64x64 layer worn on the model of a
player, laid out as `generate_armour.py` lays the others), the faces of the blocks of the sealed
rooms in the same hull plates (the air generator, out and lit, the air pump and the respawn
beacon), and the sounds: the soft alarm of a bottle of air running low, and the hiss of a sealed
room leaking.

Every picture and sound is drawn here from shapes, palettes and noise of our own, with the
primitives of `generate_armour.py` and `generate_sounds.py`.

Requirements: numpy, scipy, and ffmpeg built with libvorbis.
Usage: python3 tools/assetgen/generate_space_living.py
"""

import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_armour import (  # noqa: E402
    CLEAR,
    FEET,
    HEAD,
    ITEMS,
    LEGS,
    ARMS,
    TORSO,
    WAIST,
    WORN,
    chest,
    grid,
    paint,
    rgba,
    sleeve,
    trousers,
    waist,
    write,
)
from generate_sounds import band, colored, env, finish, t_axis, write_ogg  # noqa: E402

# Outline, dark, base, light, highlight, the orange and its shade, the visor and its glint
PALETTE = {
    "o": "#262a33",
    "d": "#9ea6b2",
    "b": "#d6dbe2",
    "l": "#eef1f4",
    "h": "#ffffff",
    "t": "#ee7a1c",
    "T": "#a9500f",
    "v": "#22384f",
    "g": "#8cc4ea",
}

ICONS = {
    # A round helmet, its dark visor glinting, an orange band about its neck ring
    "SpaceHelmet": """
................
.....oooooo.....
....ollllhbo....
...olhllllbbo...
..olhovvvvobdo..
..olovgvvvvodo..
..olovvgvvvodo..
..olovvvvvvodo..
..oboovvvvoodo..
..obbboooobbdo..
..ottttttttTTo..
...oTTTTTTTTo...
....oooooooo....
................
................
................
""",
    # A padded chest, an orange stripe down its front, the air pack's straps on its shoulders
    "SpaceSuit": """
................
..ooo......ooo..
.olbbo.oo.obbdo.
olhlbbottobbbbdo
ollbbbotTobbbddo
obbbbblttlbbbbdo
.ooobllttlbbdoo.
...oblhttlbbdo..
...oblltTbbbdo..
...obbbttbbbdo..
...obbbttbbbdo..
...oddbTTbbddo..
...oooooooooooo.
................
................
................
""",
    # Padded legs, orange knee pads
    "SpaceTrousers": """
................
...oooooooooo...
...odddTTdddo...
...olbbttbbdo...
...olbbobbbdo...
...olbbobbbdo...
...ottoo.ottTo..
...oTTo..oTTTo..
...olbo..obbdo..
...olbo..obbdo..
...olbo..obbdo..
...oddo..oddoo..
...oooo..oooo...
................
................
................
""",
    # Heavy white boots with orange soles
    "SpaceBoots": """
................
................
................
................
................
...oooo..oooo...
...olbo..obdo...
...olbo..obdo...
...olbo..obdo...
..olbbo..obbdo..
.olhbbo..obbbdo.
.oddddo..oddddo.
.ottTTo..ottTTo.
.oooooo..oooooo.
................
................
""",
}


def icon(art):
    colours = {key: rgba(colour) for key, colour in PALETTE.items()}
    return [colours.get(c, CLEAR) for row in grid(art) for c in row]


def helmet(face, x, y, w, h):
    """The whole head in the helmet: a wide dark visor on its front, an orange band about its
    neck, a light on its top."""
    if face == "bottom":
        return None
    if face == "top":
        return "t" if (x, y) in ((3, 3), (4, 3), (3, 4), (4, 4)) else "l" if x < 4 else "b"
    if y == 7:
        return "T" if face == "front" else "t"
    if face == "front":
        if x in (0, 7) or y in (0, 6):
            return "b" if y < 6 else "d"
        if y == 1 and x in (2, 3):
            return "g"
        return "v"
    if face == "back":
        # the air pack's valve
        return "t" if x in (3, 4) and y in (3, 4) else "d" if x == w - 1 else "b"
    return "l" if y < 2 else "b" if y < 6 else "d"


def boot(face, x, y, w, h):
    if face == "top":
        return None
    if face == "bottom":
        return "T"
    if y < 6:
        return None
    if y == 6:
        return "t"
    if y == 11:
        return "T"
    return "l" if x == 0 else "b"


def layer():
    colours = {key: rgba(colour) for key, colour in PALETTE.items()}
    canvas = [CLEAR] * (64 * 64)
    paint(canvas, HEAD, colours, helmet)
    paint(canvas, TORSO, colours, chest)
    paint(canvas, WAIST, colours, waist)
    for boxes, style in ((ARMS, sleeve), (LEGS, trousers), (FEET, boot)):
        for box in boxes:
            paint(canvas, box, colours, style)
    return canvas


# --- blocks -----------------------------------------------------------------

BLOCKS = ITEMS.parent / "blocks"

# The hull plates: seam, shade, plate, light; the orange trim and its shade; the ice behind a
# window, dark, and the light of a lit window or beacon
HULL = {
    "s": "#5b626d",
    "d": "#9ea6b2",
    "b": "#c3c9d1",
    "l": "#dde1e6",
    "t": "#ee7a1c",
    "T": "#a9500f",
    "k": "#1c2430",
    "i": "#6f93ad",
    "I": "#a9cde4",
    "w": "#e8fbff",
    "c": "#7fe8ff",
}


def plate():
    """A hull plate: a light upper edge, a shaded lower one, a seam all round and rivets in its
    corners."""
    rows = []
    for y in range(16):
        row = []
        for x in range(16):
            if x in (0, 15) or y in (0, 15):
                row.append("s")
            elif y == 1 or x == 1:
                row.append("l")
            elif y == 14 or x == 14:
                row.append("d")
            elif (x, y) in ((2, 2), (13, 2), (2, 13), (13, 13)):
                row.append("d")
            else:
                row.append("b")
        rows.append(row)
    return rows


def stripe(rows, y0=6, y1=9):
    """An orange band across the plate, shaded on its lower row."""
    for y in range(y0, y1 + 1):
        for x in range(1, 15):
            rows[y][x] = "T" if y == y1 else "t"
    return rows


def window(rows, lit, x0=4, y0=4, x1=11, y1=11):
    """A square window framed in seam: the ice behind it dark, or white light when lit."""
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            edge = x in (x0, x1) or y in (y0, y1)
            if edge:
                rows[y][x] = "s"
            elif lit:
                rows[y][x] = "w" if (x + y) % 5 else "c"
            else:
                rows[y][x] = "I" if (x - y) % 4 == 0 else "i"
    return rows


def grille(rows, x0=3, y0=3, x1=12, y1=12):
    """A vent of dark slats."""
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            rows[y][x] = "k" if y % 2 else "d"
    return rows


def fan(rows, out):
    """A round fan in a dark frame; an orange arrow out of it on the front, into it behind."""
    for y in range(16):
        for x in range(16):
            r = ((x - 7.5) ** 2 + (y - 7.5) ** 2) ** 0.5
            if 5.0 <= r < 6.0:
                rows[y][x] = "s"
            elif r < 5.0:
                rows[y][x] = "k" if (x + y) % 3 else "d"
    tip = (7, 3) if out else (7, 11)
    for dy in range(3):
        for x in range(tip[0] - dy, tip[0] + dy + 2):
            y = tip[1] + dy if out else tip[1] - dy
            rows[y][x] = "t"
    return rows


def beacon(rows, top):
    """A glass lantern on the plate: its light at its heart."""
    for y in range(16):
        for x in range(16):
            r = ((x - 7.5) ** 2 + (y - 7.5) ** 2) ** 0.5
            if top and r < 4.5:
                rows[y][x] = "w" if r < 2.5 else "c"
            elif not top and 4 <= x <= 11 and 3 <= y <= 12:
                inner = 5 <= x <= 10 and 4 <= y <= 11
                rows[y][x] = ("w" if 6 <= x <= 9 and 6 <= y <= 9 else "c") if inner else "s"
    return rows


BLOCK_FACES = {
    "AirGenerator": lambda: stripe(plate()),
    "AirGeneratorTop": lambda: grille(plate()),
    "AirGeneratorFront": lambda: window(stripe(plate(), 13, 14), False),
    "AirGeneratorFrontLit": lambda: window(stripe(plate(), 13, 14), True),
    "AirPump": lambda: stripe(plate(), 2, 3),
    "AirPumpFront": lambda: fan(plate(), True),
    "AirPumpBack": lambda: fan(plate(), False),
    "RespawnBeacon": lambda: beacon(stripe(plate(), 13, 14), False),
    "RespawnBeaconTop": lambda: beacon(plate(), True),
}


def face(rows):
    colours = {key: rgba(colour) for key, colour in HULL.items()}
    return [colours[c] for row in rows for c in row]


# --- sounds -----------------------------------------------------------------


def build_bottle_alarm(rng):
    """The bottle of the suit running low: two soft falling notes of a small bell, once, like
    the chime of an instrument, not a siren."""
    d = 0.9
    t = t_axis(d)
    out = np.zeros_like(t)
    for start, freq in ((0.0, 1046.5), (0.28, 784.0)):
        shifted = np.clip(t - start, 0.0, None)
        tone = np.sin(2 * np.pi * freq * shifted) + 0.25 * np.sin(2 * np.pi * 2 * freq * shifted)
        decay = np.where(t >= start, np.exp(-shifted / 0.18) * np.clip(shifted / 0.004, 0, 1), 0.0)
        out += tone * decay
    return finish(out * 0.5, -24)


def build_air_hiss(rng):
    """A sealed room leaking through a breach: a rush of air that swells at once and dies over
    a second, bright and thin."""
    d = 1.4
    rush = band(colored(rng, d, 0.4), 1200, 9000, order=2)
    body = band(colored(rng, d, 1.0), 250, 1400, order=2) * 0.4
    return finish((rush + body) * env(d, 0.03, 0.4), -20)


def main():
    for name, art in ICONS.items():
        write(ITEMS / f"{name}.png", 16, icon(art))
    write(WORN / "Space.png", 64, layer())
    for name, draw in BLOCK_FACES.items():
        write(BLOCKS / f"{name}.png", 16, face(draw()))
    write_ogg("player/bottle_alarm", build_bottle_alarm)
    write_ogg("player/air_hiss", build_air_hiss)


if __name__ == "__main__":
    main()
