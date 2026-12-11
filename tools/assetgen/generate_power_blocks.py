"""Writes the 16x16 textures of the power blocks and items (docs/rfcs/electricity.md) from the
concept art of the electricity study: the hand-drawn tiles of tools/assetgen/sources/power/,
each with its `_emit.png` mask (white where it shines) when it has one.

- Most textures are a tile as it is (`AS_IS`).
- The unlit fronts of the combustion generator and of the induction furnace are their lit tiles
  with the shining pixels of the mask darkened to the body around them.
- The cable merges the horizontal and vertical tiles, so that its line runs through the middle
  of the texture both ways and reads right on arms along x, y and z (the faces of a box take the
  part of the texture under them). The live cable is 4 frames of the lit tiles with a brighter
  pulse a quarter further each frame; its other pixels stay dark, as the whole texture glows.
- What the concept lacks is drawn here: the pole and its insulators, the breaker's sides and
  open front, the generator's sides, the turbine's front, the lightning rod cold and hot, the
  drill's bottom, the Tesla coil's base and top, the air regenerator (docs/rfcs/
  electricity-aboard.md: a fan behind a grille lit cyan, louvred sides, an intake on top), the
  electric motor (an engine's case with its windings behind a window, an end bell ringed cyan,
  fins), the ion thruster (a barrel between two coils, the grid of its optics lit cyan), the
  ship plug (a steel collar round a connector of three copper pins) and the shore socket (a
  stone bollard banded in steel round an outlet of three holes), each front dark and lit cyan
  while energy flows, and the item icons.

Cyan (`#7FE8FF` core, `#2FB8FF` halo) is electricity's colour, never the signal's copper red.
Deterministic: no randomness but seeded noise.

Requirements: Pillow.
Usage (from the repository root): just assetgen run power_blocks
(alone: python3 tools/assetgen/generate_power_blocks.py)
"""

import math
import random
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
SOURCES = HERE / "sources" / "power"
TEXTURES = HERE.parents[1] / "assets" / "graphics" / "base_textures"
BLOCKS = TEXTURES / "blocks"
ITEMS = TEXTURES / "items"


def hx(s):
    return tuple(int(s[i:i + 2], 16) for i in (0, 2, 4)) + (255,)


# Palettes, darkest to lightest
CYAN = [hx(c) for c in ("2fb8ff", "7fe8ff", "dffaff")]  # halo, core, the pulse's head
SPRUCE = [hx(c) for c in ("2b2220", "332623", "3d2e29", "49352d", "563d32", "664738")]  # SpruceLog
OAK = [hx(c) for c in ("51423b", "5e4b41", "6f5446", "85634c", "997252")]  # OakPlanks
COPPER = [hx(c) for c in ("8c5432", "c97848", "d9814d", "f19056")]  # CopperBlock
HOT = [hx(c) for c in ("ffb663", "ffc474", "ffcd7f", "fff4c4")]  # CopperHot, and white heat
STONE = [hx(c) for c in ("705f59", "786862", "80726b", "897e76", "928982", "a39994")]  # Stone
IRON = [hx(c) for c in ("1e2023", "3e4046", "52555c", "686b72", "7e8188", "9699a0", "b2b5bc")]
WHITE = [hx(c) for c in ("b0b4ba", "ced2d6", "e2e5e8", "f0f2f4")]  # NacelleSide
WIRE = [hx(c) for c in ("121215", "1a1b1f", "26282d", "33353c", "4a4d56")]  # the cable's sheath
SPARK = [hx(c) for c in ("b48cff", "e6dcff")]  # violet-white, as the arcs
RED = [hx(c) for c in ("6e1414", "d23c3c", "ff7a6e")]
CLEAR = (0, 0, 0, 0)


