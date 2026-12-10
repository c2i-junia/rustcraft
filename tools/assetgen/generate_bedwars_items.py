"""Makes the icons of the wares of Bed Wars that have no item of the game (assets/content/rustcraft/
minigames.ron), 16x16 each:

- GoldenApple and Fireball are Pixel Perfection's golden_apple.png and fire_charge.png as they are;
- LeapFeather is its feather.png, its greys laid on a mint ramp (the colour of Jump Boost), with a
  spark at its tip;
- BridgeEgg is its egg.png, its whites laid on a pale sky ramp, crossed by a path of wool;
- PopUpTower (the instant tower), which Minecraft has none of, is drawn here: a small tower of
  white wool, its merlons at the top, a dark door, and a green arrow rising beside it;
- CompactTower, drawn here too: a narrower, taller tower of wool with a ladder beside it;
- DreamDefender, drawn here: the face of an iron guardian with dream-blue eyes, a vine and a spark;
- BedBug, drawn here: a small rust-red bug seen from above, its legs and feelers out;
- MagicMilk is the game's own MilkBucket.png (Pixel Perfection's milk_bucket.png), its milk laid on
  a lavender ramp, with sparks over it.

Usage: python3 tools/assetgen/generate_bedwars_items.py DIR
where DIR holds Pixel Perfection's assets/minecraft/textures/item/{golden_apple,fire_charge,
feather,egg}.png (docs/how-to/add-a-block.md says where to fetch them). `--drawn` alone, with no DIR, makes
only the icons that need none of them (the towers, the Dream Defender, the bed bug, the magic
milk).
"""

import struct
import sys
import zlib
from pathlib import Path

from generate_armour import ITEMS, write


def read(path):
    """The pixels of an 8-bit RGBA png, as a list of (r, g, b, a) rows."""
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", path
    at, idat, width, height = 8, b"", 0, 0
    while at < len(data):
        (length,) = struct.unpack(">I", data[at : at + 4])
        kind = data[at + 4 : at + 8]
        body = data[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour = struct.unpack(">IIBB", body[:10])
            assert (depth, colour) == (8, 6), f"{path}: only 8-bit RGBA"
        elif kind == b"IDAT":
            idat += body
        at += 12 + length
    raw = zlib.decompress(idat)
    stride = width * 4
    rows, previous = [], bytearray(stride)
    for y in range(height):
        kind = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1 : (y + 1) * (stride + 1)])
        for i in range(stride):
            left = line[i - 4] if i >= 4 else 0
            up = previous[i]
            corner = previous[i - 4] if i >= 4 else 0
            if kind == 1:
                line[i] = (line[i] + left) & 255
            elif kind == 2:
                line[i] = (line[i] + up) & 255
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 255
            elif kind == 4:
                p = left + up - corner
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - corner)
                pred = left if pa <= pb and pa <= pc else up if pb <= pc else corner
                line[i] = (line[i] + pred) & 255
        rows.append([tuple(line[x * 4 : x * 4 + 4]) for x in range(width)])
        previous = line
    return rows[:16]


def save(name, rows):
    assert len(rows) == 16 and all(len(row) == 16 for row in rows), name
    write(ITEMS / f"{name}.png", 16, [bytes(pixel) for row in rows for pixel in row])


def hex_rgb(colour):
    return tuple(bytes.fromhex(colour[1:]))


def on_ramp(rows, ramp):
    """Each pixel's lightness laid on `ramp`, dark to light; its alpha kept."""
    ramp = [hex_rgb(colour) for colour in ramp]
    out = []
    for row in rows:
        line = []
        for r, g, b, a in row:
            if a == 0:
                line.append((0, 0, 0, 0))
                continue
            light = (r * 299 + g * 587 + b * 114) / 255000
            at = light * (len(ramp) - 1)
            i = min(int(at), len(ramp) - 2)
            t = at - i
            c = [round(ramp[i][k] * (1 - t) + ramp[i + 1][k] * t) for k in range(3)]
            line.append((*c, a))
        out.append(line)
    return out


def leap_feather(feather):
    rows = on_ramp(feather, ["#0f3b2a", "#1f7a4f", "#3fbf7a", "#8ff0b5", "#e9fff2"])
    # a spark at the tip of the vane
    for x, y, colour in [(14, 0, "#ffffff"), (15, 1, "#c8ffe0"), (13, 0, "#c8ffe0")]:
        if rows[y][x][3] == 0:
            rows[y][x] = (*hex_rgb(colour), 255)
    return rows


def bridge_egg(egg):
    rows = on_ramp(egg, ["#2a3e52", "#5f86a8", "#a9cbe6", "#e3f1fb", "#ffffff"])
    # a path of orange wool across its belly, dark under it
    for y, colour in [(9, "#f0a040"), (10, "#c8701e")]:
        for x in range(16):
            if rows[y][x][3] and rows[y][x][:3] != hex_rgb("#2a3e52"):
                inner = 0 < x < 15 and rows[y][x - 1][3] and rows[y][x + 1][3]
                if inner:
                    rows[y][x] = (*hex_rgb(colour), 255)
    return rows


TOWER = """
................
.ooo.ooo.ooo..G.
.owo.owo.owo.ggg
.owwwwwwwwso..g.
.owwwwwwwwso..g.
.ooooooooooo..g.
.owwwwwwwwso..g.
.owwwwwwwwso..g.
.owwooooowso..g.
.owwodddowso....
.oooodddoooo....
.owwodddowso....
.owwodddowso....
.owwodddowso....
.ooooooooooo....
................
"""
TOWER_PALETTE = {
    "o": "#2b2f36",  # outline and the seams of the wool
    "w": "#e9ecec",  # white wool
    "s": "#b4b9bb",  # its shaded side
    "d": "#3a2a1c",  # the door
    "g": "#4fd16a",  # the arrow
    "G": "#c8ffd2",  # its lit point
}


