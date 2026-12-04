"""Draws the textures of the Ember Wings, the wings the Ember Mother leaves (item id `elytra`):
long feathers of ember, deep red-orange at the root, orange, then gold toward the tips, which
glow. Our own.

- items/Elytra.png: the icon, both wings spread in a V seen from behind, 16x16.
- armour/EmberWings.png: the feathers worn, 64x32: feather `k` of a wing is a box of
  `FEATHER_WIDTH` x `FEATHER_LENGTHS[k]` x 1 pixels laid out from (8 k, 0) as a skin's
  (`client/src/player/armour.rs`), the rest transparent. Feather 0 is the leading edge, the
  longest.
- armour/EmberWings_glow.png: the same layout, what glows of it (the material's emissive
  texture): the tips, bright, and the shafts, faint.
- hud/flap.png: a flap of the wings left, on the HUD (`client/src/ui/hud/wings.rs`), 9x9.

Usage: python3 scripts/generate_ember_wings.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_village_textures import write  # noqa: E402

GRAPHICS = Path(__file__).resolve().parent.parent / "data" / "graphics"

# Keep in step with `FEATHER_LENGTHS` and `FEATHER_WIDTH` in client/src/player/armour.rs
FEATHER_LENGTHS = [24, 22, 19, 16, 12]
FEATHER_WIDTH = 3

CLEAR = (0, 0, 0, 0)
OUTLINE = (52, 12, 6, 255)
ROOT = (120, 28, 10, 255)
EMBER = (196, 62, 14, 255)
ORANGE = (236, 118, 24, 255)
GOLD = (255, 190, 64, 255)
TIP = (255, 236, 150, 255)
SHAFT = (255, 150, 50, 255)
DARK = (0, 0, 0, 255)
GLOW_TIP = (255, 214, 120, 255)
GLOW_SHAFT = (110, 42, 8, 255)


def gradient(share):
    """The colour of a feather `share` of the way from its root to its tip."""
    stops = [(0.0, ROOT), (0.3, EMBER), (0.62, ORANGE), (0.88, GOLD), (1.0, TIP)]
    for (a, ca), (b, cb) in zip(stops, stops[1:]):
        if share <= b:
            t = (share - a) / (b - a)
            return tuple(round(x + (y - x) * t) for x, y in zip(ca, cb))
    return TIP


def feather(x, y, width, length, leading):
    """A pixel of a broad face of a feather, (0, 0) at its root on the side of the joint: the
    shaft down its middle, the gradient along it, a pointed tip, the leading feather's outer
    vane brighter."""
    tip_rows = length - y
    if tip_rows == 1 and x != width // 2:
        return CLEAR
    share = y / (length - 1)
    if x == width // 2 and tip_rows > 2:
        return SHAFT if share > 0.25 else EMBER
    colour = gradient(share)
    if leading and x == 0 and share > 0.2:
        colour = tuple(min(255, c + 30) for c in colour[:3]) + (255,)
    if tip_rows > 2 and (y // 3) % 2 == 1 and x != width // 2:
        # the barbs, a little darker every other band
        colour = tuple(round(c * 0.88) for c in colour[:3]) + (255,)
    return colour


def glow(x, y, width, length):
    """What glows of a pixel of a feather: its tip, its shaft toward the tip, nothing else."""
    tip_rows = length - y
    if tip_rows == 1 and x != width // 2:
        return CLEAR
    if tip_rows <= 3:
        return GLOW_TIP
    if x == width // 2 and y > length // 2:
        return GLOW_SHAFT
    return DARK


def layout(face_colour, edge_colour, end):
    """The feathers of a wing laid out as boxes of a skin: each its top, bottom, sides and the
    two broad faces. The top and the bottom are `end`: side by side in the texture, a bright
    bottom would bleed into the top in the mipmaps."""
    pixels = [[CLEAR] * 64 for _ in range(32)]
    w, d = FEATHER_WIDTH, 1
    for k, length in enumerate(FEATHER_LENGTHS):
        u, v = 8 * k, 0

        def face(x0, y0, fw, fh, colour):
            for y in range(fh):
                for x in range(fw):
                    pixels[y0 + y][x0 + x] = colour(x, y, fw, fh)

        face(u + d, v + d, w, length, lambda x, y, fw, fh: face_colour(x, y, fw, fh, k == 0))
        face(u + 2 * d + w, v + d, w, length, lambda x, y, fw, fh: face_colour(fw - 1 - x, y, fw, fh, k == 0))
        face(u, v + d, d, length, lambda x, y, fw, fh: edge_colour(y, fh))
        face(u + d + w, v + d, d, length, lambda x, y, fw, fh: edge_colour(y, fh))
        face(u + d, v, w, d, lambda x, y, fw, fh: end)
        face(u + d + w, v, w, d, lambda x, y, fw, fh: end)
    return pixels


def wing_layer():
    return layout(feather, lambda y, length: OUTLINE if y < length - 3 else GOLD, OUTLINE)


def glow_layer():
    return layout(lambda x, y, fw, fh, leading: glow(x, y, fw, fh),
                  lambda y, length: GLOW_TIP if y >= length - 3 else DARK, DARK)


def icon():
    """Both wings spread in a V seen from behind: from the spine out, each column of a wing a
    feather hanging from the leading edge, which rises outward, longer the farther out, gold at
    its tip; every other one a little darker, so that they read apart."""
    size = 16
    pixels = [[CLEAR] * size for _ in range(size)]
    for i in range(7):
        x = 9 + i
        top = 5 - (i + 1) // 2
        length = 4 + i
        pixels[top - 1][x] = OUTLINE
        for y in range(top, top + length):
            share = (y - top) / (length - 1)
            colour = TIP if y == top + length - 1 else gradient(share)
            if i % 2 == 1:
                colour = tuple(round(c * 0.85) for c in colour[:3]) + (255,)
            pixels[y][x] = colour
        if top + length < size:
            pixels[top + length][x] = OUTLINE
    # the back between the wings
    for y in range(4, 8):
        pixels[y][8] = OUTLINE if y in (4, 7) else ROOT
    for y in range(size):
        for x in range(8, size):
            pixels[y][15 - x] = pixels[y][x]
    return pixels


def flap_icon():
    """A feather of ember lying from the bottom left to the top right, its tip glowing."""
    size = 9
    pixels = [[CLEAR] * size for _ in range(size)]
    for i in range(8):
        x, y = i + 1, 7 - i
        share = i / 7
        pixels[y][x] = TIP if i >= 6 else SHAFT
        # the vanes, on both sides of the shaft but at the quill
        if 1 <= i <= 6:
            for dx, dy in ((-1, 0), (0, 1)):
                vx, vy = x + dx, y + dy
                if 0 <= vx < size and 0 <= vy < size and pixels[vy][vx] == CLEAR:
                    pixels[vy][vx] = gradient(share)
    # the outline around it
    outline = []
    for y in range(size):
        for x in range(size):
            if pixels[y][x] != CLEAR:
                continue
            near = [(x + dx, y + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))]
            if any(0 <= nx < size and 0 <= ny < size and pixels[ny][nx] not in (CLEAR, OUTLINE)
                   for nx, ny in near):
                outline.append((x, y))
    for x, y in outline:
        pixels[y][x] = OUTLINE
    return pixels


def main():
    write(GRAPHICS / "base_textures" / "items" / "Elytra.png", icon())
    write(GRAPHICS / "armour" / "EmberWings.png", wing_layer())
    write(GRAPHICS / "armour" / "EmberWings_glow.png", glow_layer())
    write(GRAPHICS / "hud" / "flap.png", flap_icon())


if __name__ == "__main__":
    main()