class Tex:
    """A texture of 16 columns and `16 * frames` rows, as a grid of RGBA tuples."""

    def __init__(self, fill=CLEAR, frames=1):
        self.h = 16 * frames
        self.p = [[fill] * 16 for _ in range(self.h)]

    @classmethod
    def source(cls, name):
        t = cls()
        im = Image.open(SOURCES / f"{name}.png").convert("RGBA")
        assert im.size == (16, 16), name
        for y in range(16):
            for x in range(16):
                t.p[y][x] = im.getpixel((x, y))
        return t

    def copy(self):
        t = Tex()
        t.h = self.h
        t.p = [row[:] for row in self.p]
        return t

    def set(self, x, y, c):
        if 0 <= x < 16 and 0 <= y < self.h:
            self.p[y][x] = c

    def get(self, x, y):
        return self.p[y][x]

    def rect(self, x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.set(x, y, c)

    def bevel(self, x0, y0, x1, y1, base, pal):
        """Filled box lit from the top-left: light top/left edge, dark bottom/right edge."""
        self.rect(x0, y0, x1, y1, pal[base])
        for x in range(x0, x1 + 1):
            self.set(x, y0, pal[min(base + 1, len(pal) - 1)])
            self.set(x, y1, pal[max(base - 1, 0)])
        for y in range(y0, y1 + 1):
            self.set(x0, y, pal[min(base + 1, len(pal) - 1)])
            self.set(x1, y, pal[max(base - 1, 0)])

    def noise(self, pal, seed, amount=0.25):
        """Speckle: nudges some pixels of `pal` by one shade of it."""
        r = random.Random(seed)
        for y in range(self.h):
            for x in range(16):
                c = self.p[y][x]
                if c in pal and r.random() < amount:
                    i = pal.index(c) + r.choice((-1, 1))
                    self.p[y][x] = pal[max(0, min(len(pal) - 1, i))]

    def save(self, folder, name):
        im = Image.new("RGBA", (16, self.h))
        for y in range(self.h):
            for x in range(16):
                im.putpixel((x, y), self.p[y][x])
        im.save(folder / f"{name}.png")


def emit(name):
    """The mask of the tile `name`: 0 to 1 per pixel, how much it shines."""
    im = Image.open(SOURCES / f"{name}_emit.png").convert("L")
    return [[im.getpixel((x, y)) / 255 for x in range(16)] for y in range(16)]


def lerp(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3)) + (255,)


def luma(c):
    return 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]


def unlit(name):
    """The tile `name` with its shining pixels darkened to the darkest pixel that does not shine
    around each: an off lamp, a cold firebox."""
    t = Tex.source(name)
    mask = emit(name)
    out = t.copy()
    for y in range(16):
        for x in range(16):
            if mask[y][x] == 0:
                continue
            for reach in (1, 2, 3):
                around = [
                    t.get(x + dx, y + dy)
                    for dy in range(-reach, reach + 1)
                    for dx in range(-reach, reach + 1)
                    if 0 <= x + dx < 16 and 0 <= y + dy < 16 and mask[y + dy][x + dx] == 0
                ]
                if around:
                    break
            body = min(around, key=luma)
            out.set(x, y, lerp(t.get(x, y), body, mask[y][x]))
    return out


# --- Cable -----------------------------------------------------------------
def cable(horizontal, vertical, joint_colours):
    """The line of `horizontal` along rows 6-9 and of `vertical` along columns 6-9, the joint
    of `CableJoint` where they cross, in `joint_colours` (its halo and its core)."""
    h, v = Tex.source(horizontal), Tex.source(vertical)
    t = Tex()
    for y in range(16):
        for x in range(16):
            # the tiles repeat every 4 pixels: a sheath's edge, the line, then its shade
            t.set(x, y, h.get(x, (y - 6) % 16))
    for y in range(16):
        for x in range(6, 10):
            if not 6 <= y <= 9:
                t.set(x, y, v.get((x - 6) % 16, y))
    joint = Tex.source("CableJoint")
    recolour = {CYAN[0]: joint_colours[0], CYAN[1]: joint_colours[1]}
    for y in range(6, 10):
        for x in range(6, 10):
            c = joint.get(x, y)
            t.set(x, y, recolour.get(c, c))
    return t


def power_cable():
    off = Tex.source("CableOff")
    return cable("CableOff", "CableOffV", (off.get(0, 1), off.get(1, 1)))


