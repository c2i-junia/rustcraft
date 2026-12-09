"""Draws the textures of the air accessories (docs/rfcs/air-accessories.md), 16x16 items in
assets/graphics/base_textures/items/ and a 9x9 HUD icon:

- GustFeather.png: the Feather of the pack, blown pale blue, a streak of wind by its tip.
- GustAnklet.png: a leather band laced with rope, a gust feather hanging from it.
- RocketBoots.png: the Iron Boots of the pack, copper at the cuffs and a copper nozzle through
  each heel, a lick of flame under it.
- hud/rocket_fuel.png: a flame, the fuel of the Rocket Boots on the HUD
  (`client/src/ui/hud/rocket_fuel.rs`), in the palette of hud/flap.png.
- DownCape.png: a cape of cream wool on a leather collar, its hem fringed with feathers.
- SpringSoles.png: the Crampon Soles' leather sole on two iron coil springs, a red pad of
  bounce cap between them.
- AnvilHeels.png: the Leather Boots of the pack, a block of dark iron under each heel.
- GustBellows.png: leather bellows on wooden handles, a gust feather on the board, a copper
  nozzle blowing wind.
- DashBracer.png: a bronze bracer set with a purple crystal shard, a feather at its wrist and
  streaks of speed behind it.

Pixel Perfection has none of them (Minecraft has none): the feather and the boots are derived
from the pack's textures already here, the anklet, the cape, the bellows and the bracer drawn
in the leather and rope palette of generate_body_accessories.py and the pack's bronze, copper
and crystal shard.

Usage: python3 tools/assetgen/generate_air_accessories.py
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
ITEMS = ROOT / "assets" / "graphics" / "base_textures" / "items"
HUD = ROOT / "assets" / "graphics" / "hud"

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


CAPE = {
    "o": "#2b2f36",  # outline
    "L": "#8a5a32",  # leather collar
    "d": "#5e3b1f",  # leather, shaded
    "w": "#ebe3cf",  # wool
    "W": "#f8f3e6",  # wool, lit
    "s": "#c9bfa6",  # wool, shaded fold
    "f": "#ddcbc7",  # feather
    "F": "#af8b8b",  # feather, shaded
}


def down_cape():
    """A cape spread flat, seen from the back: a leather collar at the top, the wool falling
    wider in folds, a fringe of feathers along the hem."""
    rows = [
        "................",
        ".....oooooo.....",
        "....oLLLLLdo....",
        "...owdddddwWo...",
        "...oWwwswwwwo...",
        "..oWwwwswwswwo..",
        "..oWwwwswwswwo..",
        "..oWwwswwwswwo..",
        ".oWwwwswwwwswwo.",
        ".oWwwwswwwwswwo.",
        ".oWwwswwwwwwsso.",
        ".oWwwswwwwwwswo.",
        "oWwwwswwwwwwswwo",
        "ofFfFfFfFfFfFfFo",
        ".FofoFofoFofoFo.",
        "..o.o..o..o.o...",
    ]
    return from_rows(rows, CAPE)


SPRING = {
    "o": "#2b2f36",
    "e": "#98a0aa",  # iron
    "f": "#e4e8ec",  # iron, lit
    "g": "#6d747e",  # iron, shaded
    "r": "#c8352a",  # bounce cap
    "R": "#8f2119",  # bounce cap, shaded
}


def spring_soles():
    """The leather sole of the Crampon Soles, its spikes taken off, on two coil springs of iron,
    one under the heel and one under the toes, a red pad of bounce cap between them."""
    soles = Image.open(ITEMS / "CramponSoles.png").convert("RGBA")
    out = Image.new("RGBA", soles.size, (0, 0, 0, 0))
    # The sole, two pixels higher, to make room for the springs
    for y in range(3, 10):
        for x in range(16):
            out.putpixel((x, y - 2), soles.getpixel((x, y)))
    put = lambda x, y, key: out.putpixel((x, y), hex_rgba(SPRING[key]))
    for left in (2, 10):
        # A coil: three turns, lit on one side and shaded on the other
        for y, (a, b) in zip(range(8, 14), [("f", "g"), ("g", "e"), ("f", "g"), ("g", "e"),
                                             ("f", "g"), ("o", "o")]):
            put(left, y, a)
            put(left + 1, y, "e")
            put(left + 2, y, b)
        put(left - 1, 13, "o")
        put(left + 3, 13, "o")
    for x, y, key in [(6, 8, "r"), (7, 8, "r"), (8, 8, "R"), (6, 9, "R"), (7, 9, "R"), (8, 9, "o"),
                      (5, 8, "o"), (5, 9, "o"), (9, 8, "o"), (6, 10, "o"), (7, 10, "o")]:
        put(x, y, key)
    return out


ANVIL = {
    "o": "#2b2f36",
    "i": "#4a4f57",  # dark iron
    "I": "#6d747e",  # dark iron, lit
    "k": "#2f3339",  # dark iron, shaded
}


def anvil_heels():
    """The Leather Boots of the pack, a heavy block of dark iron under each heel, flared at its
    foot as an anvil is."""
    boots = Image.open(ITEMS / "LeatherBoots.png").convert("RGBA")
    out = boots.copy()
    put = lambda x, y, key: out.putpixel((x, y), hex_rgba(ANVIL[key]))
    for left in (1, 9):
        # The heel: the back of the boot from the ankle down cased in iron
        for y in range(9, 12):
            put(left, y, "o")
            put(left + 1, y, "I")
            put(left + 2, y, "i")
            put(left + 3, y, "k")
        # Under it, the block standing out below the sole, flared at its foot
        for x, key in zip(range(left, left + 4), "IiIk"):
            put(x, 12, key)
        for x, key in zip(range(left - 1, left + 5), "oIiiko"):
            if 0 <= x < 16:
                put(x, 13, key)
        for x in range(max(left - 1, 0), min(left + 5, 16)):
            put(x, 14, "o")
    return out


BELLOWS = {
    "o": "#2b2f36",  # outline
    "h": "#8f6a3e",  # wooden handle
    "H": "#6b4c2a",  # wooden handle, shaded
    "L": "#8a5a32",  # leather
    "d": "#5e3b1f",  # leather, shaded
    "t": "#b07a48",  # leather, lit
    "s": "#4a2e17",  # the pleats
    "f": "#c6e6f2",  # gust feather
    "F": "#86b6d2",  # gust feather, shaded
    "k": "#7a3f22",  # copper, shaded
    "c": "#b8663a",  # copper
    "C": "#e39a5f",  # copper, lit
    "w": "#d8f2fa",  # wind
}


def gust_bellows():
    """Leather bellows seen from above, their two handles at the back, a gust feather laid on
    the upper board, the pleats along the side, a copper nozzle at the front blowing wind."""
    rows = [
        "................",
        "............w...",
        "..............w.",
        "oo.........w....",
        "oHoooooo......w.",
        ".ohttttLoo..w...",
        "..otLLLffLoo....",
        "..oLLLfFLLLdoco.",
        "..oLLfFLLLLdkCCw",
        "..osssssssssokco",
        "..oLLLLLLLLdoo..",
        "..odLLLLLLdoo...",
        ".ohdddddddo.....",
        "oHoooooooo......",
        "oo..............",
        "................",
    ]
    return from_rows(rows, BELLOWS)


BRACER = {
    "o": "#2b2f36",  # outline
    "b": "#e0bd74",  # bronze, lit
    "B": "#bc9144",  # bronze
    "k": "#7d5d21",  # bronze, shaded
    "p": "#9b77e0",  # crystal shard
    "P": "#dcc8fb",  # crystal shard, lit
    "q": "#6d48b8",  # crystal shard, shaded
    "f": "#ddcbc7",  # feather
    "F": "#af8b8b",  # feather, shaded
    "w": "#d8f2fa",  # streak of speed
}


def dash_bracer():
    """A bronze bracer seen from the side, wider at the elbow, a purple crystal shard set in its
    middle, a feather tied at the wrist, and streaks of speed behind it."""
    rows = [
        "................",
        "................",
        "...oooooooooo...",
        "w.obbbbbbbbBBo..",
        "..obBBBoooBBBko.",
        "w.obBBoPpoBBBko.",
        "..obBopPppoBBko.",
        "w.obBoppqqoBBko.",
        "..obBBoqqoBBBko.",
        "w.obBBBooBBBBko.",
        "..obBBBBBBBBkko.",
        "...okkkkkkkkko..",
        "....ooooooooFo..",
        "...........ofFo.",
        "............oFfo",
        ".............oo.",
    ]
    return from_rows(rows, BRACER)


def write(path, image):
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path)
    print(path.relative_to(ROOT))


def main():
    write(ITEMS / "GustFeather.png", gust_feather())
    write(ITEMS / "GustAnklet.png", gust_anklet())
    write(ITEMS / "RocketBoots.png", rocket_boots())
    write(HUD / "rocket_fuel.png", fuel_icon())
    write(ITEMS / "DownCape.png", down_cape())
    write(ITEMS / "SpringSoles.png", spring_soles())
    write(ITEMS / "AnvilHeels.png", anvil_heels())
    write(ITEMS / "GustBellows.png", gust_bellows())
    write(ITEMS / "DashBracer.png", dash_bracer())


if __name__ == "__main__":
    main()
