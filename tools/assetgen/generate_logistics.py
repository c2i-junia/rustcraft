"""Draws the textures of the logistics that the texture pack lacks, from the textures of the game:

- the belt of the conveyor, animated: dark leather with ribs that run toward the top of the
  texture (the front, where it carries), four frames of a pixel each, and still, for a conveyor
  the signal stops;
- the side of the conveyor: an oak frame around the edge of the belt, with iron rollers;
- the front of the harvester: the side of a furnace, cut by a slot with a row of iron teeth.

The funnel is Pixel Perfection CE's hopper (block/hopper_outside, hopper_top, hopper_inside and
item/hopper), put in place as it is.

Usage: python3 tools/assetgen/generate_logistics.py (needs Pillow)
"""

from pathlib import Path

from PIL import Image

TEXTURES = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures"
BLOCKS = TEXTURES / "blocks"
SIZE = 16
FRAMES = 4

LEATHER = [(48, 38, 34), (58, 46, 40), (66, 53, 46)]
RIB = (92, 76, 64)
IRON = [(90, 90, 94), (150, 150, 156), (204, 204, 210), (232, 232, 236)]
SLOT = (26, 24, 24)


def load(name):
    return Image.open(BLOCKS / f"{name}.png").convert("RGBA")


def belt(shift):
    """The belt, its ribs moved `shift` pixels toward the top."""
    image = Image.new("RGBA", (SIZE, SIZE))
    for y in range(SIZE):
        for x in range(SIZE):
            if x in (0, SIZE - 1):
                colour = IRON[1]
            elif (y + shift) % 4 == 0:
                colour = RIB
            else:
                colour = LEATHER[(x * 7 + (y + shift) * 3) % 3]
            image.putpixel((x, y), colour + (255,))
    return image


def conveyor():
    strip = Image.new("RGBA", (SIZE, SIZE * FRAMES))
    for frame in range(FRAMES):
        strip.paste(belt(frame), (0, frame * SIZE))
    strip.save(BLOCKS / "Conveyor.png")
    belt(0).save(BLOCKS / "ConveyorStill.png")
    (BLOCKS / "Conveyor.anim.ron").write_text(
        "// Drawn by tools/assetgen/generate_logistics.py: a frame every tick, the ribs a pixel further\n"
        "(frame_time: 1, interpolate: false)\n"
    )


def conveyor_side():
    planks = load("OakPlanks")
    image = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    # the side of the belt is the lowest two pixels of its cell, at the bottom of the texture
    for y in range(SIZE - 2, SIZE):
        for x in range(SIZE):
            image.putpixel((x, y), planks.getpixel((x, y)))
    for x in (2, 7, 12):
        image.putpixel((x, SIZE - 2), IRON[2] + (255,))
        image.putpixel((x + 1, SIZE - 2), IRON[1] + (255,))
        image.putpixel((x, SIZE - 1), IRON[1] + (255,))
        image.putpixel((x + 1, SIZE - 1), IRON[0] + (255,))
    image.save(BLOCKS / "ConveyorSide.png")


def harvester():
    image = load("FurnaceSide")
    for y in range(6, 11):
        for x in range(2, 14):
            image.putpixel((x, y), SLOT + (255,))
    # the teeth, pointing out of the slot
    for x in range(2, 14):
        tooth = (x - 2) % 3
        top = 7 if tooth == 1 else 8
        for y in range(top, 10):
            image.putpixel((x, y), IRON[min(3, 1 + tooth + (y == top))] + (255,))
    for x in range(2, 14):
        image.putpixel((x, 10), IRON[0] + (255,))
    image.save(BLOCKS / "Harvester.png")


if __name__ == "__main__":
    conveyor()
    conveyor_side()
    harvester()