def power_cable_live():
    """4 frames of the lit cable, a pulse running along its line a quarter further each frame
    (`PowerCableLive.anim.ron`): along +x on the horizontal line, down the vertical one."""
    still = cable("Cable", "CableV", (CYAN[0], CYAN[1]))
    t = Tex(frames=4)
    for frame in range(4):
        for y in range(16):
            for x in range(16):
                t.set(x, frame * 16 + y, still.get(x, y))
        head = 4 * frame
        for back, colour in ((0, CYAN[2]), (1, CYAN[1]), (2, CYAN[1])):
            along = (head - back) % 16
            if not 6 <= along <= 9:
                t.set(along, frame * 16 + 7, colour)  # the horizontal line (row 7)
                t.set(7, frame * 16 + along, colour)  # the vertical line (column 7)
    return t


# --- Pole ------------------------------------------------------------------
def power_pole():
    """A spruce post, its grain upright, crossed near its top by the crossarm (rows 1-2)."""
    r = random.Random(31)
    t = Tex()
    for x in range(16):
        shade = (2, 3, 4, 3, 2, 3)[x % 6]
        for y in range(16):
            t.set(x, y, SPRUCE[shade])
    for _ in range(9):  # grain streaks
        x, y = r.randrange(16), r.randrange(4, 16)
        for dy in range(r.randrange(2, 6)):
            t.set(x, y + dy, SPRUCE[1])
    for x in range(16):  # the crossarm, its grain across
        t.set(x, 0, SPRUCE[1])
        t.set(x, 1, SPRUCE[5 if x % 5 else 4])
        t.set(x, 2, SPRUCE[4 if x % 7 else 3])
        t.set(x, 3, SPRUCE[0])
    for x in (2, 13):  # its bolts
        t.set(x, 2, IRON[4])
    return t


def power_pole_insulator():
    """Glazed porcelain ribbed every other row, as a small cube shows only a few pixels."""
    t = Tex.source("Porcelain")
    for y in range(16):
        for x in range(16):
            if y % 3 == 2:
                t.set(x, y, lerp(t.get(x, y), WHITE[0], 0.6))
    return t


# --- Breaker ---------------------------------------------------------------
def breaker_side():
    """The front's steel frame around a plain panel, with four screws."""
    front = Tex.source("BreakerFront")
    t = front.copy()
    panel = [front.get(1, 1), front.get(3, 1), front.get(2, 1)]
    r = random.Random(7)
    for y in range(1, 15):
        for x in range(1, 15):
            t.set(x, y, panel[r.choice((0, 1, 1, 2, 2, 2))])
    for x, y in ((2, 2), (13, 2), (2, 13), (13, 13)):
        t.set(x, y, front.get(0, 0))
    return t


def breaker_front(open_):
    """The concept's front with the lever's knob in its slot, up while closed and down when
    open, and a lamp under the sign: cyan while closed, red when open."""
    t = Tex.source("BreakerFront")
    y = 9 if open_ else 5
    for x in (5, 6):
        t.set(x, y, IRON[6])
        t.set(x, y + 1, IRON[4])
    lamp = RED if open_ else CYAN
    t.set(11, 13, lamp[1])
    t.set(12, 13, lamp[0])
    t.set(11, 14, lamp[0])
    t.set(12, 14, lamp[0])
    return t


# --- Combustion generator --------------------------------------------------
def generator_side():
    """The stone of the top around a grille that shows the copper of the alternator."""
    top = Tex.source("GenTop")
    coil = Tex.source("CoilV")
    t = top.copy()
    stone = [top.get(x, y) for y in (0, 1, 14, 15) for x in range(16)]
    for y in range(2, 14):
        for x in range(2, 14):
            t.set(x, y, stone[(x * 7 + y * 13) % len(stone)])
    t.bevel(3, 4, 12, 11, 2, IRON)
    for y in range(5, 11):
        for x in range(4, 12):
            t.set(x, y, coil.get(x, y) if x % 2 == 0 else IRON[0])
    return t


