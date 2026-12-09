#!/usr/bin/env python3
"""Draws the icon of the game, a rust-coloured block: `assets/icons/hicolor/`, laid out like the
icon theme it is installed into (the SVG, and PNGs from 16 to 512 px drawn from it by
`rsvg-convert`, the renderer of GNOME's icons).

The block is the cube of rustcraft.dev, seen in isometric view, with a grain of 8x8 pixels on
each face and a lit front edge."""

import math
import random
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "assets/icons/hicolor"
SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
GRAIN = 8
# Base colour, light and grain of the faces: top, front left, front right
FACES = [((236, 132, 74), 1.0, 0.06), ((214, 98, 38), 0.8, 0.07), ((200, 84, 30), 0.52, 0.07)]
EDGE = "#ffc08f"
COS30 = math.cos(math.radians(30))


def corners():
    """The corners of the cube scaled to fit 214x222 px, centred on (128, 122)."""
    side = min(214 / (2 * COS30), 222 / 2)
    cx, cy = 128, 122

    def point(x, y, z):
        return (cx + (x - y) * side * COS30, cy + (x + y - 1) * side * 0.5 - (z - 0.5) * side)
    return point


def face(paths, origin, u, v, base, light, amplitude, seed):
    rnd = random.Random(seed)
    # each channel of each cell varies on its own: a grain of hue as well as of light
    cells = [[[min(255, int(c * (1 + rnd.uniform(-amplitude, amplitude)))) for c in base]
              for _ in range(GRAIN)] for _ in range(GRAIN)]
    for j in range(GRAIN):
        for i in range(GRAIN):
            colour = "#%02x%02x%02x" % tuple(min(255, int(c * light)) for c in cells[j][i])
            points = [(origin[0] + u[0] * a / GRAIN + v[0] * b / GRAIN,
                       origin[1] + u[1] * a / GRAIN + v[1] * b / GRAIN)
                      for a, b in ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1))]
            # the stroke of the fill colour closes the hairlines between the cells
            paths.append('<path d="M%s Z" fill="%s" stroke="%s" stroke-width=".45" stroke-linejoin="round"/>'
                         % (" L".join("%.1f %.1f" % p for p in points), colour, colour))


def svg():
    p = corners()

    def sub(a, b):
        return (a[0] - b[0], a[1] - b[1])
    paths = ['<ellipse cx="128" cy="240" rx="92" ry="9" fill="#000" opacity=".26"/>']
    top, left, right = FACES
    o = p(0, 1, 1)
    face(paths, o, sub(p(1, 1, 1), o), sub(p(0, 1, 0), o), *left, 4)
    o = p(1, 1, 1)
    face(paths, o, sub(p(1, 0, 1), o), sub(p(1, 1, 0), o), *right, 5)
    o = p(0, 0, 1)
    face(paths, o, sub(p(1, 0, 1), o), sub(p(0, 1, 1), o), *top, 3)
    edge = p(0, 1, 1) + p(1, 1, 1) + p(1, 0, 1)
    paths.append('<path d="M%.1f %.1f L%.1f %.1f L%.1f %.1f" fill="none" stroke="%s" stroke-width="3.5" '
                 'stroke-linejoin="round" stroke-linecap="round" opacity=".9"/>' % (edge + (EDGE,)))
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">\n'
            + "\n".join(paths) + "\n</svg>\n")


def main():
    if shutil.which("rsvg-convert") is None:
        raise SystemExit("rsvg-convert is missing (librsvg)")
    scalable = ROOT / "scalable/apps/rustcraft.svg"
    scalable.parent.mkdir(parents=True, exist_ok=True)
    scalable.write_text(svg())
    for size in SIZES:
        png = ROOT / f"{size}x{size}/apps/rustcraft.png"
        png.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), str(scalable), "-o", str(png)],
                       check=True)
    print(f"wrote {scalable.relative_to(ROOT.parent.parent.parent)} and {len(SIZES)} PNGs")


if __name__ == "__main__":
    main()
