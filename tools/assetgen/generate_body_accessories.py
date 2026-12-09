"""Draws the four passive accessories of the body, 16x16 each (docs/rfcs/accessories.md): the
knee pads (two leather shells padded with wool), the grip gloves (a leather glove laced with
rope), the slide greaves (two iron shin plates on leather straps) and the crampon soles (a
leather sole on iron spikes, seen from the side). Pixel Perfection has none of them (Minecraft
has none), so they are drawn here, in the leather and iron palettes of generate_ice_axe.py.

Usage: python3 tools/assetgen/generate_body_accessories.py
"""

from generate_armour import ITEMS, write

PALETTE = {
    "o": "#2b2f36",  # outline
    "L": "#8a5a32",  # leather
    "d": "#5e3b1f",  # leather, shaded
    "t": "#b07a48",  # leather, lit
    "w": "#ece6d6",  # wool
    "W": "#c8c0ac",  # wool, shaded
    "r": "#c9a66b",  # rope
    "R": "#9b7d4c",  # rope, shaded
    "I": "#6d747e",  # dark iron
    "i": "#98a0aa",  # iron
    "h": "#e4e8ec",  # highlight
}


def outlined(keys):
    """The 16x16 rows of `keys`, a map of (x, y) to a key, with an outline around them."""
    filled = dict(keys)
    for x, y in filled:
        for dx, dy in [(1, 0), (-1, 0), (0, 1), (0, -1)]:
            at = (x + dx, y + dy)
            if 0 <= at[0] < 16 and 0 <= at[1] < 16 and at not in filled:
                keys[at] = "o"
    return ["".join(keys.get((x, y), ".") for x in range(16)) for y in range(16)]


def knee_pads():
    """Two pads side by side, each a leather shell rounded at the top, a wool rim inside its
    lower edge and a strap across it."""
    keys = {}
    for left in (1, 9):
        for y in range(3, 13):
            # rounded at the top: the corners left out
            inset = 1 if y == 3 else 0
            for x in range(left + inset, left + 6 - inset):
                lit = x == left + 1 + inset and y < 9
                shaded = x == left + 5 - inset
                keys[x, y] = "t" if lit else "d" if shaded else "L"
        for x in range(left, left + 6):
            keys[x, 11] = "w"
            keys[x, 12] = "W"
            keys[x, 7] = "d"
        keys[left + 2, 5] = "t"
    return outlined(keys)


def grip_gloves():
    """A glove, the palm toward us: four fingers up, the thumb out to the left, a rope laced
    across the back of the hand and wound at the cuff."""
    keys = {}
    # the fingers
    for finger, (x, top) in enumerate([(5, 2), (7, 1), (9, 2), (11, 3)]):
        for y in range(top, 7):
            keys[x, y] = "L" if finger % 2 == 0 else "t"
    # the palm
    for y in range(7, 12):
        for x in range(5, 12):
            keys[x, y] = "L"
        keys[11, y] = "d"
    # the thumb
    for x, y in [(3, 7), (4, 7), (3, 8), (4, 8), (4, 9)]:
        keys[x, y] = "L"
    # the lacing
    for x, y in [(6, 8), (7, 9), (8, 8), (9, 9), (10, 8)]:
        keys[x, y] = "r"
    # the cuff, wound with rope
    for x in range(5, 12):
        keys[x, 12] = "r" if x % 2 else "R"
        keys[x, 13] = "R" if x % 2 else "r"
    return outlined(keys)


def slide_greaves():
    """Two iron shin plates side by side, long and narrow, each lit down its middle and held by
    two leather straps."""
    keys = {}
    for left in (2, 9):
        for y in range(1, 15):
            inset = 1 if y in (1, 14) else 0
            for x in range(left + inset, left + 5 - inset):
                keys[x, y] = "i"
            if not inset:
                keys[left, y] = "I"
                keys[left + 4, y] = "I"
            keys[left + 2, y] = "h" if 2 <= y <= 12 else "i"
        for y in (4, 11):
            for x in range(left, left + 5):
                keys[x, y] = "L"
            keys[left + 4, y] = "d"
    return outlined(keys)


def crampon_soles():
    """A sole seen from the side, its toe to the right: a leather upper and strap over a dark
    sole, and iron spikes under it, the front ones pointing ahead."""
    keys = {}
    # the strap over the instep and around the heel
    for x, y in [(4, 5), (5, 4), (6, 4), (7, 4), (8, 5)]:
        keys[x, y] = "L"
    for y in range(6, 9):
        for x in range(2, 14):
            keys[x, y] = "t" if y == 6 else "L"
    keys[13, 6] = "L"
    keys[14, 7] = "L"
    keys[14, 8] = "d"
    # the sole
    for x in range(2, 15):
        keys[x, 9] = "d"
    # the spikes: a row under the sole, the front ones angled forward
    for x in (3, 6, 9, 12):
        keys[x, 10] = "i"
        keys[x, 11] = "h" if x < 12 else "i"
    keys[13, 11] = "h"
    keys[15, 9] = "i"
    return outlined(keys)


def draw(name, rows):
    assert len(rows) == 16 and all(len(row) == 16 for row in rows), name
    clear = bytes(4)
    pixel = lambda key: bytes.fromhex(PALETTE[key][1:]) + b"\xff"
    write(
        ITEMS / f"{name}.png",
        16,
        [clear if key == "." else pixel(key) for row in rows for key in row],
    )


if __name__ == "__main__":
    for name, drawing in [
        ("KneePads", knee_pads),
        ("GripGloves", grip_gloves),
        ("SlideGreaves", slide_greaves),
        ("CramponSoles", crampon_soles),
    ]:
        rows = drawing()
        print(name)
        for row in rows:
            print(row)
        draw(name, rows)
