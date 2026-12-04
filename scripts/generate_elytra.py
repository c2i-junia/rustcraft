"""Draws the textures of the elytra, the wings the Ember Mother leaves: a membrane of charred
black-red, veined with ember, its leading edge glowing. Our own, the pack's elytra being a
grey insect's.

- items/Elytra.png: the icon, both wings folded in a V seen from behind, 16x16.
- armour/Elytra.png: the wings worn, 64x64: the box of a wing, 10x20x2 pixels, laid out from
  (22, 0) as a skin's (`client/src/player/armour.rs`), the rest transparent.

Usage: python3 scripts/generate_elytra.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_village_textures import write  # noqa: E402

GRAPHICS = Path(__file__).resolve().parent.parent / "data" / "graphics"

CLEAR = (0, 0, 0, 0)
OUTLINE = (24, 8, 8, 255)
MEMBRANE_DARK = (46, 14, 14, 255)
MEMBRANE = (74, 22, 18, 255)
MEMBRANE_LIGHT = (98, 32, 22, 255)
VEIN = (170, 58, 20, 255)
EDGE = (232, 120, 30, 255)
GLINT = (255, 206, 90, 255)


def membrane(x, y, width, height):
    """The colour of a pixel of a wing's face of `width` by `height`, (0, 0) at the top of its
    joint side: the leading edge along the top glows, the veins fan out from the joint, the
    membrane darkens toward the tip and its bottom edge is ragged."""
    if y == 0:
        return GLINT if x < 2 else EDGE
    if y == height - 1 and x % 2 == 1:
        return CLEAR
    # veins fanning out from the joint, at slopes of 1, 2 and 4 rows a column
    for slope in (1, 2, 4):
        if y == x * slope and y < height - 1:
            return VEIN
    shade = y / height
    if shade < 0.3:
        return MEMBRANE_LIGHT
    if shade < 0.7:
        return MEMBRANE
    return MEMBRANE_DARK


def wing_layer():
    size = 64
    pixels = [[CLEAR] * size for _ in range(size)]
    u, v = 22, 0
    w, h, d = 10, 20, 2

    def face(x0, y0, fw, fh, colour):
        for y in range(fh):
            for x in range(fw):
                pixels[y0 + y][x0 + x] = colour(x, y, fw, fh)

    # the two broad faces, the inner and the outer side of the wing
    face(u + d, v + d, w, h, membrane)
    face(u + 2 * d + w, v + d, w, h, membrane)
    # the thin edges: the leading one on top glows, the others are dark
    face(u, v + d, d, h, lambda x, y, fw, fh: EDGE if y < 2 else OUTLINE)
    face(u + d + w, v + d, d, h, lambda x, y, fw, fh: EDGE if y < 2 else OUTLINE)
    face(u + d, v, w, d, lambda x, y, fw, fh: EDGE)
    face(u + d + w, v, w, d, lambda x, y, fw, fh: OUTLINE)
    return pixels


def icon():
    size = 16
    pixels = [[CLEAR] * size for _ in range(size)]
    # The right wing, from the spine (column 8) outward: each row its span, widest at the top
    # where the shoulder is, tapering to the tip. The left wing is its mirror.
    spans = [0, 5, 6, 7, 7, 7, 7, 6, 6, 5, 5, 4, 4, 3, 2, 0]
    for y, span in enumerate(spans):
        for i in range(span):
            x = 8 + i
            if i == span - 1 or y == 1 or (y + 1 < size and i >= spans[y + 1]):
                colour = OUTLINE
            elif y == 2:
                colour = GLINT if i < 2 else EDGE
            elif i == 0:
                colour = OUTLINE
            elif y == i * 2 + 2 or y == i + 2:
                colour = VEIN
            elif y < 6:
                colour = MEMBRANE_LIGHT
            elif y < 10:
                colour = MEMBRANE
            else:
                colour = MEMBRANE_DARK
            pixels[y][x] = colour
            pixels[y][15 - x] = colour
    return pixels


def main():
    write(GRAPHICS / "base_textures" / "items" / "Elytra.png", icon())
    write(GRAPHICS / "armour" / "Elytra.png", wing_layer())


if __name__ == "__main__":
    main()
