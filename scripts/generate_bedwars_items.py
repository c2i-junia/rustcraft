"""Makes the icons of the wares of Bed Wars that have no item of the game (data/content/rustcraft/
minigames.ron), 16x16 each:

- GoldenApple and Fireball are Pixel Perfection's golden_apple.png and fire_charge.png as they are;
- LeapFeather is its feather.png, its greys laid on a mint ramp (the colour of Jump Boost), with a
  spark at its tip;
- BridgeEgg is its egg.png, its whites laid on a pale sky ramp, crossed by a path of wool;
- PopUpTower (the instant tower), which Minecraft has none of, is drawn here: a small tower of
  white wool, its merlons at the top, a dark door, and a green arrow rising beside it.

Usage: python3 scripts/generate_bedwars_items.py DIR
where DIR holds Pixel Perfection's assets/minecraft/textures/item/{golden_apple,fire_charge,
feather,egg}.png (docs/TEXTURES.md says where to fetch them).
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


if __name__ == "__main__":
    pack = Path(sys.argv[1])
    save("GoldenApple", read(pack / "golden_apple.png"))
    save("Fireball", read(pack / "fire_charge.png"))
    save("LeapFeather", leap_feather(read(pack / "feather.png")))
    save("BridgeEgg", bridge_egg(read(pack / "egg.png")))
    save("PopUpTower", pop_up_tower())
