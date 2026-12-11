"""Draws the textures of the ground and the plants of the biomes of the Great Atlas
(`docs/rfcs/biome-atlas.md`) that the texture pack lacks, 16x16, in its manner:

- the peat: a dark brown earth of matted fibres, lying flat, a few pale roots in it;
- the large fern: a fern that fills its cell, in the greys of the pack's fern, which the climate
  tints (the pack's own is two blocks high);
- the lavender: purple spikes on thin stems over a tuft of grey green leaves;
- the leaf litter: fallen leaves, orange and brown, lying flat with the ground seen between them;
  it repeats without a seam.

Usage: python3 tools/assetgen/generate_biome_blocks.py (needs Pillow)
"""

import random
from pathlib import Path

from PIL import Image

BLOCKS = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "blocks"

PEAT = [(38, 26, 20), (50, 35, 27), (62, 44, 33), (75, 54, 40), (89, 65, 47)]
PEAT_ROOT = (122, 94, 66)

# The greys of the pack's fern, from the darkest
FERN = [(96, 91, 83), (117, 109, 98), (132, 121, 106), (150, 138, 118), (168, 156, 134), (178, 170, 148)]
# The fronds of the large fern, each a blade going out and up from the stem: its side (-1 the left),
# the row it leaves the stem at, its length, how steep it rises
FRONDS = [(-1, 15, 6, 0.35), (1, 14, 7, 0.4), (-1, 11, 7, 0.5), (1, 10, 7, 0.6),
          (-1, 7, 6, 0.65), (1, 6, 5, 0.75), (-1, 4, 3, 1.0)]

LAVENDER = {"a": (94, 62, 140), "b": (120, 82, 172), "c": (146, 106, 198), "d": (176, 140, 220),
            "s": (92, 112, 78), "t": (74, 94, 64), "l": (112, 134, 98)}
LAVENDER_DRAWING = [
    "................",
    ".......d........",
    "...d..dcb.......",
    "..dcb.cba..d....",
    "..cba.dcb.dcb...",
    "..dcb.cba.cba.d.",
    "..cba.dcb.dcbdcb",
    "d.dcb.cba.cbacba",
    "cbcba.dcb.dcbdcb",
    "ba.s..cba.cbacba",
    "cb.s...s...s..s.",
    ".s.t...s..s..s..",
    ".s.tl.lt..s.ls..",
    "..slt.ltl.tlt...",
    "...tltltltlt....",
    "....ttltttl.....",
]

# The shades of a leaf, from its edge to its lit heart
LEAVES = [
    [(122, 58, 24), (164, 84, 32), (196, 112, 42)],
    [(134, 70, 26), (184, 106, 36), (216, 142, 54)],
    [(92, 56, 34), (120, 76, 46), (146, 98, 60)],
    [(112, 44, 24), (148, 62, 30), (178, 84, 38)],
]
# The cells of a leaf: (dx, dy, shade)
LEAF_SHAPES = [
    [(0, 0, 1), (1, 0, 2), (2, 0, 1), (1, 1, 1), (2, 1, 0), (0, 1, 0), (3, 0, 0)],
    [(0, 0, 1), (0, 1, 2), (0, 2, 1), (1, 1, 1), (1, 2, 0), (1, 0, 0), (0, 3, 0)],
    [(0, 0, 0), (1, 0, 1), (1, 1, 2), (2, 1, 1), (2, 2, 0), (0, 1, 1), (1, 2, 1)],
]


def drawn(rows, colours):
    image = Image.new("RGBA", (16, 16))
    for y, row in enumerate(rows):
        assert len(row) == 16, (y, row)
        for x, char in enumerate(row):
            if char in colours:
                image.putpixel((x, y), colours[char] + (255,))
    return image


def peat():
    rng = random.Random(11)
    image = Image.new("RGBA", (16, 16))
    for y in range(16):
        for x in range(16):
            image.putpixel((x, y), PEAT[rng.choice([0, 1, 1, 2, 2, 3])] + (255,))
    # the matted fibres, each a short streak that bends, the later over the former
    for _ in range(34):
        x, y, length = rng.randrange(16), rng.randrange(16), rng.randint(2, 4)
        shade = rng.choice([0, 1, 2, 3, 4, 4])
        for i in range(length):
            image.putpixel(((x + i) % 16, y), PEAT[shade] + (255,))
            y = (y + rng.choice([-1, 0, 0, 1])) % 16
    for x, y in [(2, 3), (3, 3), (4, 4), (11, 8), (12, 9), (13, 9), (6, 13), (7, 12)]:
        image.putpixel((x, y), PEAT_ROOT + (255,))
    return image


def large_fern():
    image = Image.new("RGBA", (16, 16))

    def put(x, y, shade):
        if 0 <= x < 16 and 0 <= y < 16:
            image.putpixel((x, y), FERN[shade] + (255,))

    for side, root, length, rise in FRONDS:
        for i in range(1, length + 1):
            x = (7 if side < 0 else 8) + side * i
            y = root - round(i * rise)
            put(x, y, 3 if i % 2 else 2)
            # the blade is two rows thick, three where it is widest, its upper edge lit
            if i < length:
                put(x, y - 1, 5 if i % 2 else 4)
            if 2 <= i < length - 1:
                put(x, y + 1, 1)
    for y in range(1, 16):
        put(7, y, 1 if y % 3 else 0)
        put(8, y, 2 if y % 3 else 1)
    for x, y, shade in [(7, 0, 4), (8, 1, 5), (7, 1, 3)]:
        put(x, y, shade)
    return image


def leaf_litter():
    rng = random.Random(4)
    image = Image.new("RGBA", (16, 16))
    # about a leaf in each square of 4 columns, moved about, so that they lie evenly
    squares = [(x, z) for x in range(4) for z in range(4)]
    rng.shuffle(squares)
    for index, (x, y) in enumerate(squares):
        x, y = 4 * x + rng.randrange(4), 4 * y + rng.randrange(4)
        shades = LEAVES[index % len(LEAVES)]
        for dx, dy, shade in rng.choice(LEAF_SHAPES):
            image.putpixel(((x + dx) % 16, (y + dy) % 16), shades[shade] + (255,))
    return image


def main():
    peat().save(BLOCKS / "Peat.png")
    large_fern().save(BLOCKS / "LargeFern.png")
    drawn(LAVENDER_DRAWING, LAVENDER).save(BLOCKS / "Lavender.png")
    leaf_litter().save(BLOCKS / "LeafLitter.png")


if __name__ == "__main__":
    main()
