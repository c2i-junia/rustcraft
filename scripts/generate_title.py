#!/usr/bin/env python3
"""Draws the RUSTCRAFT title of the main menu (#218): `data/graphics/title.png`, pixel art at
its own small size, which the menu shows scaled by a whole number of screen pixels a pixel,
sampled to the nearest (`ui::menus::home`), so that it is sharp at every size of the window.
Its size is `TITLE_TEXELS` there: change both together.

The lettering is that of the former title: heavy block letters, cut in cells of 3x3 pixels,
fanned out like the pages of a book (the first leaning right, the last left), with a face of
cracked pale stone, a dark outline and a depth below. For the abyss, the stone is lit from below
by the lava: its lower part warms to orange, the depth glows like hot rock, and a few of its
cracks hold embers.

    python3 scripts/generate_title.py   # writes data/graphics/title.png with ImageMagick
"""

import random
import subprocess
from pathlib import Path

import numpy as np

OUT = Path(__file__).resolve().parent.parent / "data/graphics/title.png"
SEED = 218

# The letters, 8 cells high, `#` filled
LETTERS = {
    "R": ["#####.",
          "######",
          "##..##",
          "######",
          "#####.",
          "##.##.",
          "##..##",
          "##..##"],
    "U": ["##..##",
          "##..##",
          "##..##",
          "##..##",
          "##..##",
          "##..##",
          "######",
          ".####."],
    "S": [".#####",
          "######",
          "##....",
          "#####.",
          ".#####",
          "....##",
          "######",
          "#####."],
    "T": ["######",
          "######",
          "..##..",
          "..##..",
          "..##..",
          "..##..",
          "..##..",
          "..##.."],
    "C": [".#####",
          "######",
          "##....",
          "##....",
          "##....",
          "##....",
          "######",
          ".#####"],
    "A": [".####.",
          "######",
          "##..##",
          "##..##",
          "######",
          "######",
          "##..##",
          "##..##"],
    "F": ["######",
          "######",
          "##....",
          "#####.",
          "#####.",
          "##....",
          "##....",
          "##...."],
}
WORD = "RUSTCRAFT"
CELL = 3
GAP = 1  # cells between two letters
# How far each letter leans, in pixels across per pixel up: the first right, the last left
LEAN_FIRST, LEAN_LAST = 0.30, -0.12
DEPTH = 3  # pixels of depth under the face
MARGIN = 2

STONE = np.array([196, 188, 182], float)  # the pale stone of the former title
EMBER_LIT = np.array([222, 104, 44], float)  # the light of the lava on its lower part
RIM = [np.array([255, 150, 52], float), np.array([226, 96, 38], float)]  # the undersides
CRACK = np.array([92, 80, 76], float)
EMBER = [np.array([255, 196, 72], float), np.array([246, 110, 28], float)]
DEPTH_TOP = np.array([132, 46, 20], float)  # the depth, hot rock under the face
DEPTH_BOTTOM = np.array([64, 18, 12], float)
OUTLINE = np.array([20, 10, 10], float)


def letter_mask(letter, lean):
    """The pixels of `letter`, leaning by `lean`, as a boolean array, and its width."""
    rows = LETTERS[letter]
    h, w = len(rows) * CELL, len(rows[0]) * CELL
    grid = np.array([[c == "#" for c in row] for row in rows])
    upright = np.kron(grid, np.ones((CELL, CELL), bool))
    reach = int(np.ceil(abs(lean) * (h - 1)))
    out = np.zeros((h, w + reach), bool)
    for y in range(h):
        # the shift of the row, from the bottom one, which stays put (or the top one, leaning left)
        shift = round(lean * (h - 1 - y)) if lean >= 0 else reach + round(lean * (h - 1 - y))
        out[y, shift:shift + w] = upright[y]
    return out


def word_mask():
    n = len(WORD)
    masks = []
    for i, letter in enumerate(WORD):
        lean = LEAN_FIRST + (LEAN_LAST - LEAN_FIRST) * i / (n - 1)
        masks.append(letter_mask(letter, lean))
    h = masks[0].shape[0]
    # the letters set side by side, each the width of its upright self and a gap apart, the
    # lean overhanging into the gap
    width = sum(len(LETTERS[c][0]) * CELL for c in WORD) + GAP * CELL * (n - 1)
    width += max(m.shape[1] for m in masks)
    face = np.zeros((h, width), bool)
    x = 0
    for letter, mask in zip(WORD, masks):
        face[:, x:x + mask.shape[1]] |= mask
        x += (len(LETTERS[letter][0]) + GAP) * CELL
    used = np.where(face.any(axis=0))[0]
    return face[:, used[0]:used[-1] + 1]


