# Content format

The reference of the content files: every key, its type and what it does. To add a block step
by step, see [Add a block](../how-to/add-a-block.md).

The blocks, items, recipes, smelting, fuel, tags, families, mobs and biomes of the base game are
data, in `assets/content/rustcraft/*.ron`. Adding a block, a recipe or a wood is an edit to those
files plus its textures: no Rust, no protocol bump, no rebuild.

```
just check-content        # validates the files: no game, no world (see Checking for the speed)
/reload                   # in a running game or server: reads them again now
```

The fields below are those of the structs of `shared/src/content/` (`BlockDef` and `ItemDef` in
`files.rs`, `RecipeDef` and `FuelDef` in `recipes.rs`, `FamilyDef` in `families.rs`, `MobDef` in
`mobs.rs`, `BiomeFileDef` in `biomes.rs`). Every example of this page that is fenced as `ron` is loaded by a test
(`docs_examples_validate` in `shared/src/content/mod.rs`), each added to a copy of the game's
files; the manifests fenced as `toml pack` are read by the same test.

## Where the files are

Every `*.ron` of `assets/content/rustcraft/` is read, in the order of its name, then those of each
other folder of `assets/content/`, a pack (`assets/content/<pack>/`), folders in the order of their
names. The names are what matters, not the file nor the folder: they are shared by the game and
every pack (a pack prefixes its own, `abyss_rootstone`), and a block or an item is defined in one file
only (two files that define it are an error naming both). A new file, `amber.ron`, is enough for
a new feature. A pack may also carry mods, Rust compiled to WebAssembly, which give its blocks
and its mobs their behaviour: `docs/MODS.md`.
Each file is one `( ... )` with any of these keys, all optional: `blocks`, `items`, `tags`,
`recipes`, `smelting`, `fuel`, `families`, `mobs`, `biomes`. `//` comments are fine. The names are
snake_case, as the commands name them (`oak_log`); the texture of a block or an item is named
in PascalCase (`OakLog`), in `assets/graphics/base_textures/blocks/` and `.../items/`.

Unknown fields are errors (`lite: 9` fails and names `lite`), so a typo cannot pass silently.

## The manifest of a pack: `pack.toml`

Each pack has a manifest at the root of its folder, `pack.toml`: `assets/content/<pack>/pack.toml`,
or `games/<pack>/pack.toml` for a game of the official network. It names the pack and says what
it needs and what its mods may do. It is TOML, not RON, so that any tool (the hub, the wiki, a
script, `python -c 'import tomllib'`) reads a pack without the game's code. It is `PackManifest`,
in `shared/src/content/manifest.rs`; the base game's own, `assets/content/rustcraft/pack.toml`,
also splits the game into its official modules.

```toml pack
schema = 1
id = "amber"
version = "1.0.0"
name = { en = "Amber", fr = "Ambre" }
summary = { en = "Amber blocks and their tools." }
category = "ContentPack"
modapi = ">=0.3"
requires = [{ id = "rustcraft", version = ">=1.0" }]
capabilities = ["gameplay"]

[[settings]]
key = "amber_glow"
kind = { Range = { min = 0, max = 15, step = 1, default = 9 } }
label = { en = "Amber glow", fr = "Lueur de l'ambre" }
help = { en = "How bright amber shines." }
```

| Key | Type | Default | What it does |
|---|---|---|---|
| `schema` | number | `1` | The layout of the file; a newer one than the game reads is refused. |
| `id` | text | (required) | The pack's id: its folder's name. |
| `version` | text | (required) | `major.minor.patch`, numbers only. |
| `name`, `summary` | `{ en, fr }` | summary empty | Shown in the menus; `fr` falls back on `en`. |
| `category` | `"Core"`, `"FeatureModule"`, `"ContentPack"`, `"Mod"`, `"Minigame"`, `"ResourcePack"` | `"ContentPack"` | Sorts the menus. |
| `icon` | text | none | A picture, relative to the folder. |
| `modapi` | text | none | The versions of the mod API its mods are built for. |
| `default_enabled` | bool | `true` | Whether a new world has it on. |
| `requires`, `optional` | dependencies | `[]` | Packs it needs, or loads after when they are on. |
| `conflicts` | ids | `[]` | Packs it cannot be on with. |
| `capabilities` | names | every one | What its mods may ask of the server (`worldgen`, `gameplay`, ...). |
| `features` | names | `[]` | The engine's features it turns on. |
| `settings` | `[[settings]]` tables | `[]` | Settings of a new world: `key`, `kind`, `label`, and optionally `rule` (the `/gamerule` it sets) and `help`. |
| `assets` | `[assets]` table | none | Where its `textures`, `sounds`, `models`, `lang` and `codex` are. |
| `modules` | `[[modules]]` tables | `[]` | The official modules, for the base game's pack only. |

