"""Draws the textures of the Abyss pack that Pixel Perfection has none of: the glyph of its Bornes
(blocks/AbyssGlyph.png, an amber sign cut in our chiseled slate), and the textures of the life
of the precipice: the bracket's sides and cap, the cliff beard, the leaning tree (log, heart,
planks, leaves), the plume, the wyvern egg, the wyvern scale and the parasol silk; and those
of the creatures under the Veil: the garden tortoise's egg, the weaver's web and its silk, the
root prowler's claw and the climbing claws, and the mist snatcher's veil jelly.
Some are Pixel Perfection's (XSSheep's, kept up by Nova_Wostra,
https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit), recoloured or put together here:
their sources are fetched from its `assets/minecraft/textures/` into `/tmp/abyss_pp` (or
$ABYSS_PP). The same seeds draw them again.

Usage: python3 tools/assetgen/abyss_textures.py
"""

import os
import struct
import urllib.request
import zlib
from pathlib import Path

from PIL import Image

TEXTURES = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures"
BLOCKS = TEXTURES / "blocks"
ITEMS = TEXTURES / "items"
PP_URL = ("https://raw.githubusercontent.com/NovaWostra/Pixel-Perfection-Chorus-Eddit/main/"
          "assets/minecraft/textures/")
PP_CACHE = Path(os.environ.get("ABYSS_PP", "/tmp/abyss_pp"))
SIZE = 16


class Random:
    """A small linear congruential generator, so that the textures do not change with Python."""

    def __init__(self, seed):
        self.state = seed

    def next(self):
        self.state = (self.state * 1103515245 + 12345) & 0x7FFFFFFF
        return self.state

    def below(self, count):
        return (self.next() >> 8) % count


def png(width, height, pixels):
    """`pixels`, rows of RGBA quadruples, as a PNG."""
    raw = b"".join(b"\0" + b"".join(bytes(p) for p in row) for row in pixels)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


# The glyph, in the slate's carved panel (x and y 3 to 12): an arrow down into a ring, the
# shaft. `#` is the lit amber, `+` its darker edge.
GLYPH = [
    "................",
    "................",
    "................",
    "................",
    ".......##.......",
    ".....#.##.#.....",
    "......####......",
    ".......##.......",
    ".......##.......",
    "......####......",
    ".....#....#.....",
    ".....#....#.....",
    "......####......",
    "................",
    "................",
    "................",
]
AMBER = (255, 196, 84, 255)
EDGE = (214, 120, 36, 255)


def glyph():
    slate = Image.open(BLOCKS / "ChiseledSlate.png").convert("RGBA")
    rows = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            if GLYPH[y][x] == "#":
                row.append(AMBER)
            elif y > 0 and x > 0 and GLYPH[y - 1][x - 1] == "#":
                # lit from the top left: the cut's lower right edge glows darker
                row.append(EDGE)
            else:
                row.append(slate.getpixel((x, y)))
        rows.append(row)
    (BLOCKS / "AbyssGlyph.png").write_bytes(png(SIZE, SIZE, rows))


def pp(path):
    """Pixel Perfection's texture `path` (`block/vine.png`) as 16x16 RGBA, fetched once."""
    file = PP_CACHE / path.replace("/", "_")
    if not file.exists():
        PP_CACHE.mkdir(parents=True, exist_ok=True)
        file.write_bytes(urllib.request.urlopen(PP_URL + path).read())
    image = Image.open(file).convert("RGBA")
    assert image.size == (SIZE, SIZE), path
    return image


def luma(pixel):
    return (pixel[0] * 299 + pixel[1] * 587 + pixel[2] * 114) // 1000


def clamp(value):
    return max(0, min(255, int(value)))


def remap(image, colour):
    """`image` with each opaque pixel recoloured by `colour(luma, x, y)`, its alpha kept."""
    out = image.copy()
    for y in range(SIZE):
        for x in range(SIZE):
            pixel = image.getpixel((x, y))
            if pixel[3]:
                r, g, b = colour(luma(pixel), x, y)
                out.putpixel((x, y), (clamp(r), clamp(g), clamp(b), pixel[3]))
    return out


def mix(a, b, part):
    """`a` toward `b` by `part` (0 to 1)."""
    return tuple(clamp(a[i] + (b[i] - a[i]) * part) for i in range(3))