def pop_up_tower():
    rows = TOWER.strip("\n").split("\n")
    return [
        [(0, 0, 0, 0) if key == "." else (*hex_rgb(TOWER_PALETTE[key]), 255) for key in row]
        for row in rows
    ]


def canvas():
    return [[(0, 0, 0, 0)] * 16 for _ in range(16)]


def paint(rows, cells, colour):
    """`colour` on each (x, y) of `cells`."""
    for x, y in cells:
        rows[y][x] = (*hex_rgb(colour), 255)


def box(x0, y0, x1, y1):
    """The cells of a box, its corners included."""
    return [(x, y) for y in range(y0, y1 + 1) for x in range(x0, x1 + 1)]


def compact_tower():
    rows = canvas()
    # the tower, 6 wide and 13 tall, its seams every four rows, its merlons on top
    paint(rows, box(4, 2, 9, 14), "#2b2f36")
    for y0 in (3, 7, 11):
        paint(rows, box(5, y0, 7, y0 + 2), "#e9ecec")
        paint(rows, box(8, y0, 8, y0 + 2), "#b4b9bb")
    paint(rows, box(4, 1, 5, 1) + box(8, 1, 9, 1), "#2b2f36")
    # the ladder beside it: two rails and their rungs
    paint(rows, box(1, 3, 1, 14) + box(3, 3, 3, 14), "#7a4f26")
    paint(rows, [(2, y) for y in range(4, 15, 2)], "#b07a3c")
    # the green arrow rising
    paint(rows, box(13, 2, 13, 8), "#4fd16a")
    paint(rows, [(12, 2), (14, 2)], "#4fd16a")
    paint(rows, [(13, 1)], "#c8ffd2")
    return rows


def dream_defender():
    rows = canvas()
    paint(rows, box(3, 1, 12, 14), "#2b2f36")
    paint(rows, box(4, 2, 11, 13), "#b3b0a6")
    paint(rows, box(4, 2, 11, 2), "#d8d6cc")
    paint(rows, box(11, 3, 11, 13), "#8f8b82")
    # the brow, the dream-blue eyes, the long nose, the mouth
    paint(rows, box(4, 5, 11, 5), "#6b675f")
    paint(rows, [(5, 6), (6, 6), (9, 6), (10, 6)], "#5fb4ff")
    paint(rows, box(7, 6, 8, 10), "#8f8b82")
    paint(rows, box(6, 12, 9, 12), "#6b675f")
    # a vine over it
    paint(rows, [(4, 3), (4, 4), (5, 4), (10, 9), (10, 10), (9, 10), (10, 11)], "#4f8a3a")
    # a spark of the dream
    paint(rows, [(14, 1)], "#ffffff")
    paint(rows, [(13, 1), (15, 1), (14, 0), (14, 2)], "#bfe0ff")
    return rows


def bed_bug():
    rows = canvas()
    # the feelers and the head
    paint(rows, [(5, 1), (6, 2), (10, 1), (9, 2)], "#2a1410")
    paint(rows, box(6, 3, 9, 4), "#2a1410")
    # the legs, three a side
    for y in (6, 9, 12):
        paint(rows, [(3, y - 1), (4, y)], "#2a1410")
        paint(rows, [(12, y - 1), (11, y)], "#2a1410")
    # the body, its shell rust-red, a seam down its middle and a light on its back
    paint(rows, box(5, 5, 10, 13) + box(6, 14, 9, 14), "#2a1410")
    paint(rows, box(6, 6, 9, 13), "#8a3a22")
    paint(rows, box(6, 6, 7, 8), "#c0603e")
    paint(rows, [(x, y) for x in (7, 8) for y in range(9, 14)], "#6a2a18")
    return rows


def magic_milk(bucket):
    # its milk: the light, warm whites of the top of the bucket
    milk = {(219, 208, 186), (224, 217, 197), (235, 230, 215), (229, 228, 224)}
    ramp = ["#6a4cc0", "#9a7ce0", "#c4aef8", "#e4d8ff"]
    rows = [list(row) for row in bucket]
    for y in range(3, 8):
        for x in range(16):
            if rows[y][x][3] and rows[y][x][:3] in milk:
                rows[y][x] = on_ramp([[rows[y][x]]], ramp)[0][0]
    # sparks over it
    paint(rows, [(3, 1), (12, 0)], "#ffffff")
    paint(rows, [(2, 1), (4, 1), (3, 0), (11, 0), (13, 0), (12, 1)], "#d8c8ff")
    return rows


def drawn():
    save("PopUpTower", pop_up_tower())
    save("CompactTower", compact_tower())
    save("DreamDefender", dream_defender())
    save("BedBug", bed_bug())
    save("MagicMilk", magic_milk(read(ITEMS / "MilkBucket.png")))


if __name__ == "__main__":
    if sys.argv[1:] == ["--drawn"]:
        drawn()
        sys.exit()
    pack = Path(sys.argv[1])
    save("GoldenApple", read(pack / "golden_apple.png"))
    save("Fireball", read(pack / "fire_charge.png"))
    save("LeapFeather", leap_feather(read(pack / "feather.png")))
    save("BridgeEgg", bridge_egg(read(pack / "egg.png")))
    drawn()