# --- Wind turbine ----------------------------------------------------------
def wind_turbine_front():
    """The nacelle's side with the hub the rotor turns on: a white cone on a dark collar."""
    t = Tex.source("NacelleSide")
    for y in range(16):
        for x in range(16):
            d = math.hypot(x - 7.5, y - 7.5)
            if d <= 5.6:
                t.set(x, y, IRON[2] if d > 4.6 else IRON[3] if d > 4.0 else t.get(x, y))
            if d <= 4.0:
                lit = ((7.5 - x) + (7.5 - y)) / 8  # top-left lit
                t.set(x, y, WHITE[3] if lit > 0.35 else WHITE[2] if lit > -0.1 else WHITE[1] if lit > -0.5 else WHITE[0])
    t.set(7, 7, hx("ffffff"))
    t.set(6, 7, hx("ffffff"))
    return t


# --- Lightning rod ---------------------------------------------------------
def rod(pal, seed):
    """Copper drawn in round columns: the rod (columns 7-8) and the ball at its tip (6-9) take
    their light from the left; a joint between its sections every 5 rows."""
    t = Tex()
    shades = (2, 3, 1, 0)  # from column 6, every 4
    for x in range(16):
        for y in range(16):
            shade = shades[(x - 6) % 4]
            t.set(x, y, pal[max(0, shade - 1) if y % 5 == 0 else shade])
    t.noise(pal, seed, 0.12)
    return t


def lightning_rod():
    return rod(COPPER, 3)


def hot_lightning_rod():
    return rod(HOT, 3)


# --- Drill -----------------------------------------------------------------
def drill_bottom():
    """A steel plate, the hazard stripes of the top around it, the bit turning in its middle."""
    top = Tex.source("DrillTop")
    bit = Tex.source("DrillBit")
    plate = Tex.source("SteelPlain")
    t = top.copy()
    for y in range(3, 13):
        for x in range(3, 13):
            t.set(x, y, plate.get(x, y))
    for y in range(16):
        for x in range(16):
            d = max(abs(x - 7.5), abs(y - 7.5))
            if d <= 3.5:
                t.set(x, y, IRON[1])
            if d <= 2.5:  # the pipe's column, 5/16 to 11/16
                t.set(x, y, bit.get(x, y))
    return t


# --- Tesla coil ------------------------------------------------------------
def tesla_base():
    """A slab of polished stone with an iron collar where the coil stands, and copper bolts."""
    t = Tex(STONE[3])
    t.noise(STONE, 11, 0.5)
    t.noise(STONE, 12, 0.3)
    for i in range(16):
        t.set(i, 0, STONE[5])
        t.set(0, i, STONE[5])
        t.set(i, 15, STONE[0])
        t.set(15, i, STONE[0])
    for y in range(16):
        for x in range(16):
            d = math.hypot(x - 7.5, y - 7.5)
            if 3.3 <= d <= 4.4:
                t.set(x, y, IRON[2] if x + y < 15 else IRON[1])
    for x, y in ((2, 2), (13, 2), (2, 13), (13, 13)):
        t.set(x, y, COPPER[3])
        t.set(x + 1, y + 1, COPPER[0])
    return t


def tesla_top():
    """The toroid seen from above: polished steel, lit from the top-left, a dark hole in its
    middle."""
    steel = Tex.source("Steel")
    t = steel.copy()
    pal = [IRON[2], IRON[4], IRON[5], IRON[6], hx("e5e4e0")]
    for y in range(16):
        for x in range(16):
            dx, dy = x - 7.5, y - 7.5
            d = math.hypot(dx, dy)
            if d <= 7.6:
                # across the tube: its middle (radius 5) catches the light
                across = 1 - abs(d - 5.0) / 2.6
                lit = (-dx - dy) / (d + 1e-6)
                i = 1 + round(across * 2) + (1 if lit > 0.3 else 0)
                t.set(x, y, pal[max(0, min(4, i))])
            if d <= 2.4:
                t.set(x, y, IRON[0])
    return t


# --- Air regenerator -------------------------------------------------------
def steel_case():
    """The plain steel of the concept, bevelled: lit along its top and left edges."""
    t = Tex.source("SteelPlain")
    for i in range(16):
        t.set(i, 0, IRON[5])
        t.set(0, i, IRON[5])
        t.set(i, 15, IRON[1])
        t.set(15, i, IRON[1])
    return t


