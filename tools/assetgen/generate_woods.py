"""Draws the textures of the maple and the larch, two woods that the texture pack lacks, from the
textures of the game that came from it: each is the drawing of a wood of the pack, its every
pixel given the colour of the same rank of lightness along a ramp of the new wood's colours.

- the maple: a warm reddish-brown bark and planks (from the oak's), leaves of a fixed autumn red
  and orange (from the oak's) and its sapling (the oak's);
- the larch: a reddish bark close to the spruce's, warm honey planks (from the spruce's), pale
  golden needles (from the spruce's) and its sapling (the spruce's).

It also warms and lightens the leaves of the birch, which the pack draws in a bluish grey that the
colours of the climate turn dull (drawn over themselves: the shades keep their ranks).

The leaves of the two woods are drawn in their colours, not tinted by the climate (`tint: None` in
`assets/content/rustcraft/nature.ron`). Their doors and trapdoors, and the icons of their slabs,
stairs, fence gates, tables and chairs, are drawn after these from their planks: run this one,
then `palette` and `furniture`.

Usage: python3 tools/assetgen/generate_woods.py (needs Pillow)
"""

from pathlib import Path

from PIL import Image

BLOCKS = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "blocks"

# The ramps, from the darkest shade to the lightest
MAPLE_BARK = [(50, 26, 22), (82, 44, 34), (112, 62, 46), (140, 84, 62), (164, 106, 80)]
MAPLE_WOOD = [(92, 44, 32), (124, 62, 44), (152, 82, 58), (176, 104, 76), (198, 128, 96)]
MAPLE_LEAVES = [(98, 20, 14), (152, 32, 18), (196, 56, 22), (224, 94, 30), (236, 140, 46)]
BIRCH_LEAVES = [(112, 112, 78), (140, 140, 98), (168, 168, 118), (186, 186, 134), (206, 206, 152)]
LARCH_BARK = [(34, 20, 18), (56, 32, 26), (80, 46, 34), (104, 62, 44), (126, 80, 58)]
LARCH_WOOD = [(122, 74, 44), (152, 96, 58), (178, 120, 76), (200, 144, 96), (220, 168, 118)]
LARCH_NEEDLES = [(80, 90, 32), (120, 128, 42), (160, 160, 56), (196, 188, 80), (222, 212, 116)]


def load(name):
    return Image.open(BLOCKS / f"{name}.png").convert("RGBA")


def luminance(pixel):
    r, g, b = pixel[:3]
    return 0.299 * r + 0.587 * g + 0.114 * b


def along(ramp, t):
    """The colour at `t`, from 0 to 1, along `ramp`."""
    at = t * (len(ramp) - 1)
    i = min(int(at), len(ramp) - 2)
    f = at - i
    return tuple(round(a + (b - a) * f) for a, b in zip(ramp[i], ramp[i + 1]))


def ramped(image, ramp, keep=lambda pixel: True, out=None):
    """`image` with each opaque pixel that `keep` takes given the colour of `ramp` of the rank of
    its lightness among them; the others as they are, or as in `out` when given."""
    taken = [p for p in image.getdata() if p[3] > 0 and keep(p)]
    levels = sorted({luminance(p) for p in taken})
    out = image.copy() if out is None else out
    for y in range(image.height):
        for x in range(image.width):
            p = image.getpixel((x, y))
            if p[3] == 0 or not keep(p):
                continue
            rank = levels.index(luminance(p)) / max(1, len(levels) - 1)
            out.putpixel((x, y), along(ramp, rank) + (p[3],))
    return out


def green(pixel):
    """Whether a pixel of a sapling is of its leaves rather than of its stem."""
    r, g, b = pixel[:3]
    return g > r


def wood(name, bark_from, top_from, planks_from, bark, planks):
    ramped(load(bark_from), bark).save(BLOCKS / f"{name}Log.png")
    # the rings of the cut take the colours of the planks, its rim of bark, the darkest, the bark's
    ramped(load(top_from), bark[:2] + planks[1:]).save(BLOCKS / f"{name}LogTop.png")
    ramped(load(planks_from), planks).save(BLOCKS / f"{name}Planks.png")


def leaves(name, leaves_from, sapling_from, leaf, bark):
    ramped(load(leaves_from), leaf).save(BLOCKS / f"{name}Leaves.png")
    sapling = load(sapling_from)
    drawn = ramped(sapling, leaf, green)
    ramped(sapling, bark, lambda pixel: not green(pixel), drawn).save(BLOCKS / f"{name}Sapling.png")


def main():
    wood("Maple", "OakLog", "OakLogTop", "OakPlanks", MAPLE_BARK, MAPLE_WOOD)
    ramped(load("BirchLeaves"), BIRCH_LEAVES).save(BLOCKS / "BirchLeaves.png")
    leaves("Maple", "OakLeaves", "OakSapling", MAPLE_LEAVES, MAPLE_BARK)
    wood("Larch", "SpruceLog", "SpruceLogTop", "SprucePlanks", LARCH_BARK, LARCH_WOOD)
    leaves("Larch", "SpruceLeaves", "SpruceSapling", LARCH_NEEDLES, LARCH_BARK)


if __name__ == "__main__":
    main()
