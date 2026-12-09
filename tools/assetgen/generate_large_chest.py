"""Cuts the faces of a large chest out of those of the chest (blocks/Chest.png and ChestTop.png,
from Pixel Perfection CE), so that two chests side by side are drawn as one:

- ChestLeft and ChestRight, the two halves of its long side: the front of the chest stretched
  to two blocks, its latch in the middle, astride the two;
- ChestSide, its short side: the front of the chest without its latch;
- ChestBackLeft and ChestBackRight, the two halves of its back: its short side stretched to two
  blocks, without a latch;
- ChestTopOpenLeft and ChestTopOpenRight, the top of a half: the top of the chest without its
  rim on the side of the other half.

Usage: python3 tools/assetgen/generate_large_chest.py (the standard library only)
"""

import struct
import zlib
from pathlib import Path

BLOCKS = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "blocks"


def load(name):
    """The rows of pixels (RGBA tuples) of an 8-bit RGBA PNG: the block texture `name`, or the
    file at the path `name`."""
    path = name if isinstance(name, Path) else BLOCKS / f"{name}.png"
    data = path.read_bytes()
    pos, idat, width, height = 8, b"", 0, 0
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        kind, body = data[pos + 4 : pos + 8], data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            assert (depth, colour, interlace) == (8, 6, 0), name
        elif kind == b"IDAT":
            idat += body
    raw, stride, rows = zlib.decompress(idat), width * 4, []
    previous, at = bytearray(stride), 0
    for _ in range(height):
        kind, line = raw[at], bytearray(raw[at + 1 : at + 1 + stride])
        at += 1 + stride
        for x in range(stride):
            a = line[x - 4] if x >= 4 else 0
            b = previous[x]
            c = previous[x - 4] if x >= 4 else 0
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
        rows.append([tuple(line[4 * x : 4 * x + 4]) for x in range(width)])
        previous = line
    return rows


def save(name, rows):
    def chunk(kind, body):
        crc = zlib.crc32(kind + body) & 0xFFFFFFFF
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", crc)

    header = struct.pack(">IIBBBBB", len(rows[0]), len(rows), 8, 6, 0, 0, 0)
    raw = b"".join(b"\x00" + bytes(v for pixel in row for v in pixel) for row in rows)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
    png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    (BLOCKS / f"{name}.png").write_bytes(png)


def columns(rows, picked):
    """The image made of the columns `picked` of `rows`, in that order."""
    return [[row[x] for x in picked] for row in rows]


def main():
    front, top = load("Chest"), load("ChestTop")
    # the latch is in columns 6 to 9; the planks either side of it, 4 and 5, 10 and 11
    side = columns(front, [*range(6), 4, 5, 10, 11, *range(10, 16)])
    save("ChestSide", side)
    # the back: the side stretched to two blocks, without a latch
    save("ChestBackLeft", columns(side, [*range(6), *[4, 5] * 5]))
    save("ChestBackRight", columns(side, [*[10, 11] * 5, *range(10, 16)]))
    save("ChestLeft", columns(front, [*range(6), *[4, 5] * 4, 6, 7]))
    save("ChestRight", columns(front, [8, 9, *[10, 11] * 4, *range(10, 16)]))
    # the rim of the top is three columns on the left and on the right
    save("ChestTopOpenLeft", columns(top, [3, 4, 5, *range(3, 16)]))
    save("ChestTopOpenRight", columns(top, [*range(13), 10, 11, 12]))


if __name__ == "__main__":
    main()
