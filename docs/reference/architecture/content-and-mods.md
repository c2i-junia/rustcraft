# The content registry and the mods

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

## The content registry

The properties of the blocks, the items, the recipes, the smelting, the fuels, the families of
items and the mobs are data, `assets/content/rustcraft/*.ron`, read into one table, `Content`
(`shared/src/content/`: `files.rs` reads the files, `blocks.rs`, `items.rs`, `recipes.rs`,
`families.rs`, `mobs.rs` and `look.rs` hold what they define). [content-format.md](../content-format.md) documents the
files, and `docs/rfcs/content-registry.md` the design.

- **The table of the process**: `content()` reads it, and the getters of `BlockId`, `ItemId`
  and `MobKind` read it in turn, on any thread. It is a snapshot never changed in place:
  `install` puts a new one in its stead and leaks the old one, so that a reference taken from
  `content()` stays valid for the whole process; `install_changed` and the placeholders
  (`hold_block_place`) change a clone under the same lock. `Content::generation` is 0 for the
  content the process starts with and one more at each install. The game and the dedicated
  server read the files at start (`content::start`, from `<assets>/content/rustcraft/`, else
  the source tree's), and stop on an error; a process that did not, the tests, starts on those
  of the source tree. `--check-content` (`just check-content`) reads them without a game.
- **The server** (`server/src/content.rs`): `ContentFiles` reads the files again when
  `GameServerConfig::content` says so (`ContentSource`: the tests keep the content they started
  with; the dedicated server and solo watch the files). A `notify` watcher on the folder above
  the files, `content/`, which holds every namespace, asks for a read 200 ms after the last save
  of a `.ron` file, and `/reload`, an operator's command, asks for one at once;
  `reload_content_system` reads them after the messages of the tick. A reload keeps the numbers
  of the content it replaces: a new name takes the next number, and a name the files no longer
  define keeps its number as a placeholder. Valid files are installed if they change something,
  then sent to every player; an error changes nothing, and goes to the log and to the chat of
  the operators alone. A solo world opened on files that broke while the game ran keeps the
  content of the process, and tells why to its player once joined.
- **The `Content` message** (`ServerToClientMessage::Content`): the server sends the whole
  table to a player who joins, after its `AuthRegisterResponse` (to every player, if the file of
  the one who joins gave the content placeholders), and to every player after each reload.
- **The join check**: a client plays only with content that is whole and whose blocks and items
  of the engine are the first of the table, by the same names as its own
  (`Content::engine_mismatch`); otherwise the session ends with the reason (`Dismissal`).
- **The client** (`client/src/world/content.rs`): `apply_received_content_system` applies the
  content received. The client of a solo world installs nothing: its server shares the content
  of the process and alone writes it. The client of a remote server installs what it was sent,
  once no embedded server of an earlier session still runs (one may still be saving its world,
  and reads the content of the process). `AppliedContent` is the content the chunks on display
  and the caches were last made for: when the received one draws otherwise
  (`Content::draws_like`), the textures are built again and every chunk is meshed again.
  `ContentGeneration` is the generation applied last, which the caches watch
  (`resource_changed`): the new textures, the dropped items, the minimap and the item browser.

## Mods

The behaviour of new content runs as mods: Rust compiled to WebAssembly components, loaded by
the server with wasmtime (`server/src/mods/`). A pack, a folder of `content/` beside
`rustcraft/` (`assets/content/abyss/`), holds its `.ron` files, read after the base game's
(`Content::load_packs`), and up to two components, built from its `mod/` by `just build-mods`
and not committed: `gameplay.wasm` and `worldgen.wasm`. The contract is
`crates/modapi/wit/modapi.wit` (`rustcraft:modapi@0.3.0`), the guest SDK `crates/modapi`. How
to write one: `docs/MODS.md`; the design: `docs/rfcs/wasm-mods.md`.

- **Network packs** (`games/<pack>/`): the maps and games of the official network,
  packs with a `mod/` and its `gameplay.wasm` and `worldgen.wasm` but no content (Decision 6).
  They are never read but by `--network-pack <pack>` (repeatable, `init::ServerOptions`), whose
  folders `Mods::start_with_network` adds to those of the content's packs, in the order of all
  their names; a network pack named like a pack of the content stops the server. Nothing watches
  them: `/reload` reloads them. `just build-mods` builds them with the others.
- **The runtime** (`runtime.rs`): one `wasmtime::Engine` per server (no async, epoch
  interruption, canonical NaNs), with WASI linked over an empty context, and a thread that ticks
  its epoch every millisecond while it lives. `Mods` (`mod.rs`), a resource, owns one `Store`
  and one instance per pack (`Pack`), with its tables: the blocks of its `on-use` and its random
  ticks, its commands, its places, its timer, its kinds. `init` fills them, and a registration
  that names nothing the content has fails the load. Around each call the store holds the
  `ServerWorldMap`, swapped in and back (`std::mem::swap`); the imports (`host.rs`) read and
  change it, and what goes to the network waits in an outbox. `ModLimits` bounds a pack: 20 ms of
  calls per tick (past it, it traps and is disabled until its next reload), 2 ms on average over
  200 ticks (a warning), 2000 ms for `init`, `load-state` and `save-state`, 64 MiB of memory.
  What leaves the sandbox has quotas per pack and per tick, `pub const`s of `host.rs` (128
  messages, 64 spawns, 64 dropped stacks, 100 log lines; texts cut to a few hundred bytes): the
  excess is dropped and the operators warned, once a minute at most. The imports refuse a
  position past `WORLD_EXTENT` (30 000 000) or a NaN before any integer sum, read the lists of
  blocks into a bitset once per call, and `think`'s points are brought within 128 blocks of
  their mob.
- **Its systems in the tick**: `mods::think_system` first of the mobs, before Receive (every 4
  ticks, one `think` per registered kind with its loaded mobs, whose intents `ServerMob::intent`
  keeps and `mob::scripted::act` carries out each tick); in Receive, the commands and `/locate`
  in `handle_client_messages_system`, then `mods::reload_mods_system` after
  `reload_content_system`; in Simulate, `mods::use_system` right after
  `handle_player_inputs_system` (the clicks on `Scripted` blocks that `use_block` queued in
  `ServerWorldMap::mod_uses`) and `mods::tick_system` right after `block_ticks_system` (the
  random ticks of the registered blocks, `ServerWorldMap::mod_ticks`, in one call, and the
  timers), and last `mods::events_system` then `mods::network_system` (the answers of the hub to
  the requests of `network`, `network.rs`: a lobby's or a game's `Mods` hold a `NetworkHandle`
  over the realm's link, whose threads call the hub and send the answers back through a
  channel; a place found is pushed to `PendingTransfers` with its connect token, then the pack
  that registered `on-network` is told); `mods::flush_system` first of Broadcast (the outbox, the commands, the notices, the
  budget of the tick); `save-state` in `save_world_system`. A block a mod changes is logged as
  any other, so the broadcast and the save of the tick carry it.
- **Worldgen** (`worldgen.rs`): `WorldgenMods`, held by the `WorldGenerator`, keeps per pack an
  `InstancePre`, a process-unique id and the regions its `init` gave. After the engine made a
  chunk (`generate_chunk`), each pack whose regions meet it, in the order of their names, gets a
  copy of its 4096 cells and the host writes back those it changed. Every thread that makes
  chunks, of the `generation_pool` or the server's, keeps its own instance of each pack in a
  `thread_local`, made on first use; one of another id (a reload, another session) is made again.
  Its world imports `log`, `content` and `terrain` only: it is a pure function of the seed. Its
  WASI has fixed random sources (from the seed) and stopped clocks, so that `std`'s `HashMap`,
  seeded from WASI, iterates alike in every instance.
  100 ms per chunk and 64 MiB per instance; a trap or an overrun disables the pack's worldgen,
  told through a channel the server's thread reads. The worldgen mods are loaded with the
  generator when the server starts (`simulation::load_generator`, from `init.rs`; the apps of
  the tests, at the first join or input), before it answers a join; a gameplay mod's `init`
  already reads the ground of the world's seed and settings (`Mods::start_with`,
  `runtime::Terrain`), its lair included (`terrain::reserved`, `reserved_of`).
