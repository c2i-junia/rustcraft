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

It also draws the two wings of the mobility lot 6, with the very same layout:

- armour/StormWings.png and items/StormWings.png: dark slate feathers veined with a jagged
  cyan lightning, the tips a lighter steel; armour/StormWings_glow.png: the veins bright, the
  tips faint.
- armour/VeilWings.png and items/VeilWings.png: pale translucent membrane-feathers, a pearly
  gradient from lavender to white-blue, the shafts and the edges a little more opaque;
  armour/VeilWings_glow.png: a faint soft glow of the shafts and the tips.
- hud/storm_charge.png: a lightning bolt, a charge of the Storm Wings, 9x9.

Usage: python3 tools/assetgen/generate_ember_wings.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_village_textures import write  # noqa: E402

GRAPHICS = Path(__file__).resolve().parents[2] / "assets" / "graphics"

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


# --- the Storm Wings ---------------------------------------------------------

STORM_OUTLINE = (8, 12, 20, 255)
STORM_ROOT = (24, 29, 40, 255)
STORM_SLATE = (44, 53, 70, 255)
STORM_TIP = (116, 136, 162, 255)
STORM_VEIN = (70, 225, 255, 255)
STORM_CORE = (225, 250, 255, 255)
STORM_GLOW_VEIN = (120, 240, 255, 255)
STORM_GLOW_TIP = (34, 60, 74, 255)
# the column of the vein on each row, a jagged zigzag (mirrored by the second face)
VEIN_COLUMNS = [1, 2, 2, 1, 0, 0, 1, 2]


def storm_vein(x, y, width, length):
    """Whether the lightning runs through this pixel: one a row, from the root to the tip."""
    return length - y > 2 and x == min(VEIN_COLUMNS[y % len(VEIN_COLUMNS)], width - 1)


def lerp(a, b, t):
    return tuple(round(p + (q - p) * t) for p, q in zip(a, b))


def storm_feather(x, y, width, length, leading):
    tip_rows = length - y
    if tip_rows == 1 and x != width // 2:
        return CLEAR
    if storm_vein(x, y, width, length):
        return STORM_VEIN
    share = y / (length - 1)
    colour = lerp(STORM_ROOT, STORM_SLATE, min(1.0, share / 0.6))
    if share > 0.8 or tip_rows <= 2:
        colour = lerp(STORM_SLATE, STORM_TIP, min(1.0, (share - 0.8) / 0.2))
    if leading and x == 0 and share > 0.2:
        colour = tuple(min(255, c + 14) for c in colour[:3]) + (255,)
    return colour


def storm_glow(x, y, width, length):
    tip_rows = length - y
    if tip_rows == 1 and x != width // 2:
        return CLEAR
    if storm_vein(x, y, width, length):
        return STORM_GLOW_VEIN
    if tip_rows <= 3:
        return STORM_GLOW_TIP
    return DARK


def storm_wing_layer():
    return layout(storm_feather, lambda y, length: STORM_OUTLINE if y < length - 3 else STORM_TIP,
                  STORM_OUTLINE)


def storm_glow_layer():
    return layout(lambda x, y, fw, fh, leading: storm_glow(x, y, fw, fh),
                  lambda y, length: STORM_GLOW_TIP if y >= length - 3 else DARK, DARK)


# --- the Veil Wings ----------------------------------------------------------

VEIL_ROOT = (196, 192, 236)
VEIL_TIP = (240, 248, 255)
VEIL_SHAFT = (250, 248, 255, 215)
VEIL_EDGE = (214, 218, 246, 205)
VEIL_GLOW_SHAFT = (40, 48, 68, 255)
VEIL_GLOW_TIP = (60, 70, 90, 255)


def veil_colour(share, alpha):
    return lerp(VEIL_ROOT, VEIL_TIP, share) + (alpha,)


