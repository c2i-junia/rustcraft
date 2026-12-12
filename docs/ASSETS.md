# Where the assets come from

An audit before the first release, of 25.11.2026. "Verified" is what was read or compared; anything else
is marked as uncertain. It is not legal advice, and `LICENSE.txt` remains the license of the project.

Names are those under `assets/graphics/`, without `base_textures/` and `.png`. Of the 495 PNG files:

| Origin | Files | State |
|---|---|---|
| A. Identical to Pixel Perfection CE | 170 | Verified: CC BY-SA 4.0 by that repository |
| B. Identical to Nova_Wostra's pack only | 71 | **Uncertain: to be cleared** |
| C. Derived from a pack (`blocks/Cactus`, `colormap/grass`, ...) | 8 | **Uncertain: as their pack** |
| D. Were identical to a file of Minecraft | 3 | Replaced, drawn by `tools/assetgen/generate_default.py`, MIT |
| E. Drawn by scripts of this repository | 149 | Claimed by scripts and commits, MIT |
| F. Said to be drawn for Rustcraft, no script | 77 | Claimed by commits, MIT |
| G. Lettered faces (`Back`, `Front`, ...) | 12 | No source given; plain letters |
| H. Without any source | 5 | **Uncertain: to be cleared or replaced** |

## How it was checked

The decoded pixels of every file were compared with the `block`, `item`, `gui`, `colormap` and
`environment` textures (the first frame of the animated ones included) of:

- [Pixel Perfection, Chorus Edit](https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit), commit
  `3ce5c70`: **no license file**, GitHub detects none, and its `pack.txt` holds only credits: XSSheep,
  Nova_Wostra, freejusticehere, HexaBlu and others.
