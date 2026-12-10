"""Draws the 16x16 textures of the blocks an eruption leaves (`docs/rfcs/disasters.md`): the
volcanic ash it lays over the land, a soft grey powder; the cinder its cone is made of, a dark
rock riddled with holes and rusty spots; and the charred log, black bark split by glowing-dark
cracks, with its ring end. Pixel Perfection has none of them. They tile, and the same seed draws
them again.

Usage: python3 tools/assetgen/generate_volcanic.py
"""

import struct
import zlib
from pathlib import Path

BLOCKS = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "blocks"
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


def png(pixels, shades):
    raw = b"".join(
        b"\0" + b"".join(bytes.fromhex(shades[pixels[y][x]]) for x in range(SIZE)) for y in range(SIZE)
    )

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


# From the darkest to the lightest
ASH = ["262423", "2e2b29", "353230", "3b3835", "423e3a", "48443f", "534e49"]


def volcanic_ash():
    random = Random(0xA540)
    pixels = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            # a fine powder: mostly mid shades, a few darker grains and pale flecks
            roll = random.below(20)
            if roll == 0:
                shade = 0
            elif roll < 3:
                shade = 1
            elif roll > 17:
                shade = 6
            else:
                shade = 2 + random.below(4)
            row.append(shade)
        pixels.append(row)
    # soft drifts: a light band and its shadow, as wind leaves on ash
    for (x0, y0, length) in [(2, 4, 6), (9, 10, 5), (12, 2, 3)]:
        for i in range(length):
            x = (x0 + i) % SIZE
            pixels[y0][x] = max(pixels[y0][x], 5)
            pixels[(y0 + 1) % SIZE][x] = min(pixels[(y0 + 1) % SIZE][x], 2)
    return pixels


CINDER = ["120d0c", "1f1715", "2a201c", "352823", "41302a", "5a2f22", "7a3a24"]


def cinder():
    random = Random(0xC1D3)
    pixels = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            shade = 2 + random.below(3)
            # rusty spots where the rock oxidised
            if random.below(14) == 0:
                shade = 5 + random.below(2)
            row.append(shade)
        pixels.append(row)
    # vesicles: holes left by the gas, dark with a lit lower rim
    for _ in range(9):
        cx, cy = random.below(SIZE), random.below(SIZE)
        pixels[cy][cx] = 0
        if random.below(2) == 0:
            pixels[cy][(cx + 1) % SIZE] = 0
        pixels[(cy + 1) % SIZE][cx] = max(pixels[(cy + 1) % SIZE][cx], 4)
        pixels[(cy - 1) % SIZE][cx] = min(pixels[(cy - 1) % SIZE][cx], 1)
    return pixels


CHAR = ["0b0908", "151110", "1e1917", "282220", "332b27", "3f342e", "5a2a16", "8a3a14"]


def charred_log():
    random = Random(0xC4A2)
    pixels = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            # bark in vertical strips, of a dull black
            strip = (x * 7 // SIZE) % 3
            shade = [2, 3, 4][strip] - (1 if random.below(4) == 0 else 0)
            row.append(max(1, shade))
        pixels.append(row)
    # the char splits into a grid of cracks, the deepest still warm in places
    for y in (2, 7, 12):
        for x in range(SIZE):
            if random.below(5) != 0:
                pixels[(y + (x // 4) % 2) % SIZE][x] = 0
    for x in (3, 10):
        for y in range(SIZE):
            if random.below(4) != 0:
                pixels[y][x] = 0
    for _ in range(5):
        x, y = random.below(SIZE), random.below(SIZE)
        if pixels[y][x] == 0:
            pixels[y][x] = 6 + random.below(2)
    # a sheen on the raised blisters
    for _ in range(10):
        x, y = random.below(SIZE), random.below(SIZE)
        if pixels[y][x] >= 3:
            pixels[y][x] = 5
    return pixels


def charred_log_top():
    random = Random(0xC4A3)
    pixels = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            dx, dy = x - 7.5, y - 7.5
            r = (dx * dx + dy * dy) ** 0.5
            if r > 7.0:
                shade = 1  # the bark round the end
            else:
                # rings, the outer ones darkest, burnt through
                shade = 3 + int(r) % 2 if r < 5.5 else 2
            if random.below(9) == 0:
                shade = max(1, shade - 1)
            row.append(shade)
        pixels.append(row)
    # radial cracks, warm deep inside
    for (sx, sy) in [(1, 0), (0, 1), (-1, 0), (0, -1)]:
        for step in range(2, 7):
            x, y = 7 + sx * step, 7 + sy * step
            pixels[y][x] = 7 if step < 4 and random.below(2) == 0 else 0
    return pixels


def main():
    BLOCKS.mkdir(parents=True, exist_ok=True)
    for name, pixels, shades in [
        ("VolcanicAsh", volcanic_ash(), ASH),
        ("Cinder", cinder(), CINDER),
        ("CharredLog", charred_log(), CHAR),
        ("CharredLogTop", charred_log_top(), CHAR),
    ]:
        (BLOCKS / f"{name}.png").write_bytes(png(pixels, shades))
        print(f"wrote {name}.png")


if __name__ == "__main__":
    main()
