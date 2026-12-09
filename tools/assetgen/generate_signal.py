"""Draws the textures of the signal that the texture pack lacks, from the textures of the game,
in the copper of its wires:

- the copper wire, unpowered and at three stages of power, brighter as it carries more;
- the tops of the relay, the inverter and the gauge, off and on: a slab of stone with copper
  traces and the arrow of the way the signal goes, toward the top of the texture (the front);
- the icons of the copper wire (a coil), the buttons of wood and of stone and the pressure plate.

The lamp, the rams, the ejector, the lever and the daylight sensors are Pixel Perfection CE's,
put in place as they are.

Usage: python3 tools/assetgen/generate_signal.py (needs Pillow)
"""

import random
from pathlib import Path

from PIL import Image

TEXTURES = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures"
BLOCKS = TEXTURES / "blocks"
ITEMS = TEXTURES / "items"
SIZE = 16

# the copper of `CopperBlock`, from dark to light, and the glow of a powered wire
COPPER = [(140, 84, 50), (201, 120, 72), (217, 129, 77), (241, 144, 86)]
GLOW = [(255, 190, 110), (255, 220, 150), (255, 245, 205)]


def load(name):
    return Image.open(BLOCKS / f"{name}.png").convert("RGBA")


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def wire(stage, rng):
    """A copper surface whose shades rise toward the glow with `stage`, 0 to 3."""
    image = Image.new("RGBA", (SIZE, SIZE))
    for y in range(SIZE):
        for x in range(SIZE):
            shade = COPPER[rng.randrange(len(COPPER))]
            if stage:
                shade = mix(shade, GLOW[stage - 1], 0.25 + 0.2 * stage)
            # darker as the stage is lower, unpowered copper a little tarnished
            if stage == 0:
                shade = mix(shade, (90, 70, 55), 0.35)
            image.putpixel((x, y), shade + (255,))
    return image


def trace(image, points, color):
    for x, y in points:
        image.putpixel((x, y), color + (255,))


def diode(kind, on, rng):
    """The top of a relay, an inverter or a gauge: stone, a copper trace from the back (bottom of
    the texture) to the front (top), and the sign of the component."""
    image = load("Stone")
    line = GLOW[1] if on else COPPER[0]
    light = GLOW[2] if on else COPPER[2]
    # the trace down the middle
    trace(image, [(x, y) for x in (7, 8) for y in range(1, 15)], line)
    # the arrow head at the front
    trace(image, [(6, 3), (9, 3), (5, 4), (10, 4), (6, 2), (9, 2)], light)
    if kind == "Relay":
        # two rungs, the steps of its delay
        trace(image, [(x, y) for x in range(5, 11) for y in (8, 12)], light)
    elif kind == "Inverter":
        # a ring across the trace: what is off comes out on
        ring = [(5, 8), (5, 9), (10, 8), (10, 9), (6, 7), (9, 7), (6, 10), (9, 10)]
        trace(image, ring, light)
    else:
        # the two sides it compares, coming in from left and right
        trace(image, [(x, 9) for x in range(1, 7)] + [(x, 9) for x in range(9, 15)], line)
        trace(image, [(6, 8), (9, 8), (6, 10), (9, 10)], light)
    # a few specks of wear
    for _ in range(3):
        x, y = rng.randrange(SIZE), rng.randrange(SIZE)
        if not 5 <= x <= 10:
            r, g, b, a = image.getpixel((x, y))
            image.putpixel((x, y), (r - 12, g - 12, b - 12, a))
    return image


def coil():
    """The icon of the copper wire: a coil wound round, its end trailing."""
    image = Image.new("RGBA", (SIZE, SIZE))
    for y in range(SIZE):
        for x in range(SIZE):
            dx, dy = x - 7.5, y - 7.5
            distance = (dx * dx + dy * dy) ** 0.5
            for ring, shade in ((6.0, 1), (4.0, 2), (2.0, 3)):
                if abs(distance - ring) < 0.75:
                    image.putpixel((x, y), COPPER[shade] + (255,))
            if 2.6 < distance < 3.4 or 4.6 < distance < 5.4:
                image.putpixel((x, y), COPPER[0] + (255,))
    trace(image, [(13, 12), (14, 13), (15, 14)], COPPER[1])
    return image


def plate_icon(texture, box):
    """The icon of a slab of `texture` seen from the front: the box (x0, y0, x1, y1) cut from it,
    with a darker bottom edge."""
    base = load(texture)
    image = Image.new("RGBA", (SIZE, SIZE))
    x0, y0, x1, y1 = box
    for y in range(y0, y1):
        for x in range(x0, x1):
            r, g, b, a = base.getpixel((x, y))
            if y == y1 - 1 or x in (x0, x1 - 1):
                r, g, b = int(r * 0.7), int(g * 0.7), int(b * 0.7)
            image.putpixel((x, y), (r, g, b, 255))
    return image


def main():
    rng = random.Random(1515)
    for stage in range(4):
        name = "CopperWire" if stage == 0 else f"CopperWire{stage}"
        wire(stage, rng).save(BLOCKS / f"{name}.png")
    for kind in ("Relay", "Inverter", "Gauge"):
        diode(kind, False, rng).save(BLOCKS / f"{kind}.png")
        diode(kind, True, rng).save(BLOCKS / f"{kind}On.png")
    coil().save(ITEMS / "CopperWire.png")
    plate_icon("OakPlanks", (5, 6, 11, 10)).save(ITEMS / "WoodenButton.png")
    plate_icon("Stone", (5, 6, 11, 10)).save(ITEMS / "StoneButton.png")
    plate_icon("Stone", (1, 6, 15, 10)).save(ITEMS / "PressurePlate.png")


if __name__ == "__main__":
    main()
