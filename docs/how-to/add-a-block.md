# Add a block

A block is data: an entry in a `.ron` file of `assets/content/rustcraft/` and a texture. No Rust,
no protocol change, no build of the game. The fields used below are explained in full, with
every other one, in the content format ([docs/reference/content-format.md](../reference/content-format.md)).

## 1. Write its entry

Add it to the file of its kind (`blocks.ron`, or a new file for a new feature, `amber.ron`:
every `*.ron` of the folder is read). Its name is snake_case, as the commands write it:

```ron
(
    blocks: {
        "amber": (
            name: (en: "Amber", fr: "Ambre"),
            look: Transparent,
            hardness: 1.5,
            tools: [Pickaxe],
            light: 6,
        ),
    },
)
```

That is a whole block, its item and its drop: breaking it gives the item `amber`, and the item
places it. `like: "stone"` takes every field you leave out from another block. A block of a
pack goes in the pack's own `.ron` (`assets/content/<pack>/`), its name prefixed with the pack's
(`abyss_rootstone`).

## 2. Give it a texture

The texture is named after the block in PascalCase: `amber` reads
`assets/graphics/base_textures/blocks/Amber.png`, 16x16. A block with a texture per face names
them with `faces: (top: .., sides: .., bottom: ..)`. Take it from Pixel Perfection first
("Where the textures come from", below), and draw one only when the pack has none.

## 3. Give it a recipe

```ron
(
    recipes: [
        (out: "amber", count: 2, shapeless: ["stone", "#wool"]),
    ],
)
```

A pattern recipe, smelting, fuel and tags are in the content format.

## 4. Check it, and see it

```sh
just check-content        # names the file, the key and the reason of the first error
```

In a running game or server (`just play`), the content files are watched: a moment after a save
they are read again, and `/reload` does it at once. `/give amber 64` hands you the block. An
error leaves the game with the content it had and tells the operators why.

## 5. Name it in French, and in the Codex

`name: (en: .., fr: ..)` names it in both languages of the game. What the Codex and the wiki say
of it is the key `codex.item.<Name>` (PascalCase: `codex.item.Amber`) of `assets/lang/en.ron` and
`fr.ron`; `bun run data` in `web/wiki/` carries it to the wiki.

A change players can see adds a fragment to `changelog.d/` ([CONTRIBUTING.md](../../CONTRIBUTING.md#changelog-and-protocol)).

## Where the textures come from

Before drawing a texture for a new block or item, look for it in the Pixel Perfection resource
pack (XSSheep's, kept up by Nova_Wostra): https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit

- Item textures are in `assets/minecraft/textures/item/`, block textures in
  `assets/minecraft/textures/block/`, named like Minecraft's ids: `wooden_pickaxe.png`,
  `oak_planks.png`. A file is fetched from
  `https://raw.githubusercontent.com/NovaWostra/Pixel-Perfection-Chorus-Eddit/main/<path>`.
- Here they go in `assets/graphics/base_textures/items/` and `.../blocks/`, named after the
  content name of the item or the block in PascalCase (its Rust name): `wooden_pickaxe.png`
  becomes `WoodenPickaxe.png`. An item with no texture in `items/` shows the block texture of
  the same name, so a block item needs one only when its icon differs.
- Check that the texture is 16x16, like ours. An animated one is a vertical strip of frames: a
  block texture keeps them all, with its `.mcmeta` written as `<Name>.anim.ron` next to it
  (`frame_time`, `interpolate`); of an item texture we take the first.
- A block Minecraft draws as a model of its own, like the chest, has no block texture: its
  faces are cut from its sheet in `assets/minecraft/textures/entity/` (64x64 for the chest,
  each part upside down since Minecraft 1.15) and grown to 16x16 by repeating their edges.
- A block with a texture per face follows the pack's model in `assets/minecraft/models/block/`:
  north is our front (-Z), then south, west and east are our back, left and right.
- The repository has no license file, only the credits in its `pack.txt`. Say which textures
  came from it in the commit message, and credit the pack in `docs/ressources.txt`.
- Draw a texture only when the pack has none for it.

## Draw it with a generator

The textures, sounds, music, models and fonts we draw ourselves are made by the scripts of
`tools/assetgen/`, one `generate_<target>.py` each, never by hand: a texture touched by hand is
lost the next time its script runs. They form a [uv](https://docs.astral.sh/uv/) project
(`tools/assetgen/pyproject.toml`, `uv.lock`: numpy, scipy, Pillow and fontTools, pinned) with
one command line, `assetgen`, which `just assetgen` runs:

```sh
just assetgen list                  # the targets and the files each one writes
just assetgen list --kind texture   # texture, sound, music, model, font or icon
just assetgen run spawn_eggs        # runs tools/assetgen/generate_spawn_eggs.py from the root
just assetgen run beds -- PATH      # what follows `--` goes to the script (here a pack folder)
just assetgen check                 # what assets/ and the manifest disagree on, running nothing
```

`tools/assetgen/assetgen/manifest.toml` says what each target writes under `assets/`, whether it
runs in Python or in Blender (the models: `blender` on `PATH`, or `BLENDER=...`), and what it
needs (a folder of the pack fetched by hand, for the textures taken from Pixel Perfection).
A new generator, or a new file of one, gets its line there. `assetgen check` reads only the
files, never runs a generator (some are slow, some fetch from the network): it lists a file
listed but gone, a file of a folder the generators own (`[covered]`) that no target writes, a
file two targets write, and a target whose files are all gone.

Most generators draw again the very bytes committed. Not the sounds and the music (the Vorbis
encoder never gives the same bytes twice: `generate_sounds.py --only PREFIX` rewrites only some),
the accent font (fontTools stamps the date), the sheep, nor a few textures: the `note` of a
target in the manifest says so, and `assetgen list` shows it. The scripts also run on their own, as their
docstrings say (`python3 tools/assetgen/generate_<target>.py`), with a Python that has what they
import (`uv run --project tools/assetgen python ...`).