def shifted(mask, dy, dx):
    out = np.zeros_like(mask)
    h, w = mask.shape
    out[max(dy, 0):h + min(dy, 0), max(dx, 0):w + min(dx, 0)] = \
        mask[max(-dy, 0):h - max(dy, 0), max(-dx, 0):w - max(dx, 0)]
    return out


def cracks(face, rnd):
    """Short broken lines across the face, as in the former title: `1` a crack, `2` an ember."""
    h, w = face.shape
    out = np.zeros(face.shape, int)
    inner = face & shifted(face, 1, 0) & shifted(face, -1, 0) & shifted(face, 0, 1) \
        & shifted(face, 0, -1)
    starts = list(zip(*np.where(inner)))
    rnd.shuffle(starts)
    for y, x in starts[: len(starts) // 22]:
        kind = 2 if rnd.random() < 0.22 and y > h * 0.4 else 1
        length = rnd.randint(2, 5)
        dy, dx = rnd.choice([(0, 1), (0, -1), (1, 0), (-1, 0)])
        for _ in range(length):
            if not (0 <= y < h and 0 <= x < w) or not inner[y, x]:
                break
            out[y, x] = kind
            # a crack turns now and then, at right angles, as those of a cobblestone
            if rnd.random() < 0.35:
                dy, dx = (dx, dy) if rnd.random() < 0.5 else (-dx, -dy)
            y, x = y + dy, x + dx
    return out


def draw():
    rnd = random.Random(SEED)
    face = word_mask()
    face = np.pad(face, ((MARGIN, MARGIN + DEPTH), (MARGIN, MARGIN)))
    h, w = face.shape
    img = np.zeros((h, w, 4), float)

    # the depth under the face, then the outline around both
    depth = np.zeros_like(face)
    for d in range(1, DEPTH + 1):
        layer = shifted(face, d, 0) & ~face & ~depth
        t = (d - 1) / max(DEPTH - 1, 1)
        img[layer, :3] = DEPTH_TOP * (1 - t) + DEPTH_BOTTOM * t
        depth |= layer
    body = face | depth
    ring = (shifted(body, 1, 0) | shifted(body, -1, 0) | shifted(body, 0, 1)
            | shifted(body, 0, -1)) & ~body
    img[ring, :3] = OUTLINE
    img[ring | body, 3] = 255

    # the face: the stone, grained pixel by pixel, warmed from below by the lava
    rows = np.where(face.any(axis=1))[0]
    top, bottom = rows[0], rows[-1]
    crack = cracks(face, rnd)
    for y, x in zip(*np.where(face)):
        t = (y - top) / (bottom - top)
        warm = max(0.0, (t - 0.4) / 0.6) ** 1.5 * 0.3
        colour = STONE * (1 - warm) + EMBER_LIT * warm
        colour = colour * (1 + rnd.uniform(-0.05, 0.05))
        # lit from above, and from below by the lava: each stroke glows on its underside
        if not face[y + 1, x]:
            colour = RIM[0]
        elif not face[y + 2, x]:
            colour = colour * 0.5 + RIM[1] * 0.5
        elif not face[y - 1, x]:
            colour = colour * 1.14 + 10
        elif not face[y, x - 1]:
            colour = colour * 1.07
        elif not face[y, x + 1]:
            colour = colour * 0.84
        if crack[y, x] == 1:
            colour = CRACK * (1 - warm) + DEPTH_TOP * warm
        elif crack[y, x] == 2:
            colour = EMBER[rnd.randrange(2)]
        img[y, x, :3] = colour
    return np.clip(img.round(), 0, 255).astype(np.uint8)


def main():
    img = draw()
    h, w = img.shape[:2]
    subprocess.run(
        ["magick", "-size", f"{w}x{h}", "-depth", "8", "rgba:-", "-strip",
         "-define", "png:color-type=6", str(OUT)],
        input=img.tobytes(), check=True)
    print(f"{OUT}: {w}x{h}")


if __name__ == "__main__":
    main()
