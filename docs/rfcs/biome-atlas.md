# The Great Atlas: a biome overhaul

**Status:** accepted 2026-12-11, being built. Branch `feat/biome-atlas` (worktree
`main-worktrees/biome-atlas`). The vision (real map of seed 42 before/after, catalogue of the 66
biomes with vignettes, decisions) is the artifact "Le Grand Atlas"
(https://claude.ai/artifact/KybNRpNcTvfTRPNuC8dWNu, private to the owner).

## Intent

The owner asked for a great overhaul of the biomes, "be ambitious", and approved the plan of the
artifact as proposed ("ok super let's go, implémente ça"), so every decision below is the
artifact's recommendation.

Today (main ba8bab002) the world has 18 biomes that give about 8 landscapes:

- the climate is two axes cut into six rectangles, plus the coast;
- the mountains (15.2 % of seed 42) are the same two biomes over every climate: `land_biome()`
  gives every land biome the same `altitude_variants`;
- the ice plain (8.4 % of the land) has no tree: `SpruceLog`, `SpruceLeaves` and `SpruceSapling`
  exist, but `enum Tree` has six shapes and no spruce;
- the seas (31 %) have three depths and no temperature;
- the height (`TerrainNoises`) ignores the biome: no dunes, canyons nor plateaus;
- `BiomeLook` holds a place on the colour maps, the precipitation and a map colour only: same
  water, fog, sky and sounds everywhere;
- the three cave biomes (`CaveBiome`) live outside the registry; `ClimatePoint::depth` is always 0;
- a pack cannot declare a biome.

The target is 66 biomes in seven families, each with a relief, a flora, a ground, a light and a
sound, a signature animal, a reason to go there, and caves of its own.

## Decisions (D1–D8 of the artifact)

1. **Old worlds keep their biomes.** The generation is versioned: `WorldGenSettings::biomes`
   names the biome set of the world. A world saved before has the **Classic** set, the 18 biomes
   of today, frozen in Rust, which must keep generating exactly the same chunks
   (`terrain_is_pinned_for_a_fixed_seed` stays pinned on it). A new world has the **Atlas** set.
   An "extend with the new biomes" option for old solo worlds comes last (wave 5), seams accepted.
   While the waves land, the Atlas set changes: a world created on an intermediate Atlas may show
   seams later. That is accepted during development.
2. **The Atlas biomes are data**, in `assets/content/rustcraft/biomes.ron`, read with the rest of
   the content (`shared/src/content`), checked by `just check-content`, named by keys, blocks and
   mobs by their content names. A pack may add a `biomes.ron` of its own, or change a biome of the
   base game, which is how mods get biomes.
3. **60 plausible biomes, 6 rare ones** (geysers, cherry grove, salt flat, petrified forest,
   volcano, mushroom isles), rare by weirdness and priority like the ice spikes today.
4. **Order:** foundations, then the North and the forests with the ambience, then the relief, the
   waters, the underground, and last the wonders, villages and animals.
5. **Six new woods:** birch, maple, dark oak, mangrove, cherry, larch, each with the usual family
   of blocks (log, planks, leaves, sapling, stairs, slab, door, trapdoor, fence gate, table,
   chair…, as spruce and acacia have). Other trees reuse a wood.
6. **Eight signature animals**, one per family, the most visible first (elk, flamingo, crab,
   heron…).
7. **Seasons later**, after wave 3, with "Le monde qui répond".
8. **Biome size unchanged** (temperature wavelength 3600 blocks); judged on the review map of
   wave 1. `LargeBiomes` remains for wide lands.

## Principles of the code

- **Neutral defaults.** Every field a wave adds to `BiomeDef` (and to `Ground`, `Flora`,
  `BiomeLook`…) defaults to "nothing changes". The Classic set never sets them, so the Classic
  world stays byte-identical; the Atlas set turns them on.
- **Data first.** A shape of tree, a relief, a ground, an ambience is a value in `biomes.ron`, not a
  `match` on a biome. Code reads tags and fields, never a biome's key (the Classic constants
  `vanilla::JUNGLE`… remain for the Classic set and its tests).
- **The server decides, the client draws.** The server sends the biome definitions of the world to
  each client (`Biomes::defs`), as today; the client builds the same `Biomes`. Each change of what
  is sent adds a file to `crates/protocol/changes/`.
- **Tests read the data.** "Every Atlas biome is reached by some climate", "every tree of every
  biome fits its structure bound", "every block a biome names exists", never a count or a list of
  today's biomes (AGENTS.md, Writing tests).
- **Measured.** Each wave ends with a review map of seed 42 (`tools/dev/worldgen_preview.py`, the
  shares of each biome) and, for the waves that touch the column, the server bench
  (`server/src/world/bench.rs`).

## The engine sockets

