"""Draws what living in space needs (docs/rfcs/space-living.md): the space suit, white and orange
as a suit of the Anciens (its four 16x16 icons and its 64x64 layer worn on the model of a
player, laid out as `generate_armour.py` lays the others), and its sounds: the soft alarm of a
bottle of air running low, and the hiss of a sealed room leaking.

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
    write_ogg("player/bottle_alarm", build_bottle_alarm)
    write_ogg("player/air_hiss", build_air_hiss)


if __name__ == "__main__":
    main()
