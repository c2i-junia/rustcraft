"""Draws the space-tier textures (16x16) into assets/graphics/base_textures/:

- blocks/MeteoricIronOre.png: Stone of the pack with dark blue-purple metallic flecks.
- items/MeteoricIronIngot.png: the Iron Ingot of the pack recoloured dark steel-blue, with
  a faint purple sheen and Widmanstatten streaks.
- items/Jetpack.png: drawn, two metal tanks with red caps and orange nozzles.
- items/MagneticBoots.png: the Iron Boots of the pack, red magnet cuff with silver tips and a
  red sole plate.
- hud/weightless.png (9x9): a small ringed moon, the cue of the HUD that the player weighs less
  than the world (`client/src/ui/hud/weight.rs`), in the outline of hud/rocket_fuel.png.
- blocks/SpaceRegolith.png: the Pâle's loose skin (assets/content/space), the Gravel of the pack
  turned a pale cool grey.
- blocks/SpaceAnorthosite.png: the Pâle's pale stone, Pixel Perfection's block/calcite cooled to
  a grey white (fetched once into $SPACE_PP, /tmp/space_pp).
- blocks/SpaceRustDust.png, SpaceRustRock.png: Rouille's dust and rock, Pixel Perfection's
  block/red_sand and block/granite turned rustier.
- blocks/SpaceFrostIce.png: Givre's hard ice, Pixel Perfection's block/packed_ice deepened.
- blocks/SpaceFrostCrystal.png: its lit spires, Pixel Perfection's block/amethyst_block turned
  from violet to a pale cyan.

Pixel Perfection has none of them. Usage: python3 tools/assetgen/space/generate_space_textures.py
"""
import colorsys
import os
import urllib.request
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[3] / "assets/graphics/base_textures"
ITEMS, BLOCKS = ROOT / "items", ROOT / "blocks"
HUD = ROOT.parent / "hud"
PP_URL = ("https://raw.githubusercontent.com/NovaWostra/Pixel-Perfection-Chorus-Eddit/main/"
          "assets/minecraft/textures/")
PP_CACHE = Path(os.environ.get("SPACE_PP", "/tmp/space_pp"))


def rgba(code):
    return tuple(int(code[i:i + 2], 16) for i in (0, 2, 4)) + (255,)


def ore():
    img = Image.open(BLOCKS / "Stone.png").convert("RGBA")
    pal = {"d": "262a3c", "m": "3b4263", "h": "5d6a96", "p": "6b5a8e"}
    blobs = [  # (x, y, rows)
        (2, 2, ["dm", "mhd", ".dm"]),
        (9, 1, ["dd", "mpm", "dmh"]),
        (5, 8, ["dmd.", "mhpd", "dmmd", ".dd."]),
        (12, 10, ["dm", "mhd"]),
        (1, 12, ["dm", "dd"]),
        (10, 14, ["md"]),
        (14, 5, ["d", "m"]),
    ]
    for bx, by, rows in blobs:
        for dy, row in enumerate(rows):
            for dx, c in enumerate(row):
                if c != ".":
                    img.putpixel(((bx + dx) % 16, (by + dy) % 16), rgba(pal[c]))
    return img


def ingot():
    img = Image.open(ITEMS / "IronIngot.png").convert("RGBA")
    ramp = {"e5e4e0": "8d98bd", "c9c7c1": "707ca3", "afaca5": "5b6690", "938e88": "4c5578",
            "847e77": "434a69", "6b635e": "363b57", "54514f": "262a40"}
    for y in range(16):
        for x in range(16):
            r, g, b, a = img.getpixel((x, y))
            if a:
                img.putpixel((x, y), rgba(ramp["%02x%02x%02x" % (r, g, b)]))
    # purple sheen and a few Widmanstatten streaks
    for x, y in [(7, 4), (8, 5), (9, 6), (6, 7), (7, 8), (8, 9), (10, 10), (11, 11)]:
        img.putpixel((x, y), rgba("7c6fa8" if (x + y) % 2 else "6a73a0"))
    for x, y in [(8, 3), (6, 9), (4, 10), (10, 6)]:
        img.putpixel((x, y), rgba("9b8ec4"))
    return img


def jetpack():
    img = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
    c = {"o": "2b2f36", "h": "e4e8ec", "l": "b9c0c8", "m": "98a0aa", "d": "6d747e",
         "r": "c03c0e", "R": "e5572a", "y": "fd9a32", "Y": "ffec96", "k": "4a5b73"}
    tank = [
        "oooooo",
        "oRyyro",
        "orrrro",
        "ohlmdo",
        "ohlmdo",
        "orrrro",
        "ohlmdo",
        "ohlmdo",
        "olmmdo",
        "oddddo",
    ]
    nozzle = ["okkko", "oyyro", "oYyro", ".rr.."]
    for x0 in (1, 9):
        for dy, row in enumerate(tank):
            for dx, ch in enumerate(row):
                img.putpixel((x0 + dx, 2 + dy), rgba(c[ch]))
        for dy, row in enumerate(["okko", "oyro", "oYyr", ".rr."]):
            for dx, ch in enumerate(row):
                if ch != ".":
                    img.putpixel((x0 + 1 + dx, 12 + dy), rgba(c[ch]))
    # connector pipe between the tanks, and a strap hint
    for y, cols in ((5, "mm"), (9, "mm")):
        for dx, ch in enumerate(cols):
            img.putpixel((7 + dx, y), rgba(c["m"]))
    for x in (7, 8):
        img.putpixel((x, 4), rgba(c["o"]))
        img.putpixel((x, 6), rgba(c["o"]))
        img.putpixel((x, 8), rgba(c["o"]))
        img.putpixel((x, 10), rgba(c["o"]))
    return img