A dependency is `{ id = "rustcraft", version = ">=1.0" }`, `["rustcraft", ">=1.0"]`, or
`"rustcraft"` for any version. A setting's `kind` is `{ Bool = true }`,
`{ Range = { min = 0, max = 15, step = 1, default = 9 } }` or
`{ Enum = { options = ["a", "b"], default = "a" } }`. Unknown keys are errors, as in the
content files.

A folder without a manifest is still a pack, named after its folder. A pack made before
`pack.toml` has a `pack.ron`, the same fields in RON: the game still reads it when the folder has
no `pack.toml`, and warns in its log. Write it again as `pack.toml`: the RON manifest will stop
being read in a later version.

## Blocks

```ron
(
    blocks: {
        "amber": (
            name: (en: "Amber", fr: "Ambre"),
            look: Transparent,
            hardness: 1.5,
            tools: [Pickaxe],
            light: 6,
            faces: (all: "Amber"),
        ),
    },
)
```

That is a whole block, its item (see below) and its drops: breaking it gives the item `amber`.
A field left out takes its default:

| Field | Meaning | Default |
|---|---|---|
| `name: (en: .., fr: ..)` | Display name, per language; one language may be left out | the language files (`assets/lang/`), else the name |
| `like: "block"` | Takes every field it leaves out from that block (itself completed first), but `name` and `aliases` | none |
| `aliases: [..]` | Former names, see Renaming | none |
| `look` | `Solid`, `Transparent`, `Liquid`, `Decoration` | `Solid` |
| `shape` | `Cube`, `Flora`, `Plate`, `Torch`, `WallTorch`, `Pod`, `Box`, `Fence`, `Sign`, `Campfire`: each is drawn by its own code, a new one is a Rust change. A `Box` is drawn as its `collision`, or as its `outline` without one, as the leaf litter lying flat | `Cube` |
| `faces: (all, sides, top, bottom, front, back, left, right)` | Texture of each face, `all` then `sides` then the face | the texture of the block's name on every face |
| `overlay: "Tex"` | Texture drawn over the sides (grass) | none |
| `tint` | `None`, `Grass`, `Foliage`, `Green`, `Water` | `None` |
| `sway` | `None`, `Whole`, `Top` (wind) | `None` |
| `hardness: h` | Minecraft's hardness (dirt 0.5, stone 1.5, obsidian 50, a flower 0): it breaks in h × 1.5 s when it drops its items broken so (`needs_tool`), h × 5 s otherwise, divided by the speed of a tool made for it (`tools`: wood 2, stone 4, iron 6, diamond 8, gold 12); 0 breaks at once; without it, it cannot be broken | unbreakable |
| `blast: r` | Minecraft's blast resistance (dirt 0.5, stone 6): how hard a blast breaks through the block (`shared/src/world/explosion.rs`); 50 or more, or a block without a hardness, never breaks, and stops the blast | its hardness |
| `tools: [Pickaxe, Axe, Shovel, Hoe, Sword]` | Tools that mine it faster | none |
| `needs_tool: (kind: Pickaxe, level: 1)` | Tool and mining level that harvest it | none |
| `drops: [(chance, "item", count)]` | One entry is rolled, by relative `chance`; `drops: []` drops nothing | the item of the block's name |
| `light: 0..15` | Light it emits | 0 |
| `opacity: 0..15` | Light it takes | from `look` (decoration and glass 0, solid and other 1) |
| `collision`, `outline` | `FullBlock`, `None` or `Aabb((min: (x, y, z), max: (x, y, z)))`, inside the cell, up to 1.5 high | `FullBlock`; `outline` is `collision` |
| `usable`, `replaceable`, `tall`, `glass`, `container`, `submerged`, `hangs`, `cushion`, `climb`, `bounce`, `portal_proof` | The flags: right click uses it, placing replaces it, fence-high, glass panes reach it, holds items, grows under water, hangs from above, a landing on it takes no fall damage whatever the height, it is climbed as a ladder (slow fall, climb by jumping or walking against it, hold on by sneaking), a landing on it takes no fall damage and throws the player back up about 14 blocks, higher from higher, unless it sneaks, no portal of the portal gun opens on it however solid it is (`portal_proof_plating`, the walls of The Chambers) | false |
| `behaviour` | `None`, `Furnace(lit: false)` or `Scripted` (a right click on it goes to the mod of its pack, `docs/rfcs/wasm-mods.md`); any other behaviour is a Rust change | `None` |
| `sapling`, `soil: [..]`, `toggled`, `top`, `hardens` | Block or item names for leaves, plants, doors and gates, concrete | none |
| `palette: (form, base, item)` | A slab, stairs, door, trapdoor or gate of a base block (`Form`) | none |
| `ambience: "sound"` | A loop the block is heard by, `assets/sounds/<sound>.ogg` (`"waterfall"`): the client counts these blocks in each chunk it draws and plays the loop from their middle, from up to 4 of the nearest such chunks within 64 blocks, louder the nearer and the more blocks; the loops of one sound together are no louder than the loudest of them. A liquid is heard where it falls only (water: `"waterfall"`) | none |
| `power: (watts, capacity, cost)` | What an electrical block makes, draws or stores (`docs/rfcs/electricity.md`): `watts` in W (a generator's output, a machine's or a battery's draw; a water wheel's per point of water), `capacity` in kJ (a battery's, a Tesla coil's buffer, a rod's strike), `cost` in kJ (of one item smelted, of one block drilled). Each field is optional; a `like` block takes the power of the one it copies | the kind's default |

`like` is the way to make a variant:

```ron
(
    blocks: {
        "amber_bricks": (like: "stone", faces: (all: "AmberBricks"), drops: [(1, "cobblestone", 1)]),
        "amber_lamp": (like: "amber_bricks", light: 14, hardness: 0.3, faces: (all: "AmberLamp")),
    },
)
```

A block whose use a mod gives is `Scripted`: a right click on it places nothing and uses no
held item, and the server hands it to the mod of the pack that registered the block
(`docs/MODS.md`). Sneaking places a block against it, as against a chest:

```ron
(
    blocks: {
        "amber_seal": (like: "stone", faces: (all: "AmberBricks"), behaviour: Scripted),
    },
)
```

A `cushion: true` block takes a fall: a player who lands on it takes no damage, whatever the
height. A `bounce: true` block takes it too, and throws a player who does not sneak back up, as
the bounce mushroom does. A `climb: true` block is climbed as the ladder is: a slow fall, a climb by jumping or by
walking against it, holding on by sneaking, no fall damage (give it `collision: None` to climb
through it):

```ron
(
    blocks: {
        "amber_moss": (like: "stone", faces: (all: "AmberBricks"), cushion: true),
        "amber_rope": (like: "ladder", faces: (all: "AmberBricks"), climb: true),
        "amber_jelly": (like: "stone", faces: (all: "AmberBricks"), bounce: true),
    },
)
```

## Items

Every block has an item of its name, **implicit**: it places the block, stacks to 64, and is in
the category `Blocks`. The top of a door, and a door, a trapdoor or a gate open, have none: the
item of their `palette` places them. Write an `items` entry only to change that or to make an item
that is no block:

```ron
(
    items: {
        "amber_shard": (stack: 16, category: Materials, name: (en: "Amber shard")),
        "amber_jam": (food_value: (4, 4.8), crafting_remains: "glass_vial", category: Materials),
        "amber_pickaxe": (
            stack: 1, attack_damage: 3, durability: 200, category: Tools,
            tool: (kind: Pickaxe, tier: Iron, speed: 3, durability: 200, wear_per_block: 1),
            default_type: Tool(wear: 0),
        ),
    },
)
```

Fields: `name`, `aliases`, `stack` (64), `attack_damage` (1), `food_value: (hunger,
saturation)`, `food_effect: (effect, level, ticks)`, `eaten_remains` and `crafting_remains` (an
item left behind), `horse_armour`, `spawned_mob` (a spawn egg: a `MobKind`), `spawned_size`
(a giant's egg only: the size in blocks of the giant it hatches, within 8 to 128), `tool`,
`durability`, `accessory` (below), `category` (`Blocks`, `Wood`, `Nature`, `Ores`, `Materials`,
`Stations`, `Tools`, `Mobs`), `places` (the block it places, by default the block of its name)
and `default_type` (`Generic`, or `Tool(wear: 0)` for an item that wears out). `places` and
`default_type` exclude each other. By convention a tool has `tool`, `durability`, `stack: 1` and
the `Tool` type, as in `tools.ron`; the loader does not enforce it.

`accessory` makes the item an accessory, worn in the accessory slots of the inventory
(`docs/rfcs/accessories.md`): `(slot, grants)`, with `slot` the kind of slot it goes in
(`Back`, `Active` or `Passive`) and `grants` the moves of the engine it gives while worn there
(`Roll`, `Slide`, `Mantle`, `WallKick`, `Climb`, `Glide`, `Grapple`, `Blink`, `RisingColumn`,
`EtherBridge`, `AirJump`, `Rocket`, `SlowFall`, `ChargedJump`, `Slam`, `Gust`, `Dash`), at least one and each once. An accessory is worn alone: it needs `stack: 1`.
A pack declares its own accessories the same way, in its `.ron` (the probe pack's
`probe_crampons`, `server/tests/fixtures/packs/probe/probe.ron`): worn, they grant the engine's
moves as the game's do, and its mod may lend them (`players::lock_accessories`,
`docs/MODS.md`). A move beyond the list is engine work.

```ron
(
    items: {
        "amber_crampons": (
            stack: 1, category: Tools, name: (en: "Amber crampons"),
            accessory: (slot: Passive, grants: [Climb]),
        ),
    },
)
```

## Recipes

Tried in the order of the files, then of each file. `count` is 1 by default.

```ron
(
    recipes: [
        // a pattern: a space is an empty cell, each other character is named in `key`
        (out: "amber_bricks", count: 4, pattern: ["AA", "AA"], key: {'A': "amber"}),
        // a tag, written #name, takes any item of the tag
        (out: "amber_lamp", pattern: ["AAA", "ATA", "AAA"], key: {'A': "amber", 'T': "torch"}),
        (out: "amber_chest", pattern: ["PPP", "PAP", "PPP"], key: {'P': "#planks", 'A': "amber"}),
        // shapeless: the items in any place of the grid
        (out: "amber", count: 2, shapeless: ["stone", "#wool"]),
    ],
    blocks: {
        "amber": (),
        "amber_bricks": (like: "stone"),
        "amber_lamp": (like: "amber", light: 14),
        "amber_chest": (like: "chest"),
    },
)
```

A pattern is 1 to 3 rows of 1 to 3 cells, all rows as long (`pattern: its rows are not all as
long`). An item that no file defines is an error naming the recipe.

## Smelting, fuel and tags

```ron
(
    tags: {
        "gems": ["diamond", "gold_ingot"],
    },
    smelting: [
        ("amber", "glass"),
        ("#gems", "stone"),
    ],
    fuel: {
        "amber": 400,
        "#gems": 800,
    },
    blocks: {
        "amber": (),
    },
)
```

`smelting` is a list of `(input, output)`; `fuel` maps an item to the ticks it burns in a
furnace. Both take a `#tag` for each item of the tag. A tag is a name for a list of items; a
file's tag adds to the tag of the same name in the other files and in the engine (`#planks`,
`#wool`), so a new wood joins `#planks` and every recipe that takes planks.

