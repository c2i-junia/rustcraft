"""Makes the textures of the emberforged gear and of the Mother's Ember that tempers it.

- items/MotherEmber.png: the fire charge of Pixel Perfection CE
  (https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit, item/fire_charge.png), its core
  brightened to a glowing coal. Fetched once into the scratch folder given as the argument.
- items/Emberforged<Piece>.png: the diamond tools and armour of the pack (already in items/,
  Diamond<Piece>.png), their diamond turned to ember: each cyan pixel keeps its lightness, on a
  ramp from dark crimson through orange to a yellow glint; their grey metal is reddened, the
  handles stay wood.
- armour/Emberforged.png: the diamond layer of the worn armour (armour/Diamond.png), turned
  the same way.

Usage: python3 tools/assetgen/generate_emberforged.py FIRE_CHARGE_PNG
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate_village_textures import read, write  # noqa: E402

GRAPHICS = Path(__file__).resolve().parents[2] / "assets" / "graphics"
ITEMS = GRAPHICS / "base_textures" / "items"
ARMOUR = GRAPHICS / "armour"

PIECES = ["Pickaxe", "Axe", "Shovel", "Hoe", "Sword", "Helmet", "Chestplate", "Leggings", "Boots"]

# Dark to light: the colour a diamond pixel of that lightness becomes
RAMP = [
    (0.00, (52, 8, 10)),
    (0.30, (128, 22, 14)),
    (0.55, (204, 64, 18)),
    (0.75, (240, 128, 32)),
    (0.90, (255, 196, 70)),
    (1.00, (255, 240, 170)),
]


def ramp(t):
    t = max(0.0, min(1.0, t))
    for (a, ca), (b, cb) in zip(RAMP, RAMP[1:]):
        if t <= b:
            f = (t - a) / (b - a)
            return tuple(round(x + (y - x) * f) for x, y in zip(ca, cb))
    return RAMP[-1][1]


def is_diamond(p):
    r, g, b, a = p
    # cyan: green and blue well above red; the dark outline of the gem too
    return a and b > r + 12 and g > r


def is_grey(p):
    r, g, b, a = p
    return a and max(r, g, b) - min(r, g, b) <= 6 and max(r, g, b) < 140


def lightness(p):
    r, g, b, _ = p
    return (max(r, g, b) + min(r, g, b)) / 510


def temper(pixels):
    """The diamond pixels of `pixels` turned to ember."""
    lights = [lightness(p) for row in pixels for p in row if is_diamond(p)]
    low, high = min(lights), max(lights)
    out = []
    for row in pixels:
        line = []
        for p in row:
            if is_diamond(p):
                t = (lightness(p) - low) / max(high - low, 1e-6)
                line.append(ramp(t * 0.95 + 0.03) + (p[3],))
            elif is_grey(p):
                # the dark metal that binds the gem, blackened and reddened by the forge
                v = p[0]
                line.append((min(255, round(v * 1.25 + 8)), round(v * 0.62), round(v * 0.55), p[3]))
            else:
                line.append(tuple(p))
        out.append(line)
    return out


def ember(charge):
    """The fire charge, its core lit: the lighter its pixel, the more it glows."""
    out = []
    for row in charge:
        line = []
        for r, g, b, a in row:
            if not a:
                line.append((0, 0, 0, 0))
                continue
            t = (r + g + b) / 765
            line.append(ramp(min(1.0, t * 1.35)) + (a,))
        out.append(line)
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    write(ITEMS / "MotherEmber.png", ember(read(Path(sys.argv[1]))))
    for piece in PIECES:
        write(ITEMS / f"Emberforged{piece}.png", temper(read(ITEMS / f"Diamond{piece}.png")))
    write(ARMOUR / "Emberforged.png", temper(read(ARMOUR / "Diamond.png")))


if __name__ == "__main__":
    main()
