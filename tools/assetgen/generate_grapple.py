"""Draws the chain grapple, 16x16: a three-pronged iron hook up to the right, its chain down to a
ring at the bottom left. Pixel Perfection has no grapple (Minecraft has none), so it is drawn here
from pixel art and the iron palette of the armour (generate_armour.py).

Usage: python3 tools/assetgen/generate_grapple.py
"""

from generate_armour import ITEMS, write

PALETTE = {
    "o": "#2b2f36",  # outline
    "I": "#6d747e",  # dark iron
    "i": "#98a0aa",  # iron
    "l": "#b9c0c8",  # light iron
    "h": "#e4e8ec",  # highlight
}

# The hook: a shank up to the top right, a prong straight on and two flukes curling forward,
# mirrored across the shank (x, y -> 15 - y, 15 - x)
SHANK = [(7, 8), (8, 7), (9, 6)]
PRONG = [(11, 4, "l"), (12, 3, "l"), (13, 2, "l"), (14, 1, "h")]
FLUKE = [(9, 4, "i"), (8, 3, "i"), (8, 2, "i"), (9, 1, "h")]
# The chain down to the bottom left, its links turning by a quarter each, and the ring the hand
# holds
CHAIN = [(6, 9), (5, 10), (4, 11), (3, 12)]
RING = [(0, 13), (1, 13), (2, 13), (0, 14), (2, 14), (0, 15), (1, 15), (2, 15)]


def grapple():
    """The 16x16 keys of the grapple, outlined."""
    keys = {}
    for x, y in SHANK:
        keys[x, y] = "l"
    keys[10, 5] = "h"
    for x, y, key in PRONG:
        keys[x, y] = key
    for x, y, key in FLUKE:
        keys[x, y] = key
        keys[15 - y, 15 - x] = "I" if key == "i" else key
    for i, (x, y) in enumerate(CHAIN):
        keys[x, y] = "h" if i % 2 == 0 else "I"
        if i % 2 == 0:
            # a link seen by its face is wider
            keys[x + 1, y + 1] = "i"
    for x, y in RING:
        keys[x, y] = "i"
    keys[0, 13] = "l"
    keys[1, 13] = "h"
    filled = dict(keys)
    for x, y in filled:
        for dx, dy in [(1, 0), (-1, 0), (0, 1), (0, -1)]:
            at = (x + dx, y + dy)
            if 0 <= at[0] < 16 and 0 <= at[1] < 16 and at not in filled:
                keys[at] = "o"
    keys.pop((1, 14), None)
    return ["".join(keys.get((x, y), ".") for x in range(16)) for y in range(16)]


def draw(name, rows):
    assert len(rows) == 16 and all(len(row) == 16 for row in rows), name
    clear = bytes(4)
    pixel = lambda key: bytes.fromhex(PALETTE[key][1:]) + b"\xff"
    write(
        ITEMS / f"{name}.png",
        16,
        [clear if key == "." else pixel(key) for row in rows for key in row],
    )


if __name__ == "__main__":
    draw("ChainGrapple", grapple())