## Families

A family writes definitions once for each member of a list: the slabs and stairs of a wood, a
colour of wool. It is in `families`, and it holds the keys `blocks`, `items`, `tags`, `recipes`,
`smelting` and `fuel`, as a file does.

```ron
(
    families: [
        (
            each: {"g": ["amber", "opal"]},
            except: ["opal_slab"],
            blocks: {
                "{g}_block": (like: "stone", faces: (all: "{G}Block")),
                "{g}_slab": (
                    like: "{g}_block",
                    palette: (form: Slab, base: "{g}_block", item: "{g}_slab"),
                    look: Decoration,
                    collision: Aabb((min: (0, 0, 0), max: (1, 0.5, 1))),
                    faces: (all: "{G}Block"),
                ),
            },
            tags: {"gem_blocks": ["{g}_block"]},
            recipes: [
                (out: "{g}_slab", count: 6, pattern: ["BBB"], key: {'B': "{g}_block"}),
            ],
            fuel: {"{g}_slab": 150},
        ),
    ],
)
```

- `each` names the lists: `{g}` stands for each word (`amber`), `{G}` for its Rust name
  (`Amber`, `OakPlanks` for `oak_planks`). Several lists are read side by side, one word of
  each per member: `each: {"r": ["stone", "brick"], "m": ["stone", "brick_wall"]}`.
