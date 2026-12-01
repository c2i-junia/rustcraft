"""Draws the textures of the Abyss pack that Pixel Perfection has none of: the falling water of
its cascades (blocks/AbyssCascade.png, a strip of frames streaming down, with its
AbyssCascade.anim.ron), and the glyph of its Bornes (blocks/AbyssGlyph.png, an amber sign cut in
our chiseled slate). The same seeds draw them again.

Usage: python3 scripts/abyss_textures.py
"""

import struct
import zlib
from pathlib import Path

from PIL import Image

BLOCKS = Path(__file__).resolve().parent.parent / "data" / "graphics" / "base_textures" / "blocks"
SIZE = 16
# The cascade streams down 2 pixels a frame: 8 frames make a loop of the 16-pixel tile.
FRAMES = 8
STEP = 2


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


# The tones of the falling water, from foam to the deep of the sheet: colour and alpha. The
# deepest lets a little of what is behind through.
TONES = [
    (236, 244, 250, 250),
    (196, 218, 238, 240),
    (150, 188, 224, 228),
    (112, 156, 206, 210),
    (84, 128, 186, 196),
]


def cascade_tile():
    """A tile that repeats along y: each column a run of streaks of one tone, 2 to 7 long."""
    random = Random(0xCA5C)
    columns = []
    base = 2
    for _ in range(SIZE):
        # neighbouring columns keep near tones, so the streaks read as sheets of water; foam
        # only in drops
        base = max(1, min(len(TONES) - 1, base + random.below(3) - 1))
        column = []
        while len(column) < SIZE:
            tone = max(1, min(len(TONES) - 1, base + random.below(3) - 1))
            column.extend([tone] * (2 + random.below(6)))
        column = column[:SIZE]
        columns.append(column)
    # a few bright drops of foam
    for _ in range(10):
        x, y = random.below(SIZE), random.below(SIZE)
        columns[x][y] = 0
        columns[x][(y + 1) % SIZE] = 0
    return [[TONES[columns[x][y]] for x in range(SIZE)] for y in range(SIZE)]


def cascade():
    tile = cascade_tile()
    rows = []
    for frame in range(FRAMES):
        for y in range(SIZE):
            rows.append(tile[(y - frame * STEP) % SIZE])
    (BLOCKS / "AbyssCascade.png").write_bytes(png(SIZE, SIZE * FRAMES, rows))
    (BLOCKS / "AbyssCascade.anim.ron").write_text(
        "// Drawn by scripts/abyss_textures.py: the water streams down 2 pixels a tick, a loop of"
        " the block in 8\n(frame_time: 1, interpolate: false)\n"
    )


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


if __name__ == "__main__":
    cascade()
    glyph()