- [Pixel Perfection CE](https://github.com/Athemis/PixelPerfectionCE): `LICENSE.md` is CC BY-SA 4.0,
  added on 15.05.2020. Its README says that XSSheep published the original under a Creative Commons
  license that allows alteration and redistribution.
- the textures of Minecraft 1.21.1, to find copies of them. Minecraft's textures are Mojang's and
  may not be redistributed here.

XSSheep's own page ([Planet Minecraft](https://www.planetminecraft.com/texture-pack/131pixel-perfection/))
refused automated reading: a search result quotes its license as CC BY-SA 4.0, as does
[ContentDB](https://content.luanti.org/packages/sofar/pixelperfection). **The owner should read it.**

Nova_Wostra's [Pixel Perfection Legacy](https://modrinth.com/resourcepack/pixel-perfection-legacy) says
"Pixel Perfection by XSSheep is licensed under a Creative Commons Attribution-Share Alike 4.0
International License", and its license field reads `CC-BY-4.0` with the URL of CC BY-SA 4.0.
[CurseForge](https://www.curseforge.com/minecraft/texture-packs/pixel-perfection-legacy) shows "Custom
License" and quotes "Feel free to use these textures in any mixpack, project, game or whatever you
want (paid or unpaid)". These pages are about the same author's other edition, not about the
repository, whose textures of their own are therefore not cleared by any license read here.

The textures of a pack came with the commits that name Pixel Perfection, from `989f3c44` to
`6a4f3422` (`git log -i --grep='pixel perfection'`), or with `4f123aa8`, `9637839a`, `df6cccf5` and
`c1c2fa58`, which name no source: for these, the comparison is the only evidence.

## A. Identical to Pixel Perfection CE (170)

blocks/CarrotSprout, blocks/Cocoa, blocks/Dandelion, blocks/DestroyStage0, blocks/DestroyStage1,
blocks/DestroyStage2, blocks/DestroyStage3, blocks/DestroyStage4, blocks/DestroyStage5,
blocks/DestroyStage6, blocks/DestroyStage7, blocks/DestroyStage8, blocks/DestroyStage9,
blocks/DiamondBlock, blocks/GrassSideOverlay, blocks/GrassTop, blocks/Gravel, blocks/Ice,
blocks/JungleLeaves, blocks/JungleLog, blocks/JungleLogTop, blocks/OakLeaves, blocks/OakLog,
blocks/OakLogTop, blocks/OakPlanks, blocks/Poppy, blocks/PotatoSprout, blocks/RipeCarrots,
blocks/RipePotatoes, blocks/Sand, blocks/Snow, blocks/SpruceLeaves, blocks/SpruceLog,
blocks/SpruceLogTop, blocks/TallCarrots, blocks/TallGrass, blocks/TallPotatoes, blocks/Vine,
blocks/YoungCarrots, blocks/YoungPotatoes, items/BakedPotato, items/Charcoal, items/CocoaBeans,
items/DiamondAxe, items/Feather, items/FlintAndSteel, items/Grass, items/IronAxe, items/IronHoe,
items/IronShovel, items/RawBeef, items/RawPork, items/RawRabbit, items/RoastBeef,
items/RoastRabbit, items/StoneAxe, items/StoneHoe, items/StoneShovel, items/WoodenAxe,
items/WoodenHoe, items/WoodenShovel

The palette (wool, stained glass, terracotta, concrete and its powder of each colour, the dyes,
the doors and trapdoors), taken from the `master` branch of Pixel Perfection CE (CC BY-SA 4.0): where the Chorus Edit differs, its CE file was preferred, its license being the one verified.

blocks/AcaciaDoor, blocks/AcaciaDoorTop, blocks/AcaciaTrapdoor, blocks/BlackConcrete,
blocks/BlackConcretePowder, blocks/BlackStainedGlass, blocks/BlackTerracotta, blocks/BlackWool,
blocks/BlueConcrete, blocks/BlueConcretePowder, blocks/BlueStainedGlass, blocks/BlueTerracotta,
blocks/BlueWool, blocks/BrownConcrete, blocks/BrownConcretePowder, blocks/BrownStainedGlass,
blocks/BrownTerracotta, blocks/BrownWool, blocks/CyanConcrete, blocks/CyanConcretePowder,
blocks/CyanStainedGlass, blocks/CyanTerracotta, blocks/CyanWool, blocks/GrayConcrete,
blocks/GrayConcretePowder, blocks/GrayStainedGlass, blocks/GrayTerracotta, blocks/GrayWool,
blocks/GreenConcrete, blocks/GreenConcretePowder, blocks/GreenStainedGlass, blocks/GreenTerracotta,
blocks/GreenWool, blocks/JungleDoor, blocks/JungleDoorTop, blocks/JungleTrapdoor,
blocks/LightBlueConcrete, blocks/LightBlueConcretePowder, blocks/LightBlueStainedGlass,
blocks/LightBlueTerracotta, blocks/LightBlueWool, blocks/LightGrayConcrete,
blocks/LightGrayConcretePowder, blocks/LightGrayStainedGlass, blocks/LightGrayTerracotta,
blocks/LightGrayWool, blocks/LimeConcrete, blocks/LimeConcretePowder, blocks/LimeStainedGlass,
blocks/LimeTerracotta, blocks/LimeWool, blocks/MagentaConcrete, blocks/MagentaConcretePowder,
blocks/MagentaStainedGlass, blocks/MagentaTerracotta, blocks/MagentaWool, blocks/OakTrapdoor,
blocks/OrangeConcrete, blocks/OrangeConcretePowder, blocks/OrangeStainedGlass,
blocks/OrangeTerracotta, blocks/OrangeWool, blocks/PinkConcrete, blocks/PinkConcretePowder,
blocks/PinkStainedGlass, blocks/PinkTerracotta, blocks/PinkWool, blocks/PurpleConcrete,
blocks/PurpleConcretePowder, blocks/PurpleStainedGlass, blocks/PurpleTerracotta, blocks/PurpleWool,
blocks/RedConcrete, blocks/RedConcretePowder, blocks/RedStainedGlass, blocks/RedTerracotta,
blocks/RedWool, blocks/SpruceDoor, blocks/SpruceDoorTop, blocks/SpruceTrapdoor, blocks/Terracotta,
blocks/WhiteConcrete, blocks/WhiteConcretePowder, blocks/WhiteStainedGlass, blocks/WhiteTerracotta,
blocks/YellowConcrete, blocks/YellowConcretePowder, blocks/YellowStainedGlass,
blocks/YellowTerracotta, blocks/YellowWool, items/AcaciaDoor, items/BlackDye, items/BlueDye,
items/BrownDye, items/CyanDye, items/GrayDye, items/GreenDye, items/JungleDoor, items/LightBlueDye,
items/LightGrayDye, items/LimeDye, items/MagentaDye, items/OrangeDye, items/PinkDye,
items/PurpleDye, items/RedDye, items/SpruceDoor, items/WhiteDye, items/YellowDye

## B. Identical to Nova_Wostra's pack, not to CE (71)

Either XSSheep's, changed by CE, or Nova_Wostra's: not told apart. To clear them, ask Nova_Wostra for
a license on the repository, or take XSSheep's original file where there is one.

blocks/Bedrock, blocks/CoalOre, blocks/Cobblestone, blocks/CraftingTable,
blocks/CraftingTableBottom, blocks/CraftingTableSide, blocks/CraftingTableSide1,
blocks/CraftingTableSide2, blocks/CraftingTableTop, blocks/DiamondOre, blocks/Dirt, blocks/Fern,
blocks/Fire, blocks/Furnace, blocks/FurnaceBottom, blocks/FurnaceSide, blocks/FurnaceTop,
blocks/Glass, blocks/GoldBlock, blocks/GoldOre, blocks/Grass, blocks/IronBlock, blocks/IronOre,
blocks/JunglePlanks, blocks/Lava, blocks/LitFurnace, blocks/Obsidian, blocks/Stone, blocks/Torch,
blocks/Water, items/Bucket, items/Carrot, items/Coal, items/CraftingTable, items/Diamond,
items/DiamondHoe, items/DiamondPickaxe, items/DiamondShovel, items/DiamondSword, items/GoldIngot,
items/GoldenAxe, items/GoldenHoe, items/GoldenPickaxe, items/GoldenShovel, items/GoldenSword,
items/IronIngot, items/IronPickaxe, items/IronSword, items/LavaBucket, items/Leather,
items/Potato, items/RawChicken, items/RoastChicken, items/RoastPork, items/Snowball,
items/StonePickaxe, items/StoneSword, items/Torch, items/WaterBucket, items/WoodenPickaxe,
items/WoodenSword, hud/air, hud/air_bursting, hud/food_empty, hud/food_full, hud/food_half,
hud/furnace_arrow, hud/furnace_flame, hud/heart_container, hud/heart_full, hud/heart_half

## C. Derived (8)

`blocks/Cactus` and `blocks/CactusTop` share 224 and 196 of their 256 pixels with Nova_Wostra's
`cactus_side` and `cactus_top` (commit `c7dada88` gives no source). The others are said to be from that
pack by `docs/ressources.txt`: the chest cut from its sheet, the colour maps smoothed
(`tools/assetgen/smooth_colormap.py`), and the silhouettes of the furnace's flame and arrow.

blocks/Cactus, blocks/CactusTop, blocks/Chest, blocks/ChestTop, colormap/foliage, colormap/grass,
hud/furnace_arrow_empty, hud/furnace_flame_empty

## D. Were identical to Minecraft's `debug.png` (3)

Shown when a texture is missing; drawn again by `tools/assetgen/generate_default.py`.

blocks/_Default, custom_textures/blocks/_Default, custom_textures/items/_Default

## E. Drawn by scripts of this repository

Not run again to compare their output.

- `tools/assetgen/generate_armour.py` (27): armour/Bronze, armour/Diamond, armour/Iron, armour/Leather,
  items/BronzeBoots, items/BronzeChestplate, items/BronzeHelmet, items/BronzeLeggings,
  items/DiamondBoots, items/DiamondChestplate, items/DiamondHelmet, items/DiamondLeggings,
  items/IronBoots, items/IronChestplate, items/IronHelmet, items/IronLeggings, items/LeatherBoots,
  items/LeatherChestplate, items/LeatherHelmet, items/LeatherLeggings, hud/armour_empty,
  hud/armour_full, hud/armour_half, hud/slot_boots, hud/slot_chestplate, hud/slot_helmet,
  hud/slot_leggings
- `tools/assetgen/generate_boss.py` (18): blocks/EmberHeart, items/DepthsCompass,
  items/DepthsCompass_Draw1, items/DepthsCompass_Draw10, items/DepthsCompass_Draw11,
  items/DepthsCompass_Draw12, items/DepthsCompass_Draw13, items/DepthsCompass_Draw14,
  items/DepthsCompass_Draw15, items/DepthsCompass_Draw16, items/DepthsCompass_Draw2,
  items/DepthsCompass_Draw3, items/DepthsCompass_Draw4, items/DepthsCompass_Draw5,
  items/DepthsCompass_Draw6, items/DepthsCompass_Draw7, items/DepthsCompass_Draw8,
  items/DepthsCompass_Draw9
- `tools/assetgen/generate_engraving_table.py` (2): blocks/EngravingTable, blocks/EngravingTableTop
- `tools/assetgen/generate_bow.py` (5): items/Arrow, items/Bow, items/Bow_Draw1, items/Bow_Draw2,
  items/Bow_Draw3
- `tools/assetgen/generate_combat_gear.py` (6, after the audit): items/Bolt, items/Dagger, items/Mace,
  items/Shield, items/ThrowingAxe, hud/slot_shield
- `tools/assetgen/generate_accessory_slots.py` (4): hud/slot_active, hud/slot_back, hud/slot_locked,
  hud/slot_passive
- `tools/assetgen/generate_body_accessories.py` (4): items/CramponSoles, items/GripGloves,
  items/KneePads, items/SlideGreaves
- `tools/assetgen/generate_buckles.py` (2): items/EmberBuckle, items/IronBuckle
- `tools/assetgen/generate_rift_pearl.py` (1): items/RiftPearl
- `tools/assetgen/generate_spawn_eggs.py` (22): items/BrambleSpawnEgg, items/CartographerSpawnEgg,
  items/CatSpawnEgg, items/ChickenSpawnEgg, items/CinderlingSpawnEgg, items/CowSpawnEgg,
  items/DonkeySpawnEgg, items/DrownerSpawnEgg, items/FarmerSpawnEgg, items/FoxSpawnEgg, items/GnawerSpawnEgg,
  items/GoatSpawnEgg, items/GustOwlSpawnEgg, items/HorseSpawnEgg, items/MuleSpawnEgg, items/PigSpawnEgg,
  items/RabbitSpawnEgg, items/RollerSpawnEgg, items/SheepSpawnEgg, items/SmithSpawnEgg,
  items/StumplingSpawnEgg, items/WolfSpawnEgg
- `tools/assetgen/generate_palette.py` (63): the willow door and trapdoor, recoloured from the oak ones
  (blocks/OakTrapdoor is from CE, the change is told here), the polished and chiseled rocks, and
  the icons of the slabs, stairs, low walls, fence gates and stained glass panes, cut from the
  textures of their blocks: blocks/ChiseledGloomrock, blocks/ChiseledLimestone, blocks/ChiseledSlate, blocks/ChiseledStone,
  blocks/PolishedGloomrock, blocks/PolishedLimestone, blocks/PolishedSlate, blocks/PolishedStone,
  blocks/WillowDoor, blocks/WillowDoorTop, blocks/WillowTrapdoor, items/AcaciaFenceGate,
  items/AcaciaSlab, items/AcaciaStairs, items/BlackStainedGlassPane, items/BlueStainedGlassPane,
  items/BrickLowWall, items/BrownStainedGlassPane, items/CobbledGloomrockLowWall,
  items/CobbledGloomrockSlab, items/CobbledGloomrockStairs, items/CobblestoneLowWall,
  items/CobblestoneSlab, items/CobblestoneStairs, items/CyanStainedGlassPane, items/GloomrockLowWall,
  items/GloomrockSlab, items/GloomrockStairs, items/GrayStainedGlassPane, items/GreenStainedGlassPane,
  items/HewnStoneLowWall, items/JungleFenceGate, items/JungleSlab, items/JungleStairs,
  items/LightBlueStainedGlassPane, items/LightGrayStainedGlassPane, items/LimeStainedGlassPane,
  items/LimestoneLowWall, items/LimestoneSlab, items/LimestoneStairs, items/MagentaStainedGlassPane,
  items/OakFenceGate, items/OakSlab, items/OakStairs, items/OrangeStainedGlassPane,
  items/PinkStainedGlassPane, items/PurpleStainedGlassPane, items/RedStainedGlassPane,
  items/SlateLowWall, items/SlateSlab, items/SlateStairs, items/SpruceFenceGate, items/SpruceSlab,
  items/SpruceStairs, items/StoneLowWall, items/StoneSlab, items/StoneStairs,
  items/WhiteStainedGlassPane, items/WillowDoor, items/WillowFenceGate, items/WillowSlab,
  items/WillowStairs, items/YellowStainedGlassPane
- `tools/assetgen/generate_trade_icons.py` (2): items/Coin, hud/directions
- `tools/assetgen/generate_title.py` (after the audit): title, the RUSTCRAFT of the main menu, in place
  of the one of H
- `tools/assetgen/generate_app_icon.py` (after the audit, outside `assets/graphics/`): the icon of the game,
  `assets/icons/hicolor/` (an SVG and 8 PNGs)
- `tools/assetgen/generate_skins.py` (12): skins/Baker, skins/Courier, skins/Fisher, skins/Gardener,
  skins/Guard, skins/Healer, skins/Miner, skins/Ranger, skins/Sailor, skins/Scholar, skins/Smith,
  skins/Wanderer

## F. Said to be drawn for Rustcraft, without a script (77)

Commit `da9220ee` and `docs/ressources.txt` say so; `items/PortalGun` by commit `07581651`. None is
identical to a texture compared, or shares 30 % of its pixels with one.

blocks/AcaciaLeaves, blocks/AcaciaLog, blocks/AcaciaLogTop, blocks/AcaciaPlanks,
blocks/AcaciaSapling, blocks/Barrel, blocks/BarrelTop, blocks/Bedroll, blocks/BerryBush,
blocks/BrickWall, blocks/BronzeBlock, blocks/CampfireFlame, blocks/Clay,
blocks/CoalBlock, blocks/CopperBlock, blocks/CopperOre, blocks/Door, blocks/DoorTop,
blocks/FullRainCisternTop, blocks/Heather, blocks/HewnStone,
blocks/JungleSapling, blocks/Ladder, blocks/Lantern, blocks/Limestone, blocks/Mushroom,
blocks/OakSapling, blocks/RainCistern, blocks/RainCisternTop, blocks/RammedEarth, blocks/Reed,
blocks/RipeBerryBush, blocks/RipeRye, blocks/RyeSprout, blocks/Slate, blocks/SpruceSapling,
blocks/Thatch, blocks/TilledSoil, blocks/TinBlock, blocks/TinOre, blocks/WillowLeaves,
blocks/WillowLog, blocks/WillowLogTop, blocks/WillowPlanks, blocks/WillowSapling,
blocks/Wool, blocks/YoungRye, items/Bedroll, items/Berries, items/BrickSlab,
items/BrickStairs, items/BronzeAxe, items/BronzeHoe, items/BronzeIngot, items/BronzePickaxe,
items/BronzeShovel, items/BronzeSword, items/Campfire, items/CopperIngot, items/Door, items/Fence,
items/Fiber, items/FiredBrick, items/Flint, items/GlassPane, items/HewnStoneSlab,
items/HewnStoneStairs, items/RawMutton, items/RoastMushroom, items/RoastMutton, items/Rope,
items/Rye, items/RyeBread, items/Sign, items/Spear, items/TinIngot,
items/PortalGun

## G. Lettered faces (12)

From `4f123aa8`: a letter on a flat colour. No source was given.

blocks/Back, blocks/Down, blocks/Front, blocks/Left, blocks/Right, blocks/Top,
custom_textures/blocks/Back, custom_textures/blocks/Down, custom_textures/blocks/Front,
custom_textures/blocks/Left, custom_textures/blocks/Right, custom_textures/blocks/Top

## H. Without any source (5)

- `title`: `docs/ressources.txt` named https://textcraft.net for the former logo, whose font and
  texture were unknown. Since replaced (#218) by a title drawn by `tools/assetgen/generate_title.py`.
- `background`: commit `04038a7e`, no source; not compared (160x96).
- `blocks/SprucePlanks`, `items/Stick`: commit `40efc081`, no source; unlike any texture compared.
- `blocks/Moss`: commit `4f123aa8`, no source; unlike any texture compared. Since replaced by one drawn by
  `tools/assetgen/generate_caverns_textures.py`, for the moss of the damp caves.

## Fonts

| File | Source | State |
|---|---|---|
| `fonts/RustCraftRegular-Bmg3.otf` | "Minecraft Font" by JDGraphics, [FontSpace](https://www.fontspace.com/minecraft-font-f28180) | FontSpace says "Public Domain"; the file itself says "Copyright 2017 by Jacob Debono" and "Free for Commercial Use". **The two differ: uncertain.** |
| `fonts/FiraMono-Medium.ttf` | Fira Mono 3.206, by Carrois and Edenspiekermann for Mozilla | Verified in the file: SIL Open Font License 1.1 or later. **`LICENSE.txt` is wrong here: it says that the fonts are in the public domain.** The text of the license is not shipped. |

## Sounds, music and models

- The 265 files of `assets/sounds/` and the 8 of `assets/music/`: synthesised by `tools/assetgen/generate_sounds.py`
  (the voices of the donkey and the mule among them),
  `tools/assetgen/generate_feature_sounds.py` (the 84 of the armour, the bow, the experience, the engraving
  table, the anvil, the trade, the villagers, the breeding, the progress, the melee, the mounts, the
  shield, the crossbow, the fishing, the companions, the furniture, the alchemy and the food chewed, and the voices of
  the fish and the creatures of the deep caves) and `tools/assetgen/generate_music.py`, as commits `86973646`, `52050487`, `2396d533`, `75bd05c9` and others
  and `docs/ressources.txt` say. Not run again to compare their output. The 4 of the shaft pack
  are told below.
- Every generated sound and piece of music is mastered on its way out by `tools/assetgen/sound_master.py`
  (the loudness of its family, a true peak under -6 dBTP, -3 for the music, and a softened
  2-5 kHz band); the few that no generator here makes (the glass moth's, the seal's, the TNT's)
  by `tools/assetgen/master_unsourced.py`, from the files as they were at `fcd233cf`. `just audio-lint`
  (`tools/assetgen/audio_lint.py`) checks them all.
- The 39 models of `assets/models/animated/`: built by `tools/assetgen/generate_{animals,sheep,hostiles,villagers,boat,bobber,caverns,thrown_potion}.py`,
  but `GlassMoth.glb`, of the shaft pack (below). Not run again either.

## Added after the audit, from Nova_Wostra's pack (10)

As B: taken from the repository at the time of the shield and the crossbow, not cleared by a license.
items/Crossbow (`item/crossbow_standby`), items/Crossbow_Draw1 (`crossbow_pulling_0`),
items/Crossbow_Draw2 (`crossbow_pulling_2`), items/Crossbow_Draw3 (`crossbow_arrow`),
items/MilkBucket (`milk_bucket`), hud/effect_poison, hud/effect_slowness, hud/effect_weakness,
hud/effect_regeneration (`mob_effect/`), hud/effect_burn (`mob_effect/fire_resistance`).

## Added after the audit, from Pixel Perfection CE (21)

The maps, from the `master` branch of Pixel Perfection CE (CC BY-SA 4.0): the paper, the empty
map, the compass and its sixteen pictures (every other one of the pack's 32, `compass_16` ahead).
Two are put together from two of its files, and so are under its license: the map drawn
(`filled_map` under `filled_map_markings`, tinted brown) and the front of the frame of a map
(`item_frame`, the item, over our `blocks/OakPlanks`).

blocks/MapFrame, items/Compass, items/Compass_Draw1, items/Compass_Draw10, items/Compass_Draw11,
items/Compass_Draw12, items/Compass_Draw13, items/Compass_Draw14, items/Compass_Draw15,
items/Compass_Draw16, items/Compass_Draw2, items/Compass_Draw3, items/Compass_Draw4,
items/Compass_Draw5, items/Compass_Draw6, items/Compass_Draw7, items/Compass_Draw8,
items/Compass_Draw9, items/EmptyMap, items/FilledMap, items/Paper
## Added after the audit, from Pixel Perfection CE (26)

CC BY-SA 4.0, as A and the palette: made by `tools/assetgen/generate_farm_items.py` from the `master` branch
of Pixel Perfection CE. Taken as they are (8): items/FishingRod (`item/fishing_rod`), items/Egg
(`egg`), items/Apple (`apple`), items/Bowl (`bowl`), items/MushroomSoup (`mushroom_stew`), items/Stew
(`rabbit_stew`), items/BerrySalad (`beetroot_soup`), items/FishChowder (`suspicious_stew`).
Recoloured, as C, the changes being those of the script (17): items/RawRoach, items/RawEel (`cod`),
items/RawPerch (`tropical_fish`), items/RawPike (`salmon`), items/RawGlowfin (`pufferfish`),
items/GrilledRoach, items/GrilledPerch, items/GrilledGlowfin (`cooked_cod`), items/GrilledPike,
items/GrilledEel (`cooked_salmon`), items/CakeBatter (`mushroom_stew`), items/CocoaCake (`cake`),
items/RawPie, items/ApplePie (`pumpkin_pie`), items/Compost (`bone_meal`), blocks/AppleLeaves
(`block/oak_leaves`, coloured green, apples drawn on it), blocks/AppleSapling (`block/oak_sapling`,
apples drawn on it). Drawn by the script, MIT (1): items/FriedEgg.

## Added after the audit, from Pixel Perfection CE (12)

The seas and the deep caves, from the `master` branch of Pixel Perfection CE (CC BY-SA 4.0): the
kelp (`kelp_plant`, animated, and the item `kelp`), the seagrass (`seagrass`, animated, and its
item), the three reefs (`tube_coral_block`, `brain_coral_block`, `horn_coral_block`), the basalt
and the polished basalt (`basalt_side`, `basalt_top`, `polished_basalt_side`, `polished_basalt_top`)
and the magma (`magma`, animated).

blocks/AmberReef, blocks/AzureReef, blocks/Basalt, blocks/BasaltTop, blocks/Kelp, blocks/Magma,
blocks/PolishedBasalt, blocks/PolishedBasaltTop, blocks/RoseReef, blocks/Seagrass, items/Kelp,
items/Seagrass

Drawn by `tools/assetgen/generate_caverns_textures.py` (MIT): blocks/CaveVine, blocks/CrystalCluster,
blocks/Geodestone, blocks/Glowcrystal, blocks/Moss, items/CrystalShard, items/TreasureMap; and by
`tools/assetgen/generate_spawn_eggs.py` the eggs of the Glintfin, the Shoalback, the Mossback, the
Shardling and the Slagcrawler.

Built by `tools/assetgen/generate_bestiary.py` (MIT, our own designs): models/animated/Dunelurker,
Snatchling, Rimeback, FrostShard, Brinefang, Gloomborer and Hushstalker; their eggs by
`tools/assetgen/generate_spawn_eggs.py`; their voices by `tools/assetgen/generate_bestiary_sounds.py`, which
pitches and filters the voices of earlier creatures.

## Added after the audit, the guardians of the dungeons

Built by `tools/assetgen/generate_guardians.py` (MIT, our own designs): models/animated/Thornwarden,
HollowKing and ObsidianSentinel; their voices by `tools/assetgen/generate_guardian_sounds.py`, which
pitches and filters those of the Stumpling, the Hushstalker and the Ember Mother.

From the `main` branch of Pixel Perfection (XSSheep's, kept up by Nova_Wostra), as they are:
items/GravediggerMattock (`item/netherite_pickaxe`), items/EmberCharm (`item/fire_charge`);
and items/Thornblade, its `item/iron_sword` with the blade turned green and pale thorns added on
its edges.

## Added after the audit, the guardians of the great structures

Built by `tools/assetgen/generate_structure_guardians.py` (MIT, our own designs): models/animated/
Dunecaller, IronCastellan and Tidecaller; their voices by `tools/assetgen/generate_guardian_sounds.py`,
which pitches and filters those of the Dunelurker, the Gloomborer and the Drowner.

From the `main` branch of Pixel Perfection (XSSheep's, kept up by Nova_Wostra): blocks/VaultDoor
(`block/iron_door_bottom`) as it is; blocks/VaultDoorTop, its `block/iron_door_top` with the
window closed in dark iron; blocks/Wardstone, its `block/lodestone_side` tinted ochre;
items/Sunreaver, its `item/golden_axe` with the head turned to a white-hot sun and the haft to
terracotta and gold; items/TidePearl, its `item/ender_pearl` turned pale aqua; and
items/CastellanSignet, its `item/iron_nugget` cut into a ring under the top of its
`item/gold_nugget` for a seal.

## Added after the audit, the signal

From the `master` branch of Pixel Perfection CE (CC BY-SA 4.0), as they are (the first frame of the
animated ones): blocks/SignalLamp (`block/redstone_lamp`), blocks/LitSignalLamp
(`block/redstone_lamp_on`), blocks/Ram (`block/piston_top`), blocks/GrapplingRam
(`block/piston_top_sticky`), blocks/RamSide (`block/piston_side`), blocks/RamBack
(`block/piston_bottom`), blocks/RamInner (`block/piston_inner`), blocks/Ejector
(`block/dispenser_front`), blocks/EjectorVertical (`block/dispenser_front_vertical`), blocks/Lever
(`block/lever`), blocks/LightSensor (`block/daylight_detector_top`), blocks/InvertedLightSensor
(`block/daylight_detector_inverted_top`), blocks/LightSensorSide (`block/daylight_detector_side`).

Drawn by `tools/assetgen/generate_signal.py` (MIT), from textures of the game: blocks/CopperWire,
CopperWire1, CopperWire2, CopperWire3 (the copper of `CopperBlock`, brighter with the power),
blocks/Relay, RelayOn, Inverter, InverterOn, Gauge, GaugeOn (our stone with copper traces), and
items/CopperWire, WoodenButton, StoneButton, PressurePlate.

## Added after the audit, the furniture

From the `master` branch of Pixel Perfection CE (CC BY-SA 4.0), as they are: blocks/Bookshelf
(`block/bookshelf`), items/Book (`item/book`), items/FlowerPot (`item/flower_pot`),
items/ItemFrame (`item/item_frame`), items/Painting (`item/painting`).

Drawn by `tools/assetgen/generate_furniture.py` (MIT), from textures of the game: the bedrolls of fifteen
colours (blocks and items, the red `Bedroll` recoloured with the shades of each wool), the lanterns
of sixteen colours (`Lantern` with its light tinted), the banners of sixteen colours (blocks, of
their wool, and items), the carpets' icons, the tables' and the chairs' icons (of the planks of
each wood), blocks/FlowerPot (our terracotta and dirt), blocks/ItemFrame (our oak planks and
leather), and the canvases, original pictures drawn pixel by pixel: blocks/DawnPainting,
MeadowPainting, HarbourPainting, StillLifePainting, ValleyPainting, ValleyPaintingRight,
SeascapePainting, SeascapePaintingRight, ForestPainting, ForestPaintingRight, items/WidePainting.
The patterns of the banners are drawn by the game (`client/src/world/decor.rs`), not from files.

## Added after the audit, from Nova_Wostra's pack (5)

Taken as they are from the `main` branch of the Chorus Edit, not compared with CE: as B until they
are. items/LeatherHorseArmour (`item/leather_horse_armor`), items/IronHorseArmour
(`iron_horse_armor`), items/GoldHorseArmour (`golden_horse_armor`), items/DiamondHorseArmour
(`diamond_horse_armor`), items/Lead (`lead`).

## Added after the audit, alchemy

From the `master` branch of Pixel Perfection CE (CC BY-SA 4.0), made by
`tools/assetgen/generate_alchemy_textures.py`. Taken as they are (7): items/GlassVial (`item/glass_bottle`),
items/Alembic (`item/brewing_stand`), hud/effect_healing (`mob_effect/instant_health`),
hud/effect_nightvision (`night_vision`), hud/effect_waterbreathing (`water_breathing`),
hud/effect_swiftness (`speed`), hud/effect_strength (`strength`), hud/effect_jumpboost
(`jump_boost`, added with the mod API's effects). Put together from its files, as
C, the changes being those of the script (16): the vials and the potions, the inside of the flask
of `item/potion` (items/WaterVial, NeutralBase, HealingPotion, NightVisionPotion,
WaterBreathingPotion, FireResistancePotion, SwiftnessPotion, StrengthPotion, RegenerationPotion)
or of `item/splash_potion` (items/SplashPoisonPotion, SplashSlownessPotion, SplashWeaknessPotion)
filled with the colour of the potion; blocks/Alembic (`block/cauldron_side`, its gaps closed by
`block/cauldron_inner`), blocks/AlembicTop (`block/cauldron_top` over a violet brew), and
hud/effect_fireresistance (`mob_effect/fire_resistance`, its reds turned golden). Drawn by the
script, MIT (1): items/GnawerFang. The model of the splash potion in flight,
models/animated/ThrownPotion.glb, is built by `tools/assetgen/generate_thrown_potion.py`; that of the rift
pearl in flight, models/animated/ThrownPearl.glb, by `tools/assetgen/generate_thrown_pearl.py`.

## Added after the audit, the shaft pack (13)

The first Abyss, now the test pack `server/tests/fixtures/packs/shaft/`; its files stay in
`assets/`. Copied, renamed, from the branch `feat/ombilic` of this repository (`git show
feat/ombilic:...`), whose `docs/ASSETS.md` and `docs/ressources.txt` say where they come from.
Not compared here with the packs nor with Minecraft. Licences **unconfirmed** unless said otherwise.

- From Nova_Wostra's pack, taken as they are on that branch, not compared with CE: as B, not
  cleared by a license, **unconfirmed** (6). blocks/AbyssSlate (Ombilic's `Tuff`, the pack's
  `block/tuff`), blocks/AbyssGlassrock (`Calcite`, `block/calcite`), blocks/AbyssSeal and
  blocks/AbyssSealTop (`EmberSeal` and `EmberSealTop`, `block/reinforced_deepslate_side` and
  `_top`), blocks/AbyssMothNest (`LivingAmber`, `block/shroomlight`), items/AbyssKey (`Prism`,
  `item/amethyst_shard`).
- Derived from that pack by scripts of `feat/ombilic` that this branch does not have: as C,
  **unconfirmed** (2). blocks/AbyssLampDim (`LitAmethyst`, `block/amethyst_block` brightened by
  `tools/assetgen/generate_glass_organs.py`), blocks/AbyssLamp (`AmberLantern`, our `blocks/Lantern`,
  of F, turned to bronze and amber by `tools/assetgen/generate_ombilic_lights.py`).
- Built by scripts of `feat/ombilic`, claimed by its commits as made for Rustcraft; the scripts
  are not on this branch, and were not run again: **unconfirmed** (4).
  models/animated/GlassMoth.glb (`tools/assetgen/generate_ombilic_creatures.py`), and
  sounds/mob/glass_moth/cry1.ogg, cry2.ogg and hurt.ogg (`tools/assetgen/generate_ombilic_sounds.py`).
- A copy of a sound of this repository (1): sounds/abyss/seal_open.ogg, our
  `sounds/weather/thunder_far1.ogg`, synthesised by `tools/assetgen/generate_sounds.py`, MIT as the
  other sounds of that script.
- The 8 textures came after the audit, whose 495 PNG files leave them out.

## Added after the audit, the Abyss pack (10)

The blocks of the game's pack, `assets/content/abyss/`, as `docs/ressources.txt` says.

- From Nova_Wostra's pack, `block/`: as B, not cleared by a license, **unconfirmed** (6).
  blocks/AbyssRootstone (`rooted_dirt`), blocks/AbyssRoot and blocks/AbyssRootTop
  (`mangrove_roots_side` and `_top`), blocks/AbyssHangingLeaves (`azalea_leaves`),
  blocks/AbyssLiana (`cave_vines_plant`), blocks/AbyssChain (`iron_chain`).
- Drawn for Rustcraft by `tools/assetgen/abyss_textures.py` (1): blocks/AbyssGlyph (over our
  blocks/ChiseledSlate, of `tools/assetgen/generate_palette.py`).
- Copied from `feat/ombilic`, as the shaft pack's above, **unconfirmed** (2).
  blocks/AbyssHangingRoots (`HangingRoots`, the pack's `block/hanging_roots`), blocks/AbyssAmber
  (`LivingAmber`, `block/shroomlight`).

## Added after the audit, the life of the precipice (16)

The blocks and items of the Abyss pack's precipice, `assets/content/abyss/`, as `docs/ressources.txt`
says, made by `tools/assetgen/abyss_textures.py` from Nova_Wostra's pack (fetched from its
`assets/minecraft/textures/`), not compared with CE.

- From Nova_Wostra's pack, as it is: as B, not cleared by a license, **unconfirmed** (4).
  blocks/AbyssBracketBottom (`block/mushroom_block_inside`), blocks/AbyssNest and
  blocks/AbyssNestTop (`block/hay_block_side` and `_top`), items/AbyssLanternFruit
  (`item/glow_berries`).
- Derived from that pack by the script, put together or recoloured: as C, **unconfirmed** (8).
  blocks/AbyssBracket and blocks/AbyssBracketTop (`block/brown_mushroom_block`, `mushroom_stem`
  and `mushroom_block_inside`), blocks/AbyssCliffBeard (`block/vine`), blocks/AbyssLeaningLog
  (`block/oak_log`), blocks/AbyssLeaningLogTop (`block/birch_log_top`), blocks/AbyssLeaningPlanks
  (`block/birch_planks`), blocks/AbyssLeaningLeaves (`block/birch_leaves`), items/AbyssParasolSilk
  (`item/string`).
- Drawn for Rustcraft by the script, MIT (4): blocks/AbyssLanternFruitPod (in the colours of the
  pack's glow berries), blocks/AbyssPlume, blocks/AbyssWyvernEgg and items/AbyssWyvernScale.

## Added after the audit, the creatures of the precipice (16)

The mobs of the Abyss pack's precipice, our own designs (MIT), after the vision's concept models
(`tools/assetgen/abyss_life/creatures.py`, of this repository).

- Built by `tools/assetgen/generate_abyss_creatures.py` (4): models/animated/AbyssWyvern, AbyssMatriarch,
  AbyssSwift and AbyssParasol.
- Synthesised by `tools/assetgen/generate_abyss_sounds.py`, with the primitives of
  `tools/assetgen/generate_sounds.py` (12): sounds/mob/abyss_wyvern, abyss_matriarch, abyss_swift and
  abyss_parasol, each cry1.ogg, cry2.ogg and hurt.ogg.

## Added after the audit, the woods of the Great Atlas (56)

The birch and the dark oak (18), taken as they are from the `main` branch of the Chorus Edit, not
compared with CE: as B until they are (CE has textures of its own for both, its birch leaves in
autumn colours). blocks/BirchLog, BirchLogTop, BirchPlanks, BirchLeaves, BirchSapling, BirchDoor,
BirchDoorTop, BirchTrapdoor and items/BirchDoor (`block/birch_log`, `birch_log_top`,
`birch_planks`, `birch_leaves`, `birch_sapling`, `birch_door_bottom`, `birch_door_top`,
`birch_trapdoor`, `item/birch_door`); the same nine of DarkOak (`dark_oak_...`). The colours of
BirchLeaves are ours since: `generate_woods.py` gives its greys a warm, lighter ramp.

Recoloured, as C, by `tools/assetgen/generate_woods.py` (10): the maple's log, log top, planks,
leaves and sapling (blocks/Maple*), of our OakLog, OakLogTop, OakPlanks, OakLeaves and OakSapling;
the larch's (blocks/Larch*), of our SpruceLog, SpruceLogTop, SprucePlanks, SpruceLeaves and
SpruceSapling, each pixel given the colour of its rank of lightness along a ramp of the new wood.

Drawn by `tools/assetgen/generate_palette.py` and `generate_furniture.py` (MIT), as their other
woods (28): the maple's and the larch's doors and trapdoors (blocks/<Wood>Door, <Wood>DoorTop,
<Wood>Trapdoor, items/<Wood>Door, the oak's recoloured with the shades of their planks), and the
icons of the slabs, stairs, fence gates, tables and chairs of the four woods.

## Added after the audit, the grounds and plants of the Great Atlas (20)

Taken as they are from the `main` branch of the Chorus Edit, not compared with CE: as B until they
are (16). blocks/Podzol, PodzolTop, Mycelium, MyceliumTop, CoarseDirt, RedSand, Sandstone,
SandstoneTop, SandstoneBottom, RedSandstone, RedSandstoneTop, RedSandstoneBottom, PackedIce,
BlueIce, Calcite and DeadBush (`block/podzol_side`, `podzol_top`, `mycelium_side`, `mycelium_top`,
and the others by their names).

Drawn by `tools/assetgen/generate_biome_blocks.py` (MIT) (4): blocks/Peat, LargeFern (in the greys
of the pack's fern), Lavender and LeafLitter.

## Added after the audit, the deer and the elk (12)

- Built by `tools/assetgen/generate_animals.py` (MIT, our own designs) (2): models/animated/Deer and Elk.
- Synthesised by `tools/assetgen/generate_sounds.py` (6): sounds/mob/deer and sounds/mob/elk, each
  cry1.ogg, cry2.ogg and hurt.ogg.
- Drawn by `tools/assetgen/generate_spawn_eggs.py` (2): items/DeerSpawnEgg and ElkSpawnEgg.
- Recoloured, as C, by `tools/assetgen/generate_farm_items.py` from the `master` branch of Pixel
  Perfection CE, CC BY-SA 4.0 (2): items/RawVenison (`item/mutton`) and items/RoastVenison
  (`cooked_mutton`).

## To do before the release

1. Read XSSheep's page, and settle the 79 files of B and C with Nova_Wostra or with XSSheep's originals.
2. Replace the 3 copies of `debug.png`.
3. Find the author of, or replace, the 5 files of H, and have the authors confirm F and G.
4. Correct the fonts in `LICENSE.txt`, and ship the text of the Open Font License.
5. CC BY-SA 4.0 asks for the changes to be told: section C does it.
6. Confirm the licences of the 12 files of the shaft pack and the 2 of the Abyss pack copied from `feat/ombilic`.
7. Settle the 12 files of the precipice's life taken or derived from Nova_Wostra's pack, with those of B and C.
