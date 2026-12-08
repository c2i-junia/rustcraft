"""Draws the textures of the air accessories (docs/design/air-accessories.md), 16x16 items in
data/graphics/base_textures/items/ and a 9x9 HUD icon:

- GustFeather.png: the Feather of the pack, blown pale blue, a streak of wind by its tip.
- GustAnklet.png: a leather band laced with rope, a gust feather hanging from it.
- RocketBoots.png: the Iron Boots of the pack, copper at the cuffs and a copper nozzle through
  each heel, a lick of flame under it.
- hud/rocket_fuel.png: a flame, the fuel of the Rocket Boots on the HUD
  (`client/src/ui/hud/rocket_fuel.rs`), in the palette of hud/flap.png.

Pixel Perfection has none of them (Minecraft has none): the feather and the boots are derived
from the pack's textures already here, the anklet drawn in the leather and rope palette of
generate_body_accessories.py.

Usage: python3 scripts/generate_air_accessories.py
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ITEMS = ROOT / "data" / "graphics" / "base_textures" / "items"
HUD = ROOT / "data" / "graphics" / "hud"

OUTLINE = (43, 47, 54, 255)


def hex_rgba(code):
    code = code.lstrip("#")
    return tuple(int(code[i : i + 2], 16) for i in (0, 2, 4)) + (255,)


def from_rows(rows, palette):
    """An image of `rows`, one character a pixel, `.` transparent, the others keys of
    `palette`."""
    image = Image.new("RGBA", (len(rows[0]), len(rows)), (0, 0, 0, 0))
    for y, row in enumerate(rows):
        for x, key in enumerate(row):
            if key != ".":
                image.putpixel((x, y), hex_rgba(palette[key]))
    return image


# The feather's tones, from the darkest of the pack's shaft to its lightest vane, blown blue
GUST = {
    (122, 96, 96): "#3d5f7a",
    (175, 139, 139): "#5f8fb0",
    (198, 167, 165): "#86b6d2",
    (206, 187, 185): "#a7d2e6",
    (221, 203, 199): "#c6e6f2",
    (229, 221, 220): "#eef9fc",
}
WIND = "#d8f2fa"


def gust_feather():
    feather = Image.open(ITEMS / "Feather.png").convert("RGBA")
    out = Image.new("RGBA", feather.size, (0, 0, 0, 0))
    for y in range(16):
        for x in range(16):
            pixel = feather.getpixel((x, y))
            if pixel[3] == 0:
                continue
            out.putpixel((x, y), hex_rgba(GUST.get(pixel[:3], "#a7d2e6")))
    # A streak of wind off the tip, curling back
    for x, y in [(15, 3), (15, 4), (14, 5)]:
        if out.getpixel((x, y))[3] == 0:
            out.putpixel((x, y), hex_rgba(WIND))
    return out


ANKLET = {
    "o": "#2b2f36",  # outline
    "L": "#8a5a32",  # leather
    "d": "#5e3b1f",  # leather, shaded
    "t": "#b07a48",  # leather, lit
    "r": "#c9a66b",  # rope
    "R": "#9b7d4c",  # rope, shaded
    "f": "#c6e6f2",  # gust feather
    "F": "#86b6d2",  # gust feather, shaded
    "s": "#3d5f7a",  # its shaft
    "w": "#eef9fc",  # its light edge
}


def gust_anklet():
    """A leather band seen a little from above, laced with rope where it closes at the front,
    and a gust feather hanging from the knot."""
    rows = [
        "................",
        "................",
        "....oooooooo....",
        "..ooddddddddoo..",
        ".odLo......oLdo.",
        ".oLo........oLo.",
        ".otLoo....ooLLo.",
        "..otLLoooorLLo..",
        "...ottLLrRrto...",
        "....oooorRro....",
        ".......osfo.....",
        "......ofswo.....",
        "......oFsfo.....",
        "......oFfso.....",
        ".......oFo......",
        "........o.......",
    ]
    return from_rows(rows, ANKLET)


COPPER = {
    "o": "#2b2f36",
    "c": "#b8663a",  # copper
    "C": "#e39a5f",  # copper, lit
    "k": "#7a3f22",  # copper, shaded
    "y": "#ffec96",  # flame, hottest
    "e": "#fd9a32",  # flame
    "h": "#c03c0e",  # flame, its edge
}


def rocket_boots():
    """The Iron Boots of the pack, a copper band at the cuff and a copper nozzle through each
    heel, a lick of flame under it."""
    boots = Image.open(ITEMS / "IronBoots.png").convert("RGBA")
    out = boots.copy()
    put = lambda x, y, key: out.putpixel((x, y), hex_rgba(COPPER[key]))
    for left in (1, 9):
        # The cuff: a copper band under the outline of the top
        put(left + 1, 4, "C")
        put(left + 2, 4, "c")
        # The nozzle through the sole, under the heel, and the flame out of it
        put(left + 1, 12, "k")
        put(left + 2, 12, "c")
        for x, y, key in [(left + 1, 13, "y"), (left + 2, 13, "e"), (left + 1, 14, "e"),
                          (left + 2, 14, "h"), (left + 1, 15, "h")]:
            put(x, y, key)
    return out


FLAME = {
    "a": "#340c06",  # outline
    "b": "#ffec96",  # hottest
    "c": "#fdb83c",
    "e": "#ff9632",
    "f": "#e66e16",
    "g": "#d45412",
    "h": "#c03c0e",
}


def fuel_icon():
    """A flame, 9x9, in the palette of hud/flap.png."""
    rows = [
        "....a....",
        "...afa...",
        "...afa.a.",
        "..afea.ag",
        ".afecfaga",
        ".afcbcfea",
        "agecbbcfa",
        "ahfcbbfha",
        ".aahhhaa.",
    ]
    return from_rows(rows, FLAME)


def write(path, image):
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path)
    print(path.relative_to(ROOT))


def main():
    write(ITEMS / "GustFeather.png", gust_feather())
    write(ITEMS / "GustAnklet.png", gust_anklet())
    write(ITEMS / "RocketBoots.png", rocket_boots())
    write(HUD / "rocket_fuel.png", fuel_icon())


if __name__ == "__main__":
    main()
