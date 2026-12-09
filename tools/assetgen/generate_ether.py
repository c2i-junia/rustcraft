"""Draws the textures of the ether runes (mobility lot 7), 16x16: the ether shard, the three runes
(a stone tablet carved with a glowing glyph each), the light tether (the chain grapple's shape in
light) and the ether slab, a pane of pale light. Pixel Perfection has none of them (Minecraft has
no such things), so they are drawn here from pixel art, in a teal of their own.

Usage: python3 tools/assetgen/generate_ether.py
"""

from generate_armour import GRAPHICS, ITEMS, write
from generate_grapple import grapple

BLOCKS = GRAPHICS / "base_textures" / "blocks"

PALETTE = {
    "o": "#1d3340ff",  # outline
    "d": "#2f7f86ff",  # dark ether
    "b": "#4fc3c0ff",  # ether
    "l": "#9ff0e0ff",  # light ether
    "h": "#f0fffbff",  # highlight
    "k": "#45484dff",  # stone shade
    "s": "#6f7378ff",  # stone
    "S": "#92969bff",  # stone lit
    "g": "#62e6d8ff",  # glyph
    "G": "#e6fffaff",  # glyph's heart
}

SHARD = [
    "................",
    "................",
    "..........oo....",
    ".........ohlo...",
    "........ohlbo...",
    ".......ohlbdo...",
    "......ohlbbdo...",
    ".....ohlbbdo....",
    "....ohlbbdo.....",
    "...olbbbdo......",
    "..olbbddo.......",
    "..obbddo........",
    "..odddo.........",
    "...ooo..........",
    "................",
    "................",
]


def tablet():
    """A stone tablet, rounded at its corners, lit from the top left: a dict of keys by (x, y)."""
    keys = {}
    for y in range(1, 15):
        for x in range(2, 14):
            corner = (x in (2, 13)) and (y in (1, 14))
            if corner:
                continue
            edge = x in (2, 13) or y in (1, 14) or ((x in (3, 12)) and (y in (1, 14)))
            if edge:
                keys[x, y] = "o"
            elif x == 3 or y == 2:
                keys[x, y] = "S"
            elif x == 12 or y == 13:
                keys[x, y] = "k"
            else:
                keys[x, y] = "s"
    # The corners rounded inside the outline
    for x, y in [(3, 2), (12, 2), (3, 13), (12, 13)]:
        keys[x, y] = "o"
    return keys


# The glyph of each rune on its tablet: an arrow through a gap (the step), a column under rising
# chevrons (the column), and three slabs in a row, glowing (the bridge). "G" is its glowing heart.
GLYPHS = {
    "EtherStepRune": [
        "............",
        "............",
        "......g.....",
        ".......g....",
        "..g.g.gGg...",
        ".......g....",
        "......g.....",
        "............",
        "............",
        "............",
    ],
    "RisingColumnRune": [
        ".....g......",
        "....gGg.....",
        "...g.G.g....",
        ".....G......",
        "....gGg.....",
        "...g.G.g....",
        ".....G......",
        ".....G......",
        "....ggg.....",
        "............",
    ],
    "EtherBridgeRune": [
        "............",
        "............",
        "............",
        "...G..G..G..",
        "............",
        "..gg.gg.gg..",
        "..GG.GG.GG..",
        "............",
        "............",
        "............",
    ],
}


def rune(name):
    keys = tablet()
    for dy, row in enumerate(GLYPHS[name]):
        for dx, key in enumerate(row):
            if key != ".":
                keys[2 + dx, 3 + dy] = key
    return ["".join(keys.get((x, y), ".") for x in range(16)) for y in range(16)]


def tether():
    """The chain grapple's shape, its iron turned to light."""
    light = {"o": "o", "I": "d", "i": "b", "l": "l", "h": "h"}
    return ["".join(light.get(key, key) for key in row) for row in grapple()]


def pixels(rows, palette=PALETTE):
    clear = bytes(4)
    return [clear if key == "." else bytes.fromhex(palette[key][1:]) for row in rows for key in row]


def draw(name, rows, folder=ITEMS):
    assert len(rows) == 16 and all(len(row) == 16 for row in rows), name
    write(folder / f"{name}.png", 16, pixels(rows))


def slab():
    """The ether slab: a pane of pale light, brighter at its rim, flecked with sparks; seen
    through (the chunks' cutout draws its half-clear fill dithered)."""
    rim = bytes.fromhex("a8fff2e6")
    fill = bytes.fromhex("5fd8d08c")
    spark = bytes.fromhex("f0fffbd0")
    sparks = {(4, 5), (10, 3), (7, 11), (12, 9), (3, 12)}
    out = []
    for y in range(16):
        for x in range(16):
            if x in (0, 15) or y in (0, 15):
                out.append(rim)
            elif (x, y) in sparks:
                out.append(spark)
            else:
                out.append(fill)
    return out


if __name__ == "__main__":
    draw("EtherShard", SHARD)
    for name in GLYPHS:
        draw(name, rune(name))
    draw("LightTether", tether())
    write(BLOCKS / "EtherSlab.png", 16, slab())