- The substitution is made in every name and every text of the definitions.
- `except` lists names, once substituted, that the family does not make.
- A block or an item that a file writes out under the name the family would give it (or one
  of its `aliases`) is the file's: the family's is dropped, and the check tells it
  ("replaced by the one ... writes out"). The same for a recipe with the same output and
  cells.
- The recipes of a family follow those of the file, member after member.

**A new wood** (`palette.ron`, the first family) is a word in its `each` list, and its
textures in `assets/graphics/base_textures/blocks/`: `<Wood>Log`, `<Wood>LogTop`,
`<Wood>Planks`, `<Wood>Door`, `<Wood>DoorTop`, `<Wood>Trapdoor`, as `JungleLog` for the jungle.
The log, planks, slab, stairs, door, trapdoor and fence gate, their recipes, their fuel, the
`#planks` tag and the log's charcoal smelting come with the word. A new rock or dye colour is
a word in the list of its family the same way.

## Aliases and renaming

`aliases: ["old_name"]` on a block or an item makes the old name find it: in saved worlds, in
the commands and in other files. To rename a block, give it the new key and put the old one in
`aliases`. An alias must be a name that no other block (or item) has.

```ron
(
    blocks: {
        "amber_block": (like: "stone", aliases: ["amber_stone"], faces: (all: "AmberBlock")),
    },
)
```

