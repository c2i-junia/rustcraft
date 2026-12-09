"""Draws the textures of the wizard spells, 16x16 (and 9x9 for the HUD): the conjured stone and
the rune crown that caps a conjured wall (a glowing glyph), rime ice and frost spikes, the wizard
staff and the ember sceptre, the rune stone of the circles of the rituals, six stone tablets (one glowing glyph per school: wall, frost, storm,
blink, bloom, lift) and the ether gauge icons (full, half, empty diamond) of the HUD. Pixel
Perfection has none of them, so they are drawn here from pixel art, deterministic.

Usage: python3 tools/assetgen/generate_spell_textures.py
"""

import random
from pathlib import Path

from PIL import Image

from generate_ether import tablet

GRAPHICS = Path(__file__).resolve().parents[2] / "assets" / "graphics"
BLOCKS = GRAPHICS / "base_textures" / "blocks"
ITEMS = GRAPHICS / "base_textures" / "items"
HUD = GRAPHICS / "hud"


def rgba(code, alpha=255):
    code = code.lstrip("#")
    return (int(code[0:2], 16), int(code[2:4], 16), int(code[4:6], 16), alpha)


def save(path, size, pixels):
    image = Image.new("RGBA", (size, size))
    image.putdata([pixels.get((x, y), (0, 0, 0, 0)) for y in range(size) for x in range(size)])
    image.save(path)


def blend(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(4))


# ---------------------------------------------------------------- blocks

STONE = [rgba(c) for c in ("#2a2e36", "#323742", "#3a4050", "#454c5c")]
TEAL_DARK, TEAL, TEAL_LIGHT = rgba("#1f8f9a"), rgba("#3fd8d8"), rgba("#aaf8f0")


def slate(seed):
    """Dark slate with a few lighter flecks and a lit top left edge."""
    rng = random.Random(seed)
    px = {}
    for y in range(16):
        for x in range(16):
            r = rng.random()
            px[x, y] = STONE[0] if r < 0.3 else STONE[1] if r < 0.7 else STONE[2] if r < 0.93 else STONE[3]
    return px


def stroke(px, points, core=TEAL, glow=TEAL_DARK):
    """A carved glyph stroke: its pixels in `core`, the pixels beside them dimly glowing."""
    for x, y in points:
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            p = (x + dx, y + dy)
            if p in px and p not in points:
                px[p] = blend(px[p], glow, 0.55)
    for p in points:
        px[p] = core


def line(a, b):
    (x0, y0), (x1, y1) = a, b
    n = max(abs(x1 - x0), abs(y1 - y0))
    return [(round(x0 + (x1 - x0) * i / n), round(y0 + (y1 - y0) * i / n)) for i in range(n + 1)]


def conjured_stone():
    px = slate(11)
    pts = set()
    # carved strokes: a hooked line, a branch and a short bar, like a worn glyph
    for a, b in [((1, 3), (6, 3)), ((6, 3), (6, 8)), ((6, 8), (11, 8)), ((11, 8), (11, 13)),
                 ((9, 2), (14, 2)), ((2, 11), (2, 14)), ((2, 14), (6, 14))]:
        pts.update(line(a, b))
    stroke(px, pts)
    for p in [(6, 8), (11, 13), (14, 2)]:
        px[p] = TEAL_LIGHT
    return px


