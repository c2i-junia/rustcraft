# Assets

Where the assets of the game are, and where they come from.

## Where they are

| Folder | What it holds |
|--------|---------------|
| `assets/graphics/` | Images: `base_textures/` (blocks, items, colour maps), `custom_textures/` (read with `--use-custom-textures`, [cli.md](cli.md)), `creatures/`, `armour/`, `skins/`, `hud/`, `panorama/`. |
| `assets/sounds/`, `assets/music/` | Sounds and music. |
| `assets/models/` | The animated models (`.glb`) of the mobs and of some items. |
| `assets/experiences/` | The experiences a new world starts from: which feature modules it turns on (`ExperiencePreset`, `classic`, `survival`...). |
| `assets/icons/` | The icons of the game for the desktop. |
| `assets/fonts/` | The fonts. |
| `assets/lang/` | The texts of the game, one `.ron` file per language. |
| `assets/codex/` | The guides of the Codex, the in-game wiki. |
| `assets/content/` | The content of the base game (`rustcraft/`) and of each pack: [content-format.md](content-format.md). |
| `assets/ui/` | The theme of the UI (`theme.ron`). |
| `assets/credits.txt` | The credits the game shows. |

A release puts `assets/` in `data/` beside `bin/`, and the packs of the official network
(`games/`) in `data/network/`. The scripts that draw some of the assets are in
`tools/assetgen/` (`just assetgen list`, `run`, `check`); how to take or draw the texture of a new
block, and how to run them: [add-a-block.md](../how-to/add-a-block.md).

## Where they come from

The origin and the license of every texture, font, sound and model is audited in
[docs/ASSETS.md](../ASSETS.md). That page stays where it is: the release copies it into the
archive beside `LICENSE.txt` (the `Justfile`'s `release` recipe and the release workflow).
