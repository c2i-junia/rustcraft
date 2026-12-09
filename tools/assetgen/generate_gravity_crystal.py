"""Draws the textures of the gravity crystal, which the texture pack has no block like:

- blocks/GravityCrystal: the facets of a cut teal gem, lit from the top left, which the gem of
  the block shows a part of;
- blocks/GravityCrystalOut: the same facets in slate grey, for a crystal the signal put out;
- items/GravityCrystal: the gem floating over its slate socket, with two motes.

The socket of the block is the game's polished slate (blocks/PolishedSlate).

Usage: python3 tools/assetgen/generate_gravity_crystal.py (needs Pillow)
"""

from pathlib import Path

from PIL import Image

TEXTURES = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures"
SIZE = 16


def rgb(hex_colour):
    return tuple(int(hex_colour[i : i + 2], 16) for i in (0, 2, 4)) + (255,)


LIT = {
    "edge": rgb("0a7864"),
    "dark": rgb("159e84"),
    "mid": rgb("20c4a0"),
    "light": rgb("78f0d6"),
    "glint": rgb("dcfff6"),
}
OUT = {
    "edge": rgb("1e2a2c"),
    "dark": rgb("2c3a3d"),
    "mid": rgb("3b4b4f"),
    "light": rgb("56686c"),
    "glint": rgb("7a8c90"),
}
GLINTS = [(2, 2), (10, 2), (6, 6), (14, 6), (2, 10), (10, 10), (6, 14), (14, 14)]

ICON = [
    "................",
    ".......#........",
    "......#W#.......",
    ".....#WLM#......",
    ".....#LMMD#.....",
    "....#WLMMMD#....",
    "....#LMMMMD#....",
    "...#WLMMMMMD#...",
    "....#DMMMMD#....",
    ".....#DMMD#.....",
    "......#DD#......",
    ".......##.....W.",
    "..L.............",
    "...#sssssssss#..",
    "..#SSSGGGGSSSS#.",
    "..#############.",
]
ICON_COLOURS = {
    "#": rgb("102a28"),
    "W": rgb("dcfff6"),
    "L": rgb("78f0d6"),
    "M": rgb("20c4a0"),
    "D": rgb("0a7864"),
    "s": rgb("343c44"),
    "S": rgb("545e68"),
    "G": rgb("28e6be"),
}


def facets(palette):
    """Lozenges 8 texels wide, their upper left halves lit."""
    image = Image.new("RGBA", (SIZE, SIZE))
    for y in range(SIZE):
        for x in range(SIZE):
            u, v = (x + y) % 8, (x - y) % 8
            if u == 0 or v == 0:
                colour = palette["edge"]
            elif u < 4 and v < 4:
                colour = palette["light"]
            elif u >= 4 and v >= 4:
                colour = palette["dark"]
            else:
                colour = palette["mid"]
            image.putpixel((x, y), colour)
    for glint in GLINTS:
        image.putpixel(glint, palette["glint"])
    return image


def icon():
    image = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    for y, row in enumerate(ICON):
        for x, key in enumerate(row):
            if key != ".":
                image.putpixel((x, y), ICON_COLOURS[key])
    return image


def main():
    facets(LIT).save(TEXTURES / "blocks" / "GravityCrystal.png")
    facets(OUT).save(TEXTURES / "blocks" / "GravityCrystalOut.png")
    icon().save(TEXTURES / "items" / "GravityCrystal.png")


if __name__ == "__main__":
    main()