## Mobs

`mobs.ron` has one entry per kind of the engine (`MobKind::ALL`), which the Rust code gives
its behaviour; the file gives it its numbers. A name no engine kind has defines a kind of a
pack (`MobKind::Pack`), numbered after the engine's kinds, as a block of a pack is. Each field
of a pack kind, in the shaft pack's glass moth (`server/tests/fixtures/packs/shaft/shaft.ron`) with every optional
field it uses written out:

```ron
(
    mobs: {
        "glass_moth": (
            name: (en: "Glass Moth", fr: "Phalène de verre"),   // a pack kind's only; its name in the files otherwise
            health: 4,                       // points; required, as the next five
            size: (0.6, 0.4, 0.6),           // width, height, depth of its box, in blocks
            walk_speed: 1.6,                 // blocks/s; a flyer's speed too
            model: "models/animated/GlassMoth.glb",
            clips: [Attack, Idle, Walk],     // in the order of the model's animations; needs Idle and Walk
            sounds: "glass_moth",            // folder in sounds/mob/
            body: Flyer,                     // a pack kind's only: Walker (the default) or Flyer, which has no gravity
            mount: false,                    // a Flyer pack kind's only: a flying mount its owner steers (the Abyss's wyvern)
            strike: (damage: 1, reach: 1.0, cooldown: 20, knock_back: 0.0),   // none; what it strikes with when told to attack
            experience: 0,                   // 0
            drops: [(item: "glass", count: Odds(1, 4), when: Always)],
            lift: 0.0,                       // metres its box is above its model's origin
        ),
    },
)
```

An engine kind takes the same fields but `name` and `body`, and four more: `hunt: (sight:
16.0, forget: 24.0, speed: 2.8)`, which a hostile has with its `strike`; `shy: (sneaking: 2.5,
walking: 8.0, running: 13.0)`, for an animal of the land that runs from the players, how near
one frightens it, in blocks, by how it moves; `tameable` (false; tamed by feeding it `eats`) and
`eats: ["berries"]`. An animal with a `hunt` and a `strike` goes at the player who strikes it
instead of running away, until it is farther than `forget`; its `sight` is 0, as it looks for
nobody. Its entry cannot be an
example here: a kind is defined in one file only, and `mobs.ron` defines them all.

A giant (the titan, the ember wyrm, the behemoth: `docs/rfcs/giants.md`) has one more,
required, and no other kind may: `giant: (native: 16.0, stride: 8.0)`. `native` is the size in
blocks of its model as built (a titan's height, a wyrm's wingspan); its `health`, `size` and
`walk_speed` are those of a giant of that size, and a giant of another size is drawn and boxed
at `size / native`, its health at that ratio to the power 1.5. `stride` is how far one cycle of
its walk clip carries it at its native size, which paces the clip to its feet. Its eggs give
their size with `spawned_size`; an egg without one hatches it at its native size.

`drops` lines are `item`, `count` (`Range(min, max)`, `Odds(n, d)` or `Chance(p)`; default one)
and `when` (`Always`, `NotSheared`, `Saddled` or `Otherwise`, default `Always`). A spawn egg is
an item with `spawned_mob: Fox`: the name of a kind written bare, that of its variant
(`GustOwl`) or its name in the files (`gust_owl`, or `abyss_wyvern` for a pack's). Every kind
has its egg but the projectiles: a vehicle's is its item, and the boss's and the guardians' are
eggs too. A guardian hatched from one fights where it was put, as in its hall, its bar shown,
and beaten leaves its loot and is gone, its structure untouched and nobody credited; it is not
saved. The Ember Mother's summons her as a mod does (`mobs::summon-boss`) with her bar shown, in
a world without a lair only: elsewhere, or while she is there, the egg goes back to the player.

A pack kind is always scripted: its pack's mod tells it what to do five times a second (stand,
wander, walk or fly to a point, attack a player; `docs/MODS.md`), and the engine moves it; the
engine neither spawns, breeds, tames, leashes nor grazes it, nor gives it a hunt (a mod may tame
it, `mobs::tame`: with `mount: true` its owner then rides it as a flying mount). It strikes
with its `strike`, if it has one, when its mod tells it to attack. It has health, takes blows,
drops its `drops` and is saved with the world, which lists the names of the pack kinds; a mob
whose kind no pack defines any more is left out of a load. A spawn egg may name it, the egg an
item of its pack: the mob hatched remembers where it was put (`mobs::hatched`), and its mod
keeps it there, out of the pack's populations (`mobs::count` leaves it out). It has no page in
the Codex; its death line is a generic one that names it.