def regenerator_side():
    """Steel louvres over a white enamel band, a cyan lamp in it: power and the air."""
    t = steel_case()
    for y in (3, 6, 9):
        for x in range(3, 13):
            t.set(x, y, IRON[0])
            t.set(x, y + 1, IRON[5] if x < 12 else IRON[3])
    for x in range(1, 15):
        t.set(x, 12, WHITE[3])
        t.set(x, 13, WHITE[1])
    t.set(12, 12, CYAN[1])
    t.set(13, 12, CYAN[0])
    t.set(12, 13, CYAN[0])
    return t


def regenerator_front():
    """A fan of four blades in a ring lit cyan: where the air comes out."""
    t = steel_case()
    for y in range(16):
        for x in range(16):
            dx, dy = x - 7.5, y - 7.5
            d = math.hypot(dx, dy)
            if d > 6.6:
                continue
            if d > 5.5:
                t.set(x, y, CYAN[1] if dx + dy < 0 else CYAN[0])
                continue
            # four blades a quarter turn apart, swept a little toward their tips
            turn = (math.atan2(dy, dx) / (math.pi / 2) - d / 14) % 1
            if turn < 0.42:
                t.set(x, y, IRON[5] if turn < 0.14 else IRON[4])
            else:
                t.set(x, y, IRON[0])
            if d <= 1.5:
                t.set(x, y, IRON[6] if dx + dy < 0 else IRON[2])
    return t


def regenerator_top():
    """The intake: a grid of holes in the steel, a cyan lamp at a corner."""
    t = steel_case()
    t.bevel(3, 3, 12, 12, 2, IRON)
    for y in range(4, 12):
        for x in range(4, 12):
            t.set(x, y, IRON[0] if (x + y) % 2 == 0 else IRON[3])
    for x, y in ((1, 1), (14, 1), (1, 14)):
        t.set(x, y, IRON[6])
    t.set(14, 14, CYAN[1])
    return t


# --- Electric motor --------------------------------------------------------
def motor_side():
    """The engine's steel case with fins along it, a window on its copper windings and a cyan
    lamp: an engine whose fire gave way to coils."""
    t = steel_case()
    coil = Tex.source("CoilV")
    for y in (2, 13):  # the fins, top and bottom
        for x in range(1, 15):
            t.set(x, y, IRON[0] if x % 2 else IRON[5])
    t.bevel(3, 4, 12, 11, 2, IRON)
    for y in range(5, 11):
        for x in range(4, 12):
            t.set(x, y, coil.get(x, y) if x % 3 else IRON[0])
    t.set(13, 6, CYAN[1])
    t.set(13, 7, CYAN[0])
    return t


def motor_front():
    """The end bell: a ring of bolts round the bearing, its shaft of copper, a cyan ring at the
    rim of the bell."""
    t = steel_case()
    for y in range(16):
        for x in range(16):
            dx, dy = x - 7.5, y - 7.5
            d = math.hypot(dx, dy)
            if d > 6.6:
                continue
            if d > 5.6:
                t.set(x, y, CYAN[1] if dx + dy < 0 else CYAN[0])
            elif d > 2.4:
                t.set(x, y, IRON[4] if dx + dy < 0 else IRON[3])
            elif d > 1.5:
                t.set(x, y, IRON[0])
            else:
                t.set(x, y, COPPER[3] if dx + dy < 0 else COPPER[1])
    for x, y in ((7, 4), (11, 8), (8, 11), (4, 7)):  # the bolts of the bell
        t.set(x, y, IRON[6])
    return t


def motor_top():
    """Cooling fins across the top, a cyan lamp at a corner."""
    t = steel_case()
    for y in range(2, 14):
        for x in range(2, 14):
            t.set(x, y, IRON[0] if y % 2 else IRON[4] if x < 13 else IRON[3])
    t.set(14, 1, CYAN[1])
    return t