def magnetic_boots():
    img = Image.open(ITEMS / "IronBoots.png").convert("RGBA")
    for x0 in (0, 8):
        # magnet cuff: red with silver tips
        img.putpixel((x0 + 2, 4), rgba("e0463a"))
        img.putpixel((x0 + 3, 4), rgba("b02a2a"))
        img.putpixel((x0 + 2, 5), rgba("b02a2a"))
        img.putpixel((x0 + 3, 5), rgba("8a1f24"))
        for x in range(x0 + 2, x0 + 4):
            img.putpixel((x, 3), rgba("2b2f36"))
        img.putpixel((x0 + 2, 6), rgba("e4e8ec"))
        img.putpixel((x0 + 3, 6), rgba("b9c0c8"))
        # sole plate: red with silver end caps
        row = ["b9c0c8", "e0463a", "c03030", "c03030", "a82828", "8a1f24", "b9c0c8"]
        for i, col in enumerate(row):
            img.putpixel((x0 + 1 + i, 11), rgba(col))
        for i in range(1, 8):
            img.putpixel((x0 + i, 12), rgba("2b2f36"))
    return img


def weightless():
    img = Image.new("RGBA", (9, 9), (0, 0, 0, 0))
    c = {"a": "2b2f36", "h": "e4f1fb", "b": "a9d4f5", "c": "6aa5d8", "d": "3f6fa3",
         "r": "f3dc8a", "s": "b8973f"}
    rows = [
        "......rs.",
        "...aaar..",
        "..abhrca.",
        ".abbrccda",
        ".abrccdda",
        ".arccddda",
        "rrcccddaa",
        "s.adddda.",
        "...aaaa..",
    ]
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch != ".":
                img.putpixel((x, y), rgba(c[ch]))
    return img


def pp(path):
    """Pixel Perfection's texture `path` (`block/calcite.png`) as RGBA, fetched once."""
    file = PP_CACHE / path.replace("/", "_")
    if not file.exists():
        PP_CACHE.mkdir(parents=True, exist_ok=True)
        file.write_bytes(urllib.request.urlopen(PP_URL + path).read())
    return Image.open(file).convert("RGBA")


def regolith():
    img = Image.open(BLOCKS / "Gravel.png").convert("RGBA")
    for y in range(16):
        for x in range(16):
            r, g, b, a = img.getpixel((x, y))
            h, l, s = colorsys.rgb_to_hls(r / 255, g / 255, b / 255)
            # a cool grey, lighter than the gravel, its grains kept
            r, g, b = colorsys.hls_to_rgb(0.6, min(1.0, 0.85 * l + 0.22), 0.05)
            img.putpixel((x, y), (round(r * 255), round(g * 255), round(b * 255), a))
    return img


def anorthosite():
    img = pp("block/calcite.png")
    for y in range(16):
        for x in range(16):
            r, g, b, a = img.getpixel((x, y))
            img.putpixel((x, y), (round(r * 0.93), round(g * 0.94), round(b * 0.97), a))
    return img


def toned(path, hue, light, grey=1.0):
    """Pixel Perfection's `path` with the hue `hue`, its lightness through `light`, its
    saturation times `grey`."""
    img = pp(path)
    for y in range(img.height):
        for x in range(img.width):
            r, g, b, a = img.getpixel((x, y))
            h, l, s = colorsys.rgb_to_hls(r / 255, g / 255, b / 255)
            r, g, b = colorsys.hls_to_rgb(hue, min(1.0, max(0.0, light(l))), min(1.0, s * grey))
            img.putpixel((x, y), (round(r * 255), round(g * 255), round(b * 255), a))
    return img


def main():
    for path, im in [(BLOCKS / "MeteoricIronOre.png", ore()), (ITEMS / "MeteoricIronIngot.png", ingot()),
                     (ITEMS / "Jetpack.png", jetpack()), (ITEMS / "MagneticBoots.png", magnetic_boots()),
                     (HUD / "weightless.png", weightless()), (BLOCKS / "SpaceRegolith.png", regolith()),
                     (BLOCKS / "SpaceAnorthosite.png", anorthosite()),
                     (BLOCKS / "SpaceRustDust.png", toned("block/red_sand.png", 0.05, lambda l: 0.14 + 0.6 * l, 0.6)),
                     (BLOCKS / "SpaceRustRock.png", toned("block/granite.png", 0.035, lambda l: 0.62 * l, 1.5)),
                     (BLOCKS / "SpaceFrostIce.png", toned("block/packed_ice.png", 0.565, lambda l: 0.93 * l, 1.1)),
                     (BLOCKS / "SpaceFrostCrystal.png",
                      toned("block/amethyst_block.png", 0.49, lambda l: 0.35 + 0.75 * l, 1.3))]:
        im.save(path)
        print("wrote", path)


if __name__ == "__main__":
    main()