## Biomes

`biomes.ron` holds the biomes of the new worlds, the Atlas set (`docs/rfcs/biome-atlas.md`). A
world saved before the biome sets keeps the Classic set, frozen in Rust
(`shared/src/world/biome/vanilla.rs`), whatever these files say; a world keeps the biomes it was
created with while it runs, so a reload changes those of the worlds created after it.

A biome is named by its key: bare for one of the base game (`desert` is `rustcraft:desert`), after
its namespace for one of a pack (`abyss:rim`), and so are the biomes it links to. Each field, with
its default:

```ron
(
    biomes: {
        "badlands": (
            name: "Badlands",                // required: the name shown when no language has `biome.badlands`
            // where it stands: boxes of the climate parameters, each (min, max) within (-1.0, 1.0),
            // the whole range when left out (temperature, humidity, continentalness, erosion,
            // weirdness, depth); none: it is only reached from another biome
            climate: [(temperature: (0.2, 1.0), humidity: (-0.7, -0.5), continentalness: (-0.4, 1.0))],
            offset: 0.0,                     // added to its distance to a climate outside every box
            priority: 2,                     // 0; the boxes of the highest priority holding a climate win it
            weight: 1.0,                     // its share of a climate it shares at its priority, above 0
            dither: true,                    // its borders with other dithering biomes are scattered
            tags: ["hot", "dry"],            // none; see `tags` in `shared/src/world/biome.rs` (no new player spawns in "harsh")
            altitude_variants: [(100, "high_mountain_grass"), (84, "medium_mountain")],  // (height, biome)
            sub_biomes: [("desert", 0.1)],   // (biome, share): patches deep inside it
            border: (biome: "savanna", width: 0.05),   // none; a biome along its border with another
            ground: (                        // grass over dirt, none of the options; trees and plants
                // root on the blocks a sapling is planted on (its `soil`: grass, podzol, mycelium...),
                // and on snow over one of them
                surface: "sand",
                sub_surface: "sand",
                frozen: false,               // its water freezes, its shores stay as they are
                depth: 4,                    // blocks of sub_surface under the surface, from 0
                // other grounds in patches a dozen columns wide, each over its share of the
                // columns (the shares add up to 1 at most); sub_surface: the ground's if left out
                patches: [(surface: "gravel", share: 0.1), (surface: "clay", sub_surface: "clay", share: 0.05)],
                strata: [("cobblestone", 3)],   // (block, depth) under the sub-surface, before the rock
                slope: "gravel",             // none; the ground of steep faces, over itself
                bands: (from: 70, blocks: ["clay", "terracotta"]),   // none; see below
            ),
            relief: (                        // the land as it is: none of the operators; see below
                amplitude: 1.0,              // how far the land rises and sinks around its base height, from 0
                offset: 0.0,                 // blocks the land is lifted by (sunk, below 0)
                plateau: (from: 72.0, height: 92.0),   // none; land above `from` onto tables at `height`, not below `from`
                canyons: (depth: 16.0, width: 24.0),   // none; valleys about `width` blocks wide (2 or more), `depth` deep
                terraces: (step: 6.0, sharpness: 0.8), // none; steps of `step` blocks (1 or more), sharpness within 0 and 1
                dunes: (height: 20.0, wavelength: 64.0),   // none; ridges across the wind, wavelength 8 or more
                spires: (chance: 0.3, height: 40.0, radius: 6.0),   // none; a tower per square of 4 * radius blocks by chance, radius within 1 and 32
            ),
            flora: (
                flowers: 0.0,                // chances per column, within 0 and 1
                tall_grass: 0.05,            // a number, or (edge, heart): growing from its border inward
                ferns: (0.0, 0.02),
                cacti: 0.01,
                ice_spikes: 0.0,
                trees: [(Acacia, 0.004), (Shape("spruce"), 0.02)],   // Oak, BigOak, Jungle, Bush, Acacia, BounceMushroom, or Shape("key") of Trees; each after the previous on the same roll
                giant_trees: false,          // giant jungle trees deep inside it
                // plants of one block, each after the previous where none grew, a chance per column on its
                // own `soil` (one without, where trees root); share (1.0): the part of the columns its
                // patches take; a column that takes one grows no flower, fern nor grass
                plants: [(plant: "heather", chance: 0.6, share: 0.5), (plant: "dead_bush", chance: 0.02)],
            ),
            herds: [(mob: "goat", chance: 0.02, size: (2, 3))],   // per column of chunks; size (fewest, most)
            look: (colormap: (1.0, 0.0), precipitation: None, map_colour: (200, 90, 40)),   // (0.5, 0.5), Rain, grey
            village: Desert,                 // none; Plains, Savanna, Desert or Snowy
        ),
    },
)
```

