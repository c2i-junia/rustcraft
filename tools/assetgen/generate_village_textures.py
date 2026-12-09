"""Makes the textures of the workstations of the villagers and of the order board.

Most faces are Pixel Perfection's (https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit),
fetched into a folder by hand: the composter, the smithing table, the cartography table, the
smoker, the loom, the lectern and the stonecutter. The open top of the composter is filled with
its compost, and the sides of the stonecutter, half a block high, are grown to a whole block by
repeating their stone. The order board and the top of the remedy table are our own, drawn here.

Usage: python3 tools/assetgen/generate_village_textures.py <folder of the pack's block/ textures>
"""

import random
import struct
import sys
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "blocks"

# Our name: the pack's file, copied as it is
COPIED = {
    "CompostBin": "composter_side",
    "CompostBinBottom": "composter_bottom",
    "SmithingBench": "smithing_table_side",
    "SmithingBenchFront": "smithing_table_front",
    "SmithingBenchTop": "smithing_table_top",
    "SmithingBenchBottom": "smithing_table_bottom",
    "ChartTable": "cartography_table_side2",
    "ChartTableFront": "cartography_table_side3",
    "ChartTableBack": "cartography_table_side1",
    "ChartTableTop": "cartography_table_top",
    "FishSmoker": "smoker_side",
    "FishSmokerFront": "smoker_front",
    "FishSmokerTop": "smoker_top",
    "FishSmokerBottom": "smoker_bottom",
    "WeavingLoom": "loom_side",
    "WeavingLoomFront": "loom_front",
    "WeavingLoomTop": "loom_top",
    "WeavingLoomBottom": "loom_bottom",
    "ReadingDesk": "lectern_sides",
    "ReadingDeskFront": "lectern_front",
    "ReadingDeskTop": "lectern_top",
    "ReadingDeskBottom": "lectern_base",
    "RemedyTable": "smithing_table_bottom",
    "StoneSawTop": "stonecutter_top",
    "StoneSawBottom": "stonecutter_bottom",
}