# --- Ion thruster ----------------------------------------------------------
def ion_side():
    """A steel barrel ringed by two coils, a cyan band between them where the ions run."""
    t = steel_case()
    for y in (3, 4, 11, 12):  # the coils, wound across
        for x in range(1, 15):
            t.set(x, y, COPPER[2] if (x + y) % 2 else COPPER[1])
    for x in range(1, 15):
        t.set(x, 7, CYAN[0])
        t.set(x, 8, CYAN[1] if x % 4 else CYAN[2])
    return t


def ion_nozzle():
    """The grid of the ion optics in a steel ring: its holes lit cyan."""
    t = steel_case()
    for y in range(16):
        for x in range(16):
            dx, dy = x - 7.5, y - 7.5
            d = math.hypot(dx, dy)
            if d > 6.8:
                continue
            if d > 5.6:
                t.set(x, y, IRON[5] if dx + dy < 0 else IRON[2])
            elif (x + y) % 2 == 0 and x % 2 == 1:
                t.set(x, y, CYAN[2] if d < 2.5 else CYAN[1] if d < 4.2 else CYAN[0])
            else:
                t.set(x, y, IRON[0])
    return t


# --- Ship plug and shore socket --------------------------------------------
PINS = ((5, 5), (9, 5), (7, 9))  # the top-left pixel of each of the three 2x2 pins


def connector(t, live, pins):
    """A round connector on `t`: a steel ring, cyan while `live`, round a dark face holding the
    three `PINS`, copper pins when `pins` (the plug) or holes (the socket), lit while `live`."""
    for y in range(16):
        for x in range(16):
            dx, dy = x - 7.5, y - 7.5
            d = math.hypot(dx, dy)
            if d > 6.6:
                continue
            if d > 5.5:
                if live:
                    t.set(x, y, CYAN[1] if dx + dy < 0 else CYAN[0])
                else:
                    t.set(x, y, IRON[5] if dx + dy < 0 else IRON[2])
            else:
                t.set(x, y, IRON[1] if d > 4.5 else WIRE[2])
    for px, py in PINS:
        for x, y in ((px, py), (px + 1, py), (px, py + 1), (px + 1, py + 1)):
            lit = (x, y) == (px, py)  # the corner the light falls on
            if live:
                c = (CYAN[2] if lit else CYAN[1]) if pins else (CYAN[1] if lit else CYAN[0])
            else:
                c = (COPPER[3] if lit else COPPER[1]) if pins else WIRE[0]
            t.set(x, y, c)
    return t


def plug_side():
    """The plug's steel collar with a copper band round it and a cyan lamp: it carries power."""
    t = steel_case()
    for y in (4, 11):
        for x in range(1, 15):
            t.set(x, y, IRON[0])
    for y in range(5, 11):
        for x in range(1, 15):
            t.set(x, y, COPPER[2] if (x + y) % 3 else COPPER[1])
    t.set(13, 2, CYAN[1])
    t.set(13, 13, CYAN[0])
    return t


def plug_front(live):
    """The connector of the plug: three copper pins in a steel ring, lit cyan while energy
    flows."""
    return connector(steel_case(), live, pins=True)


def socket_side():
    """A stone bollard banded in steel, a copper conduit running up it."""
    t = Tex.source("GenTop")
    for y in (2, 3, 12, 13):  # the steel bands
        for x in range(16):
            t.set(x, y, IRON[5] if y in (2, 12) else IRON[2])
    for y in range(4, 12):  # the conduit
        t.set(7, y, COPPER[2])
        t.set(8, y, COPPER[1])
    return t


def socket_top():
    """The bollard's steel cap, bolted, a cyan lamp in its middle."""
    t = steel_case()
    t.bevel(2, 2, 13, 13, 3, IRON)
    for x, y in ((3, 3), (12, 3), (3, 12), (12, 12)):
        t.set(x, y, IRON[6])
    t.rect(7, 7, 8, 8, CYAN[0])
    t.set(7, 7, CYAN[1])
    return t


def socket_front(live):
    """The outlet of the socket: three holes in a steel ring on the bollard's stone, lit cyan
    while energy flows."""
    return connector(socket_side(), live, pins=False)


