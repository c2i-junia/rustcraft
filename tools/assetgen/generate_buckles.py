"""Draws the two harness buckles, 16x16 each (docs/rfcs/accessories.md): a square buckle frame
with its centre bar and tongue, on a leather strap that runs through it, in iron for the Iron
Buckle and in the reds of a Mother's Ember for the Ember Buckle, an ember set in its strap.
Pixel Perfection has none (Minecraft has none), so they are drawn here, in the leather and iron
palettes of generate_body_accessories.py.

Usage: python3 tools/assetgen/generate_buckles.py
"""

from generate_armour import ITEMS, write
from generate_body_accessories import outlined

PALETTE = {
    "o": "#2b2f36",  # outline
    "L": "#8a5a32",  # leather
    "d": "#5e3b1f",  # leather, shaded
    "t": "#b07a48",  # leather, lit
    "x": "#3d2614",  # a hole of the strap
}
METALS = {
    # dark, base, lit, highlight
    "Iron": ("#6d747e", "#98a0aa", "#b9c0c8", "#e4e8ec"),
    # the reds of MotherEmber.png
    "Ember": ("#6d130d", "#b93511", "#db5a18", "#ffb347"),
}


def buckle(ember):
    """The strap across the middle, through a frame of rounded corners whose centre bar holds a
    tongue through the strap; holes in its free end, and an ember set on the strap at the
    left for the Ember Buckle."""
    keys = {}
    # the strap, 4 rows high, across the whole icon
    for x in range(0, 16):
        keys[x, 6] = "t"
        keys[x, 7] = "L"
        keys[x, 8] = "L"
        keys[x, 9] = "d"
    # holes in its free end, at the right
    keys[13, 7] = "x"
    keys[13, 8] = "x"
    # the frame: x 4 to 11, y 3 to 12, its corners left out
    for x in range(5, 11):
        keys[x, 3] = "l"
        keys[x, 12] = "m"
    for y in range(4, 12):
        keys[4, y] = "l"
        keys[11, y] = "m"
    keys[5, 4] = "h"
    keys[6, 3] = "h"
    # the centre bar, behind which the strap folds, and the tongue over the strap to the right
    for y in range(4, 12):
        keys[7, y] = "m"
    keys[7, 4] = "l"
    for x in range(8, 11):
        keys[x, 7] = "h" if x == 8 else "l"
        keys[x, 8] = "M"
    # the inside of the frame, above and under the strap, is clear
    for x in (5, 6, 8, 9, 10):
        for y in (4, 5, 10, 11):
            if keys.get((x, y)) not in ("h",):
                keys.pop((x, y), None)
    if ember:
        # an ember set on the strap, left of the frame
        keys[1, 7] = "l"
        keys[2, 7] = "h"
        keys[1, 8] = "M"
        keys[2, 8] = "m"
    return outlined(keys)


def draw(name, rows, metal):
    assert len(rows) == 16 and all(len(row) == 16 for row in rows), name
    dark, base, lit, highlight = METALS[metal]
    palette = dict(PALETTE, M=dark, m=base, l=lit, h=highlight)
    clear = bytes(4)
    pixel = lambda key: bytes.fromhex(palette[key][1:]) + b"\xff"
    write(
        ITEMS / f"{name}.png",
        16,
        [clear if key == "." else pixel(key) for row in rows for key in row],
    )


if __name__ == "__main__":
    for name, metal in [("IronBuckle", "Iron"), ("EmberBuckle", "Ember")]:
        rows = buckle(metal == "Ember")
        print(name)
        for row in rows:
            print(row)
        draw(name, rows, metal)