def read(path):
    """The pixels of a PNG, rows of (r, g, b, a): 8-bit RGB(A), or a palette of any depth."""
    data = path.read_bytes()
    pos, idat, palette, alpha = 8, b"", None, None
    while pos < len(data):
        (n,) = struct.unpack(">I", data[pos:pos + 4])
        kind, body = data[pos + 4:pos + 8], data[pos + 8:pos + 8 + n]
        pos += 12 + n
        if kind == b"IHDR":
            width, height, depth, colour = struct.unpack(">IIBB", body[:10])
        elif kind == b"IDAT":
            idat += body
        elif kind == b"PLTE":
            palette = body
        elif kind == b"tRNS":
            alpha = body
    raw = zlib.decompress(idat)
    bpp = {6: 4, 2: 3, 3: 1}[colour]
    stride = (width * depth + 7) // 8 if colour == 3 else width * bpp
    rows, prev, i = [], bytearray(stride), 0
    for _ in range(height):
        kind = raw[i]
        line = bytearray(raw[i + 1:i + 1 + stride])
        i += 1 + stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if kind == 1:
                line[x] = (line[x] + a) & 255
            elif kind == 2:
                line[x] = (line[x] + b) & 255
            elif kind == 3:
                line[x] = (line[x] + (a + b) // 2) & 255
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line))
        prev = line
    pixels = []
    for row in rows:
        out = []
        for x in range(width):
            if colour == 6:
                out.append(tuple(row[x * 4:x * 4 + 4]))
            elif colour == 2:
                out.append(tuple(row[x * 3:x * 3 + 3]) + (255,))
            else:
                per = 8 // depth
                j = (row[x // per] >> (8 - depth * (x % per + 1))) & ((1 << depth) - 1)
                a = alpha[j] if alpha and j < len(alpha) else 255
                out.append(tuple(palette[j * 3:j * 3 + 3]) + (a,))
        pixels.append(out)
    return pixels


def write(path, pixels):
    raw = b"".join(b"\0" + b"".join(bytes(p) for p in row) for row in pixels)

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    header = struct.pack(">IIBBBBB", len(pixels[0]), len(pixels), 8, 6, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def hex_colour(colour, factor=1.0):
    return tuple(min(255, int(c * factor)) for c in bytes.fromhex(colour[1:])) + (255,)


def order_board(rng):
    """A frame of oak round a board of cork, three notes pinned on it."""
    frame = ["#6b4a2b", "#7a5633", "#5d3f24"]
    cork = ["#b8895a", "#a97c50", "#c29467", "#9e7148"]
    pixels = [[hex_colour(rng.choice(cork)) for _ in range(16)] for _ in range(16)]
    for y in range(16):
        for x in range(16):
            if x in (0, 15) or y in (0, 15):
                pixels[y][x] = hex_colour(frame[2])
            elif x in (1, 14) or y in (1, 14):
                pixels[y][x] = hex_colour(rng.choice(frame[:2]))
    notes = ((3, 3, 5, 5, "#d33a2c"), (9, 2, 5, 6, "#2c6ad3"), (5, 9, 6, 4, "#3a9a3a"))
    for left, top, width, height, pin in notes:
        for y in range(top, top + height):
            for x in range(left, left + width):
                shade = 0.92 if (y - top) % 2 == 1 and 0 < x - left < width - 1 else 1.0
                pixels[y][x] = hex_colour("#efe6cf", shade)
        for x in range(left, left + width):
            pixels[top + height - 1][x] = hex_colour("#cdbf9f")
        pixels[top][left + width // 2] = hex_colour(pin)
    return pixels


def remedy_table_top(base, rng):
    """The planks of `base`, a bundle of herbs, a mortar and two vials on them."""
    pixels = [list(row) for row in base]
    herbs = ["#4f8f3a", "#3f7a2f", "#6aa84f"]
    for x, y in ((3, 3), (4, 2), (2, 4), (4, 4), (3, 5), (5, 3), (2, 2), (5, 5)):
        pixels[y][x] = hex_colour(rng.choice(herbs))
    for x, y in ((6, 6), (7, 7)):
        pixels[y][x] = hex_colour("#8a6a3a")
    for y in range(9, 13):  # the mortar
        for x in range(3, 7):
            if (x, y) not in ((3, 9), (6, 9), (3, 12), (6, 12)):
                pixels[y][x] = hex_colour("#9a9a94" if y > 9 else "#7c7c76")
    pixels[10][4] = pixels[10][5] = hex_colour("#5f8f3f")
    for left, colour in ((10, "#c8343a"), (12, "#3a74c8")):  # the vials
        for y in range(4, 9):
            for x in (left, left + 1):
                pixels[y][x] = hex_colour(colour, 1.15 if x == left else 0.9)
        pixels[3][left] = pixels[3][left + 1] = hex_colour("#8a6a3a")
    return pixels


def main():
    pack = Path(sys.argv[1])
    for ours, theirs in COPIED.items():
        write(OUT / f"{ours}.png", read(pack / f"{theirs}.png"))
    # The open top of the composter, filled with its compost
    rim, compost = read(pack / "composter_top.png"), read(pack / "composter_compost.png")
    write(OUT / "CompostBinTop.png",
          [[p if p[3] else compost[y][x] for x, p in enumerate(row)] for y, row in enumerate(rim)])
    # The stonecutter's side, its stone repeated up to the top of the block
    side = read(pack / "stonecutter_side.png")
    opaque = [y for y, row in enumerate(side) if all(p[3] == 255 for p in row)]
    first = opaque[0]
    grown = [side[first + (y - first) % (16 - first)] if y < first else side[y] for y in range(16)]
    write(OUT / "StoneSaw.png", grown)
    rng = random.Random(7)
    write(OUT / "OrderBoard.png", order_board(rng))
    write(OUT / "RemedyTableTop.png", remedy_table_top(read(pack / "smithing_table_bottom.png"), rng))


if __name__ == "__main__":
    main()
