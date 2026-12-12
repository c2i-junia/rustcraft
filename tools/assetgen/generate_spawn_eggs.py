"""Draws the 16x16 icons of the spawn eggs of the mobs:
a plain egg in the colour of the coat, with a band of patches in a second colour. The giants
have an egg of each of their sizes, the bigger ones marked with one to three pips.

Usage: python3 tools/assetgen/generate_spawn_eggs.py
"""

import random
import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parents[2] / "assets" / "graphics" / "base_textures" / "items"
EGGS = {
    "Fox": ("#c9652b", "#f0e4d2"),
    "Sheep": ("#f3efe6", "#dcae8e"),
    "Cow": ("#eee8dc", "#8a4f2c"),
    "Pig": ("#e6a3a0", "#8d5d5c"),
    "Chicken": ("#a85a2a", "#c5352f"),
    "Rabbit": ("#9a8468", "#ece5d8"),
    "Wolf": ("#7c828a", "#4b5058"),
    "Horse": ("#8b4d2b", "#2a211f"),
    "Goat": ("#b9ab96", "#6b5848"),
    "Cat": ("#8f8376", "#574c43"),
    "Gnawer": ("#5b5049", "#c98b8b"),
    "Bramble": ("#3f6b2c", "#7a2e3a"),
    "Roller": ("#8a8a86", "#4f4f4b"),
    "Stumpling": ("#6b4a2e", "#4f7a32"),
    "Drowner": ("#3d6b6a", "#9bb7a4"),
    "Cinderling": ("#2b2523", "#ff8c1a"),
    "GustOwl": ("#2b2d5c", "#e9e4d8"),
    "Farmer": ("#d9b65a", "#4f7a3a"),
    "Smith": ("#5a3a28", "#c8542a"),
    "Cartographer": ("#2f4f86", "#e8d9ae"),
    "Glintfin": ("#f08a24", "#3fb6e0"),
    "Shoalback": ("#9fb0bd", "#4d6a85"),
    "Mossback": ("#6b5a44", "#5d8a33"),
    "Shardling": ("#c9b6ef", "#7a54c8"),
    "Slagcrawler": ("#2e2a28", "#e8611c"),
    "Donkey": ("#8a7d6e", "#4a4038"),
    "Mule": ("#6b4a32", "#3a2a20"),
    "Fisher": ("#3f6f8f", "#e8c26a"),
    "Shepherd": ("#e8e2d2", "#6b8a3a"),
    "Librarian": ("#5a2f5f", "#e9dcb0"),
    "Healer": ("#f0ede6", "#c8343a"),
    "Mason": ("#8f8a82", "#4a3a2c"),
    "Dunelurker": ("#d8b878", "#8a5a2b"),
    "Snatchling": ("#5b6b2e", "#ffb020"),
    "Rimeback": ("#e8eef2", "#7cc4f0"),
    "Brinefang": ("#1f4b52", "#57f0d2"),
    "Gloomborer": ("#3b3646", "#c9b8ff"),
    "Hushstalker": ("#b9b4a8", "#3a1f22"),
    "EmberMother": ("#5a1e12", "#ffb347"),
    "Thornwarden": ("#6f6a60", "#4f7a32"),
    "HollowKing": ("#4a4038", "#d9b13a"),
    "ObsidianSentinel": ("#1e1726", "#ff5a1f"),
    "Dunecaller": ("#e0c48a", "#a8452a"),
    "IronCastellan": ("#8c9096", "#3a3f47"),
    "Tidecaller": ("#2f6f8f", "#bff0e6"),
    "AbyssWyvern": ("#5d6b52", "#d8b25a"),
    "AbyssMatriarch": ("#3e3a36", "#e8dcc0"),
    "AbyssSwift": ("#4a4a52", "#e9e4d8"),
    "AbyssParasol": ("#e7d9f0", "#8fd0c8"),
    "TrainingDummy": ("#d9b45a", "#c33a2c"),
    "EtherOrb": ("#1f9aa3", "#f2c14e"),
    "Deer": ("#b0713c", "#f0e4cf"),
    "Elk": ("#5c3f2c", "#d8bf91"),
}
# The giants (`docs/rfcs/giants.md`): an egg of each size, its tier's word before the name
GIANTS = {
    "Titan": ("#7a806b", "#e3a231"),
    "EmberWyrm": ("#2b2725", "#ff7b1c"),
    "Behemoth": ("#5d6670", "#2db3a2"),
}
TIERS = ["", "Great", "Huge", "Colossal"]
PIP = "#f6f1e4"
CENTRE_X, CENTRE_Y = 7.5, 8.5


def inside(x, y):
    """An egg narrower at its top."""
    dy = (y - CENTRE_Y) / 6.2
    return abs(x - CENTRE_X) <= 5.2 * max(0.0, 1 - dy * dy) ** 0.5 * (1 + 0.16 * dy)


def shade(colour, factor):
    return bytes(min(255, int(c * factor)) for c in bytes.fromhex(colour[1:])) + b"\xff"


def pip_cells(count):
    """Where the pips of a bigger giant's egg go: a row across its belly."""
    xs = {0: [], 1: [7], 2: [6, 9], 3: [5, 7, 9]}[count]
    return {(x, 11) for x in xs}


def egg(base, spot, rng, pips=0):
    marked = pip_cells(pips)
    rows = []
    patches = [(rng.randint(3, 12), rng.randint(4, 13), rng.uniform(1.2, 2.0)) for _ in range(6)]
    for y in range(16):
        row = b"\0"
        for x in range(16):
            if not inside(x, y):
                row += bytes(4)
                continue
            edge = not all(inside(x + dx, y + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)))
            patched = any((x - px) ** 2 + (y - py) ** 2 < r * r for px, py, r in patches)
            light = 0.55 if edge else 1.1 - 0.025 * (x + y - 8)
            if (x, y) in marked:
                row += shade(PIP, 1.0)
                continue
            row += shade(spot if patched else base, light)
        rows.append(row)
    return b"".join(rows)


def png(pixels):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    header = struct.pack(">IIBBBBB", 16, 16, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(pixels, 9)) + chunk(b"IEND", b""))


for name, (base, spot) in EGGS.items():
    (OUT / f"{name}SpawnEgg.png").write_bytes(png(egg(base, spot, random.Random(name))))
for name, (base, spot) in GIANTS.items():
    for pips, tier in enumerate(TIERS):
        rng = random.Random(name)
        (OUT / f"{tier}{name}SpawnEgg.png").write_bytes(png(egg(base, spot, rng, pips)))