def bracket():
    """A fungus shelf: the cap of the brown mushroom, paler at its rim; its sides the cap over a
    pale rim and the cream gills; its underside the gills."""
    cap = pp("block/brown_mushroom_block.png")
    rim = pp("block/mushroom_stem.png")
    gills = pp("block/mushroom_block_inside.png")
    top = cap.copy()
    for y in range(SIZE):
        for x in range(SIZE):
            if min(x, y, SIZE - 1 - x, SIZE - 1 - y) == 0:
                top.putpixel((x, y), mix(cap.getpixel((x, y)), rim.getpixel((x, y)), 0.55) + (255,))
    side = cap.copy()
    for y in range(SIZE):
        source = cap if y < 11 else rim if y < 14 else gills
        for x in range(SIZE):
            side.putpixel((x, y), source.getpixel((x, y)))
    (BLOCKS / "AbyssBracketTop.png").write_bytes(png_of(top))
    (BLOCKS / "AbyssBracket.png").write_bytes(png_of(side))
    (BLOCKS / "AbyssBracketBottom.png").write_bytes(png_of(gills))


def png_of(image):
    return png(image.width, image.height,
               [[image.getpixel((x, y)) for x in range(image.width)] for y in range(image.height)])


def cliff_beard():
    """Grey-green strands of lichen: Pixel Perfection's vine, greyed and greened."""
    vine = remap(pp("block/vine.png"),
                 lambda l, x, y: (l * 0.78 + 8, l * 0.95 + 22, l * 0.72 + 12))
    (BLOCKS / "AbyssCliffBeard.png").write_bytes(png_of(vine))


def leaning_tree():
    """Pale silver bark with no black marks, a dark red-brown heart, silver-green leaves. The
    bark is the oak's grain turned silver: the birch's, with its marks taken out, read as stone
    from the lip."""
    def bark(l, x, y):
        v = 96 + l * 0.85
        return (v - 4, v, v - 1)

    log = remap(pp("block/oak_log.png"), bark)
    top = pp("block/birch_log_top.png")
    heart = top.copy()
    for y in range(SIZE):
        for x in range(SIZE):
            l = luma(top.getpixel((x, y)))
            if min(x, y, SIZE - 1 - x, SIZE - 1 - y) == 0:
                colour = bark(l, x, y)
            else:
                colour = (30 + l * 0.38, 12 + l * 0.2, 10 + l * 0.18)
            heart.putpixel((x, y), tuple(clamp(c) for c in colour) + (255,))
    planks = remap(pp("block/birch_planks.png"),
                   lambda l, x, y: (l * 0.9 + 14, l * 0.92 + 14, l * 0.9 + 12))
    leaves = remap(pp("block/birch_leaves.png"),
                   lambda l, x, y: (l * 0.72 + 10, l * 0.95 + 14, l * 0.78 + 10))
    (BLOCKS / "AbyssLeaningLog.png").write_bytes(png_of(log))
    (BLOCKS / "AbyssLeaningLogTop.png").write_bytes(png_of(heart))
    (BLOCKS / "AbyssLeaningPlanks.png").write_bytes(png_of(planks))
    (BLOCKS / "AbyssLeaningLeaves.png").write_bytes(png_of(leaves))


def drawn(rows, key):
    """A tile from rows of characters, `key` giving the RGBA of each; `.` is clear."""
    return [[key.get(c, (0, 0, 0, 0)) for c in row] for row in rows]


# The plume: `#` white, `+` pale blue-grey in the shade of the feathers, `s` the stem, `S` the
# stem's shade.
PLUME = [
    ".......#........",
    "......###....+..",
    ".....+###+..+#+.",
    "....+#####+.+##.",
    "...+#######+.+#+",
    "....+#####+..+s.",
    ".....+###+..+#s.",
    "......+#+....+s.",
    ".......s.....s..",
    ".......s.....s..",
    "......Ss....Ss..",
    "......s.....s...",
    "......s.....s...",
    "......Ss....s...",
    ".......s....s...",
    ".......s....s...",
]
PLUME_KEY = {
    "#": (248, 248, 252, 255),
    "+": (206, 216, 230, 255),
    "s": (132, 156, 112, 255),
    "S": (98, 124, 84, 255),
}


def plume():
    (BLOCKS / "AbyssPlume.png").write_bytes(png(SIZE, SIZE, drawn(PLUME, PLUME_KEY)))