- **Sky wells** (`shared/src/world/sky_wells.rs`): after its `init`, each worldgen's `surface`
  is asked at the middle of every square of `SKY_WELL_STEP` (8) blocks over the x-z box of its
  regions, at most 128 by 128 squares, within a deadline of their own of 2000 ms; a pack whose
  answers are not all none gets a `SkyWell`, its surfaces by square (`KEEP` where the engine's stays). `Mods`
  keeps them (`sky_wells`), and `AuthRegisterResponse` carries them to every player who joins
  (a worldgen reloaded later sends none to the players connected). The client keeps them in
  `WorldSkyWells`, and its light prior (`TerrainSurfaces`, `client/src/world/rendering/
  lighting.rs`), which says where the chunks that are not loaded are ground, reads a column's
  well before the noise, with no lower bound: a shaft whose upper chunks are far is lit by the
  sky down to its bottom. The generator reads them too (`WorldgenMods::surface_at`): no engine
  animal is born, nor comes back, in a column a pack lowered. A well may carry the pack's veil
  (`SkyWell::veil`, the worldgen's `veil` export, asked once after `surface`): a band of
  clouds, `top` and `bottom`, which the client draws as a sea of clouds over the squares whose
  surface is under `bottom` and near them (`client/src/world/clouds/veil.rs`, [One client frame](client-frame.md)).
- **The world floor** (`ChunkMap::floor`): the lowest height of the world, which the server
  sets with its generator, and again after a reload of the worldgen mods: the engine's bottom,
  or the lowest `min.y` of the packs' regions when it is lower. A player falls out of the world
  50 blocks under it (`fall_limit`, read through `simulation::fell_out`), an item 64
  (`void_y`), and the depth statistic counts down to it (`Player::count_tick`). The client
  never reads it.
- **Reload** (`reload.rs`): the content watcher (`server/src/content.rs`) also sees `.wasm`
  files, and `/reload` reads content and mods together. A changed `gameplay.wasm` is compiled and
  instantiated, its `init` checked, the old instance's `save-state` handed to the new one's
  `load-state`, and the two swapped, with their tables; a failure keeps the old one, untouched.
  A new `worldgen.wasm`, saved again or added to a pack after the start, serves the chunks made
  from then on (a server with a folder of packs always gives its generator a `WorldgenMods`,
  empty until one comes). A file event restarts a disabled mod only when its own `.wasm`
  changed; `/reload` restarts every disabled one. The states are also written to
  `<world>/mods/<pack>.state` at each save, and handed back when the server starts.
  `--check-content` loads every built pack and runs its `init` (`mods::check`).
- **Three messages**, appended to `ServerToClientMessage`: `ModSound` (a sound of the assets by
  name, to the players within 48 blocks; `crates/rc_audio/src/playback.rs`), `ModTitle` (a title
  and a line under it, `client/src/ui/hud/title.rs`) and `ModCommands` (the commands of the
  mods, after a reload changed them, for the completion of the chat; `AuthRegisterResponse`
  carries them at the join). Errors go to the log and to the chat of the operators.
- **`MobKind::Pack(u16)`**: a kind a pack's `.ron` defines, numbered after the engine's kinds
  (`MobKind::index` is `ALL.len() + n`), sent as variant 33 and its number. It is always
  scripted (`is_scripted`): no engine behaviour but a body, a walker or a flyer
  (`MobKind::flies`), and what its mod's `think` tells it.