# --- Items -----------------------------------------------------------------
def item_wire_spool():
    """Black wire wound on an oak reel, its end trailing."""
    t = Tex()
    for y in range(3, 13):  # the wire
        shade = (3, 4, 2, 1)[y % 4]
        for x in range(4, 12):
            t.set(x, y, WIRE[shade])
    for x0 in (2, 12):  # the flanges, seen edge-on
        for y in range(1, 15):
            for x in (x0, x0 + 1):
                t.set(x, y, OAK[3] if x == x0 else OAK[1])
        t.set(x0, 1, OAK[4])
        t.set(x0 + 1, 14, OAK[0])
    for i, (x, y) in enumerate(((11, 12), (12, 13), (13, 14), (14, 14), (15, 15))):  # the end
        t.set(x, y, WIRE[3] if i % 2 else WIRE[2])
    t.set(15, 15, COPPER[3])
    return t


def item_copper_coil():
    """An upright coil: the copper turns of `CoilH` between two iron caps."""
    coil = Tex.source("CoilH")
    t = Tex()
    for y in range(4, 12):
        for x in range(4, 12):
            t.set(x, y, coil.get(x, y))
        t.set(4, y, lerp(coil.get(4, y), COPPER[3], 0.5))
        t.set(11, y, lerp(coil.get(11, y), COPPER[0], 0.6))
    for y in (2, 3, 12, 13):
        for x in range(3, 13):
            t.set(x, y, IRON[5] if y in (2, 12) else IRON[3])
        t.set(3, y, IRON[6])
        t.set(12, y, IRON[2])
    return t


def item_power_cable():
    """A length of cable across the icon, its copper showing at both ends."""
    t = Tex()
    for i in range(2, 14):
        x, y = i, 15 - i
        t.set(x, y - 1, WIRE[4])
        t.set(x, y, CYAN[1] if i % 4 == 1 else CYAN[0])
        t.set(x, y + 1, WIRE[2])
        t.set(x + 1, y, WIRE[1])
        t.set(x - 1, y + 1, WIRE[0])
    for x, y in ((1, 14), (14, 1)):
        t.set(x, y, COPPER[3])
    t.set(0, 15, COPPER[1])
    t.set(15, 0, COPPER[2])
    return t


def item_power_pole():
    """The post, its crossarm and the two insulators."""
    t = Tex()
    for y in range(3, 16):
        t.set(7, y, SPRUCE[4])
        t.set(8, y, SPRUCE[2])
    for x in range(2, 14):
        t.set(x, 4, SPRUCE[5])
        t.set(x, 5, SPRUCE[3])
    for x in (3, 12):
        t.set(x, 2, WHITE[3])
        t.set(x, 3, WHITE[1])
        t.set(x - 1, 3, WHITE[2])
        t.set(x + 1, 3, WHITE[0])
    t.set(7, 3, SPRUCE[5])
    return t


def item_lightning_rod():
    """A copper rod on its foot, the ball at its tip."""
    t = Tex()
    for y in range(4, 14):
        t.set(7, y, COPPER[3])
        t.set(8, y, COPPER[1])
    for y, (x0, x1) in ((1, (7, 8)), (2, (6, 9)), (3, (6, 9)), (4, (7, 8))):
        for x in range(x0, x1 + 1):
            t.set(x, y, COPPER[3] if x <= 7 and y <= 2 else COPPER[2] if x <= 7 else COPPER[0])
    for x in range(5, 11):
        t.set(x, 13, COPPER[2])
        t.set(x, 14, COPPER[0])
    t.set(7, 2, hx("ffd2a8"))
    return t


def item_tesla_coil():
    """Stone base, copper coil, steel toroid, and a spark leaving it."""
    t = Tex()
    for x in range(3, 13):
        t.set(x, 13, STONE[4])
        t.set(x, 14, STONE[2])
        t.set(x, 15, STONE[0])
    for y in range(7, 13):
        for x in range(6, 10):
            t.set(x, y, COPPER[3] if y % 2 else COPPER[1])
        t.set(9, y, COPPER[0])
    for y, (x0, x1) in ((3, (5, 10)), (4, (3, 12)), (5, (3, 12)), (6, (5, 10))):
        for x in range(x0, x1 + 1):
            t.set(x, y, IRON[6] if y == 3 or (y == 4 and x < 8) else IRON[4] if y < 6 else IRON[2])
    for x, y, c in ((12, 3, SPARK[0]), (13, 2, SPARK[1]), (13, 1, SPARK[0]), (14, 0, SPARK[1])):
        t.set(x, y, c)
    return t


