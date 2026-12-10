# What is in the game

What a player finds in Rustcraft, in a few lines each. The wiki (wiki.rustcraft.dev) and the
Codex of the game (F1) tell each one in full.

| Structures | Caves & lighting |
| :---: | :---: |
| ![Lakeside village with houses, crops, lanterns and a distant ruin](../screenshots/structures.png) | ![Deep crystal cavern lit by torches, lanterns and lava](../screenshots/caves.png) |

| Multiplayer | Interface |
| :---: | :---: |
| ![Multiplayer gathering around a village campfire with skins, chat and survival HUD](../screenshots/multiplayer.png) | ![Survival inventory, equipment and item browser over the world](../screenshots/ui.png) |

- Procedurally generated worlds with biomes (Plains, Forest, Mountains, Desert, Savanna, Jungle, Ice Plain, Ice Spikes, Flower plains, Flower forest, Grove, rivers and oceans), trees, cactus, tall grass, ferns and flowers, in four world types: default, large biomes, archipelago and single biome.
- Villages whose villagers trade, dungeons with loot and guards, and, at the bottom of the world, the Ember Mother, a boss that a depths compass points to. Below ground, hostile mobs get harder and more rewarding with depth.
- Multiplayer, on a dedicated server with operators, bans and a whitelist.
- Day/night cycle
- Block breaking and placing mechanics.
- Inventory system with a functional hotbar.
- An item browser beside the open inventory: every item of the game, searched by name or by `#category` and filtered by category chips; a drawer at the right edge in a small window. It is also the recipe book: the recipes and the uses of any item, the furnace's included, the ingredients you lack in red, in Survival what you can craft now, and a button that fills the crafting grid with a recipe, or lays a faint ghost of it over the grid, the lacking cells in red, when ingredients are missing. Ctrl+click on an item fills the grid with its first recipe made now, without opening it. In Creative it hands out stacks of any item, and destroys the stack you hold. A over any item slot bookmarks its item: the bookmarks show above the list, kept for each world and each server, and a Recent row under them holds the last items crafted in the session.
- World saving and loading.
- Survival and creative game modes: in survival, players have 10 hearts and cannot fly. They get hurt by falls of more than 3 blocks, run out of air under water, burn in fire and lava, starve, and get attacked by the hostile mobs; the death screen tells what killed them. A dead player drops its whole inventory where it died, for 5 minutes, and respawns at its bedroll or the spawn of the world. New players start in survival.
- Hunger: 10 drumsticks that efforts empty and food fills: meats raw and roasted, bread, berries, carrots, potatoes. Health only comes back well fed, a hungry player cannot sprint, and an empty bar starves.
- Fire, lit with a flint and steel, which spreads through what burns and goes out in the rain; and lava, which flows, sets things on fire, fills the bottom of the caves and hardens into obsidian or cobblestone where water meets it.
- Seven hostile mobs, which spawn in the dark: Gnawers, Brambles, Rollers, Stumplings, Drowners, Cinderlings, which throw embers, and Gust Owls, which dive at the players of the peaks. Blows knock them back; each drops its loot. `/difficulty peaceful` keeps them away.
- A furnace that smelts with an input, a fuel and an output slot, also while nobody watches it, as long as its chunk is loaded: iron and gold ore into ingots, diamond ore into diamonds, sand into glass, cobblestone into stone and logs into charcoal. Coal and charcoal burn for 8 items, wood for 1.5, wooden tools and sticks for less. Lit, it glows; it keeps what it holds in the save and drops it when broken.
- Tool tiers: wooden, stone, iron, golden and diamond pickaxes, axes, shovels, hoes and swords, each tier faster and longer-lasting (gold is the fastest and wears out the soonest). Ores need a pickaxe of their level, or they break without dropping anything: a wooden one for coal, a stone one for iron, an iron one for gold and diamonds, found deep underground. Nine ingots or diamonds make a block of iron, gold or diamond, and a block gives them back.
- Bow and arrows, a spear, and armour of leather, bronze, iron and diamond.
- Experience, spent on enchantments at an engraving table: efficiency, durability, sharpness, protection and bow power.
- Ten kinds of animals, each with its voice, which breed; wolves and cats are tamed and follow their owner.
- Skins to choose from or to import, worn by a body the other players see; sounds and original music.
- A world map and a minimap.
- A bucket, of three iron ingots, takes a water source and pours it elsewhere, where it flows.
- Weather: clear spells, rain and thunderstorms follow each other on their own, the same for every player and kept in the save. Rain rolls in under thicker, darker clouds and a grey sky that dims the light and closes the fog in; drops slanted by the wind splash on the ground and ring the water, but not under a roof or the leaves; snow falls in the cold, nothing in the deserts. In the High and Ultra shaders the ground open to the rain darkens, glistens and gathers puddles that mirror the sky, and dries after. Thunderstorms strike lightning that lights the world and the clouds, its thunder heard after the flash. The rain hisses in the open and drums on a roof, at its own Weather volume in Settings > Audio.
- Sprinting, sneaking and swimming.
- Portals: with the portal gun (`/give portal_gun 1`), a left click shoots your blue portal at a wall, a floor or a ceiling and a right click your orange one: a glowing bolt flies there, every player sees it, and the portal opens where it lands. Through each, you see what lies in front of the other, yourself included, and two facing portals show each other three times over; walk or fall in and you come out of the other, keeping your speed.
- Mods: the behaviour of new content is Rust compiled to WebAssembly, which the server loads and swaps while it runs, keeping its state (see [Write your first mod](../tutorials/first-mod.md)). The Abyss, the game's pack, opens a shaft 400 blocks across somewhere in each world (`/locate abyss`), lit by the sky down to a lake at y -256: the Rim, tiers of turf and limestone with ramps and waterfalls, and under it the Hanging Woods, forests hung under giant ledges, root bridges, and galleries glowing with amber.
- Credits, opened from the About tab of the settings. [docs/ASSETS.md](../ASSETS.md) says where the textures, sounds and fonts come from.
- In-game chat, with commands completed as they are typed (Tab, ↑↓): `/time set <day|night>`, `/give <item> <count>` (e.g. `/give oak_log 64`), `/gamemode <creative|survival>`, `/weather <clear|rain|thunder>`, `/difficulty <peaceful|easy|normal|hard>`, `/locate <biome|village|ruin|crypt|sanctuary>` and `/tp <x> <y> <z>` (`~` for where you are, `~10` for an offset), and the commands of the mods (`/locate abyss`); on a server they are its operators' (see [Operators, bans and the whitelist](./run-a-server.md#operators-bans-and-the-whitelist)), and `/list` names the players online. In Singleplayer you are always an operator.
- Customizable keybindings, a mouse sensitivity, a field of view, fullscreen, and a render distance set in Settings > Video or with O and P.

The keys are in [Controls](./controls.md), playing with others in [Multiplayer](./multiplayer.md).