def wyvern_egg():
    """A grey egg banded in the strata of the cliff, speckled."""
    random = Random(0xE66)
    bands = [(170, 166, 158), (142, 140, 136), (188, 178, 160), (122, 120, 120), (160, 150, 138)]
    rows = []
    for y in range(SIZE):
        band = bands[(y // 3) % len(bands)]
        row = []
        for x in range(SIZE):
            # a little shade to the right and a ragged edge between bands
            shade = -8 * (x // 6 - 1)
            colour = tuple(clamp(c + shade) for c in band)
            if y % 3 == 0 and random.below(3) == 0:
                colour = bands[((y // 3) - 1) % len(bands)]
            row.append(colour + (255,))
        rows.append(row)
    for _ in range(22):
        x, y = random.below(SIZE), random.below(SIZE)
        rows[y][x] = (84, 80, 84, 255) if random.below(3) else (214, 210, 200, 255)
    (BLOCKS / "AbyssWyvernEgg.png").write_bytes(png(SIZE, SIZE, rows))


# The scale: slate bands under an outline, lit at the top left. `o` outline, `a` `b` `c` the
# bands, `h` the highlight.
SCALE = [
    "................",
    ".......oo.......",
    ".....oohhoo.....",
    "....ohhhaaao....",
    "...ohhaaaaaao...",
    "...oaaaaaaabo...",
    "...obbbbbbbbo...",
    "...obbbbbbbbo...",
    "...occccccco....",
    "....occcccco....",
    "....occcccco....",
    ".....occcco.....",
    "......occo......",
    ".......oo.......",
    "................",
    "................",
]
SCALE_KEY = {
    "o": (46, 52, 64, 255),
    "h": (172, 184, 196, 255),
    "a": (124, 134, 148, 255),
    "b": (92, 102, 116, 255),
    "c": (68, 76, 90, 255),
}


def wyvern_scale():
    (ITEMS / "AbyssWyvernScale.png").write_bytes(png(SIZE, SIZE, drawn(SCALE, SCALE_KEY)))


def parasol_silk():
    """Pixel Perfection's coil of string, turned pale blue-white and a little see-through."""
    silk = remap(pp("item/string.png"),
                 lambda l, x, y: (120 + l * 0.5, 135 + l * 0.48, 165 + l * 0.4))
    for y in range(SIZE):
        for x in range(SIZE):
            r, g, b, a = silk.getpixel((x, y))
            silk.putpixel((x, y), (r, g, b, a * 215 // 255))
    (ITEMS / "AbyssParasolSilk.png").write_bytes(png_of(silk))


def lantern_fruit_pod():
    """One glowing amber fruit on a stem from the top of the tile, in the colours of Pixel
    Perfection's glow berries."""
    centre_x, centre_y, radius = 7.5, 10.0, 4.6
    rows = [[(0, 0, 0, 0)] * SIZE for _ in range(SIZE)]
    for y in range(0, 6):
        rows[y][7] = (88, 62, 36, 255)
        rows[y][8] = (66, 46, 28, 255)
    rows[3][9] = rows[3][10] = (74, 110, 52, 255)
    rows[4][10] = (74, 110, 52, 255)
    for y in range(SIZE):
        for x in range(SIZE):
            distance = ((x - centre_x) ** 2 + (y - centre_y) ** 2) ** 0.5
            if distance <= radius:
                # brighter toward the upper left, as if lit from within
                light = 1.0 - ((x - 6) ** 2 + (y - 8.5) ** 2) ** 0.5 / 7.0
                rows[y][x] = mix((214, 112, 28), (255, 222, 110), max(0.0, min(1.0, light))) + (255,)
            elif distance <= radius + 0.9:
                rows[y][x] = (150, 70, 20, 255)
    rows[8][6] = rows[8][7] = (255, 244, 176, 255)
    (BLOCKS / "AbyssLanternFruitPod.png").write_bytes(png(SIZE, SIZE, rows))


def copies():
    """What Pixel Perfection's textures serve as they are: the hay of the nest and the glowing
    berries, the lantern fruit's icon."""
    lantern_fruit_pod()
    for path, to in [
        ("block/hay_block_side.png", BLOCKS / "AbyssNest.png"),
        ("block/hay_block_top.png", BLOCKS / "AbyssNestTop.png"),
        ("item/glow_berries.png", ITEMS / "AbyssLanternFruit.png"),
    ]:
        to.write_bytes(png_of(pp(path)))


def tortoise_egg():
    """A cream egg speckled with moss, in the colours of Pixel Perfection's turtle egg, whose
    icon it takes as it is."""
    random = Random(0x7E66)
    rows = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            # lit from the upper left
            shade = 10 - (x + y) * 20 // (2 * SIZE)
            row.append(tuple(clamp(c + shade) for c in (226, 214, 180)) + (255,))
        rows.append(row)
    for _ in range(18):
        x, y = random.below(SIZE), random.below(SIZE)
        colour = (88, 124, 92, 255) if random.below(3) else (64, 92, 84, 255)
        rows[y][x] = colour
        if random.below(2) and x + 1 < SIZE:
            rows[y][x + 1] = colour
    (BLOCKS / "AbyssTortoiseEgg.png").write_bytes(png(SIZE, SIZE, rows))
    (ITEMS / "AbyssTortoiseEgg.png").write_bytes(png_of(pp("item/turtle_egg.png")))


def weaver_web():
    """Pixel Perfection's cobweb, a cooler silver, and its string as the weaver's silk, warm as
    the lantern of its abdomen."""
    web = remap(pp("block/cobweb.png"),
                lambda l, x, y: (140 + l * 0.42, 150 + l * 0.42, 160 + l * 0.4))
    (BLOCKS / "AbyssWeb.png").write_bytes(png_of(web))
    silk = remap(pp("item/string.png"),
                 lambda l, x, y: (150 + l * 0.42, 122 + l * 0.45, 70 + l * 0.42))
    (ITEMS / "AbyssWeaverSilk.png").write_bytes(png_of(silk))


def prowler_claw():
    """Pixel Perfection's goat horn as a hooked claw: dark bark-brown at its root, ivory at its
    point (the horn's tip, at the lower right)."""
    def claw(l, x, y):
        tip = max(0.0, min(1.0, (x + y - 14) / 10)) ** 1.5
        base = (14 + l * 0.42, 10 + l * 0.34, 8 + l * 0.3)
        point = (170 + l * 0.34, 156 + l * 0.32, 122 + l * 0.3)
        return tuple(base[i] + (point[i] - base[i]) * tip for i in range(3))

    (ITEMS / "AbyssProwlerClaw.png").write_bytes(png_of(remap(pp("item/goat_horn.png"), claw)))


# The climbing claws: a leather cuff, `L` its edge, `l` the leather, `m` its stitches, `b` a
# bone buckle; three claws hang from it (drawn by `climbing_claws`).
CUFF = [
    "................",
    "................",
    "..LLLLLLLLLLLL..",
    ".LllllllllllllL.",
    ".LlmllmllmllmlL.",
    ".LllllllbbllllL.",
    ".LLLLLLLbbLLLLL.",
]
CUFF_KEY = {
    "L": (74, 46, 28, 255),
    "l": (128, 84, 50, 255),
    "m": (176, 136, 92, 255),
    "b": (214, 204, 176, 255),
}


def climbing_claws():
    """Three of the prowler's claws on a leather cuff, hooked down and forward (drawn: Pixel
    Perfection has nothing of the kind)."""
    rows = drawn(CUFF, CUFF_KEY) + [[(0, 0, 0, 0)] * SIZE for _ in range(SIZE - len(CUFF))]
    dark, mid, ivory = (40, 30, 26, 255), (88, 70, 56, 255), (206, 192, 160, 255)
    for start in (3, 7, 11):
        for k, shift in enumerate([0, 0, 0, 1, 1, 2, 2]):
            y, x = 7 + k, start + shift
            last = k == 6
            rows[y][x] = ivory if last else dark
            if not last and x + 1 < SIZE:
                rows[y][x + 1] = ivory if k == 5 else mid
    (ITEMS / "AbyssClimbingClaws.png").write_bytes(png(SIZE, SIZE, rows))


def veil_jelly():
    """Pixel Perfection's slime block turned the pale blue-white of the Veil, and see-through."""
    jelly = remap(pp("block/slime_block.png"),
                  lambda l, x, y: (128 + l * 0.52, 146 + l * 0.48, 168 + l * 0.42))
    for y in range(SIZE):
        for x in range(SIZE):
            r, g, b, a = jelly.getpixel((x, y))
            edge = min(x, y, SIZE - 1 - x, SIZE - 1 - y) == 0
            jelly.putpixel((x, y), (r, g, b, a * (230 if edge else 170) // 255))
    (BLOCKS / "AbyssVeilJelly.png").write_bytes(png_of(jelly))


def serpent_scale():
    """Pixel Perfection's armadillo scute as one of the Veil Serpent's scales: the pale
    blue-grey of its back, with a sheen of mother-of-pearl, pink to cyan, across it."""
    def scale(l, x, y):
        grey = (40 + l * 0.66, 52 + l * 0.66, 74 + l * 0.66)
        sheen = (x - y + 15) / 30
        pearl = mix((246, 196, 230), (170, 240, 246), sheen)
        return mix(grey, pearl, min(0.75, max(0.0, (l - 70) / 110)))

    (ITEMS / "AbyssSerpentScale.png").write_bytes(
        png_of(remap(pp("item/armadillo_scute.png"), scale)))


if __name__ == "__main__":
    glyph()
    bracket()
    cliff_beard()
    leaning_tree()
    plume()
    wyvern_egg()
    wyvern_scale()
    parasol_silk()
    copies()
    tortoise_egg()
    weaver_web()
    prowler_claw()
    climbing_claws()
    veil_jelly()
    serpent_scale()
