"""Cuts the faces of the beds out of the bed sheets of Pixel Perfection CE
(assets/minecraft/textures/entity/bed/<colour>.png, 64x64), for the model of a bed
(client/src/world/rendering/voxel.rs, `VoxelShape::bed`), and copies its bed items
(assets/minecraft/textures/item/<colour>_bed.png) as the icons of the bedrolls.

A half of a bed is a mattress 16 wide, 16 long and 6 thick on legs 3 high; on the sheet, the head
is the box at (0, 0), the foot the box at (0, 22), and the legs the boxes at (50, 0..18). For each
bedroll (`Bedroll` is the red one), in the frame of the model, the head toward +Z:

- <Bedroll>HeadTop and <Bedroll>FootTop, the top of each half seen from above, the north (-Z, the
  foot) up: the pillow at the bottom of the head's;
- <Bedroll>HeadSides and <Bedroll>FootSides: in rows 0 to 5 the side of the half seen from the
  west (-X), the foot on the left, its top up (the east side is its mirror); in rows 6 to 11 the
  end of the half, its top up: the wooden head board, the end of the blanket at the foot.

And for all of them BedBottom, the planks under the mattress, and BedLeg, the four sides of a leg
in rows 0 to 2, its bottom under the first in rows 3 to 5.

Usage: python3 tools/assetgen/generate_beds.py path/to/textures (the folder that holds entity/bed/ and
item/, the standard library only)
"""

import shutil
import sys
from pathlib import Path

from generate_large_chest import BLOCKS, load, save

ITEMS = BLOCKS.parent / "items"

COLOURS = {
    "Bedroll": "red",
    "WhiteBedroll": "white",
    "OrangeBedroll": "orange",
    "MagentaBedroll": "magenta",
    "LightBlueBedroll": "light_blue",
    "YellowBedroll": "yellow",
    "LimeBedroll": "lime",
    "PinkBedroll": "pink",
    "GrayBedroll": "gray",
    "LightGrayBedroll": "light_gray",
    "CyanBedroll": "cyan",
    "PurpleBedroll": "purple",
    "BlueBedroll": "blue",
    "BrownBedroll": "brown",
    "GreenBedroll": "green",
    "BlackBedroll": "black",
}


def region(sheet, x, y, width, height):
    return [row[x : x + width] for row in sheet[y : y + height]]


def turned(rows):
    """`rows` turned half a turn."""
    return [row[::-1] for row in rows[::-1]]


def sides(side, end, end_flipped):
    """The tile of the sides of a half: its side `side` (6 columns, the bottom on the left, 16
    rows, the head at the top) seen from the west, and its end `end` (16 columns, 6 rows, the top
    at the bottom), mirrored when `end_flipped`."""
    west = [[side[15 - u][5 - r] for u in range(16)] for r in range(6)]
    end = [row[::-1] if end_flipped else row for row in end[::-1]]
    rows = west + end
    return rows + [rows[-1]] * (16 - len(rows))


def main():
    textures = Path(sys.argv[1])
    for name, colour in COLOURS.items():
        sheet = load(textures / "entity" / "bed" / f"{colour}.png")
        assert len(sheet) == 64 and len(sheet[0]) == 64, "the 64x64 sheet of a bed"
        save(f"{name}HeadTop", turned(region(sheet, 6, 6, 16, 16)))
        save(f"{name}FootTop", turned(region(sheet, 6, 28, 16, 16)))
        head_end = region(sheet, 6, 0, 16, 6)
        save(f"{name}HeadSides", sides(region(sheet, 0, 6, 6, 16), head_end, True))
        foot_end = region(sheet, 22, 22, 16, 6)
        save(f"{name}FootSides", sides(region(sheet, 0, 28, 6, 16), foot_end, False))
        shutil.copyfile(textures / "item" / f"{colour}_bed.png", ITEMS / f"{name}.png")
    sheet = load(textures / "entity" / "bed" / "red.png")
    save("BedBottom", region(sheet, 28, 6, 16, 16))
    leg_sides = region(sheet, 50, 3, 12, 3)
    leg = [[leg_sides[y % 3][x % 12] for x in range(16)] for y in range(16)]
    for y, row in enumerate(region(sheet, 56, 0, 3, 3)):
        leg[3 + y][0:3] = row
    save("BedLeg", leg)


if __name__ == "__main__":
    main()