def veil_feather(x, y, width, length, leading):
    """The membrane: translucent, a pearly gradient to the tip, the shaft and the outer vane
    more opaque, a faint banding of the barbs."""
    tip_rows = length - y
    if tip_rows == 1 and x != width // 2:
        return CLEAR
    share = y / (length - 1)
    if x == width // 2 and tip_rows > 2:
        return veil_colour(share, 215)
    alpha = 140 + round(30 * share) + (18 if tip_rows <= 2 else 0)
    if leading and x == 0:
        alpha += 18
    if (y // 3) % 2 == 1:
        alpha -= 10
    return veil_colour(share, alpha)


def veil_glow(x, y, width, length):
    tip_rows = length - y
    if tip_rows == 1 and x != width // 2:
        return CLEAR
    if tip_rows <= 3:
        return VEIL_GLOW_TIP
    if x == width // 2:
        return VEIL_GLOW_SHAFT
    return DARK


def veil_wing_layer():
    return layout(veil_feather, lambda y, length: VEIL_EDGE, VEIL_EDGE)


def veil_glow_layer():
    return layout(lambda x, y, fw, fh, leading: veil_glow(x, y, fw, fh),
                  lambda y, length: VEIL_GLOW_TIP if y >= length - 3 else DARK, DARK)


def wings_icon(feather_colour, outline, back, vein=None):
    """The V of two wings of `icon`, in another palette: `feather_colour(share, tip, odd)` the
    colour of a pixel of a feather, `vein(i, y)` an optional bright pixel over it."""
    size = 16
    pixels = [[CLEAR] * size for _ in range(size)]
    for i in range(7):
        x = 9 + i
        top = 5 - (i + 1) // 2
        length = 4 + i
        pixels[top - 1][x] = outline
        for y in range(top, top + length):
            share = (y - top) / (length - 1)
            colour = feather_colour(share, y == top + length - 1, i % 2 == 1)
            if vein is not None and vein(i, y - top, length):
                colour = STORM_VEIN
            pixels[y][x] = colour
        if top + length < size:
            pixels[top + length][x] = outline
    for y in range(4, 8):
        pixels[y][8] = outline if y in (4, 7) else back
    for y in range(size):
        for x in range(8, size):
            pixels[y][15 - x] = pixels[y][x]
    return pixels


def storm_icon():
    def colour(share, tip, odd):
        c = STORM_TIP if tip else lerp(STORM_ROOT, STORM_SLATE, min(1.0, share / 0.6))
        return tuple(round(v * 0.85) for v in c[:3]) + (255,) if odd and not tip else c

    # a jagged vein: a bright pixel on every other column, alternating up and down
    return wings_icon(colour, STORM_OUTLINE, STORM_SLATE,
                      lambda i, row, length: i % 2 == 0 and row == (length // 2 + (i // 2) % 2))


def veil_icon():
    def colour(share, tip, odd):
        return veil_colour(share, 215 if tip else (165 if odd else 190))

    return wings_icon(colour, (150, 150, 200, 200), (210, 210, 245, 220))


def storm_bolt_icon():
    """A lightning bolt falling from the top right to the bottom left, cyan around a white core,
    in a dark outline."""
    size = 9
    pixels = [[CLEAR] * size for _ in range(size)]
    bolt = [(5, 6), (4, 5), (3, 4), (2, 3, 4, 5, 6), (4, 5), (3, 4), (3,), (2,)]
    for row, xs in enumerate(bolt, start=0):
        for x in xs:
            pixels[row][x] = STORM_VEIN
    for row, x in ((0, 5), (1, 4), (2, 3), (3, 4), (4, 5), (5, 4)):
        pixels[row][x] = STORM_CORE
    outline = []
    for y in range(size):
        for x in range(size):
            if pixels[y][x] != CLEAR:
                continue
            near = [(x + dx, y + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))]
            if any(0 <= nx < size and 0 <= ny < size and pixels[ny][nx] not in (CLEAR, STORM_OUTLINE)
                   for nx, ny in near):
                outline.append((x, y))
    for x, y in outline:
        pixels[y][x] = STORM_OUTLINE
    return pixels


def main():
    write(GRAPHICS / "base_textures" / "items" / "Elytra.png", icon())
    write(GRAPHICS / "armour" / "EmberWings.png", wing_layer())
    write(GRAPHICS / "armour" / "EmberWings_glow.png", glow_layer())
    write(GRAPHICS / "hud" / "flap.png", flap_icon())
    write(GRAPHICS / "base_textures" / "items" / "StormWings.png", storm_icon())
    write(GRAPHICS / "armour" / "StormWings.png", storm_wing_layer())
    write(GRAPHICS / "armour" / "StormWings_glow.png", storm_glow_layer())
    write(GRAPHICS / "base_textures" / "items" / "VeilWings.png", veil_icon())
    write(GRAPHICS / "armour" / "VeilWings.png", veil_wing_layer())
    write(GRAPHICS / "armour" / "VeilWings_glow.png", veil_glow_layer())
    write(GRAPHICS / "hud" / "storm_charge.png", storm_bolt_icon())


if __name__ == "__main__":
    main()