def rune_crown():
    px = slate(23)
    for p in px:  # a glowing halo behind the big rune
        d = ((p[0] - 7.5) ** 2 + (p[1] - 7.5) ** 2) ** 0.5
        if d < 7.5:
            px[p] = blend(px[p], rgba("#1c6f78"), (1 - d / 7.5) * 0.9)
    # frame of the cap: a dim teal rim
    for i in range(16):
        for p in [(i, 0), (i, 15), (0, i), (15, i)]:
            px[p] = blend(px[p], TEAL_DARK, 0.7)
    # big rune: a ring cut by a vertical bar and two arms
    ring = set()
    for a, b in [((5, 3), (10, 3)), ((10, 3), (12, 5)), ((12, 5), (12, 10)), ((12, 10), (10, 12)),
                 ((10, 12), (5, 12)), ((5, 12), (3, 10)), ((3, 10), (3, 5)), ((3, 5), (5, 3)),
                 ((7, 1), (7, 14)), ((4, 8), (11, 8))]:
        ring.update(line(a, b))
    ring.update(line((8, 1), (8, 14)))
    stroke(px, ring, core=TEAL, glow=rgba("#2fb8c0"))
    for p in line((7, 4), (7, 11)) + line((8, 4), (8, 11)) + line((5, 8), (10, 8)):
        px[p] = rgba("#fff2b8")
    for p in [(7, 7), (8, 7), (7, 8), (8, 8)]:
        px[p] = rgba("#ffffff")
    return px


def rune_stone():
    """A pale standing stone, its edges worn, a ring of glowing runes carved in it."""
    rng = random.Random(41)
    pale = [rgba(c) for c in ("#6e6a64", "#7d7870", "#8b867d", "#9a958b")]
    px = {}
    for y in range(16):
        for x in range(16):
            r = rng.random()
            px[x, y] = pale[0] if r < 0.2 else pale[1] if r < 0.6 else pale[2] if r < 0.9 else pale[3]
    for i in range(16):
        for p in [(i, 0), (0, i)]:
            px[p] = blend(px[p], pale[3], 0.6)
        for p in [(i, 15), (15, i)]:
            px[p] = blend(px[p], rgba("#45413c"), 0.6)
    ring = set()
    for a, b in [((6, 2), (9, 2)), ((9, 2), (12, 5)), ((12, 5), (12, 10)), ((12, 10), (9, 13)),
                 ((9, 13), (6, 13)), ((6, 13), (3, 10)), ((3, 10), (3, 5)), ((3, 5), (6, 2))]:
        ring.update(line(a, b))
    stroke(px, ring, core=TEAL, glow=TEAL_DARK)
    star = set(line((7, 5), (7, 10)) + line((5, 7), (10, 7)) + line((8, 5), (8, 10)))
    stroke(px, star, core=TEAL_LIGHT, glow=TEAL)
    return px


