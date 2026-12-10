# The crates and `shared`

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

## The crates

| Crate | Role | Depends on |
|-------|------|------------|
| `crates/protocol` | What the game and the hub share, with no Bevy: device certificates and the join signature (`identity`), the JSON types of the hub API (`api`), the status packet codec (`status`) and `DEFAULT_HUB`. | — |
| `hub` (a separate Cargo project, not a member of the workspace) | The hub: accounts, device certificates and hosted worlds, served by `rustcraft-hub serve` over axum and Postgres; see `hub/README.md`. | `rustcraft-protocol` |
| `hub/realm-agent`, `hub/agent-protocol` (members of the hub's workspace) | The realm agent, `rustcraft-realm-agent`: the only part of the hub with Docker's socket, which runs the hosted worlds in containers on the hub's requests over a Unix socket; `rustcraft-agent-protocol` holds those requests and their responses. | `rustcraft-protocol`, `bollard` |
| `crates/rc_core` | The base of the game's crates, which knows no block, item, player or message: the constants, the folders, the files of a browser page (`web_files`), the clocks of the performance report (`perf`), the markup of the texts. `shared` gives its modules again under its own name (`shared::paths`), so the rest of the game names them there. | `rustcraft-protocol` |
| `shared` | What both sides must agree on: the network messages and their encoding, the block containers, the player simulation. | `rustcraft-protocol`, `rc_core` |
| `crates/codex` | The Codex, the game's own wiki: the markup of its texts, its guides and their tables, and the texts they embed (`assets/lang`, `assets/codex/guides`). Only the client reads it, so that saving a text does not rebuild the server. Its example `wiki_export` writes the data of wiki.rustcraft.dev. | `shared` |
| `crates/rc_modhost` | The host's bindings of the mods' API: the types, `Host` traits and linker functions that wasmtime generates from `crates/modapi/wit`, for the worlds `gameplay` and `worldgen`. Generated once here rather than at every build of the server, which implements the traits (`server/src/mods/host.rs`). | `wasmtime` |
| `crates/rc_audio` | The sound engine: the sounds and their files, the messages that ask for one (`PlaySound`), and the mix every sound plays through, on a bus and under a limiter. The client's `audio/` listens to the game and asks. | `shared` |
| `crates/rc_perf` | The performance report without the game it measures: the clocks of the frames, of the systems and of the GPU, the recorder of the last minutes, the words and the files of the report, and the batches of telemetry. It does not know `shared`. The client reads its world into it, asks for the reports and sends the batches (`client/src/perf_report/`). | `rc_core`, `rustcraft-protocol` |
| `server` | The authority on the world: it simulates the inputs of the players, generates and saves the world, and sends the changes. A library, plus the `server` binary for a dedicated server. | `shared`, `crates/rc_modhost` |
| `client` | The game window: menus, rendering, inputs, and the prediction of the local player. A library: in solo mode it starts the server it is handed (`client/src/local_server.rs`) in a thread of its own process. It does not depend on `server`, so the two build side by side and an edit of the server does not rebuild it; its tests take `server` as a dev-dependency. | `shared`, `codex`, `rc_audio`, `rc_perf` |
| `crates/game` | The game's binary, `client`: it hands the client the functions of the server it embeds (`server::init`, the server's measures), then runs it. | `client`, `server` |
| `crates/web` | The game in a browser page, built for wasm32 (`web/play/README.md`): it installs the asset pack the page fetched (`shared::web_files`), then runs the client, with no server. | `client`, `shared` |

Solo and multiplayer use the same code path: the client always talks to a server over UDP, on
the loopback interface in solo. The only difference is `GameServerConfig::is_solo`: a solo
server stops when its player leaves and saves on request.
A dedicated server stops on SIGTERM or Ctrl-C: the `server` binary catches them (`ctrlc`) and
`shutdown_system` saves the world and the players, then sends `AppExit`; a second signal exits
with status 130.

## `shared`

- `messages/`: `ClientToServerMessage` and `ServerToClientMessage`, and the structs they carry.
- `codec.rs`: a message is encoded with bincode, then compressed with lz4 from 128 bytes on, a
  first byte telling which. The decoders bound the decompressed size before allocating. The
  files on disk keep the format without that byte (`encode_stored`, `decode_stored`).
- `channels.rs`: the renet channels and the channel of each message, how many bytes a
  connection may send per tick (`AVAILABLE_BYTES_PER_TICK`), and the size of the socket
  buffers, enlarged by both ends so that a burst of chunks is not dropped by the kernel. The
  inputs (`CTS_INPUT_CHANNEL`), and the snapshots of the players and the motions of the mobs
  (`STC_SNAPSHOT_CHANNEL`), are unreliable, first in the order renet shares the bandwidth of an
  update in: a lost one is followed by the next, never waited for. The rest is reliable and
  ordered, on channels split by how long a message may wait (gameplay, standard, auth, chunks),
  so that a burst of chunks never holds a block edit or a blow.