| Socket | What changes | Where today | Wave |
|---|---|---|---|
| Biome sets | Classic (Rust, frozen) and Atlas (`biomes.ron`, packs) | `shared/src/world/biome/vanilla.rs`, `server/src/init.rs` | 0 |
| Trees as data | `Tree::Shape(key)` beside the Classic shapes; `TreeShape` (trunk, branches, crown, wood) in the data; one generator | `server/src/world/generation.rs` (`tree_blocks`…) | 0 |
| Ground strata | `Ground` gains patches (noise-picked alternates), strata, a slope cover, bands by height | `ground_blocks`, `terrain_block` | 0 |
| Look v2 | `BiomeLook` gains water colour, fog, sky tint, particles, ambience; the client blends them per column like the colour maps | `client/src/world/rendering/climate.rs` | 0 (pipe), 1 (values) |
| Altitude by climate | each family its own `altitude_variants`; the snow line follows the temperature | `land_biome()`, `SNOW_LINE` | 2 |
| Relief | a relief profile per biome (amplitude, terraces, plateau, dunes, spires, cliffs) blended by climate weights on the `CLIMATE_CELL` grid | `shared/src/world/terrain.rs` | 2 |
| Seas and coasts | the seas read the temperature; border rules between land and sea (beach, cliffs, mangrove, fjord) | `sea()`, `LAND_AXES` | 3 |
| Underground biomes | cave biomes in the registry on the `depth` axis, chosen with the biome above | `server/src/world/generation/caverns.rs` | 4 |
| Rare biomes | priority and weirdness | `Biomes::pick` | 5 |
| Fauna and villages | herds, signature animals, `VillageStyle` from 4 to 9 | `herds`, `generation/village` | 5 |
| Pack biomes | a pack's `biomes.ron` adds or changes biomes | content loader | 0 (loader), 5 (docs, example) |

## Waves and lots

Each lot is a branch of commits on `feat/biome-atlas`, compiles, passes its targeted tests, clippy
and fmt, and leaves the Classic world unchanged.

### Wave 0, foundations (nothing new on screen)

- **0.1 Biome sets.** `WorldGenSettings::biomes` (`Classic` for a world saved before, `Atlas` for
  a new one); the Classic definitions frozen in Rust; `assets/content/rustcraft/biomes.ron` loaded
  with the content (blocks, mobs, linked biomes checked; packs may add or change biomes); the
  server builds the world's `Biomes` from its set; the Codex, the wiki export, `/locate biome` and
  the commands read the world's or the Atlas set. At the end of the lot the Atlas set is a copy of
  the Classic one, so nothing changes on screen.
- **0.2 Trees as data.** `TreeShape` in the data and its generator; the Atlas copies of today's
  trees may stay on the Classic shapes. Structure bounds checked from the data.
- **0.3 Ground strata.** Patches, strata, slope cover, height bands.
- **0.4 Look v2 pipe.** The new `BiomeLook` fields, sent and blended on the client, read by the
  shaders (water colour, fog colour and density, sky tint) and by the particles and ambience;
  defaults give today's look.
- **0.5 Review map.** `just biome-map [seed]`: the dump, the map PNG and the share of each biome
  of a world type, for each lot to look at.

### Wave 1, the North, the forests, the ambience

New woods birch, maple, dark oak, larch (D5); spruce trees at last; podzol, heather, peat,
leaf litter, berries; the biomes tundra, snowy plains (reworked), taiga, snowy taiga, old taiga,
birch forest, autumn forest, dark forest, moor, prairie; the temperate split in ten; the look
values of every family (water, fog, sky, ambience); elk and deer.

### Wave 2, the relief

The relief socket; desert dunes, erg, canyons (terracotta bands), savanna plateau, highlands,
karst; altitude by climate: alpine meadows, mountain forest, scree, rocky and snowy peaks,
glaciers, cloud forest; the snow line by climate.

### Wave 3, the waters

Seas by temperature (warm, temperate, cold, frozen, deep), coral reef, kelp forest, lagoon;
beaches, cliffs, fjords, mangroves, deltas; rivers by climate (frozen, muddy); swamp; the
mangrove wood.

### Wave 4, the underground

The cave biomes in the registry on `depth`, chosen under the surface biome; dripstone, ice caves,
fungal caves, underground lakes, ossuary.

### Wave 5, wonders and peoples

The six rare biomes, the cherry wood; five new village styles (taiga, swamp on stilts, canyon,
jungle, coast); the signature animals; the Codex atlas; pack biomes documented with an example;
the "extend with the new biomes" option for old solo worlds.

## Risks

- **Seams in old worlds:** none, by D1.
- **Frozen tests:** the tests that pin today's biomes either target the Classic set (kept) or are
  rewritten as properties.
- **Performance:** the relief blend runs on the existing `CLIMATE_CELL` grid; wave 2 measures the
  server bench and RD 64 before and after.
- **Protocol:** one change file per lot that changes what is sent.
- **Textures:** Pixel Perfection first, drawn by `tools/assetgen` where it has none.
- **The Abyss:** a worldgen mod placed on the world; check that its rim falls well on each family.
  The official network runs `Void` worlds: untouched.
