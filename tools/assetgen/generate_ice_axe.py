"""Draws the ice axe, 16x16: a blue shaft up to the right with a leather grip and a spike at its
foot, its head across the top, a toothed pick drooping down to the right and a flat adze up to
the left. Pixel Perfection has no ice axe (Minecraft has none), so it is drawn here from pixel art
and the iron palette of the armour (generate_armour.py).

Usage: python3 tools/assetgen/generate_ice_axe.py
"""

from generate_armour import ITEMS, write

PALETTE = {
    "o": "#2b2f36",  # outline
    "I": "#6d747e",  # dark iron
    "i": "#98a0aa",  # iron
    "l": "#b9c0c8",  # light iron
    "h": "#e4e8ec",  # highlight
    "b": "#4a7fbf",  # shaft
    "B": "#2f5687",  # shaft, shaded
    "L": "#8a5a32",  # leather grip
    "d": "#5e3b1f",  # leather, shaded
}

# The shaft, from its foot up to the head, each cell with its shaded side to the right
SHAFT = [(3, 12, "L"), (4, 11, "L"), (5, 10, "L"), (6, 9, "b"), (7, 8, "b"), (8, 7, "b")]
# The spike at its foot
SPIKE = [(2, 13, "l"), (1, 14, "h")]
# The head, across the top of the shaft from the adze, up to the left and flared, to the pick,
# down to the right, its tip drooping and its underside toothed: a light top edge and a dark
# underside
HEAD = (
    [(x, x - 5, "l") for x in range(6, 14)]
    + [(x, x - 4, "I") for x in range(6, 14)]
    + [(5, 1, "i"), (6, 0, "i"), (5, 2, "I"), (7, 2, "h"), (11, 6, "h")]
    + [(14, 9, "i"), (14, 10, "l"), (14, 11, "h"), (12, 9, "I"), (10, 7, "I")]
)


def ice_axe():
    """The 16x16 keys of the ice axe, outlined."""
    keys = {}
    for x, y, key in HEAD:
        keys[x, y] = key
    for x, y, key in SHAFT:
        keys[x, y] = key
        keys[x + 1, y] = "d" if key == "L" else "B"
    for x, y, key in SPIKE:
        keys[x, y] = key
    filled = dict(keys)
    for x, y in filled:
        for dx, dy in [(1, 0), (-1, 0), (0, 1), (0, -1)]:
            at = (x + dx, y + dy)
            if 0 <= at[0] < 16 and 0 <= at[1] < 16 and at not in filled:
                keys[at] = "o"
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
    for row in ice_axe():
        print(row)
    draw("IceAxe", ice_axe())
