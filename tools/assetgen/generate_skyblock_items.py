"""Draws the icon of the sky coin (`sky_coin`, data/content/rustcraft/minigames.ron), the currency
of Skyblock's merchants (data/network/skyblock/), 16x16: a gold coin, its rim lit at the top left,
with a small floating island on a sky-blue face, a cloud beside it. Minecraft has no coin to take
from Pixel Perfection, so it is ours, drawn from the shape and the palette below.

Usage: python3 tools/assetgen/generate_skyblock_items.py
"""

from generate_armour import ITEMS, write

COIN = """
................
.....oooooo.....
...oohhhhhGoo...
..ohhGGGGGGGgo..
..ohGsssssssgo..
.ohGssswwsssgdo.
.ohGsswwwwsssdo.
.ohGsssssssssdo.
.ohGsssssssssdo.
.ohGsssssssssdo.
.ogGsssssssssdo.
..ogGsssssssddo.
..oggddddddddo..
...oogdddddoo...
.....oooooo.....
................
"""
PALETTE = {
    "o": "#3b2608",  # outline
    "d": "#9a6512",  # the rim in shade
    "g": "#c98d1d",  # the rim
    "G": "#e9b53a",  # the rim lit
    "h": "#fff0a8",  # its highlight
    "s": "#7fd3f0",  # the sky of the face
    "w": "#f4fbff",  # a cloud
}
# The island on the face, under the cloud: its grass over its dirt, by (x, y)
GRASS, DIRT, DEEP = "#5fbf3f", "#7a5230", "#5a3a20"
ISLAND = {
    **{(x, 7): GRASS for x in range(5, 10)},
    **{(x, 8): DIRT for x in range(6, 9)},
    (8, 9): DEEP,
}


def hex_rgba(colour):
    return bytes.fromhex(colour[1:]) + b"\xff"


def sky_coin():
    rows = COIN.strip("\n").split("\n")
    assert len(rows) == 16 and all(len(row) == 16 for row in rows)
    pixels = []
    for y, row in enumerate(rows):
        for x, key in enumerate(row):
            if (x, y) in ISLAND:
                pixels.append(hex_rgba(ISLAND[(x, y)]))
            elif key == ".":
                pixels.append(b"\0\0\0\0")
            else:
                pixels.append(hex_rgba(PALETTE[key]))
    return pixels


if __name__ == "__main__":
    write(ITEMS / "SkyCoin.png", 16, sky_coin())