# Textures that are a concept tile as it is, by the tile they are
AS_IS = {
    "CombustionGeneratorTop": "GenTop",
    "CombustionGeneratorFrontLit": "GenFront",
    "SolarPanel": "SolarTop",
    "SolarPanelSide": "SolarSide",
    "WindTurbine": "NacelleSide",
    "WaterWheel": "WheelHousing",
    "WaterWheelFront": "WheelHub",
    "Battery": "BatterySide",
    "BatteryTop": "BatteryTop",
    **{f"BatteryFront{n}": f"BatteryFront{n}" for n in range(5)},
    "InductionFurnace": "InductionSide",
    "InductionFurnaceTop": "InductionTop",
    "InductionFurnaceFrontLit": "InductionFront",
    "Drill": "DrillSide",
    "DrillTop": "DrillTop",
    "DrillPipe": "DrillPipe",
    "TeslaCoil": "CoilH",
}

BLOCK_TEXTURES = {
    "PowerCable": power_cable,
    "PowerCableLive": power_cable_live,
    "PowerPole": power_pole,
    "PowerPoleInsulator": power_pole_insulator,
    "Breaker": breaker_side,
    "BreakerFront": lambda: breaker_front(False),
    "BreakerFrontOpen": lambda: breaker_front(True),
    "CombustionGenerator": generator_side,
    "CombustionGeneratorFront": lambda: unlit("GenFront"),
    "WindTurbineFront": wind_turbine_front,
    "LightningRod": lightning_rod,
    "HotLightningRod": hot_lightning_rod,
    "InductionFurnaceFront": lambda: unlit("InductionFront"),
    "DrillBottom": drill_bottom,
    "TeslaCoilBase": tesla_base,
    "TeslaCoilTop": tesla_top,
    "AirRegenerator": regenerator_side,
    "AirRegeneratorFront": regenerator_front,
    "AirRegeneratorTop": regenerator_top,
    "ElectricMotor": motor_side,
    "ElectricMotorFront": motor_front,
    "ElectricMotorTop": motor_top,
    "IonThruster": ion_side,
    "IonThrusterNozzle": ion_nozzle,
    "ShipPlug": plug_side,
    "ShipPlugFront": lambda: plug_front(False),
    "ShipPlugFrontLive": lambda: plug_front(True),
    "ShoreSocket": socket_side,
    "ShoreSocketTop": socket_top,
    "ShoreSocketFront": lambda: socket_front(False),
    "ShoreSocketFrontLive": lambda: socket_front(True),
    **{name: (lambda tile=tile: Tex.source(tile)) for name, tile in AS_IS.items()},
}

ITEM_TEXTURES = {
    "Multimeter": lambda: Tex.source("Multimeter"),
    "WireSpool": item_wire_spool,
    "CopperCoil": item_copper_coil,
    "PowerCable": item_power_cable,
    "PowerPole": item_power_pole,
    "LightningRod": item_lightning_rod,
    "TeslaCoil": item_tesla_coil,
}

# A frame every 4 ticks, without fading: the pulse steps a quarter of the block
LIVE_ANIMATION = (
    "// Drawn by tools/assetgen/generate_power_blocks.py: the pulse a quarter of the block further\n"
    "// each frame\n"
    "(frame_time: 4, interpolate: false)\n"
)


def main():
    for name, draw in sorted(BLOCK_TEXTURES.items()):
        draw().save(BLOCKS, name)
        print("wrote blocks/", name, sep="")
    (BLOCKS / "PowerCableLive.anim.ron").write_text(LIVE_ANIMATION)
    print("wrote blocks/PowerCableLive.anim.ron")
    for name, draw in sorted(ITEM_TEXTURES.items()):
        draw().save(ITEMS, name)
        print("wrote items/", name, sep="")


if __name__ == "__main__":
    main()