def rime_ice():
    rng = random.Random(5)
    base = [rgba("#bfe4f2", 205), rgba("#cfeefa", 215), rgba("#dff6ff", 225)]
    px = {(x, y): base[rng.choice((0, 0, 1, 1, 2))] for y in range(16) for x in range(16)}
    frost = rgba("#ffffff", 235)
    soft = rgba("#eefaff", 228)
    # white frost feathers: a spine with diagonal barbs
    for sx, sy, ln in [(3, 14, 9), (11, 15, 8), (14, 7, 6)]:
        for i in range(ln):
            x, y = sx + (i // 2), sy - i
            if 0 <= x < 16 and 0 <= y < 16:
                px[x, y] = frost
            if i % 2 == 1:
                for k in (1, 2):
                    for bx, by in ((x + k, y - k), (x - k, y - k)):
                        if 0 <= bx < 16 and 0 <= by < 16:
                            px[bx, by] = soft if k == 2 else frost
    for p in [(1, 2), (8, 5), (5, 8), (13, 12), (9, 10), (2, 7)]:
        px[p] = frost
    for i in range(16):  # a frosted rim
        for p in [(i, 0), (0, i)]:
            px[p] = rgba("#f4fcff", 235)
        for p in [(i, 15), (15, i)]:
            px[p] = rgba("#9fd0e6", 215)
    return px


def frost_spike():
    deep, mid, lit, white = rgba("#4fb8d8", 215), rgba("#7ee0f4", 225), rgba("#b8f6ff", 235), rgba("#f2ffff", 245)
    px = {(x, y): rgba("#58bcd8", 190) for y in range(16) for x in range(16)}
    # (centre x, base y, half width, tip y): three jagged spikes with a lit left facet
    for cx, base, hw, tip in [(4, 15, 4, 3), (10, 15, 5, 0), (14, 15, 3, 6), (7, 15, 2, 8)]:
        for y in range(tip, base + 1):
            w = hw * (y - tip) / (base - tip)
            for x in range(16):
                dx = x - cx
                if abs(dx) <= w + 0.3:
                    px[x, y] = lit if dx < -w * 0.25 else deep if dx > w * 0.35 else mid
            if 0 <= cx < 16:
                px[cx, y] = white if y < base - 3 else px[cx, y]
        px[cx, tip] = white
    for y in range(16):  # a facet edge in every spike's flank
        for x in range(16):
            if px[x, y] == deep and (x + y) % 5 == 0:
                px[x, y] = rgba("#3a9cc0", 225)
    return px


# ---------------------------------------------------------------- items

OUT = rgba("#14161c")


def outlined(px, size=16):
    """Adds a dark outline around the opaque pixels (8 neighbours)."""
    out = dict(px)
    for (x, y) in px:
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                p = (x + dx, y + dy)
                if p not in px and 0 <= p[0] < size and 0 <= p[1] < size:
                    out[p] = OUT
    return out


def crystal(px, cx, cy, dark, mid, light, white):
    """A faceted gem about 5x5, its centre at (cx, cy)."""
    shape = {(0, -2): light, (-1, -1): mid, (0, -1): white, (1, -1): light, (-2, 0): mid, (-1, 0): light,
             (0, 0): mid, (1, 0): dark, (2, 0): dark, (-1, 1): mid, (0, 1): dark, (1, 1): dark, (0, 2): dark}
    for (dx, dy), c in shape.items():
        px[cx + dx, cy + dy] = c


def staff(shaft, fitting, gem):
    px = {}
    for i in range(10):
        x, y = 2 + i, 13 - i
        px[x, y] = shaft[1]
        px[x + 1, y] = shaft[2]  # a shaded right side
    for i in (6, 7):  # gold binding
        x, y = 2 + i, 13 - i
        for p, c in (((x, y), fitting[1]), ((x + 1, y), fitting[2])):
            px[p] = c
    for p, c in (((11, 4), fitting[1]), ((10, 4), fitting[2]), ((11, 5), fitting[2])):  # the claw
        px[p] = c
    px[3, 13], px[2, 13] = fitting[2], fitting[2]  # the foot cap
    crystal(px, 12, 3, *gem)
    return outlined(px)


WOOD = [rgba("#b98a4a"), rgba("#8a5f2e"), rgba("#5e3f1e")]
DARK_WOOD = [rgba("#4a3b4e"), rgba("#322838"), rgba("#1e1824")]
GOLD = [rgba("#ffe27a"), rgba("#e0b030"), rgba("#9a6a14")]


def wizard_staff():
    return staff(WOOD, GOLD, (rgba("#1d7fb0"), rgba("#38c8e8"), rgba("#9af0ff"), rgba("#ffffff")))


def ember_sceptre():
    return staff(DARK_WOOD, GOLD, (rgba("#b02a10"), rgba("#ff6a1a"), rgba("#ffb040"), rgba("#fff0c0")))


GLYPHS = {
    "WallTablet": ("#ffbe6a", [
        "............",
        "....gggg....",
        "...gGGGGg...",
        "..gG....Gg..",
        "..gG....Gg..",
        "..gG....Gg..",
        "..gG....Gg..",
        "..gg....gg..",
        "............",
        "............",
    ]),
    "FrostTablet": ("#8fe6ff", [
        "............",
        "..gggggggg..",
        "..GGGGGGGg..",
        "........g...",
        ".......g....",
        "......g.....",
        ".....g......",
        "..gggggggg..",
        "..GGGGGGGG..",
        "............",
    ]),
    "StormTablet": ("#b9c6ff", [
        "............",
        "......gG....",
        ".....gG.....",
        "....gG......",
        "....gGGGg...",
        ".......G....",
        "......G.....",
        ".....G......",
        "....GG......",
        "............",
    ]),
    "BlinkTablet": ("#b47dff", [
        "............",
        "..gg....gg..",
        "..gG....Gg..",
        "...gG..Gg...",
        "...gG..Gg...",
        "....gGGg....",
        "....gGGg....",
        ".....GG.....",
        ".....GG.....",
        "............",
    ]),
    "BloomTablet": ("#8cf06c", [
        "............",
        "....gggg....",
        "...gGGGGg...",
        "..gG....Gg..",
        "..gG....Gg..",
        "..gG....Gg..",
        "..gG....Gg..",
        "...gGGGGg...",
        "....gggg....",
        "............",
    ]),
    "LiftTablet": ("#dcfff0", [
        "............",
        ".....GG.....",
        "....gGGg....",
        "...gGGGGg...",
        "..g.GGGG.g..",
        "....gGGg....",
        "....gGGg....",
        "....gGGg....",
        "....gGGg....",
        "............",
    ]),
}


def glyph_tablet(colour, rows):
    px = {p: rgba({"o": "#1d3340", "k": "#45484d", "s": "#6f7378", "S": "#92969b"}[k]) for p, k in tablet().items()}
    base = rgba(colour)
    bright = blend(base, rgba("#ffffff"), 0.6)
    dim = blend(base, rgba("#2a2e36"), 0.35)
    for dy, row in enumerate(rows):
        for dx, key in enumerate(row):
            if key != ".":
                px[2 + dx, 3 + dy] = bright if key == "G" else base
    return px


# ---------------------------------------------------------------- HUD

DIAMOND = [  # 9x9: "." clear, "#" inside; the outline is added around it
    "....#....",
    "...###...",
    "..#####..",
    ".#######.",
    "..#####..",
    "...###...",
    "....#....",
]


def hud_diamond(fill, left_only=False):
    inside = {(x, y + 1) for y, row in enumerate(DIAMOND) for x, c in enumerate(row) if c == "#"}
    px = {}
    for p in inside:
        px[p] = rgba("#1c2024", 150)
    if fill:
        shades = {(4, 1): "#e8fffb", (3, 2): "#aaf8f0", (4, 2): "#7eeedf", (5, 2): "#4fc3c0",
                  (2, 3): "#7eeedf", (3, 3): "#5ad8cf", (4, 3): "#4fc3c0", (5, 3): "#3aa5aa", (6, 3): "#2f8f98",
                  (1, 4): "#4fc3c0", (2, 4): "#3fb0b4", (3, 4): "#3aa5aa", (4, 4): "#2f8f98", (5, 4): "#2f8f98",
                  (6, 4): "#277a86", (7, 4): "#277a86", (2, 5): "#2f8f98", (3, 5): "#2a8590", (4, 5): "#277a86",
                  (5, 5): "#277a86", (6, 5): "#216a76", (3, 6): "#216a76", (4, 6): "#216a76", (5, 6): "#1b5a66",
                  (4, 7): "#1b5a66"}
        for p, c in shades.items():
            if p in inside and (not left_only or p[0] <= 4):
                px[p] = rgba(c)
    px = outlined(px, 9)
    return px


HUD_OUT = rgba("#101113")


def main():
    for name, art in [("ConjuredStone", conjured_stone()), ("RuneCrown", rune_crown()),
                      ("RimeIce", rime_ice()), ("FrostSpike", frost_spike()),
                      ("RuneStone", rune_stone())]:
        save(BLOCKS / f"{name}.png", 16, art)
    save(ITEMS / "WizardStaff.png", 16, wizard_staff())
    save(ITEMS / "EmberSceptre.png", 16, ember_sceptre())
    for name, (colour, rows) in GLYPHS.items():
        save(ITEMS / f"{name}.png", 16, glyph_tablet(colour, rows))
    for name, px in [("ether_full", hud_diamond(True)), ("ether_half", hud_diamond(True, True)),
                     ("ether_empty", hud_diamond(False))]:
        save(HUD / f"{name}.png", 9, px)


if __name__ == "__main__":
    main()
