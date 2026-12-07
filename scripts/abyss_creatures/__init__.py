"""The Abyss pack's newer creatures, one module each (`<snake_name>.py`): a builder returning a
`Sculpt` and a clips function, which `generate_abyss_creatures.py` lists in `CREATURES` and
`BOXES`. The modules take the generator's helpers (`Sculpt`, `shades`) when their builder runs,
not when they are imported, as the generator imports them."""
