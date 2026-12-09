"""Cuts the inside of a chest drawn open out of the chest's sheet of Pixel Perfection CE
(assets/minecraft/textures/entity/chest/normal.png, 64x64), for the lids of the chests
(client/src/world/chest_lids.rs):

- ChestInside, the inside of its body seen from above: the top of the body's box on the sheet;
- ChestLidInside, the inside of its lid seen from below: the bottom of the lid's box;
- their halves of a large chest, ChestInside{Left,Right} and ChestLidInside{Left,Right}, without
  their wall on the side of the other half, as ChestTopOpen{Left,Right} lose their rim.

Each part of the sheet is 14x14 and upside down (since Minecraft 1.15): it is turned upright
and grown to 16x16 by repeating its edges.

Usage: python3 tools/assetgen/generate_chest_inside.py path/to/normal.png (the standard library only)
"""

import sys
from pathlib import Path

from generate_large_chest import columns, load, save


def part(sheet, u, v):
    """The 14x14 part of `sheet` at (u, v), upright, grown to 16x16 by repeating its edges."""
    rows = [row[u : u + 14] for row in sheet[v : v + 14]][::-1]
    rows = [[row[0], *row, row[-1]] for row in rows]
    return [rows[0], *rows, rows[-1]]


def main():
    sheet = load(Path(sys.argv[1]))
    assert len(sheet) == 64 and len(sheet[0]) == 64, "the 64x64 sheet of the chest"
    body, lid = part(sheet, 28, 19), part(sheet, 28, 0)
    save("ChestInside", body)
    save("ChestLidInside", lid)
    # the body: a border, a rim and the shadow of the wall on the left; a rim and a border on
    # the right
    save("ChestInsideLeft", columns(body, [*range(6, 12), *range(6, 16)]))
    save("ChestInsideRight", columns(body, [*range(12), 8, 9, 10, 11]))
    # the lid: three columns of its sides on the left and on the right
    save("ChestLidInsideLeft", columns(lid, [3, 4, 5, *range(3, 16)]))
    save("ChestLidInsideRight", columns(lid, [*range(13), 10, 11, 12]))


if __name__ == "__main__":
    main()
