"""Makes the textures of the scrolls of the rare enchantments.

Each is the paper of Pixel Perfection CE (https://github.com/Athemis/PixelPerfectionCE, CC BY-SA
4.0), already in items/Paper.png, aged to parchment, rolled at its top and its bottom edges, tied with a
ribbon and sealed with wax of the colour of its enchantment: red for life steal, gold for reaping,
orange for flame, violet for plunder.

Usage: python3 tools/assetgen/generate_scrolls.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_village_textures import read, write  # noqa: E402

ITEMS = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "items"

# Our name: the wax of its seal and of its ribbon
SCROLLS = {
    "LifeStealScroll": (170, 28, 40),
    "ReapingScroll": (214, 168, 40),
    "FlameScroll": (232, 110, 24),
    "PlunderScroll": (120, 60, 170),
}


def shade(colour, factor):
    return tuple(max(0, min(255, round(c * factor))) for c in colour[:3]) + (255,)


def scroll(paper, wax):
    pixels = [list(row) for row in paper]
    opaque = [(x, y) for y, row in enumerate(pixels) for x, p in enumerate(row) if p[3]]
    top = min(y for _, y in opaque)
    bottom = max(y for _, y in opaque)
    for x, y in opaque:
        r, g, b, _ = pixels[y][x]
        # Aged: warmer and a little darker toward the edges
        edge = y in (top, bottom) or pixels[y][x - 1][3] == 0 or pixels[y][x + 1][3] == 0
        factor = 0.82 if edge else 0.97
        pixels[y][x] = shade((r, g * 0.93, b * 0.74), factor)
    # The rolls: the top and the bottom rows, rounded and shaded
    for y, dark in ((top, 0.62), (top + 1, 0.8), (bottom, 0.62), (bottom - 1, 0.8)):
        for x, p in enumerate(pixels[y]):
            if p[3]:
                pixels[y][x] = shade(p, dark)
    # The ribbon across the middle, and its seal of wax
    middle = (top + bottom) // 2
    row = [x for x, p in enumerate(pixels[middle]) if p[3]]
    for x in row:
        pixels[middle][x] = shade(wax, 0.85)
    sx = (row[0] + row[-1]) // 2
    for dx, dy, f in ((0, 0, 1.15), (1, 0, 1.0), (0, 1, 0.9), (1, 1, 0.7),
                      (-1, 0, 0.85), (2, 0, 0.75), (0, -1, 1.05), (1, -1, 0.95)):
        pixels[middle + dy][sx + dx] = shade(wax, f)
    return pixels


def main():
    paper = read(ITEMS / "Paper.png")
    for name, wax in SCROLLS.items():
        write(ITEMS / f"{name}.png", scroll(paper, wax))


if __name__ == "__main__":
    main()
