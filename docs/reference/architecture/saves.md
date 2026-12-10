# Saves

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

A world is a folder under `saves/`:

| Path | Content | Written by |
|------|---------|------------|
| `world.ron` | Name, seed, world type (`generation`), difficulty, the game mode new players start in, whether the boss was beaten, time, mobs, the items lying on the ground, the weather and the ticks it has left, the names of its blocks and its items by the numbers its files hold them as (`block_names`, `item_names`), the names of the kinds of mobs of the packs (`mob_names`), the chunks whose animals are not born yet (`unborn`), the places whose guardian was beaten (`guardians_defeated`), and the format version | the writer thread |
| `chunks/<x>_<y>_<z>.region` | The chunks of a region of 8×8×8 chunks, each encoded like a network message, after an index of where each starts | the writer thread |
| `chunks/<x>_<y>_<z>.bin` | One chunk, encoded the same way, as worlds saved before version 5 hold them: read when its region does not hold it | worlds saved before |
| `containers/<x>_<y>_<z>.bin` | The contents of the chests of one chunk, encoded the same way; only a chunk holding a chest has one | the writer thread |
| `furnaces/<x>_<y>_<z>.bin` | The furnaces of one chunk, what they hold and how far they burnt and cooked, likewise | the writer thread |
| `players/<id>.ron` | Position, orientation and inventory of one player; `<account uuid>` instead of the id on a server in hub mode | the writer thread |
| `mods/<pack>.state` | The state of the mod of a pack (`save-state`), an opaque blob of at most 1 MiB, handed back to it when the server starts; an older game ignores it | the writer thread |

Every file is written to a temporary file and renamed, so a crash never leaves a half-written
file (`server/src/world/format.rs`). The writer thread (`world/writer.rs`) keeps the disk out
of the tick. It writes the files of a save aside on 8 threads, syncs them all at once (one
`syncfs` on Linux, where syncing each file costs milliseconds; a save of 16 files or fewer syncs
each of them instead), then puts them in place, the metadata first. Only the changed chunks are written, into their regions, which keep the other chunks they held, with the files of their chests and their furnaces, each
removed once they hold none (`world/container_files.rs`, generic over the `Stored` kind of
block). Worlds saved by older versions are converted
on their first load and the old files are kept: `world.ron.legacy` for the single-file formats,
`chunks.v1/` for the chunks of format version 1, whose blocks had no level (`world/legacy.rs`,
`world/load_from_file.rs`). A world without `furnaces/`, saved before the furnaces smelted, has
empty furnaces. Format version 2 differs from 3 only by having no `containers/`,
3 from 4 only by writing a chunk cell by cell, and 4 from 5 only by a file per chunk: all load
as they are.

Format version 6 lists in `world.ron` the name of each block of the world, by the number its
files hold it as (`block_names`), and version 7 the name of each item as well (`item_names`):
a block or an item the content files define has a number of the process that another game, or
the same one after an edit, may give otherwise. A world without a list, saved before or
converted from an older format, reads as one of `LEGACY_BLOCK_NAMES` and `LEGACY_ITEM_NAMES`.
`SavedNumbers` (`server/src/world/block_numbers.rs`) turns what is read into the numbers of the
process, and what is written back into those of the world: the blocks of the palettes of the
chunks, the stacks of the chests and the furnaces (their items, and the blocks they place) and
the blocks drawn on the paper maps (`maps/`, `cartography.rs`); nothing is done to a chunk whose
blocks have the same numbers in both, as those of the engine do. A list only grows: a block or
an item the world does not know yet takes the next number when a save holds it, before the list
is written. A name the content does not define, of content that is gone, is given a
placeholder: a block of its own, drawn as the debug block and dropping nothing, or an inert
item, installed in the content of the process (`SavedNames::open` for the lists; `HoldingPlaces`
while `world.ron` and the player files, which name blocks and items in RON, are read), so that the world saves it back under its name until
the name is defined again. Adding a block or an item needs no new version.

Format version 8 lists the names of the kinds of mobs of the packs (`WorldMeta::mob_names`), by
the number a `MobKind::Pack` of the world holds: a load maps them to the numbers of the process,
and a mob whose kind no pack defines any more is left out, the log counting them. A world of an
older version has no pack kind.

Format version 9 lists the chunks generated whose animals are not born yet (`WorldMeta::unborn`,
`mob/birth.rs`): an older game would never bear them, so it refuses the world. A world of an
older version has none: the animals of every chunk it saved are in its mobs.

A server started with `--ephemeral` (`init::ServerOptions::ephemeral`, the official network's)
has no folder: it neither reads a world saved under its name (`new_world_data`) nor writes one
(`WorldWriter::discarding`, `ServerWorldMap::saved` none), keeps no player files
(`ServerWorldMap::ephemeral`: a player who joins is a new one, with nothing), no states of the
mods, and, in hub mode, a key of its own made at start. `--world-type void`
(`WorldPreset::Void`) makes a world of empty chunks: no ground, cave, structure, lair nor animal
of the engine, a spawn over the origin at `VOID_SPAWN_HEIGHT`, only what the worldgen mods add;
the client's light prior takes every chunk it lacks for air.

The rules of a world (`shared::world::WorldRules`, a resource of the server, saved in the world's
manifest) are on by default, the game as it always was, but `keep_inventory`, off; the mods and `/gamerule <rule> [true|false]` set them.
`hunger` off keeps the food full (`metabolism_system`), `natural_regen` off heals nothing,
`fall_damage` off spares the falls, `mob_spawning` off stops the hostile spawns, the herds that
come back and the animals born with the chunks (spawn eggs and mods still make mobs), `item_drops`
off drops nothing broken or killed and lets the dead keep their inventory (`DroppedItems::off`,
`world::rules::apply_rules_system`), `keep_inventory` on lets the dead keep their inventory and
experience while the rest still drops (`DroppedItems::keep_inventory`), `weather` off holds the weather, and `daylight_cycle` off
holds the time of day: `ServerWorldMap::day_frozen_at`, which every reader of the time of day
asks (`day_tick`), while `ServerTime` goes on; the clients are told by `DayFrozen` and stop
their clock. `pvp` is read by the combat between players. A third game mode, `Adventure`, is
survival that changes no block (`GameMode::may_build`): no breaking, placing, buckets, fire,
portals, tilling nor planting, in the server and in the client's prediction alike; doors, the
blocks of the signal and of the mods, and chairs are still used.

The Singleplayer screen manages the folders (`client/src/ui/menus/worlds.rs`): it writes
`world.ron` when a world is created, with the world type, the game mode and the difficulty
chosen (`NewWorldOptions`), so that the world is listed at once; a rename renames the folder and the name in `world.ron`, keeping its format version and its date; a delete removes
the folder, after a confirmation.