The ground's options apply where a column is of its biome's own ground: not under the water,
where sand, gravel, clay or stone cover the bed, not on a beach, and not in the heights, bare
stone and then snow. A face is steep where a column stands more than 3 blocks above one of its
neighbours. Its depth and strata together go 32 blocks deep at most. `bands` stripe the ground
from the height `from` up (at least the lowest ground, 16), one layer of each block in turn,
repeated, as the walls of a canyon: under the surface of every column above the sea, the rock
included, and at the surface of the steep faces, while a flat top keeps its own surface.

The relief shapes the height the noises give a column of land, before the rivers, the lakes
and the sea carve it, by its operators in this order: `amplitude` scales the land around its
base height (that of a flat land before its hills; below 1 toward a flat swamp) and `offset`
lifts it; `plateau` pulls the land above `from` onto tables at `height`, which keep a fifth of
the land's rise, over cliffs of `height - from` blocks (both equal: flattened from there up);
`canyons` cut valleys along winding lines, their floors 2 blocks above the sea at the lowest;
`terraces` step the land above the sea, from a smooth slope (`sharpness` 0) to flat treads between
steep risers (1); `dunes` lay ridges of sand across the wind of the world, rising gently and
falling steeply, their crests bent and of uneven heights; `spires` stand towers, round with three
lobes, of 0.6 to 1 times their height and radius, wholly inside their square. Each column blends
the reliefs of the biomes around it, picked every 16 blocks by the climate (with their borders and
sub-biomes, not the rivers nor the altitude variants, whose relief is never used), over 48 blocks
across a border: a relief rises there as a slope, never a wall. The reliefs fade out where a
mountain range rises, which keeps its shape. A column's altitude variant goes by the lower of
its height and the one it would have without the reliefs: a plateau or a spire keeps its biome,
however high, while the steep faces of either take the `slope` of the ground (and are bare stone
from the mountains' height). The check refuses a relief that could raise a column above the
highest ground (183) or sink it below the lowest (16, with the roughness of the beds).

`look` also takes the air and water of the biome, each left out for today's look:
`water`, `fog` and `sky` are tints (`Some((colour: (40, 150, 170), strength: 0.6))`, strength
within 0 and 1), mixed into the water of its columns, the fog and the sky around the camera;
`fog_density: Some(1.5)` brings the fog nearer (above 1) or pushes it back (below 1, never past
today's); `particles` is `None`, `Fireflies`, `Pollen`, `FallingLeaves`, `Petals`, `Sand`,
`SnowDust`, `Spores` or `Ash`; `ambience: Some("ambient/wind")` is the loop heard all around in it,
`assets/sounds/<name>.ogg`, or two, by day and by night, `Some("ambient/birds|ambient/crickets")`
(`"|ambient/crickets"` is silent by day). The client blends them across the borders of the biomes.
The fireflies come out at night, the pollen by day, and both hide from the rain.

A biome is defined once in the files of a folder. A pack that defines a biome of the base game
(or of a pack read before it) replaces its whole definition, in its place: write it out from
`biomes.ron`, then change it. The biomes of the base game keep the order of its files and the
others follow by key: the order of their ids, which breaks the ties between biomes. The check
refuses a block, a mob, a linked biome or a shape of tree that does not exist, a number out of
its range and altitude variants that lead back to their biome, naming the file and the biome.

## Trees

`trees.ron` holds the shapes of trees the Atlas biomes grow, beside the Classic trees the code
draws (`Oak`, `BigOak`...): a biome names one in its flora as `Shape("spruce")`. A shape is named
by its key, as a biome is (`spruce` is `rustcraft:spruce`). Positions count from the root, the
block above the ground, and a crown's layers from the top log of the trunk. Each field, with its
default:

```ron
(
    trees: {
        "pine": (
            log: "spruce_log",               // required: the blocks of the trunk and the branches
            leaves: "spruce_leaves",         // required: the blocks of the crown and the tips
            trunk: (6, 9),                   // required: (fewest, most) logs, from 1
            wide: false,                     // a trunk of 2 × 2 logs, rooted on its -x -z corner
            lean: 0,                         // how far the top of the trunk may lean, bending
            branches: (                      // none by default
                count: (0, 2),               // (fewest, most)
                length: (1, 2),              // logs, rising one block every two
                height: (3, 6),              // the layers above the root they leave the trunk at
                tip: 1,                      // the radius of the blob of leaves at each tip; 0 none
            ),
            crown: Layers(radius: 2, height: 6),   // required, one of:
            //   Blob(radius, height)          round, `height` layers from one above the top log down
            //   Layers(radius, height)        conifer: rings from a tip down, every other narrower
            //   Flat(radius, height)          umbrella: layers from the top log up, narrowing
            //   Drooping(radius, height, hang)   round, with strands up to `hang` long hanging
            //                                 from the edge of its lowest layer
            //   Palm(fronds, length)          1 to 8 fronds out of the top, bending down
            //   Column(radius, height)        narrow and tall, from a tip down
        ),
    },
)
```

The largest tree of a shape must stay within 3 columns of its root along x and z, its lean,
branches and crown counted, and within 27 blocks above the ground: the generation reads the
structures of a chunk within these bounds, and the check refuses a shape that could grow out of
them, naming the file and the shape. A pack that defines a shape of the base game replaces it,
and every biome naming it grows the new one. A sapling grows the first shape, in the order of the
files, whose leaves drop it (the `sapling` of their block) and whose trunk has room: put the everyday
tree of a wood first, and give a wood of `wide` trees a shape on a single log too, for a sapling
between two walls. The leaves of a tree never take the cell of one of
its logs; the ground, and the logs of other trees, outrank its leaves.

## Checking, and how a reload works

`just check-content [DIR]` (the server's `--check-content [DIR] [--verbose]`) loads the files
exactly as the game does and exits 0 only when they are valid. On stdout it prints the
warnings (a new name close to an existing one, likely a typo), a count of the notes (other new
names, family members a file writes out; `--verbose` lists them) and a summary. On stderr it
prints the first error only, as `error: <file>: <key>: <reason>`, for example
`error: assets/content/rustcraft/amber.ron: block "amber": light 99 is above 15`. Fix it and run
again for the next one. A syntax or unknown-field error names the file and the key, with the
position of a syntax error.

DIR is the folder of the `*.ron` files, which must hold the complete base set (every block and
item of the engine, every mob, the biomes): a partial folder fails the engine check, and the error is
named after the folder, not a file. DIR is checked alone, without the packs. No DIR means the
files the server reads: those of the base game, then those of every pack beside it; the built
mods of the packs are then loaded too, and their `init` run (`docs/MODS.md`).

Speed: the check itself takes about 0.5 s, but `just check-content` is `cargo run -p server`,
so it first rebuilds the server when `shared/` or `server/` changed (not for `assets/lang/*.ron` or
`assets/codex/guides/*.md`, which only the client embeds); on a cold `target/` that is a full
server build. Editing `assets/content/*.ron` alone rebuilds nothing.

In a running server (solo included), the files are watched: a moment (0.2 s) after one is
saved, all of them are read again. `/reload` does it at once, for the files edited somewhere
the watcher misses. The result is all or nothing:

- **Valid**: the new content is installed, sent to every player (a client rebuilds its
  meshes, recipes and item browser), and told in the chat and the log. A block keeps its number.
- **An error**: nothing changes. The error goes to the server's log and to the chat of the
  operators (`Content files not reloaded: <file>: <key>: <reason>`), the other players being
  told nothing, and the game goes on with the content it had. At the start of the game or of
  a dedicated server, an error stops it instead. A solo world opened after a file broke while
  the game ran plays with the content the game holds, and its player is told the error in the
  chat on joining (`Content files not used: <file>: <key>: <reason>`).
- **Warnings**: a block or an item that no earlier content had is told, as `block "tourch" in
  amber.ron is new; did you mean "torch"?`. A misspelled key that defines a new block is not an
  error, because it is valid: the warning is how it is found. A misspelled name that is
  *referred* to (in a recipe, `like`, `drops`...) is an error.

**A removed pack**: when a file, a block or an item is deleted, a world that holds it still
loads. The blocks keep their number as placeholders (drawn as the debug block, dropping
nothing) and the items as inert placeholders, until the name is defined again, when they come
back. Nothing in a save is lost until the player breaks it.

**A renamed block**: use `aliases` (above); without it the old name is a removed block and the
new name a new one.