- `world/`: `Chunk` (a cube of `CHUNK_SIZE`³ cells, held as the one cell they all are when
  they are of one kind, as the air above the ground and the stone below it, else as the kinds
  of cells it holds and a byte per cell naming its kind, else, past 256 kinds, as a dense
  array; its copies share the cells until one of them changes: meshing, sending and saving a
  chunk copy it for nothing), `ChunkMap` (the
  loaded chunks, the log of the blocks that changed and the portals), blocks, items, mobs, the
  furnace and the raycast. A portal (`world/portal.rs`) is 2 blocks wide and 3 high on any
  face of a block, its long side along its `up` (the vertical on a wall), each player owning a
  blue one and an orange one; `Portals::through`, a rigid transform, takes the space in front of
  a portal to the space in front of its twin, the other colour of the same owner.
  A chunk is encoded as its runs of equal cells, half the bytes of its cells and ten
  times faster to decode; a sequence of exactly `CHUNK_SIZE`³ elements is read as cells, which
  is how RON and the saves of format version 3 hold a chunk.
- `world/terrain.rs` and `world/biome.rs`: the shape of the world, which the server generates
  from and the client colours and rains by (see below).
- `players/`: `simulate_player_actions`, made of the block interactions (`blocks.rs`) and the
  movement (`movement.rs`).
- `paths.rs`: where the game keeps its saves and assets on each platform.

`TerrainNoises` gives the height and the biome of any column, a pure function of the seed, the
world type (`WorldGenSettings`: default, large biomes, archipelago, or a single biome) and the
biomes. Each column has a climate of five parameters, temperature, humidity, continentalness,
erosion and weirdness, each a fractal noise remapped so that it spreads evenly over [-1, 1]
(`Remap`): a biome's share of the climate is its share of the world. They are read where three
layers of warp lead, the coarsest first, which bend whole biomes and fray their borders, on
the corners of cells of 4 blocks, interpolated between (`column_shapes` reads an area,
sharing the corners). The continentalness and the erosion shape the ground, with the hills,
the mountain ranges, the rivers and the lakes.

A biome is data, a `BiomeDef` registered by its key (`rustcraft:jungle`) in a `BiomeRegistry`:
the boxes of the climate it holds, its priority and weight against the boxes it shares, its
ground, its plants and trees (`Flora`), its herds, its look (colours, precipitation, map
colour), its tags (`ocean`, `snowy`...) and the keys of the biomes it leads to: its variants
by altitude (the mountains), its sub-biomes, in patches deep inside it (the grove in the
plains), and the biome along its border (the jungle's edge). `BiomeRegistry::finish` gives
the ids: the biomes of the base game first, in the order of `vanilla::KEYS`, then the others
by key, so that a biome added or changed by code (`register`, `modify`) never moves another.
A column takes the biome of the highest priority whose box holds its climate, moved a little
by a white noise across the borders where both biomes allow it, one of several sharing a box
by a slow noise (`Biomes::pick`), else the nearest box; then its border or its sub-biome,
then the river over it, then its variant of altitude. The server sends its biomes and world
type to each client that joins (`AuthRegisterResponse`); biomes the client does not know are
drawn as sent, and the game warns about them. `worldgen_dump` and
`tools/dev/worldgen_preview.py` draw maps of the blocks, the biomes and the climate.

The enums that travel in messages are append only: their position is their encoding. Tests
pin every value (`messages/mod.rs`, and `world/blocks.rs` and `world/items.rs` for
`BlockDirection`, `BlockData` and `ItemType`), and any change adds a file to
`crates/protocol/changes/`, which the build counts into `PROTOCOL_ID` and hashes into
`PROTOCOL_HASH`, what two peers compare ([protocol.md](../protocol.md)).
`BlockId` and `ItemId` are not enums but numbers (`u16`) given by name: the blocks and the items
the engine names first (`BlockId::ENGINE`, `ItemId::ENGINE`, constants spelled as the variants
they once were), then those only the content files define, in the order of their names; a
reload keeps every number and numbers a new name after the others ([content registry](content-and-mods.md)).
These numbers are the process's own: a client takes those of its server, and a world saves its
blocks and its items by name, in lists of its own ([Saves](saves.md)). The lists of the worlds saved
before they had theirs, `LEGACY_BLOCK_NAMES` (`world/block_names.rs`) and `LEGACY_ITEM_NAMES`
(`world/item_names.rs`), the order of the former enums, are frozen, and tests guard them.
