# Architecture

Rustcraft's root Cargo workspace has six member crates: `shared`, `server`, `client`,
`crates/protocol`, `crates/codex` and `crates/game`. Beside it, separate Cargo workspaces build
on their own: `hub`, `crates/modapi`, `crates/minigame-kit`, `crates/habitants`, and the WASM
mods of the packs (`assets/content/*/mod`, `games/*/mod`). This page says what each crate
holds, how a client and a server talk, and in which order things happen. The details live in
the doc comments of the files named here.

[FEATURES.md](./FEATURES.md) maps every gameplay feature to its code, its content data and its
toggles, and defines the three modular tiers (core engine, built-in feature modules, data packs
and WASM mods) that new features must respect.

The ways to play with others (inviting friends, servers, realms, the official server), the hub
behind them and the names the code gives them (`realm`, `network`, `hosting`) are laid out in
[MULTIPLAYER.md](./MULTIPLAYER.md). A realm is what this page calls a hosted world.

## The crates

| Crate | Role | Depends on |
|-------|------|------------|
| `crates/protocol` | What the game and the hub share, with no Bevy: device certificates and the join signature (`identity`), the JSON types of the hub API (`api`), the status packet codec (`status`) and `DEFAULT_HUB`. | — |
| `hub` (a separate Cargo project, not a member of the workspace) | The hub: accounts, device certificates and hosted worlds, served by `rustcraft-hub serve` over axum and Postgres; see `hub/README.md`. | `rustcraft-protocol` |
| `hub/realm-agent`, `hub/agent-protocol` (members of the hub's workspace) | The realm agent, `rustcraft-realm-agent`: the only part of the hub with Docker's socket, which runs the hosted worlds in containers on the hub's requests over a Unix socket; `rustcraft-agent-protocol` holds those requests and their responses. | `rustcraft-protocol`, `bollard` |
| `shared` | What both sides must agree on: the network messages and their encoding, the block containers, the player simulation. | `rustcraft-protocol` |
| `crates/codex` | The Codex, the game's own wiki: the markup of its texts, its guides and their tables, and the texts they embed (`assets/lang`, `assets/codex/guides`). Only the client reads it, so that saving a text does not rebuild the server. Its example `wiki_export` writes the data of wiki.rustcraft.dev. | `shared` |
| `server` | The authority on the world: it simulates the inputs of the players, generates and saves the world, and sends the changes. A library, plus the `server` binary for a dedicated server. | `shared` |
| `client` | The game window: menus, rendering, inputs, and the prediction of the local player. A library: in solo mode it starts the server it is handed (`client/src/local_server.rs`) in a thread of its own process. It does not depend on `server`, so the two build side by side and an edit of the server does not rebuild it; its tests take `server` as a dev-dependency. | `shared`, `codex` |
| `crates/game` | The game's binary, `client`: it hands the client the functions of the server it embeds (`server::init`, the server's measures), then runs it. | `client`, `server` |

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
`PROTOCOL_HASH`, what two peers compare ([reference/protocol.md](reference/protocol.md)).
`BlockId` and `ItemId` are not enums but numbers (`u16`) given by name: the blocks and the items
the engine names first (`BlockId::ENGINE`, `ItemId::ENGINE`, constants spelled as the variants
they once were), then those only the content files define, in the order of their names; a
reload keeps every number and numbers a new name after the others (content registry, below).
These numbers are the process's own: a client takes those of its server, and a world saves its
blocks and its items by name, in lists of its own (Saves, below). The lists of the worlds saved
before they had theirs, `LEGACY_BLOCK_NAMES` (`world/block_names.rs`) and `LEGACY_ITEM_NAMES`
(`world/item_names.rs`), the order of the former enums, are frozen, and tests guard them.

## Content registry

The properties of the blocks, the items, the recipes, the smelting, the fuels, the families of
items and the mobs are data, `assets/content/rustcraft/*.ron`, read into one table, `Content`
(`shared/src/content/`: `files.rs` reads the files, `blocks.rs`, `items.rs`, `recipes.rs`,
`families.rs`, `mobs.rs` and `look.rs` hold what they define). `docs/CONTENT.md` documents the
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
  surface is under `bottom` and near them (`client/src/world/clouds/veil.rs`, below).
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
  name, to the players within 48 blocks; `client/src/audio/playback.rs`), `ModTitle` (a title
  and a line under it, `client/src/ui/hud/title.rs`) and `ModCommands` (the commands of the
  mods, after a reload changed them, for the completion of the chat; `AuthRegisterResponse`
  carries them at the join). Errors go to the log and to the chat of the operators.
- **`MobKind::Pack(u16)`**: a kind a pack's `.ron` defines, numbered after the engine's kinds
  (`MobKind::index` is `ALL.len() + n`), sent as variant 33 and its number. It is always
  scripted (`is_scripted`): no engine behaviour but a body, a walker or a flyer
  (`MobKind::flies`), and what its mod's `think` tells it.

## Network

The game goes through netcode (renet) on one UDP port, the game port (`shared::DEFAULT_PORT`,
8000, by default). The server list asks a server for its status before anyone joins it, on a
second UDP port, the game port + 1 (`shared::status::status_port`), where a thread of the
dedicated server answers (`server/src/network/status.rs`); the integrated server of solo opens
none. The status is not on the game socket because `NetcodeServerTransport` reads that socket
itself and drops whatever is not netcode: a second reader would race it for packets.

A request and a reply are both `STATUS_PACKET_LEN` = 32 bytes (`crates/protocol/src/status.rs`,
re-exported as `shared::status`): the magic `RCST`, `STATUS_FORMAT`, the kind and a nonce, and
in a reply the server's `PROTOCOL_ID`, its players, its maximum and, in the two bytes that were
padding, the hash of the changes of its protocol folded to a tag
(`ProtocolVersion::status_tag`; zero from a server older than the tag). A reply is never larger than
its request, so the port cannot amplify a spoofed request, and the server drops anything but a
well-formed request of exactly 32 bytes. The client (`client/src/network/status.rs`) asks from a
connected socket, sends a new nonce every 500 ms, takes only a reply that carries one of them,
measures the latency from the send of that nonce, and says "Offline" after 2 s, or at once when
the port is refused. The exchange is versioned by its own `STATUS_FORMAT`, not by `PROTOCOL_ID`,
which it leaves unchanged: a reply whose protocol or tag differs from the client's makes the
server "Incompatible", and the client never joins it. Netcode itself is given `PROTOCOL_HASH`
as its protocol id, so a client of other changes is refused by the handshake whatever the
status said. Format 1 never changes; a new layout gets a new
format, and servers keep answering the older ones.

A session (`client/src/network/session.rs`) goes from the Singleplayer or Multiplayer screen to
the game and back. `SessionOrigin` says where it was started from: a world, or a server with
its address as typed, which may be a hosted world of the hub (`realm`). `SessionEnd` says why it ended, and the menus read it when they open: no
error is a cancel, which lands on the list the session came from with its card selected; an
error opens the error card (`ui/menus/connect_error.rs`), with the way back to that list and,
when trying again may succeed, Try again. Every writer of an end goes through `end_session`,
which does nothing while the game state already changes in the frame: the first end of a
session wins, whatever the order of the systems.

A server sends a player to another server with `ServerToClientMessage::Transfer { address,
connect_token }` (`host:port`), on the authentication channel: `/transfer <player> <host:port>`
(an operator's) or any system pushes into `PendingTransfers` (`server/src/network/transfer.rs`),
sent at the end of the tick; the server does not disconnect the player itself. On a server of
the official network a transfer needs the connect token the hub issued with the place it gave
(see the authenticated transport below), and `/transfer`, which has none, is refused. The client
(`client/src/network/transfer.rs`) follows it only in a session of the official network,
opened by `open_network_session` (`SessionOrigin::Server::network`: the host the hub announced,
the lobby, and how the current server was reached, `Hop`), and only to a port of that host
(Decision 3); anywhere else it logs and ignores it. Following leaves the game for the menus,
which open no screen while a `PendingTransfer` waits and open the new session at once: its
start waits for the status port as a hosted world's (`HostedStart::waiting`, `TransferTimeout`),
the card says Changing servers, and the join signs the usual proof for the new address, over a
connection opened with the transfer's token when it has one. A session that fails after a
transfer goes back to its lobby once (`retry_the_lobby`, before the menus read the end), and a
failure there shows the error card; with an account the hub is asked for a lobby again
(`official::lobby_start`), since the lobby's token was used.

**The authenticated transport of the official network** (`rustcraft_protocol::netcode`). A
lobby or a game runs netcode with `ServerAuthentication::Secure`: the `netcode` of its realm's
config holds a private key, new at each start of the realm (the hub derives it from the hash of
the realm token of that start, `hub/src/network/netcode.rs`, and stores nothing), and the
addresses (`ip:port`) the hub's tokens name, which the server answers at beside its socket's
(`init::secure_transport`). The hub issues a connect token (60 s, for the player id of one
account and that server's addresses) with the lobby of `GET /v1/network` and with the places of
`POST /v1/network/queue` and `/lobby` (`RealmAddress::connect_token`, URL-safe base64); the
client connects with it (`setup::open_connection_with`, `TargetServer::connect_token`, used by
one connection), and a server of the network hands the token of a place to its player in the
`Transfer`. A client without a token, or with a token of another key, never completes the
handshake; one with the token of another account connects as that account's id, which its proof
does not match (`WRONG_ID`). The proof of identity stays: the token says the hub sent this
account here, the proof that the player holds the account. The packets after the handshake are
encrypted and authenticated with the keys of the token. A hub that cannot resolve
`--realm-host` as it starts (`Hosting::ips`) gives no key and no token, and its servers run with
the unauthenticated transport, which it warns about. Every other server (hosted worlds,
dedicated, solo) is unchanged.

**The relay of friends' worlds** (`rustcraft_protocol::relay`, `hub/src/hosting/`). A world of
solo opened to friends keeps its integrated server on 127.0.0.1; two players who can take no
connection in (both on a phone's 4G) meet through a UDP relay that the hub runs (`--relay-port`,
24000, announced as `--relay-public`). The host asks `POST /v1/hosting` for a session: a code
(`XXX-XXX`, of an alphabet without 0, O, 1, I, L) and a host token; a friend gives the code to
`POST /v1/hosting/join` for a guest token (4 guests a session). On the host, a bridge links the
relay to the local server with one local socket per guest, so the server sees each guest as an
address of its own on 127.0.0.1; on a guest, a bridge opens a socket on 127.0.0.1 which the
client's netcode connects to as to any server. The netcode packets cross unchanged, so the
protocol of the game is not involved and `PROTOCOL_ID` does not move.

A relay packet is the token (16 bytes), a kind (`Data` 0, `Hello` 1, `Close` 2), then for
`Data` one netcode packet as it is (1 to 1400 bytes, renetcode's `NETCODE_MAX_PACKET_BYTES`):
17 to 1417 bytes, anything else is dropped. A guest's packets carry its guest token both ways:
the relay forwards them to the host with it, the host's bridge sorts its guests by it, and
sends back with it what goes to that guest, whose bridge takes the header off. The host's
bridge says `Hello` with the host token every 10 s, which tells the relay where the host is;
the relay answers each `Hello` it accepts with one. A guest's address is the source of its
first packet, for good, and the host's packets go to a guest only from the host's address.
`Close` ends a guest (either side), or the session (the host's token, from the host). The relay
keeps everything in memory (`hosting::relay::Sessions`, pure and tested without a socket): a
session ends after 60 s without the host's `Hello`, a guest after 60 s of silence; each session
forwards 1 MiB/s at most (bursts of 512 KiB), the hub holds 50 at most.

The bridges are `rustcraft_protocol::relay::bridge`, in std alone (blocking sockets with a
250 ms read timeout, a thread per socket) so that they are tested without the game:
`HostBridge` (one socket to the relay, a socket on 127.0.0.1 per guest token, 4 at most,
connected to the integrated server) and `GuestBridge` (a socket on 127.0.0.1 for the client, one
to the relay, never changed). Both say `Hello` at once and every 10 s, end when the relay sends
their token's `Close`, and send it when stopped; the relay's host is resolved to IPv4. The game
(`client/src/network/friends.rs`) runs them: the pause menu of a world opens it to friends
(`FriendsHosting`: the hub's `POST /v1/hosting`, then the host bridge, both on a thread), shows
its code and closes it (the bridge's `Close`, then `DELETE /v1/hosting`), as leaving the game
does; Join with a code on the Multiplayer screen (`ui/menus/multi/friends.rs`) turns a code into
a guest token and a `GuestBridge` (`FriendBridge`, dropped back in the menus), and joins its local
address as a server, without writing it to `servers.ron`. The integrated server knows its player
by `GameServerConfig::solo_host` (`shared::SoloHost`, the hash of the player's name and a shared
flag the client sets while the world is open, as `SaveCounter` nothing goes over the network):
only that player has the rights of solo (`is_owner`: an operator, stops and saves the server, no
chat limit), others join only while the world is open (`admits`) and get at most
`FRIEND_RENDER_DISTANCE` (12) chunks (`max_render_distance_of`). A guest's `Exit` only
disconnects it.

While the connecting card shows (`GameState::PreGameLoading`), `ConnectWatch` holds the step of
the session: Starting the world (the local server loads, then accepts the player) or Connecting
(netcode, then the authentication), then Loading chunks `n / 27`, then Spawning (the textures
and the local player). The authentication is sent as soon as netcode is connected. From then
on, the client reads the server's messages and
counts the chunks within `shared::SPAWN_CHUNK_RADIUS` (1) of the local player's chunk, the
(2r + 1)³ = 27 chunks nearest to it; it enters the game once all of them are in, so a player
never spawns over the void. Every render distance reaches that radius and the server sends the
nearest chunks first, so they come before the rest. The radius is therefore part of the
protocol: a change of it bumps `PROTOCOL_ID`. Entering the game asks a mesh for every chunk held, and a
cancel forgets them. The mobs that arrive while loading are kept in `ClientMobs` and drawn
on entering the game, as the server sends a mob only when it comes within reach or changes.
The player updates and the `BlockChanged` messages that arrive while loading are dropped: the
server sends the players again on every broadcast, and a changed block is written into the map
anyway, only its sound and particles are lost.

A failure is read from what netcode and the status already say, without a protocol change
(`failure_of`). Before the authentication, a denied connection is a full server; a disconnect by
the server is a refusal (the server drops a player whose name is in use), or an invalid name
when `sanitize_username` refuses ours; anything else is no answer, after which the status of a
server is asked once, and a server of another protocol says so. After the authentication and
before the game, a dropped connection is lost while loading; in the game, a disconnect by the
server is a server that stopped (a dedicated server only disconnects a player when it shuts
down), anything else a lost connection. A name no server accepts ends the session before a local
server starts or a packet leaves. `CONNECT_TIMEOUT` (10 s) without a new step ends a session
that is Connecting or Loading chunks. It counts from the last change of step, not from the start:
a busy server may send the chunks of other players first, and each chunk that comes in is a new
step. Netcode itself gives up on a silent server only after 15 s, the timeout of renetcode's
unsecure connect token, so the 10 s are what end a silent connect. Starting the world and
Spawning have no timeout.

The local server of a world runs on a thread of the client (`LocalServerHandle`), which is the
watchdog of Starting the world: a thread that finishes says why the world could not be opened,
and, in the game, that the world stopped (with its error, if any) without waiting for netcode;
a connection that gives up while the thread still loads (a world slower than netcode's
15 s) is opened again, and the authentication sent again. A local server is told to stop
whenever its session ends: on Cancel, on an error, and when the player leaves the game. One that
cannot be told yet, because its connection is not up, is stopped from the menus, the error card
included, once it is (`finish_stopping_local_server`). Opening a world while the server of the
last one, told to stop, still saves waits for it on the connecting card ("Closing the last
world...") up to `STOP_TIMEOUT` (10 s), then says so (`WorldBusy`) rather than starting a second
server on the same save; one never told to stop says so at once.

Leaving a world never blocks a frame (`client/src/network/leave.rs`). Save and quit to title
triggers `LeaveGame`: `Exit` is sent to the local server at once, `ExitSent` records it so that
the end of the session does not send it again, and `Leaving` keeps the game running behind the
pause menu's "Saving..." until the server has saved and stopped, or for `STOP_TIMEOUT`, when the
title opens anyway and the server finishes in the background. Quitting saves a world first: the
window's close button and the main menu's Quit trigger `QuitRequested` (`ui/quit.rs`), and with
a world being played or still starting, a card says the world is being saved, the world is left
as by `LeaveGame` (a world still starting is cancelled, then told to stop once it accepts the
connection), and the app exits once its server stopped, or after `STOP_TIMEOUT`. A second close
quits at once. "Save now" knows when the world is written from a `SaveCounter`
(`shared/src/lib.rs`), counters of the saves written and failed that the embedded server bumps
and the client of the same process reads: nothing goes over the network, so the protocol is
unchanged, and a dedicated server's saves are not counted.

## Prediction and reconciliation

The player simulation in `shared/src/players` runs on both sides, and both must get the same
result from the same input.

1. Each rendered frame, the client gathers the inputs of the frame in a `PlayerFrameInput`,
   applies it to its own copy of the player and of the blocks, and records the movement state
   it predicts.
2. Each frame, once simulated, the client uploads its new inputs on an unreliable channel,
   with the last ones the server has not acknowledged (`INPUT_REDUNDANCY`): a lost packet is
   made up by the next ones.
3. The server applies each input once, by its number (`PlayerFrameInput::seq`), to its own
   state, which is the truth, and sends the client at each tick a `PlayerSnapshot` holding the
   state reached and the number of the last input it processed; the inventory comes only when
   it changes (`OwnInventory`).
4. The client compares that state with what it predicted for that input. If they differ, it
   takes the server's state and replays the inputs the server has not processed yet
   (`client/src/player/update.rs`).

What this asks of code added to the simulation (`simulate_player_movement` and what it calls):

- **The same numbers on both sides.** Only arithmetic and `sqrt`: no `exp`, `powf`, `sin`,
  `cos`, `atan2` or any other function whose last bits may differ between machines, or the
  client is rolled back for nothing. A drag is linear (`swim`), an angle comes from the look
  vector's components (the elytra's glide), and a curve is tabulated or polynomial.
- **Everything it carries over is in `MovementState`** (`shared/src/players/data.rs`), which
  the server sends with each acknowledgement. A new field there is part of the protocol
  (`PROTOCOL_ID`), and the client resumes its prediction from it.
- **A decision of the server that the simulation must know** (a world rule, a mod's ban, the
  game mode) is copied by the server into the `Player` and carried in `MovementState`, never
  read from the server's resources by the simulation: `WorldRules::gliding` becomes
  `Player::gliding_forbidden` in `server/src/world/simulation.rs`, and the client predicts it
  from the last acknowledgement.
- **A press, not a held key**, starts a one-shot move (a jump that opens the elytra): the inputs
  carry the keys held, so the client sends an action of its own on the frame the key goes down
  (`NetworkAction::Glide`).
- Its tests sit beside it in `movement.rs`, at several frame lengths (8 to 100 ms), since the
  client and the server do not step by the same `delta`.

Blocks follow the same idea: the client applies its own clicks at once, and the server sends
`BlockUpdates` for every block that changed, at every real-time tick. The input whose prediction changed a block names
its cell (`PlayerFrameInput::predicted_block`), and the server restates that cell once it
simulated the input, whatever it did there, so that a refused edit is corrected. The updates
carry the last input of the player the server simulated (`BlockUpdates::ack_input_seq`): the
client's `BlockPredictionLedger` (`client/src/world/prediction.rs`) holds an update of a cell
it predicted an edit in until the updates acknowledge that edit, then applies the server's
word, so that no block of its own flickers back and no ghost block outlives a round trip. A
settled cell that touches the player replays its movement. Until the server acknowledges an
input, the client also replays on each inventory of the server what that input's prediction
used up (`shared/src/players/consumption.rs`), and its wait between two placements follows the
server's (`OwnMotion::place_wait_ms`). The cracks of the blocks being mined are not part of the
blocks but an overlay of the chunks (`shared/src/world/mining.rs`), sent on their own
(`BlockCracks`, tagged with the miner) and mended by the server (`server/src/world/cracks.rs`):
a hit changes no block, and a client draws its own player's cracks as it predicts them. The
flow of the liquids is not predicted: the client only receives the cells it changes. The
lag compensation of the blows, the arrows and the fireballs is in `server/src/mob/rewind.rs`
(`WorldHistory`); the whole netcode is summed up in `docs/rfcs/netcode-v2.md`
("Final architecture").

The portals are placed with the portal gun (`ItemId::PortalGun`): held in the selected slot,
it shoots its owner's blue portal on a left click and the orange one on a right click, once
per press (`Player::portal_triggers_held`), up to `PORTAL_GUN_REACH` (32) blocks, and then
neither mines nor places blocks (`shared/src/players/blocks.rs`); a right click on a
container shoots too, where it would open it. It aims as any item but the empty bucket (`aim`),
through water sources, and further: its ray goes 36 blocks (`raycast_far`), every other item's
20, and only a block that collides stops it, so that it shoots through the vines, the flora and
the torches that may stand in front of a portal. The portal goes on the face aimed at, a wall, a floor or a ceiling, its long side up on a
wall and, on a floor or a ceiling, away from the shooter along the horizontal axis the shot
goes most along (`opening_up`), on the placement of the six holding the aimed cell nearest to the
point hit that fits: its wall cells solid full blocks (a furnace or a chest is one), its
front free of anything that collides (water, a vine or a fern does not; a cocoa pod, a furnace
or a chest does), no portal of another colour or player on those cells but on their opposite face, a
pair through a wall one block thick (`fit_portal`, `shared/src/world/portal.rs`). Placing a colour again moves it. The client predicts a shot like
a block, and the server's `PortalUpdates`, every portal of the world, replace its portals: the
server sends them to everyone in the tick they changed, and to a player when it joins. A
refused shot makes the server send them again, which corrects a wrong prediction. A player's
portals go when it leaves, and a portal goes when, after the block changes of a tick, its wall
or front no longer fits (`server/src/world/portals.rs`). Portals are not saved.
Every shot, placed or refused, is a `PortalShot`: from the origin of the aim ray to where it
meets the aimed face (or `PORTAL_GUN_REACH` along it when nothing is aimed at), its colour and
whether it placed the portal; the aim stops at the wall behind a portal, so a shot never goes
through one. The server keeps those of a tick (`ServerWorldMap::portal_shots`) and sends each to
every player but its shooter, who predicted it, as `ServerToClientMessage::PortalShot`, before
the `PortalUpdates` of the same tick on the same ordered channel. Its start is the camera of
the input, which comes from the network: the server tells of a shot only if its ends are numbers
and it starts within `SHOT_START_TOLERANCE` (2 blocks) of the shooter's eyes before the input
(`is_believable`), and a client flies no bolt for a shot whose ends are not numbers, nor any for
longer than `MAX_FLIGHT_TIME`.

Players go through the open portals in the movement simulation, which both sides run, so the
server decides and the client predicts (`shared/src/players/movement.rs`). When the centre of a
player goes, over one input, from in front of an open portal to behind it, through the opening
(`Portals::crossed`), its position, velocity and camera go through `Portals::through`. The
centre comes out within the twin's opening shrunk by the box's half extents, so that a box
falling out of a floor portal into a wall portal fits it, and no deeper in front of the twin
than half a block (`MAX_EXIT_DEPTH`, a player's longest step) nor than keeps the box within the
block in front, which a portal keeps clear: the rest of a fast move is dropped, never put inside
a block; the camera keeps where it looks, set
upright (`Look::upright`: no roll, the pitch clamped to `MAX_PITCH_DEGREES`), and the simulation
reports that look (`MovementOutcome::turned`). The client sets its camera to it when it predicts
a frame, never when it replays inputs after a correction, and its next inputs carry the turned
camera. A player keeps a horizontal velocity in the air, which only a portal gives it (falling
into a floor portal shoots it out of a wall as fast), blocked per axis by blocks, dropped when
it lands, flies or swims. Players, mobs and items fall no faster than `TERMINAL_VELOCITY` (73.5
blocks/s, what an item's drag tends to), so a fall between a floor and a ceiling portal settles
at that speed rather than growing for ever. While the centre of a player is in front of an open portal's opening,
shrunk by half its width, that portal's wall cells do not collide with it
(`Portals::passable_cells`, `check_player_collision`), so that it walks into the wall up to the
plane, or falls into a floor portal it stands on; the vertical step that takes its centre into
such a portal is made whatever lies behind the wall cells, and ends the input's fall. In front means at most a millimetre behind the plane (`PORTAL_SLACK`), so that no
rounding leaves a player that came out of a portal behind it, in its wall. A player left inside
blocks, as in the wall of a portal that closed or moved, may make the moves that reach no new
block and go no deeper into those it is in, so that it walks back out.

Mobs and dropped items go through the portals by the same rule, on the server, which simulates
them: `Portals` holds it for any entity, with its own box (`passable_cells`, `goes_into`, the
move into a portal made whatever lies behind its wall, and `pass`, the transform and the exit
point), and players, items (`step_dropped_item`) and mobs (`server/src/mob/behavior.rs`) call
it. An item's half-width is half its size, a mob's half the larger of its width and depth. An
entity that passes comes out with its velocity turned; a mob's body faces where it faced,
turned upright as a camera's look, and the spot it walks to goes through too, so it walks on
(through a floor and a wall it stops walking instead). A mob going faster than it goes by
itself, which only a portal does, flies by its velocity until it lands.
Out of a floor portal, gravity brings an entity back to it: one that comes out too slowly to
rise `REST_CLEARANCE` (half a block) clear of the portal rests on it (`Passage::resting`, which
players keep in `MovementState::portal_rest`, mobs and items in their own `portal_rest`, never
saved). That portal does not take it back, and its cells collide with it once its box is out
of them, so that it lands on it; one too slow to lift its box out of them is given just the
speed to. The portal takes it again once it has left its front or risen above the clearance,
as by a jump, or once it or its twin was shot again or went, as it may now lead elsewhere: the
rest keeps both portals as they were (`PortalRest`, `Portals::still_resting`). So an entity
resting on a floor portal whose twin is a floor too goes through once and stands on the twin,
rather than back and forth for ever; one that falls in from higher bounces from one to the
other as before. The rule holds for every pair whose exit is a floor: a player walking into a
wall portal whose twin is a floor comes up and stands on it. An item, whose gravity comes before
its move and its drag after, rises a little less high than it is lifted for: the cells of the
portal it rests on collide with it once it no longer rises, and it goes up out of them onto it.
Each counts the portals it went through (`DroppedItem::passes`, `ServerMob::passes`, sent with
it): a client that sees the count change puts the entity where it is told at once, instead of
easing it across the gap. Items are sent by the chunks a client has, those around the twins
included, and mobs within their view or in those chunks (`MobView`): what walks or falls to a far
twin stays known to a client that sees it there.

The contents of a chest live in the `ChunkMap`, at its position (`shared/src/world/container.rs`):
the server holds those of every chest, a client only those of the chest its player has open,
which the server sends with each `PlayerUpdate`. While a chest is open, its 27 stacks are lent
to the inventory as slots 45 to 71 for the length of one `InventoryAction`, so that a click on
them is a click on any slot (`shared/src/players/inventory.rs`). The item browser's actions are
inventory actions too: `TakeFromCatalog` and `DestroyFloating`, which `apply_inventory_action`
refuses unless its `creative` argument says the player is in Creative
(`simulate_inventory_actions` reads it from `Player::game_mode`, which the client's player follows
from the server, so that the prediction refuses what the server refuses), and
`FillCraftingGrid`, in both modes, which puts the grid back into the inventory and moves the
ingredients of a recipe into it, all or nothing. The client inserts the contents
the server sent before replaying its unacknowledged actions on them, as it does for the
inventory. A broken chest drops what it held on the ground with itself.

`simulate_inventory_actions` returns an `InventoryActionOutcome` for each action it applied: the
action, the floating stack before and after it, its result (`Ok` or the `InventoryRefusal`),
the stack it threw and the item it crafted. The server and the client's replays ignore it; only
the client's live prediction reports it, once, as `InventoryActionPredicted`, from which the
audio plays the pick, place and craft sounds and the item browser fills its Recent row. A
refusal goes through one door, the `ActionRefused` message of `ui/widgets/slot.rs`, whatever
made the action (`report_refused_actions` for a predicted one, the item browser for a refused
Ctrl+click): the audio plays the refused thud, and its slot shakes (`RefusalShake`). A refusal
of a slot already shaking shows nothing more, so that a burst of refusals shakes and thuds once.

What a player throws out of its inventory (Q, a click outside the panel with a held stack, or a
stack picked up from a cell and released outside the panel) comes back to the server in
`ActionsOutcome::thrown`, beside `dropped`, what it had no room for: `throw_from_player`
throws it faster, out of the player's reach, and it cannot be picked up for 40 ticks
(`THROWN_PICKUP_DELAY_TICKS`, 2 s, as in Minecraft) where an overflow waits 10. The delay is
not saved: a loaded item takes the shorter one.

The recipes, the smelting, the fuels and the families of items are content: written in
`assets/content/rustcraft/` (`crafting.ron`, `palette.ron`, `palette_dyes.ron`, `recipes.ron`, tried
in the order of the files), read into `Content::crafting` (`shared/src/content/recipes.rs`)
and reloaded with the rest of the content, so a recipe edited there applies after `/reload`.
The palette of the builder (the woods, the rocks, the colours) is written as families, once for
each member of a list (`shared/src/content/families.rs`): a new wood is a word in the list of
the woods, and its textures (nothing else: the recipe of its planks is the family's, and a recipe a
file writes out the same, as the five older woods in `crafting.ron`, keeps its place); a block the
families make otherwise is written out, as the oak door `door`, whose aliases (`oak_door`) the
family meets.
A recipe cell is an `Ingredient` (`shared/src/world/crafting.rs`): an item, or a family,
`ItemTag` (`#planks` in the files), whose members any one of fills it (`ItemTag::Planks`: every
planks item), so that a recipe of planks is written once and its species mix in the grid. Every fill of the grid has a
single entry point, `plan_grid_fill` (`shared/src/players/inventory.rs`): on a copy of the
inventory, it puts the grid back and plans the rounds and the item of each cell, a single
species of a family whenever one is enough, and which cells one round leaves without their
ingredient. `FillCraftingGrid` applies it, and the client's Ctrl+click on the item browser and
the ghost of a recipe over the grid (`ui/hud/inventory/ghost.rs`) call it too, so that they
agree with the server.

A furnace (`shared/src/world/furnace.rs`) holds an input, a fuel and an output stack, and how
long its fuel still burns and its input has cooked; `Furnace::tick` applies Minecraft's rules
to it, from the content's tables `smelting_result` and `fuel_ticks`, which the dialog and the item
browser read too. The `ChunkMap` keeps the chests' contents and the furnaces in one generic
store, `Held<T>`, by position, with the positions whose value changed. An open furnace
works as an open chest: its three stacks are lent to the inventory as slots 72 to 74 for the
length of an action, and the server sends what it holds with each `PlayerUpdateEvent`
(`open_furnace`), to its player only, 20 times a second, which the dialog draws its flame and
its arrow from. Only the server ticks the furnaces; the client predicts the clicks on their
slots, never the smelting. A lit furnace is a block of its own, `LitFurnace`, which the server
swaps with `Furnace` as it lights and goes out, so that the clients learn it from the block
updates and light it from `light_emission`.

A bucket is predicted like a placed block (`fill_bucket` and `pour_liquid` in
`shared/src/players/blocks.rs`). An empty bucket aims with `raycast_to_source`, which also
stops at the sources of water and lava, every other item through them (`aim`, which the client
outlines the aimed block with). Filled, it takes the source away; a water or lava bucket pours a
source against the aimed face, which the flow of the server then spreads. A full bucket filled
from a stack with no room left in the inventory is returned to the server in
`ActionsOutcome::dropped`, and dropped ahead of its player. A lava bucket burnt in a furnace
leaves its bucket in the fuel slot (`fuel_remains`).

A tool (`ItemId::tool`, `shared/src/world/items.rs`) stacks to one, and its stack carries its
wear in its `ItemType::Tool`, so that the wear follows it into the cursor, a chest or the
ground. Held in the selected hotbar slot, a tool made for the aimed block
(`BlockId::is_mined_faster_by`) counts each mining hit as its speed, and each block it breaks
wears it, until it breaks itself (`shared/src/players/blocks.rs`). The tier of a tool
(`ToolTier`: wood, stone, iron, diamond, gold) gives its speed, its durability and its mining
level. A block that needs a tool (`BlockId::get_required_tool`: a kind and a mining level),
like iron ore and a stone pickaxe, still breaks without it or with a lower tier, but its
`BrokenBlock` is not `harvested` (`BlockId::is_harvested_by`), and the server drops none of its
items. The client predicts
the wear like any change of the inventory.

The stance of a player is part of the `MovementState` both sides carry over
(`shared/src/players/movement.rs`): sprinting starts with `NetworkAction::Sprint` while moving
forward and lasts until the player stops going forward or sneaks, sneaking is the sneak key on
foot, and a sprint in a liquid is a swim, which goes where the camera looks. A sneaking player on
the ground refuses a step after which nothing would be under its box. The vertical move is cut
into steps of at most half a block, and a player that runs into a block is put against it: on
top when it falls, which lands it, right under when it rises, which does not. The blocks fallen
since the player last stood, swam or flew are carried over too, and `simulate_player_movement`
returns them when it lands.

The game mode (`shared/src/players/game_mode.rs`), the health and the cause of a death are the
server's: they are saved with the player, sent in every `PlayerUpdate`, and the client takes
them as they come, before it checks its prediction. The simulation reads the mode, which keeps
a survival player from flying, but changes neither: the server hurts a player that landed
(`fall_damage`, one point per block beyond 3) or fell below `fall_limit` of the floor of its
world (`ChunkMap::floor`), in survival only, and
runs each player's metabolism every `REGENERATION_TICKS` (`metabolism_system`). Every hurt
goes through `Player::hurt(amount, DamageSource)`, which ignores a hit within
`INVULNERABILITY_TICKS` of the last one (the void and starvation pierce it) and turns the source
into the `DeathCause`, a deadly fall within `THROWN_OFF_TICKS` of a mob's hit being that mob's.
`Player::knock_back` sets a horizontal velocity, which the movement simulation carries and brakes:
being part of the `MovementState`, it reaches the client through the reconciliation. The client
sees its health drop and answers with a red vignette, a camera tilt, the hurt sound and blinking
hearts (`player/hurt.rs`). The air (`players/air.rs`) is the server's too, sent in every
`PlayerUpdate` but not saved: `breathe_system` takes a tick of it each tick the eyes
(`Player::eye_position`, where the client's camera is) are under the surface of a liquid
(`eye_in_liquid`, which the underwater fog reads as well), and with none left the player drowns,
2 damage every 20 ticks. The client draws it as bubbles over the right of the hotbar
(`ui/hud/air.rs`) while it is not full. Fire (`players/fire.rs`) works alike: `burn_system`
sets a player whose body touches a fire block burning for 80 ticks (`burning_ticks`, not saved),
1 damage every 20 ticks, until water around the body or rain on the head under the open sky puts
it out; the client draws flames over the bottom of the screen meanwhile (`ui/hud/burning.rs`).
Lava first (`bathe_in_lava`): a body in it burns for 300 ticks, which nothing puts out while it
stays there, and takes 4 damage every 10 ticks; it moves at 0.3 of its speed, and its eyes in
lava see an orange fog two blocks deep (`eye_liquid`).
Hunger (`players/hunger.rs`): `food` (0 to 20), `saturation` and `exhaustion` are saved with the
player, and only the food is sent. The efforts add to the exhaustion on the server only: the
movement simulation measures a sprint, a swim and a jump in `MovementOutcome.exhaustion`,
`simulate_player_actions` adds the broken blocks, and the server's input loop hands the sum to
`Player::exhaust`, as the blows (`mob/combat.rs`), the hits taken (`Player::hurt`) and the
health regenerated do; the client's prediction drops it. Every 4 of exhaustion take a point of
saturation, or of food once the saturation is gone. The metabolism (`Player::metabolise`) gives a
point of health back from 18 food, and starves a player with none. `Player::may_sprint` (more
than 6 food, or creative) is read by the movement simulation on both sides, the client with the
food of the last update. Eating (`players/blocks.rs`, `ItemId::food_value`) gives food and
saturation, refused at full food. The client draws drumsticks over the right of the hotbar
(`ui/hud/food.rs`), the bubbles above them.
A dead
player is not simulated: the server acknowledges its inputs without applying them, and the client
neither predicts nor sends any, and shows the death screen (`ui/menus/death.rs`) until the
server, asked by `Respawn`, brings the player back. Players spawn and respawn at
`ServerWorldMap::spawn`, computed once from the seed and the world type (`world/generation.rs`,
`spawn_position`): on the column nearest x = 0, z = 0, among one every 4 blocks, that stands deep
inside a biome that is not cold, wet or high, in a clearing where nothing grows. `/gamemode`
changes the mode of its author. `/locate biome <biome>` searches the nearest column of a biome
on the generation pool, and answers once it is found (`world/locate.rs`); `/locate village` the
nearest village, and `/locate ruin|crypt|sanctuary|temple|fortress|sunken_city` the nearest
dungeon or great structure (within 4096 blocks), the same way. A place
the game does not know goes to the mod that registered it (`Mods::locate`), which answers at
once, worded as the game (`commands::mod_place_answer`).

## One server tick

The server runs at 20 ticks per second. Its loop turns every 4 ms (`LOOP_PERIOD`): the
transport sends and receives on every turn, so that the round trips of a connection do not
each wait for a tick, and the tick, the systems of `FixedUpdate`, runs on the turns its time
has come. A request to join brings the next tick forward to the turn it arrives on
(`take_join_requests_system`), so that the player gets its chunks at once. `ServerSet`
(`server/src/network/dispatcher.rs`) orders the systems of the tick:

1. **Receive**: connection events, then the messages of each client, one handler per kind of
   message (`network/handlers.rs`). A client that is not authenticated may only ask to be.
   A chat message that starts with `/` is a command (`network/commands.rs`): the server runs
   it and answers its author alone. Their syntax is in `shared/src/commands.rs`, which the
   client completes them from. On a dedicated server every command but `/list` is an
   operator's (`commands::refusal`), the mods' included; a solo player is always an operator.
   A line the game does not parse goes to the mod that registered its first word
   (`Mods::run_command`).
   `Permissions` (`network/permissions.rs`) holds the operators, the bans and the whitelist,
   read from `ops.ron`, `banned.ron` and `whitelist.ron` of the game folder when the server
   starts (a list it cannot read stops it, rather than forget its bans) and written atomically
   at each change; a solo world keeps them in memory only. `/op`, `/deop`, `/kick`, `/ban`,
   `/pardon` and `/whitelist` are run by `Permissions::apply`. The authentication refuses a
   banned player, and one off the whitelist while it is on (not an operator). A refused,
   kicked or banned client is sent `Dismissed` with its reason, on the authentication channel,
   and disconnected `DISMISS_DELAY` (500 ms) later (`Dismissals`), so that the message arrives
   first: the client ends its session on it, with the reason on the error card. Until then the
   server ignores what it sends. A name is taken, banned or an operator's whatever its case.
   In hub mode the lists hold `Entry`s, an account (`id`, `name`) or a name alone, and a
   player is compared by account when the entry has one; `Permissions::identify` rewrites a
   name entry with the account and the name of the player it matches when it joins. The
   account of a name given to `/op`, `/ban`, `/pardon`, `/whitelist` (`name_to_resolve`: not
   a name that a list to remove from holds) is the one of the player online, or comes from
   `GET /v1/profiles?name=` in a thread (`network/profiles.rs`, `ProfileLookups`, polled by
   `finish_lookups_system`, which runs the command and answers its author); `--op` asks it
   at start (`hub::resolve_names`). Tests replace the question with `set_profile_lookup`.
   A hosted world (`--realm`, `init_hosted`) has `Permissions::hosted`: the members of
   `GET /v1/realms/{id}/config` (`hub::watch_realm`, read at start and every minute by a thread
   that sends `RealmEvent`s) as the whitelist, its operator members and its owner as the
   operators, nothing read from or written to files, and `Permissions::refuses` answers the
   commands that change the lists. `realm_system` applies each new config, dismisses the
   players it no longer lets in and, on `Gone` (401 or 404), saves and exits.
   `ServerWorldMap::accounts` gives the files of the players their account for name.
   Joining starts with a challenge: as soon as a client connects, `send_challenges_system`
   (`network/join.rs`, in `PreUpdate`) sends it `AuthChallenge`, a nonce of its own, the
   server's key and the hub of a server in hub mode, and the client answers with its
   `AuthRegisterRequest`. A client that has not joined 5 s after connecting (`AuthTimeout`) is
   dismissed, in every mode. In hub mode (`ServerAuth::Hub`, `--auth hub`) the request carries
   a `JoinProof`: the certificate of the hub, the address the player dialed (normalized,
   `normalize_address`) and the signature of the device over the nonce, the server key
   (`server_key.ron`, hub mode only) and that address. `check_proof` verifies the certificate
   against the hub keys read at start (`hub.rs`, cached in `hub_keys.ron`) and its `hub`
   against the hub's URL, refuses those revoked (`/v1/revoked`, read every hour by a thread,
   every 5 minutes after a failure; `dismiss_revoked_players_system` dismisses the players
   online whose certificate is revoked since), a proof made for an address not among the
   server's `--public-address` (a server relaying the challenge of another), and the client
   whose announced id is not the account's (`identity::player_id`), each with its reason. The
   player then takes the name of its certificate, and only one connection per account is let
   in. In offline mode the proof is ignored; a solo world is always offline.
2. **Simulate**: the inputs are applied to the world. Chunks are loaded within the reach of
   the players (`ChunkReach`, see the broadcast: their render distance, then around the twins
   of the portals they see) before the inputs, in the background (`ChunkLoader`): a tick
   inserts the chunks made since the last one and asks for the missing ones, nearest first,
   at most `CHUNKS_IN_FLIGHT` (8192) at once, which the server's own pool, of up to 16
   threads (`world/pool.rs`), reads or generates between the ticks. A chunk next to an input
   is made at once, on the tick. The generator computes the columns of the terrain once per
   column of chunks (`ColumnsCache`) and samples the noises of the caves on a coarse grid it
   interpolates (`world/caves.rs`). While no player changes chunk and no portal changes, the
   chunks around them are not looked at again (`LoadedAround`). A chunk is read from its file in
   the world's folder the first time a player needs it, else generated: opening a world reads
   no chunk. Then every furnace of the loaded chunks ticks once (`world/furnaces.rs`), one in a
   chunk that is not loaded waiting, as in Minecraft; a burning furnace keeps its chunk to be
   saved. Then the blocks get their ticks (`world/ticks.rs`, the one system of the blocks that
   change by themselves): 4 random cells of each loaded chunk within `SIMULATION_DISTANCE`
   (4 chunks) of a player (`chunks_near_players`), but the chunks of air, get a random tick,
   what the shared rules make of them (`shared/src/world/ticks.rs`, `random_tick`): crops step
   up a stage one tick in 4, in 2 when the rain falls on them or water lies within 4 blocks of
   their tilled soil, berries ripen, the rain fills the cisterns and puts the campfires out
   (`shared/src/world/growth.rs`), and a sapling grows into the tree the server's generator
   shapes; fires get theirs on their own schedule instead, every 30 to 40 ticks, at
   most 64 a tick (`shared/src/world/fire.rs`: they age, spread to and burn what is flammable,
   and go out in the rain or without support); lava may set fire to the air by a flammable
   block near it (`shared/src/world/lava.rs`). Then the liquids flow (`world/flow.rs`): every
   5 ticks for water and 30 for lava (`Liquid::ticks_per_step`), the cells next to a block that
   changed take the level their neighbours give them, lava 2 levels down a cell so that it
   reaches 3 cells, and lava touched by water hardens into obsidian (a source) or cobblestone
   (`shared/src/world/liquid.rs`). A generated chunk changes no cell, so the lava lakes that
   fill the caves up to y = 10 (`LAVA_LEVEL`) are not scheduled until something touches them.
   Then the weather counts down (`world/weather.rs`): a clear
   spell of 10 to 100 minutes is followed by rain (2 in 3) or a thunderstorm (1 in 3) of 5 to
   15 minutes, then by a clear spell again (`shared/src/world/weather.rs`), and `/weather`
   sets one for a spell of the same length. A change is sent to the authenticated clients
   (`WeatherSet`), and the answer to the authentication carries the weather of the moment.
   During a thunderstorm a strike falls every 3 to 15 seconds, on the top block of a column
   16 to 160 blocks from a player drawn at random, and is sent with a seed that shapes its
   bolt (`LightningStrike`) to the clients within 1,500 blocks of it (`LIGHTNING_REACH`),
   beyond which it is neither seen nor heard; a column whose top is not loaded gets none.
   Last, the portals whose wall or front changed and no longer fits go.
3. **Broadcast**: block changes, new chunks and mobs are sent to each client, and the
   shots of the portal gun to the other players, then the portals when they changed.

   Each client gets the chunks within the render distance of its own player along x and z,
   and within at most `MAX_VERTICAL_RENDER_DISTANCE` (8) of it along y, as the ground lies
   within a few chunks of height (`within_render_distance`): nearest first
   (`render_distance_offsets`) and at most 1024 per tick, not counting the chunks of one kind
   of cell, in messages of 32 chunks encoded in parallel. The mobs are sent within a view of
   their own (`MobView`), whatever the render distance: within `MOB_VIEW_DISTANCE` (12) chunks
   of the centre of the player's chunk along x and z, or the render distance when smaller, and
   above and below as far as the client's chunks reach, so that the deep shaft of a pack keeps
   its mobs below the player; and in the chunks around the twin of a portal it sees, at most
   as far from the twin. A large render distance thus costs chunks, not the thousands of
   animals they hold. A mob is sent whole when it comes within the view, and again when its
   look changes, what the client draws of it but where it is (`look_of`: its action, damage,
   wool, saddle, lead, owner, age, love, portal passes and so on); one that only moved is sent
   its motion. The states go in `MobStates`, 32 mobs to a message, on the reliable channel, at
   most `MAX_NEW_MOBS_PER_TICK` (256) mobs come into view a tick, the nearest first, so that a
   join by thousands of mobs spreads over a few ticks; the chest on a donkey's back is sent
   empty, its contents going to the player who opens it. The motions, the position in 1/256
   of a block and the rotation in 32 bits (`MobMotions`, 32 bytes a mob, 34 to a message of
   one packet), go on the unreliable channel of the motions, which renet gives the bandwidth
   of an update first: an unreliable message beyond it would be dropped, not kept. At most
   `MAX_MOTIONS_PER_TICK` (1,088, some 35 KiB) a tick, those owed longest first, then the
   nearest; the last motion of a mob that stopped is sent once more. Each message carries the
   number of the server's broadcast (not its clock, which `/time set` moves back): a client drops a motion older than what it holds of the mob, and one of a
   mob it does not hold. `MobOutOfView` takes a mob back once it is `MOB_VIEW_MARGIN` (1) chunk
   beyond the view, so that one on the border is not sent over and over, and `MobRemoved` when
   it leaves the world, which a client alone ends with its effects, a float's reel or a
   potion's burst (`sent_mobs` holds what each client was sent, and the look it was sent).
   The player chooses it, from 1 to `MAX_CHUNK_RENDER_DISTANCE_RADIUS` (64), in the Video
   tab of the settings or with the O and P keys (`RenderDistance`, saved in `video.ron`): the
   authentication request carries it and `SetRenderDistance` changes it. The answer to the
   authentication carries the server's maximum (`ServerRenderDistanceLimit`), which the Video
   tab names in game when it is below the choice; a world of Singleplayer grants 64. The server keeps it between
   `MIN_RENDER_DISTANCE` (1) and its `--max-render-distance` (`DEFAULT_MAX_RENDER_DISTANCE`,
   64), in `RenderDistances`. `sent_chunks` records what each client has. A chunk more than
   the render distance plus `UNLOAD_MARGIN` away is unloaded, after a move as after a lowered
   render distance: the server forgets it sent it and tells the client in a
   `ChunkUnloads`, which removes it and despawns its meshes. A chunk of the margin is kept but
   never sent first, so that walking to and fro across a chunk border neither unloads nor
   sends anything. The server decides, as the client's predicted position runs ahead of the
   server's: a client that unloaded on its own could drop a chunk the server believes sent,
   and never get it back. `ChunkUnloads`, `BlockUpdates` and `WorldUpdate` share one ordered
   channel and go in that order, so that no update is sent for a chunk being unloaded.

   A client also gets the chunks within `PORTAL_VIEW_RADIUS` (4) of the twin of every open
   portal within its render distance, which the portal shows, after its own: one rule in
   `shared/src/world/reach.rs` (`ChunkReach`) says what a client is sent and keeps, and the
   server unloads, loads and forgets chunks by it. The chunk of a portal is that of the cells
   it opens onto. They take at most a quarter of the 1024 chunks of a tick, the player's own
   the rest, so that neither starves, and come after the player's own on the wire. With the
   margin, they are kept while the portal is within the render distance plus the margin, and
   unloaded once it is beyond, closed or moved: the reach, portals included, is the key of
   `SentChunks::progress`. A portal the player approaches has the twin's whole render distance
   sent instead (`TwinArea`), so that after crossing the player stands in chunks it already
   holds: about 4 900 chunks at a render distance of 8, 700 KiB over 7 broadcasts. A portal is
   approached 2 s before the player can reach it (`approach_radius`, from the speed of its
   stance, or its velocity past 12 blocks a second, which a jump never reaches): within 2
   chunks on foot, 6 in a flying sprint, 8 at most. With no portal within 8 chunks the
   approach is always 2, so that it never changes the reach, which keys what is walked again.
   The areas
   approached add at most `MAX_APPROACHED_EXTRA_CHUNKS` (10 625, a render distance of 12)
   chunks together to the player's own, the nearest portal first: past a render distance of 12
   an area keeps as many shells as fit, rounded down to a multiple of 4 so that moving near a
   twin seldom changes it (`CAPPED_RADIUS_STEP`), and kept a step wider, so that a step back
   across a chunk border unloads none of it; the client's fog follows what it holds.
   The chunks of an area go by shells, nearest the
   twin first and those behind its plane after (`twin_area_offsets`), merged across the areas
   (`ChunkReach::portal_chunks`, kept by `SentChunks::portal_progress` while the portals do not
   change, so that a broadcast goes on from where the last stopped); left past the widest
   approach (8) and the margin, the area shrinks back to the view radius, so that releasing a
   sprint or landing unloads nothing. The sorted offsets are kept for the 16 (radius, facing)
   last used (`twin_area_offsets`). A reach holds only the open portals within its render
   distance plus the widest margin it is asked about (`MAX_REACH_MARGIN`), so that a pair
   opened far off leaves every reach, and what it keys, as it was. The loader lists those
   chunks once per reach too (`LoadedAround::behind_portals`), each tested only against the
   reaches near its twins: 1.1 ms for 8 players each by a portal at a render distance of 8,
   each time one comes into another chunk (`bench_portal_players`).
4. **Save**: on request or every 60 seconds, the metadata, the players and the changed chunks
   are handed to the writer thread. A generated chunk is saved too, but not one of a single
   kind of cell, which is generated again at once. Then, every 5 seconds, the chunks more than
   `KEPT_MARGIN` beyond the reach of every player (`ChunkReach::kept`) are forgotten
   (`world/unload.rs`), but those
   not saved yet, and none while the writer has saves to write: their file could be read back
   before it is written. A mob over chunks that are not loaded stays where it is.

The animals of a chunk are decided with it (`WorldGenerator::chunk_animals`): each column of
chunks may hold a herd (`world/generation/animals.rs`), decided by its position and the biome of
its centre, which belongs to the chunk holding the surface there, and the seas their shoals, the
deep caves their creatures, the villages their villagers and pens. They are born on approach
(`mob/birth.rs`), not with the chunk, which a render distance of 64 generates a kilometre away:
a generated chunk that has some is noted unborn (`ServerWorldMap::unborn`, saved in `world.ron`
as `unborn`) and saved, even when it is a single kind of cell, and its animals are born, from the
seed and its position as the generator puts them, once a player comes within
`MOB_BIRTH_DISTANCE` (13) chunks of it along x and z, or it lies in the area of a twin a player
sees through a portal (as far at most). That is the distance a client forgets a mob at
(`MOB_VIEW_DISTANCE` and its margin): they are born out of the client's view and walk into it
like the others. They are worked out at the end of `handle_player_inputs_system`, against the
columns around the players only when one moved to another chunk (or the twins changed), else
against the chunks noted since. A chunk is born once: it leaves the set, and a chunk read from
its file is never noted. A world saved before format version 9 has the animals of every chunk
it saved already. A spawn egg used on a block brings its mob there too (`place_block`).

The animals breed (`mob/breeding.rs`). A right click on an animal with its food in hand
(`MobKind::eats`: rye, carrots, potatoes, berries or meat by kind) feeds it, one item every
half second the button is held, rather than the player eating it (`combat::interact`). A fed
adult wants a mate for 30 s (`ServerMob::in_love`); `breed`, after the moves, walks two that
want one within 8 blocks to each other and, once 1.5 blocks apart, adds a young one between
them (`ServerMob::young`, half the size, `growing` for 10 minutes, then `grow_up`), and the
parents wait 5 minutes before they breed again. A young one fed grows up a tenth of its time
sooner, is not shorn and leaves no loot. A wolf or a cat fed its meat is tamed one time in
three (`TAME_CHANCE`): its `owner` is the player's name, as the ids change with each
connection. A tamed one runs to its owner farther than 6 blocks until 2.5 away, is brought to
its feet beyond 24 (`behavior::follow_owner`), and only tamed ones of the same owner breed,
their young belonging to them. The client draws a young one smaller (`MobModel`) and lets
hearts rise over one that wants a mate, and burst over one as it is tamed (`mob/hearts.rs`).

The villages (`world/generation/village/`) are built where `WorldGenSettings::villages` is set,
which a new world has and a world saved before them has not. The world is cut into regions of
512 blocks, each holding at most one village, whose centre is drawn from the seed and the
region and kept where its biome has a `VillageStyle`, deep inside it, on dry, rather flat land
(`placement.rs`). Its plan, a square around a well, streets and buildings along them, is laid
out from the seed and `TerrainNoises` alone (`layout.rs`, the buildings in `pieces.rs`), cached
by region in the `WorldGenerator`, and each chunk it touches places the blocks of the plan that
fall in it after the terrain and the plants: a village is the same whichever of its chunks is
generated first. Nothing grows on its columns (`Column::village`), and the caves stay under
them. The chests and barrels of a generated chunk come filled (`loot.rs`), and the animals of
its pens are born as a player comes near, like the herds.

The dungeons (`world/generation/dungeon/`) are built likewise where `WorldGenSettings::dungeons`
is set: a ruin with a cellar on flat land, a crypt off a cave (y 20 to 50), a sanctuary off a
cave by the lava (y 9 to 17), at most one of each per region of 256 blocks. `placement.rs` draws
a few places in the region and keeps the first that suits: a ruin reads the terrain and keeps
away from the village; the others carve one chunk (`Caves::carve`) and put their door in a
wall of the cave. `blueprints.rs` holds the layers of each, `loot.rs` its table (a new item goes
at the end). Their blocks are placed after the ores; `structure.rs` holds what they share with
the villages. The region `lair_region` holds no sanctuary, for the lair of a boss to come. Their
hostiles are not born with the chunks, which load beyond where a hostile despawns:
`dungeon_guards_system` (`mob/guards.rs`), every 40 ticks, 1 time in 4, adds one at a place of
the plan of each dungeon within 36 blocks of a player, up to 5 in it and within the caps of the
hostiles, out of the sight of the players and 8 blocks from them. A torch, lantern or lit
campfire within 3 cells of a place keeps it empty; a peaceful world has none.

The great structures (`dungeon/great.rs`) are three more kinds of dungeon (`DungeonKind::GREAT`),
rare (about one region in 30 to 50 each) and large: a temple buried in the sands of the desert, a
fortress fallen on the mountains, three floors high, and a city sunk on the sea floor round a
dome of glass that keeps its air, entered from below through a flooded passage that comes up as
a pool in its floor (water does not rise). `placement::on_its_land` samples 7 × 7 columns of the
footprint for the land of each (`suits`: sand and dry, mountain, unfrozen sea) and its flatness;
`great::Ground` fills under them (sand, cobblestone, gravel) and clears the sea over a city up to
its surface. Their plans are built by code a box at a time (`Plan`), into the layers of
characters of `blueprints.rs`, once per process. Each has its guards, its guardian, its chests
(`loot::table`) and a vault of wardstone, unbreakable, whose chests hold `GREAT_VAULT`, behind a
`vault_door` no hand opens (`structures.ron`): only the signal does. Its puzzle, all off as
generated, so that a chunk loaded evaluates the same: four levers on the wall of the temple's
hall, each over an ejector, the right one under the gold glyph, wired through the thickness of
the wall to the door (`great::lever_wall`), the others shoot arrows (`Arming`); the same in the
dome of the city, under coloured glyphs, the right colour that of the mosaic of the plaza, the
others pour water; the fortress's door beside a plate in a niche too low for a player, pressed by
an item thrown in. A lever inside each vault opens it from within. The temple's corridor has
plates beside ejectors and a pit. A region that holds a great structure has no common dungeon
(`WorldGenerator::dungeon_site`), and a world keeps them from the regions it had generated:
`WorldGenSettings::great_structures` lists those regions, measured from the names of the chunk
files (`chunk_files::saved_areas`) when a world saved before them is first opened
(`load_from_file::regions_generated`); `None` has none.

The systems of the server run one after the other on its thread: an integrated server would
otherwise share the compute pool with its client, whose frames would wait for its ticks.

The mobs and the dropped items move first, before the inputs of the tick are read. The mobs are
then pushed out of the players and of one another (`push_mobs`): only the server does it, and it
never moves a player, so the prediction of the clients is left alone.

Far mobs sleep (`mob/sleep.rs`). `wake_system`, first of the mob systems, works out once per tick
which mobs are awake (`ServerWorldMap::awake_mobs`): those within `MOB_SIMULATION_DISTANCE` (8)
chunks of a player along x and z, at any height (a set of chunk columns built from the players'
chunks), and those in the areas of the twins of the portals a player sees (`ChunkReach::areas`,
their radius capped at 8, as the mob view caps them at 12), plus the projectiles and the boss,
which their own systems fly and fight. It looks at every mob only once in 20 ticks and when a
player changes chunk or the twins seen change; in between, at the mobs awake and those changed
since (`AwakeMobs::note_changed`, from `broadcast_world_state`), a sleeping mob not moving. The mob
systems after it go through the awake mobs only:
`think_system`, `villager_day_system`, the steps, the paths, the shoals, the pack survey, the
guards, breeding and the eggs, `push_mobs`, `burrow_at_dawn`, `fit_boxes_system`. A sleeping mob
is not marked changed, so its clients are sent nothing: between 8 and 12 chunks a player sees it
stand still. A sleeping animal still ages: once every `SLEEP_TICK_INTERVAL` (20) ticks its timers
(growing up, love, the wait before breeding again) go down by 20, so a young one grows up as fast;
it looks for no mate. A world with no player has no sleep at all (every mob is awake, the loaded
terrain alone keeping one still, as before): the tests of the mobs run with none, and a server
with no one unloads its saved chunks within seconds (`unload_far_chunks`). A tamed pet whose owner went farther than
8 chunks sleeps too, and no longer comes to it (`FOLLOW_TELEPORT`) until the owner comes back.

### The systems of a tick, in order

Before **Receive**: `mob::sleep::wake_system` (which mobs are awake), `mods::think_system` (every 4 ticks the mods tell the mobs of their kinds what
to do), `villager_day_system` (night sends the villagers home), `mob_behavior_system` (the animals wander, flee, follow their owner and
breed, the hostiles hunt and strike, the mobs of the packs do what their mod told them, `push_mobs`), `cinder_system` (the embers fly), `arrow_system` (the arrows fly), `fishing_system` (the floats of the rods), `hostile_spawning_system`,
`wildlife_system` (the herds coming back), `dungeon_guards_system`, and
`dropped_items_physics_system`. In **Simulate**, chained: `tick_damage_timers_system` (the
invulnerability and the memory of the last mob hit count down), `handle_player_inputs_system`
(movement, blocks, blows, eating; a fall hurts here), `boss_system`, `breathe_system`, `burn_system` (lava
first, then fire), `tick_furnaces_system` (the alembics too), `metabolism_system` (every 80 ticks: regeneration or
starvation), `trade_system`, `drop_on_death_system`, `pickup_dropped_items_system`, `announce_depths_system`, `home_system` (bedrolls and
signs), `block_ticks_system` (the one random tick, above), `liquid_flow_system`, `signal_system` (the
signal, below), `weather_system`, `remove_unfit_portals_system`. Every source of damage of a tick, the mobs'
included, comes before `drop_on_death_system`, and the pickups after it.

### Damage, death and respawn

Every hurt goes through `Player::hurt` (above), which only survival takes. A dead player is one
with no health. `drop_on_death_system` (`world/dropped_items.rs`, `DroppedItems::drop_on_death`)
empties the inventory of a dead survival player where it died, its slots, crafting grid and
cursor stack, each stack popping in a random direction as from a broken block, and closes its
table, chest or furnace; creative keeps everything. A dead player picks nothing up, so its
items lie there for the usual 5 minutes (`LIFETIME_TICKS`). `Respawn` (`handlers::respawn`)
brings it back at its bedroll while the bedroll stands (`home::respawn_position`), else at the
spawn (a home whose bed is gone is forgotten, and the player told), in full health and fed (food 20, saturation 5), breathing, put out and no longer
dragged (`Player::respawn`).

### Armour

`players/armour.rs` holds it: `ItemId::armour()` gives the `ArmourPiece` and `ArmourMaterial` of an
item, as `tool()` does a tool's. The pieces worn are stacks of the inventory in the slots 75 to 78
(`armour_slots`, helmet first), so they are predicted, saved, sent to their player and dropped at
death with the rest, and a save without them loads; `takes` refuses any other piece in a slot, and a
quick move puts one on when nothing is open. `Player::hurt` gives the hit to `Player::absorb`: each
point of armour absorbs 4 % (a suit is 7 points in leather, 11 in bronze, 15 in iron, 19 in diamond,
20 at most count) and each piece worn wears by one, then breaks. Health going by whole points, what
is left is counted in hundredths and the rest carried to the next hit (`armour_carry`).
`DamageSource::is_absorbed_by_armour` says which hits it stops: the mobs', embers included, the arrows, fire and
lava; not drowning, hunger, the void nor falls (armour does not soften a landing). Protection
(Enchantments, below) adds to what `absorb` takes, 90 % at most. `PlayerUpdateEvent::worn` (`Inventory::worn`) tells the
others what a player wears, and the client's `player/armour.rs` puts it on the model: boxes around
the parts of the body, children of them, cut from `graphics/armour/<material>.png`, laid out as a
skin with the leggings in the second layer. `tools/assetgen/generate_armour.py` draws every texture of the
armour. The bar (`ui/hud/armour.rs`) shows above the hearts.

### The off hand

The off hand, the left one, is a slot of the inventory as the armour, `OFFHAND_SLOT` (109, after
the second half of a large chest), so it is predicted, saved, sent to its player and dropped at
death with the rest. The key of the hands (X, `GameAction::SwapHands`; F and a double jump fly)
sends `InventoryAction::SwapHands(slot)`: in the game with the selected hotbar slot, in the open
inventory with the slot under the cursor; a shift-click puts a shield there. A right click places
from it when the selected slot holds nothing that places (`blocks::placing_slot`): a torch beside a
pickaxe. A shield there is raised first (`shield::shield_slot`). `PlayerUpdateEvent::off_hand`
(`Inventory::off_hand`) tells the others, and the client's `player/off_hand.rs` draws it in the
left hand of the model and, in first person, in the lower left of the screen.

### Combat

A left click on a mob within reach (3 blocks, 5 with the spear) is a blow
(`server/src/mob/combat.rs`, `interact`): `MobKind::blow_damage(held)` (the weapon's
`attack_damage`, 1 by hand, half again with an axe on a Stumpling), 10 ticks of invulnerability
(`ServerMob.hurt_ticks`), a knock back of 6 blocks/s away from the player, and the wear of the
weapon (1 for a sword, 2 for another tool). A hit animal flees for 5 s; a hit hostile takes the
player as its prey (`hostile::provoke`). A killed mob is removed and drops its loot
(`combat::loot`) as dropped items. The client tints a hurt mob red and plays its hurt sound when
`ServerMob::damage` rises in the state of a mob (`MobStates`).

The blows have a rhythm (`shared/src/players/melee.rs`). Each `WeaponClass` recharges in its own
time (hand 0.4 s, sword 0.5 s, pickaxe, shovel or hoe 0.65 s, spear 0.75 s, axe 1 s); a
`Recharge` counts it from the inputs alone: every press of the left button is a swing, whatever
it meets, and so is a full recharge while it stays down; changing the item held starts it again.
The server keeps one per player (`ServerWorldMap::recharges`) and is the only judge of the damage:
`melee::blow_damage` gives a fifth of the weapon's damage to a hurried blow and all of it to a
full one (0.2 + 0.8 × charge²), half as much again for a critical one (`is_critical`: full, while
falling, neither flying nor swimming). A full blow of a sword on the ground sweeps (`sweeps`,
`in_sweep`): the other mobs within 2 blocks of its target and in front of the player take a third
of its damage, but the tamed animals and the villagers. `ServerMob::struck` tells the clients what
made the last blow special; `MobHurt` carries it, for the sparks (`mob/strikes.rs`) and the sounds
(`Sound::CriticalHit`, `Sound::Sweep`). The client counts the same `Recharge` from its own inputs
for the gauge under the reticle (`ui/hud/recharge.rs`). The mace (`WeaponClass::Mace`, 1.4 s) is
the slowest and throws back 2.2 times as far (`WeaponClass::knock_back`).

A left click on another player within reach, before any mob and block, is a blow on that player
(`combat::interact` into `PlayerBlow`, landed by `combat::land` once all the inputs of the tick
are in): the same damage as on a mob (`blow_damage`, critical, weakness, sharpness), 10 ticks of
invulnerability (`Player::hurt`, `INVULNERABILITY_TICKS`, during which a blow swings for nothing),
the armour's share (`DamageSource::Player`), a raised shield that parries it (an axe knocks it
down), a knock back of 5 blocks/s for a full blow away from the striker, and the weapon's wear,
life steal and the striker's tiredness. It lands only while `ServerWorldMap::duels` lets it:
`WorldRules::pvp`, kept there by `apply_rules_system`, and the teams of the mods
(`players.set-team`), whose members never hurt each other; the arrows of the players follow the
same rule (they pass through). A player killed so dies of `DeathCause::Slain(striker)`, which the
death screen names, and its death is queued for the mods with its killer (`ModEvent::Died`). The
client takes the click out of its block prediction when the ray of the eyes meets a mob or
another player first, as the server does, and tints a player whose health drops red for 0.3 s as
it does a hurt mob (`player/hurt.rs`).

### Shields, crossbows, throwing axes

The shield (`shared/src/players/shield.rs`) is raised by holding the right button, from the
selected slot or, as in the other hand, from anywhere in the hotbar while the hand holds a melee
weapon or nothing (`shield_slot`). `raise_shield` runs with `draw_bow` in the movement: the raise
(`Player::shield_ms`, up after 250 ms) and the time a knocked-down shield stays down
(`shield_disabled_ms`, 5 s of input) are part of the `MovementState`, as the shield halves the speed
and stops the sprint. Every source of a hit asks `Player::parry` first with where the hit comes from:
a raised shield parries what comes from the front half (`shield::in_front`), wears by the damage, and
counts `Player::parries`, which the clients hear (`Sound::ShieldBlock`). The hostiles' blows
(`hostile::strike_player`), the embers, the arrows and the Ember Mother's blow go through it; the
Roller's charge and the Ember Mother knock it down. A parried arrow falls as an item. The
Stumpling parries the player's blows from its front with its bark (`MobKind::guards`,
`ServerMob::parries`, heard the same); an axe (`WeaponClass::breaks_shields`) knocks it aside for
4 s (`ServerMob::guard_down`) and lands.

`players/bow.rs` draws three weapons (`full_draw_ms`): the bow, the crossbow (1.25 s to load, it
shoots only once loaded, a bolt of 11 points that flies 1.3 times as fast and pierces two creatures:
`BowShot::pierce`, `ArrowFlight::pierce_left`; a piercing bolt goes through what it already hurt)
and the throwing axe (thrown out of its stack of 16, it falls back as an item where it ends). All
three fly as `MobKind::Arrow`; `BowShot::ammo` says what is picked up again.

### Status effects

`shared/src/players/effects.rs` is the generic system the potions use: an `EffectKind`
(poison, burn, slowness, weakness, regeneration, and those of the potions below), a level and the
ticks left (`Effect`), one at most
of each kind in `Player::effects` (`StatusEffects::give`: the higher level wins, at the same level
the longer time). The server gives them (`Player::give_effect`, never in creative) and counts them
down once a tick (`status_effects_system`, `Player::tick_effects`): poison takes a point every 25
ticks (halved by level) but never the last, burn every 20 ticks and may kill (`DamageSource::Fire`),
regeneration heals every 50; slowness sets `Player::slowness`, part of the `MovementState`
(15 % per level), and weakness takes 2 points per level from a blow (`StatusEffects::weakened`).
They are saved with the player, sent in `PlayerUpdateEvent::effects` and shown at the top left of
the HUD (`ui/hud/effects.rs`). The Drowner's grip slows, the Bramble's thorns poison, the Gnawer's
bite weakens (`hostile::inflicted_effect`), an ember burns. A bucket of milk, from a cow with a
bucket, takes them all away (`blocks::drink_milk`).

The potions add six: healing is instant (`EffectKind::is_instant`: `Player::take_effect` heals 4
points per level and keeps nothing), night vision is drawn by the client alone
(`night_vision_system` sets `ChunkShading::night_vision`, which `chunk.wgsl` reads as a floor of
light: nothing is darker than three quarters of the full light of the blocks; it fades in and out
and flickers in its last 10 s), water breathing keeps the air from running out (`Player::breathe`),
fire resistance turns away every hit of `DamageSource::Fire` and `Lava` in `Player::hurt` (the
burning, the lava, the magma, an ember's burn), swiftness sets `Player::swiftness`, part of the
`MovementState` beside the slowness (20 % per level, `StatusEffects::speed_factor_of`), and
strength adds 3 points per level to a blow (`StatusEffects::weakened`, which weakness lowers).

### Alchemy

`shared/src/world/alchemy.rs` holds the rules. The alembic (`BlockId::Alembic`) holds a `Furnace`
as a furnace does (`BlockId::holds_furnace`): placed, broken, saved in the furnace files, opened by
`InventoryAction::OpenFurnace` into the same three slots. `Furnace::tick_as(Station::Alembic)`
ticks it by the furnace's rules of fuel, but every `DISTILL_TICKS` (15 s) turns the vial in its
output slot into `alchemy::distilled(input, vial)` and spends one ingredient: water and a mushroom
make the neutral base, the base and an ingredient a potion (`alchemy::RECIPES`), and a potion
with moss (`LONGER`) or a crystal shard (`STRONGER`) is kept as `ItemType::Brewed { longer,
stronger }`, once each: twice the time, or a level more for half the time
(`PotionKind::effect`). `tick_furnaces` (server) never lights an alembic's block. While an alembic
is lent to the inventory (`OpenContents::Alembic`, `Inventory::alembic_lent`), its output takes
what goes in a vial (`ItemId::is_vial`), and a quick move sends a vial there, an ingredient to the
input and a fuel to the fuel slot. A filled vial stacks to one, so that the modifiers of a potion
never mix with another's.

A glass vial is filled at a source of water, which stays (`blocks::fill_vial`); a potion is drunk
at a right click (`blocks::drink_potion`) and leaves its vial. A splash potion is swung back and
thrown as a throwing axe (`BowShot::splash`, which carries its `ItemType` in `ammo_type`): the
server flies it as `MobKind::ThrownPotion`, whose `ServerMob::potion` the clients colour it by,
through `arrow_system`, and it bursts on the first player, mob, block or water it meets
(`arrow::burst`): every player within `SPLASH_RADIUS` (4 blocks) takes its effect for a share of
its time (`splash_share`: all of it at the burst, half at the edge), and a splash of poison hurts
the mobs around, which have no status effects, 4 points at the burst. The client shatters it in
drops of its colour (`mob/potions.rs`) as it is removed. The Gnawer drops its fang, the strength
of the potions. The recipe view lists the distillations (`BrowserCard::Distilling`).

### Hostile mobs

The numbers of every kind of mob are content: `assets/content/rustcraft/mobs.ron` gives each kind
of `MobKind` its health, size, walking speed, hunt and strike, experience, whether it is
tameable and what it eats, its drops, and its model, the clips of the model, the lift of its box
above the model and the folder of its sounds; they are read into `Content::mobs`
(`shared/src/content/mobs.rs`), which the getters of `MobKind` read, and reloaded with the rest
of the content: after `/reload` the mobs hunt, strike, walk and drop by the new numbers, and a
mob keeps the damage it took against its new health. Every 20 ticks `fit_boxes_system`
(`server/src/mob/mod.rs`) gives each mob but the projectiles the box of its kind
(`ServerMob::fit_kind_box`: `MobKind::size`, halved for a young one), on its feet, once that box
is free of blocks in loaded chunks; until then it keeps its own. So a size edited in the files,
or a mob saved with the box of an older tuning, comes to agree with what the client draws and
rides by. What a kind is and does (`is_hostile`, `is_villager`,
`inflicted_effect`, the AI of `server/src/mob/`) and the spawn rules stay Rust: a new kind of
the engine is still an enum variant. A pack defines kinds of its own in its files
(`MobKind::Pack`, Mods above), which do what its mod tells them.

The rules are shared (`shared/src/world/hostiles.rs`): `MobKind::hunt` (sight, forget distance,
speed) and `strike` (damage, reach, cooldown, knock back), `is_prey` (a living survival player),
`line_of_sight`, `is_dark`, `spawn_kind` and `pack_size`. `hostile_spawning_system`
(`mob/spawning.rs`) removes every hostile and ember of a peaceful world (`/difficulty`, saved in
`world.ron`; `Difficulty::strike_damage` scales the blows and the embers in an easy or a hard
one); otherwise, every 40 ticks, it despawns the hostiles 96 blocks from every player
and gives each player one attempt: a spot 24 to 64 blocks away horizontally, at a random height
within 24 of its feet, scanned down for water or a floor with two free cells; if it is far
enough from every player, dark ((night and open sky) or covered, and no light emitter in the
17³ cube around it), its place picks the kind: Gnawers (packs of 2 to 4, 3 in 4) or a Roller in
the caves below y = 50, a Cinderling 1 in 3 below y = 20, Rollers above y = 100, a Gust Owl 1 in 2
at night under the sky above y = 110, Stumplings on night grass and Brambles or Stumplings in
the woods, a Drowner in water 3 deep or more (1 in 4 by day, 1 in 2 at night, no darkness
needed). Caps (more in the deep tiers, below): 10 hostiles per player within 64 blocks (a spawned hostile is always within
them), 40 in the world; the embers do not count. At dawn the Stumplings burrow into the ground
and go.

A hostile (`mob/hostile.rs`, `act`) keeps its prey until it is out of the forget distance,
dead or in creative, else finds the nearest prey within its sight and in sight, then acts by
kind: the Gnawer and the Stumpling walk to it along the way they find (`hostile::chase`,
`mob/path.rs`) and strike in reach (the Stumpling flees fire and lava within 6 blocks). Their
way is an A* over the cells their feet may stand in: round walls, up a step of one block, down
a drop of 3 blocks plus one per point of health left beyond the first (6 at most), never into
water, lava or fire. A search expands at most 400 nodes within 24 blocks, all of one tick 1600
(`path::Pathing`), so that those over budget keep their way, or walk straight, one tick more;
it runs again every 20 ticks, when the prey moved 2 blocks or the mob strayed 3 blocks from it.
Short of the prey it leads to the nearest cell met. The Stumpling opens the closed doors of
its way (`path::open_doors`, once all mobs stepped) and walks through open doors; the Bramble never moves and bites who comes within 2.5 blocks;
the Roller winds up 20 ticks, then rolls at 7 blocks/s until it hits the player (4 damage, a
knock back of 8) or a block (stunned 40 ticks); the Drowner swims in 3D, never leaves the water
to chase, and its grab drags the player down (`Player::drag`, part of the `MovementState`); the
Cinderling hovers 2 blocks above the ground at 6 blocks from its prey and throws embers; the
Gust Owl circles 8 blocks over its prey and dives at it, a deadly fall within 3 s being put on
it. A strike shows as `MobAction::Attack` for 10 ticks, which the client plays once
(`HOSTILE_CLIPS`); the fliers and the Drowner in water skip gravity (`behavior::floats`).

Every other mob in water floats (`mob/float.rs`): the water eases its vertical velocity toward the
one that brings it to its waterline, 60% of its height under water, and leaves it still there. It
goes at `WATER_SPEED_MULTIPLIER`, and a block on its way at most a block above the surface is
leapt on (`climb_out`). Afloat with nothing else to do, it walks to the nearest shore within 16
blocks (`swim_ashore`); an animal on land never wanders across a liquid.

### Villagers and trade

`MobKind::{Farmer, Smith, Cartographer}` (`is_villager`) are born with the animals of the
chunks of a village, as a player comes near (`mob/birth.rs`), one per house (`Piece::home`): the
villages of a world already generated get none. They are
saved with the mobs, with what they remember (`ServerMob::villager`: their home and what they
sold), never despawn, are never hurt, and the hostiles ignore them. By day they walk about their
home, at night they go into it, along routes of cells (`server/src/mob/villager.rs`,
`find_route`, A* over a bounded number of cells); no door stops them (`collides_at`). One from a
spawn egg lives where it first stood. Each trade has a voice of its own, heard now and then and as a trade opens.

The offers are a table both sides know (`shared/src/world/trade.rs`), against `Coin`s, which
players earn by selling; the stock of each offer is renewed at sunrise (`market_day`). A press
of the right button on a villager opens a trade (`combat::interact` into `Trades`). `trade_system`
checks and makes the trades asked (`Trade`), sends `TradeUpdate` with what is left when it
changes, holds the villagers trading, and ends the trade of a player farther than
`TRADE_DISTANCE`, dead or gone. The client predicts no trade: the inventory of the next
`PlayerUpdate` shows it. It draws the offers in the inventory panel
(`client/src/ui/hud/inventory/trade.rs`), and sends `EndTrade` when the panel closes. The
directions a cartographer sells are searched on the generation pool
(`Locator::start_directions`) and come in the chat, with the rumour of the nearest great
structure within 2048 blocks; a world without dungeons sells none.

### Villages that live

Eight professions (`trade::PROFESSIONS`), each a `MobKind` tied to a workstation the content
files define (`villages.ron`): the houses of a new village are built with the workstation of
their villager (`Role::Workstation`), and an order board stands by the well. A villager gains
experience with each trade (`Villager::experience`, `trade_experience`); its level
(`level_of`, 1 to 5) unlocks the offers of that level (`Offer::level`), and `TradeView` carries
it to the client. `mob::village::village_growth_system` has two villagers near each other, by
day, give birth to a grown child by a bed of their village that no villager lives by, once in
`BREED_DAYS` (`Villager::bred`); the child takes the profession of a workstation lacking a
villager. The order board is `Scripted`: `world::orders::order_board_system` takes its clicks
out of `mod_uses` before the mods get them, hands in the orders fulfilled and lists those the
board posts, drawn from the board, the day and the tier of the reputation
(`shared::world::orders::posted`), so that nothing but what the player took is kept: its
`Player::village` (`Standing`: reputation, orders, those taken today), saved with it. `/orders`
takes and drops them; `Player::beat` counts the hunts, and `order_progress_system` the places
reached. Every answer is an English line of the chat, translated by the client (`server.order_*`).

### The ember

An ember is a mob kind (`MobKind::Ember`, `is_projectile`) that the server moves itself
(`mob/cinder.rs`, `cinder_system`): exact ballistics under −16 blocks/s², stepped by at most a
quarter of a block, for at most 100 ticks. The first player box it touches takes 1 damage and
burns for at least 60 ticks; the first cell with a hitbox or a liquid ends it, and lights the air
cell it came from when that block is flammable. Embers are neither pushed, struck, counted in
the caps nor saved. A Cinderling that touches water, or sees the sky in the rain, goes out
without loot.

### The bow

`players/bow.rs` (shared) draws the bow while the right button is down: `draw_bow`, part of
`simulate_player_movement` so that a client replays it, counts `MovementState::bow_draw_ms`,
which slows the player, stops its sprint and, being sent, shows the others the draw. `shoot_bow`,
at the release, spends an arrow of the 36 slots and wears the bow (not in creative), and returns
a `BowShot`: its power, its damage (bow power adds to it) and whether the
arrow may be picked up. Only the server turns it into a mob, `MobKind::Arrow`, a projectile as the
ember, with its `ArrowFlight` (neither sent nor saved). `arrow_system` (`mob/arrow.rs`) flies it
in a curve, tested every tenth of a block: it hits the players in survival
(`DamageSource::Arrow`, absorbed by armour; the death names the shooter, `DeathCause::Shot`) and
the mobs (`combat::wound`, shared with the blows), but its shooter for its first 5 ticks. In a
block it sticks, `MobAction::Idle`, falls again if the block goes, and goes as a dropped item to
a player with room who touches it, or after 3 minutes. The pictures of the drawn bow,
`Bow_Draw1` to `Bow_Draw3`, are told by `bow::draw_stage` (`ItemHolder::draw`).

### Experience

`players/experience.rs` (shared) holds `Player::experience`, an `Experience`: a level and the points
toward the next, which costs `level_cost(level)`, 8 points and 3 more per level. Only the server
changes it; every `PlayerUpdateEvent` sends it and the save of the player keeps it. The engraving
table asks `Player::has_levels` and takes `Player::spend_levels`. An orb is a `DroppedItem` whose
`experience` is above 0 (its stack means nothing): it moves, lasts, is saved and sent as an item,
merges with any orb within 1 block, flies to the nearest living player within 6
(`DroppedItems::attract_orbs`) and gives its points on contact. Orbs come from the hostiles the
players kill (`MobKind::experience`), from the ores that drop their resource, coal and diamond, when
harvested (`BlockId::experience`; an ore that drops itself would be placed and mined again for ever)
and, at the player, from the stacks taken out of a furnace (`InventoryActionOutcome::smelted`,
`smelting_experience` in hundredths of a point). Death takes all the experience and leaves an orb of
half of it, 400 points at most (`Experience::lose_at_death`). The bar (`ui/hud/experience.rs`) sits
right over the hotbar, under the hearts and the drumsticks.

### Enchantments

`world/enchantments.rs` (shared) is their one table: what takes each `Enchantment`, its three levels,
their cost (3, 5 then 8 levels of experience) and what they do: efficiency +50 % mining speed a level,
durability +50 % durability, sharpness and bow power +1 damage, protection +1 % absorbed by the piece.
They are part of the type of the stack, `ItemType::Enchanted`, as its wear: what moves, saves, drops or
sends a stack keeps them, and older saves and chest files, which hold the other variants, load as they
are. What carries them stacks to 1, so nothing merges. Read the wear and the durability of a stack with
`ItemType::wear` and `ItemStack::durability`, not by matching `Tool`.

The engraving table (`BlockId::EngravingTable`) opens the inventory panel with a slot,
`ENGRAVING_SLOT`, kept in the inventory as the crafting grid and given back at the close.
`InventoryAction::Enchant` raises an enchantment of the item there (`players/enchanting.rs`): the
server alone applies it, free in creative, and the next `PlayerUpdate` shows it. The client lists the
enchantments in `ui/hud/inventory/engraving.rs`; an enchanted item shows a tinted icon, a gem in its
slot (`SlotGem`) and a line each in its tooltip. In the world, in a hand or on the ground, it glints
(`dropped_items/glint.rs`): a copy of its mesh over it, added to its colours in a teal that breathes
and drifts to violet, whose material is shared by every glint of a texture and coloured anew each
frame. `Inventory::in_hand` gives the item held with whether it is enchanted (`Held`), so that the
others see the glint too.

### The anvil

`world/anvil.rs` (shared) is what it does: `forge` takes the item of its first slot, which must wear,
what its second slot holds and the name asked for, and gives a `Forging` (the item made, its cost in
levels, what it takes from the second slot) or a `ForgeRefusal`. A unit of the material of the item
(`repair_material`: planks, cobble, an ingot, a diamond, leather, rope) repairs a quarter of its
durability, for a level each; another item of its kind merges with it, their durabilities added with
12 % more and their enchantments combined, two of the same level making the next, for 2 levels and
those of the enchantments it brings; a name costs a level, an empty one gives back the name of the
kind. Each repair or merge counts on the item, and adds 1, 3, 7, 15... levels to the next work; beyond
39 levels it is too dear. The count and the name are in a variant of the type of the stack,
`ItemType::Forged`, built by `ItemType::worked`, which keeps the older variants for what was never
worked; `ItemName` holds the name inline, up to 24 characters, so that a stack stays `Copy`, and saves
and sends it as a string.

The anvil also tempers: diamond gear with the Mother's Ember (`ItemId::MotherEmber`, which the Ember
Mother drops) in its second slot becomes its emberforged self (`ItemId::EMBERFORGED`,
`ForgeWork::Temper`), the same stack under another item, its wear, enchantments, repairs and name
kept, for `TEMPER_COST` levels and the repairs it carries. The emberforged items are data
(`emberforged.ron`, twice the durability of diamond); diamond to `ItemId::armour` and their tier.
Rust gives them the rest: `ItemId::is_fireproof` (they, the ember and the Ember Heart lie in lava or
fire without burning, where the other dropped items burn, `server/world/dropped_items.rs`, and float
up out of lava), `EMBER_WARD_PERCENT` (a whole emberforged suit wards off half of what fire and lava
leave, `players/armour.rs`), and the ember layer of the worn armour (`client/player/armour.rs`).

The anvil (`BlockId::Anvil`, from three blocks and four ingots of iron) opens the inventory panel
with `ANVIL_LEFT_SLOT` and `ANVIL_RIGHT_SLOT`, kept in the inventory as the crafting grid.
`InventoryAction::Forge` carries the name typed (`players/anvil.rs`): the server alone applies it,
free in creative. `ui/hud/inventory/anvil.rs` shows the name field, filled with the name of the item
put in, what the work does and costs, and the button.

### Nothing is lost

What a player gets and has no room for falls at its feet (`DroppedItems::drop_from_player`) instead of
vanishing: what a block it uses gives (`ActionsOutcome::dropped`), what a close puts back from the
cursor, the crafting grid, the engraving table and the anvil (`InventoryActionOutcome::dropped`), and
what `/give` gives, a backpack of it at most. Crafting into the inventory and trades are refused
without room, and an item on the ground stays there until there is.

### Mounts

`players/riding.rs` (shared) is the ride: `Player::riding` (`Riding`: the mob, its kind, the seat,
the heading, and for a horse its speed, jump, breath and the charge of its jump) is part of the
`MovementState`, so the client predicts a ride as it predicts a walk, the server repeats it, and the
others see the rider seated. While it is set, `simulate_player_movement` hands the input to
`simulate_riding`: the sneak key gets off (`dismount`, beside the mount where there is room); the
driver moves the mount's box, steered by where it looks, and sits on it (`seat_offset`). A horse walks
at its speed, gallops `GALLOP` times faster with the sprint key while its breath lasts (winded, it
waits for a third of it back), steps up a block, and jumps when the jump key, held on the ground, is
let go, as high as it was held long (`CHARGE_MS`); a fall is cushioned by 3 blocks. A boat floats,
glides to its speed, 8 blocks/s on the water and 1 on land. The passenger of a boat (seat 1) does not
move by itself.

`server/src/mob/riding.rs` puts a player on a mount when it right-clicks it (`mount`, from
`combat::interact`): a boat on a free seat, a horse grown up, tamed and saddled by that player
(`free_seat`). After the inputs of each tick, `riding_system` puts each driven mob where its driver's
simulation says, carries each passenger with its boat, and takes off the riders whose mount is gone
or who died; `ServerMob::riders`, neither saved nor sent, is rebuilt from them. A driven mob has no
behaviour of its own and is not pushed, and a rider pushes nothing. On the client, the mount of the
local driver is drawn under its prediction (`place_ridden_mount`), and `ui/hud/mount.rs` writes the
line over the hotbar.

A horse is tamed by its food like the wolf (`MobKind::is_tameable`), but does not follow its owner
(`follows_owner`); a hurt tamed horse heals by eating. Each horse has `HorseTraits` (`world/mobs.rs`):
a `Coat` whose base gives its speed and endurance, varied at random, and a jump; `add_mob` rolls
them, and a foal inherits the mean of its parents' with a little drift. The coat picks the model,
`Horse<Coat>.glb`, of the same parts as `Horse.glb` whose clips move them; its `saddle` part shows
when the horse is saddled (`ServerMob::saddled`, which a saddle item sets). The boat is the mob
`MobKind::Boat` (`is_vehicle`: no behaviour, no voice, it floats), put down from `ItemId::Boat` as a
spawn egg aimed like a bucket, on the water, and dropping its item when broken.

### Companions and steeds

`server/src/mob/companions.rs` keeps the tamed animals beside their owners. A right click of its
owner sits a wolf or a cat, or stands it up (`toggle_sit`, `ServerMob::sitting`, saved and sent: the
client tilts the model back, `model_transform`). A follower runs to its owner along the way the
hostiles' path finder gives (`hostile::chase_to`, the budget of the tick shared), and is brought next
to it (`behavior::beside`) beyond `FOLLOW_TELEPORT` when the owner stands in loaded terrain. A wolf
hunts (`ServerMob::prey`, neither saved nor sent) what its owner struck (`rally`, from
`combat::interact`) and the hostiles that go at its owner (`guard`), never a player nor a tamed
animal (`may_hunt`); `mob_behavior_system` surveys the mobs first (`Pack`: the tamed cats, the box
of each mob), the wolves run at their prey (`hunt`) and bite in reach, and the bites land once every
mob moved (`apply_bites`): `WOLF_BITE` points, an animal flees, a hostile that strikes in reach
strikes back. A tamed wolf heals by eating meat (`breeding::feed`). The Gnawer and the Gust Owl
(`fears_cats`) keep `CAT_FEAR_DISTANCE` from a tamed cat (`hostile::shun_cats`). The steeds
(`MobKind::is_steed`: the horse, the donkey and the mule) are ridden alike (`Riding::steed`); the
blows of the hostiles at a rider fall half on its steed (`Player::mount_blows`,
`bear_mount_blows`), lessened by its horse armour (`ItemId::horse_armour`, `armoured_damage`: 4 % a
point), as are the blows of the players and the wolves (`take_blow`). The models of the steeds have
`saddle`, `armour_<material>` and `chest` parts, shown from the mob (`shows_part`).

A horse and a donkey have a mule (`breeding::young_kind`), which does not breed. A chest put on a
tamed donkey or mule (`ServerMob::pack`, a `Container`, saved and sent) is opened sneaking with a
right click (`InventoryAction::OpenPack`, `Inventory::open_pack`): `server/src/mob/pack.rs` lends it
to `ChunkMap::packs` while the server simulates the inputs of its owner within `PACK_REACH`, which
the inventory uses as an open chest, and takes it back after; the update of the player carries it
in `open_chest`, and the client keeps it in its own `ChunkMap::packs`. What it holds drops where the
mob dies.

`server/src/mob/leash.rs` handles the leads (`ServerMob::leash`, `Leash::Player` by name or
`Leash::Post` by cell, saved and sent). `combat::interact` ties an animal to the hand with a lead
and takes the lead back; `tie_to_post`, after it, ties the animals a player leads to the fence post
it right-clicks. An animal farther than `LEASH_SLACK` from what holds its lead walks back to it
(`pull`, before anything else it does), and `leash_system` drops the lead of one pulled beyond
`LEASH_BREAK`, of a player gone, or whose post was broken. The client draws the leads
(`mob/leads.rs`).

### Fishing, cooking and the farm

`world/fishing.rs` (shared) holds the rules of fishing: the waits, the bite, the line, and what a
catch is (`catch`: 84 % fish, 11 % junk, 5 % treasure; the glowfin bites at night only). The float
is the mob `MobKind::Bobber`, a projectile, which `server/src/mob/fishing.rs` flies: `use_rod`, from
`handle_player_inputs_system` after `combat::interact`, casts one at a press of the right button
with a rod in hand (the client's `simulate_player_block_interactions` leaves the rod alone) and
draws it in at the next press, `ServerWorldMap::fishing` (`Lines`) keeping the float of each
angler. `fishing_system` flies it (`MobAction::Walk`), floats it on the top of the water it falls
into (`Idle`, `Bobber::in_water`), and after `BITE_WAIT_TICKS` makes it bite (`Attack`, lowered by
`BITE_DIP`) for `BITE_TICKS`. Drawn in during a bite, the catch drops at the angler's feet with an
orb, and the rod wears by `CATCH_WEAR`; a float caught on the ground wears it by `SNAG_WEAR`. A float
whose angler left, died, went beyond `LINE_LENGTH` or put the rod away is drawn in for nothing. Its
`owner` is the angler's name: the client draws the line to that player (`mob/fishing.rs`,
`draw_lines`), plays the cast, the bite and the reel from the float's appearance, its `Attack` and
its removal (`apply_mob_updates`), and bursts bubbles at a bite (`show_bites`). Its model,
`Bobber.glb`, plunges in its Attack clip.

The dishes are foods (`ItemId::food_value`) more filling than their ingredients. `food_effect` gives
an effect as they are eaten (regeneration for the fish chowder and the grilled glowfin, which a full
player may eat), `eaten_remains` the bowl left in the hand, and `crafting_remains` what a craft
leaves in a cell of the grid (the bucket of a bucket of milk, `take_one_from_each_cell`). The
shapeless recipes take families (`ItemTag::RawFish`, `ItemTag::RoastMeat`). The furnace grills the
fish, fries the eggs and bakes the batter and the raw pies (`smelting_result`); a campfire cooks at
once what the furnace cooks into a food.

The hens lay an egg every `EGG_ODDS` ticks on average (`breeding::lay_eggs`, from
`mob_behavior_system`); a sheep shorn grows its wool back as it grazes. An apple sapling grows an oak
of `AppleLeaves`, which `block_ticks_system` makes drop an apple below them one random tick in
`APPLE_ODDS`; broken, they drop an apple one time in four, and oak leaves an apple sapling one time
in sixty (`DroppedItems::drop_block_items`). Compost, used on a crop, a berry bush or a sapling
(`use_block`), grows the crop a stage or ripens the bush at once, both predicted; for a sapling the
server grows the tree one time in two (`BlockInteractions::fertilized`, `ticks::grow_tree`).

`server/src/mob/wildlife.rs` brings the wild animals back: every `RETURN_INTERVAL_TICKS`, each player
has a chance of a herd of the biome (`WorldGenerator::wild_herds_at`, none on a village) appearing on
grass or snow under the sky in `RETURN_RING` around it, at least `AWAY_FROM_PLAYERS` from every
player and `AWAY_FROM_BEDROLLS` from every bedroll, cut so that the animals within `ZONE_RADIUS`
stay under `ZONE_CAP` (`may_return_at`).

### The depth tiers

`world/depths.rs` (shared) is their one definition: `DepthTier` is the caves (y 50 to 20), the depths
(20 to 12) and the furnace (below 12: the shores of the lava lakes, `LAVA_LEVEL` 10, and all that is
lower). `DepthTier::of` gives that of a cell, none unless ground is above it: air, liquids, leaves
and decorations are not ground, so a valley or a sea floor is in no tier. `strength` is 100, 150
and 200 %. A hostile takes the tier of where it appears (`ServerMob::tier`, saved; guards and spawn
eggs too), which multiplies its health (`max_health`), its damage before the difficulty, its
experience and the rolls of its loot, a treasure added in the two lower tiers (`combat::loot`). The
tier of a player multiplies its spawn attempts and its cap (`player_cap`), that of a guard's place
the odds and the number of the guards; the world's cap stays at 40. `announce_depths_system` tells
a player (`DepthReached`) the first time it is in each tier, kept in `Player::depths_reached` in
its save; the client shows `ui/hud/depths.rs`.

### The lair and the Ember Mother

`world/lair.rs` (shared) draws the one lair of a world with dungeons from its seed and its terrain,
320 to 1000 blocks from the origin, under land; `generation/dungeon/lair.rs` carves it, after the
dungeons, cell by cell from the seed, whatever the order of the chunks. A world saved before the
dungeons has none. The client works out the same place for the depths compass
(`player/compass.rs`), whose needle spins over the lair and where there is none.

`mob/boss.rs` is the Ember Mother (`MobKind::is_boss`): the behaviour, the pushes, the spawns, the
despawns and the save of the mobs leave her alone. `boss_system` runs after the inputs, puts her
asleep on her island when her lair is loaded, invulnerable, and wakes her when a prey (`is_prey`)
is in the lair (`lair::holds`); 5 s without any, or a peaceful world, where she never wakes, put
her back asleep, healed. 200 points of health, 80 more per other player inside. She keeps to her
arena and melts the blocks in her way. Over half her health she keeps 9 blocks away, throws
volleys of embers, calls Cinderlings (2, one more per player, 5 at most) and rests 6 s in each 15;
under it she hunts, strikes and lights the ground (40 fires at most). Her bar is `BossBar`, sent
when it changes to the players near, and plays the boss music (`ui/hud/boss.rs`). A fatal blow
leaves her to `boss_system`, which drops her loot; gone any other way, she sleeps anew. Beaten: `boss_defeated` in `world.ron`, the lava is obsidian, and `Victory` shows
the credits (`ui/credits.rs`, read from `assets/credits.txt`; `spawn_credits` serves any screen).

### The guardians of the dungeons

`mob/guardians.rs` gives each ruin, crypt, sanctuary and great structure a guardian
(`MobKind::is_guardian`): a kind, a structure and a loot. `GUARDIANS` ties the kind to the structure's name, the plan of the
structure holds the cell it appears at (`DungeonPlan::guardian`, the `G` of the blueprints, in
the main hall, three cells high), and its kind's first drop in `mobs.ron` is the item that is its
own (`guardians.ron`). A later kind of dungeon gets one by a line in `GUARDIANS`, its sites
come with it (`sites_near`). `guardians_system` runs with `boss_system`: it adds the guardian of each site within
36 blocks of a player, unless its place (`GuardianPlace`: the structure and the feet) is in
`Guardians::defeated`, saved as `guardians_defeated` in `world.ron`, or it is alive. Unlike the
boss it is a hostile that `behavior` steps: `hostile::act` hands it to `guardians::act`, which
keeps it within 20 blocks of its place (`ServerMob::home`, going back there and healing without a
prey) and uses its power (`ServerMob::power_wait`): the Thornwarden slows and poisons who stands
within 6 blocks, the Hollow King steps behind a prey it cannot reach (`blink_spot`, a new `passes`
so that the clients put it there at once), the Obsidian Sentinel throws and burns who is within 5
blocks and hurls embers farther; the Iron Castellan parries from the front (`MobKind::guards`)
and bashes away and weakens who is within 3.5 blocks, the Tidecaller drags to it who it sees
within 12 blocks, and the Dunecaller raises Dunelurkers beside it, three at most near it, which
`guardians_system` does (`raise`) since it sees the other mobs; between, it strikes as the
Gnawer (`melee`, `chase_to`). Its
blows leave their effect (`inflicted_effect`). As the boss (`MobKind::is_unique`), a blow never
kills it, no wolf hunts it, and neither an egg, a mod nor the save makes one: `guardians_system`
ends it, drops its loot and its orb, and the players within 32 blocks beat it. Gone any other way
(despawned far from the players, a peaceful world), it comes back whole. Its bar is the boss's
`BossBar`, sent to the players within 28 blocks of a guardian that fights. Its loot: the
Thornblade gives a point of health back for each blow that lands (`combat::drinks_blood`), the
Ember Charm anywhere in the inventory keeps the fire resistance up, the Castellan's Signet the
strength, the Tide Pearl the water breathing (`simulation::CHARMS`, `wear_charm`).

### Maps and waypoints

`world/cartography.rs` (shared) holds what the maps know: `Surface`, the top block of a column as
the minimap scans it (`scan_cell`), the paper maps (`PaperMap`, a square of 128 × 128 blocks on a
grid centred on the origin, `paper_map_centre`, with a `Surface` per column seen) and the
`Waypoints` of a player, kept in its save: its last death (set by `Player::hurt`), the places it
found (`find`, one of a kind within 48 blocks) and its markers (`mark`, at most 64, names of 24
characters). Paper (three reeds), the empty map (eight paper around coal or charcoal), the compass
(four iron ingots around a copper ingot) and the frame of a map (eight sticks around leather) are
crafted (`recipes.ron`); a map drawn and an empty map make a copy, the map staying in its cell
(`copies_a_map`, `craft_result`, `take_one_from_each_cell`). A filled map is `ItemType::Map { id }`.

The simulation does not draw: a right click with an empty map, or on a frame of a map, is told
to the server (`BlockInteractions::drawn_maps`, `frames`), which `world/cartography.rs` (server)
acts upon after the signs and bedrolls: it gives the map an id, fills it around its user, and puts
a map in a frame or takes it back; a broken frame drops its map. Every 5 ticks the map in the hand
of each player fills within 40 blocks; every 20 ticks the village, dungeons and lair of the
regions of the players are looked at (`LoadedGenerator`), and those near enough are found. Every
10 ticks each player is sent the maps it carries or may see in a frame whose revision changed
(`PaperMap`), when they change its waypoints with its home (`Waypoints`), and the frames
(`FramedMaps`). The maps are kept in `maps/<id>.map` of the world (bincode and lz4), written with
the world; the frames in `places.ron` with the signs.

### The seas and the deep caves

`server/src/world/generation/ocean.rs` (`Seas`) adds the life of the seas to the generation, as
a pure function of the seed and the place. Each column of an ocean biome decides its plants and
its reef (`Seas::decorate`, after the terrain of the column): seagrass, a column of kelp whose top
stays under the surface, or, where a slow noise peaks, a reef of the three colours. A column of
chunks may hold a shoal of Glintfins (reefs, shallows) or Shoalbacks (`chunk_fish`, with the
animals). A region of 320 blocks may hold a wreck (`site`, `layout`): a hull of planks 11 long
on a sea floor 9 to 40 deep, turned, rotted, with a broken mast and a chest in its stern whose
loot holds a `TreasureMap` of `ItemType::Treasure { at }`, the chest buried under two blocks of a
column 24 to 72 blocks away, on a shore if one of a few tried is. The wrecks are cached by region
and placed, with their containers, like a structure (`StructureBlocks`), from the regions around
a chunk, since the treasure may lie in the next one. `world/treasure.rs` marks every 20 ticks the
treasure of each treasure map a player holds as a marker named "X" of its waypoints.

Kelp and seagrass grow in water (`BlockId::is_submerged`): their visibility is `Liquid`, so that
they are swum in, breathed in and lit as water, and `is_watery` stands for water in the checks of
the mobs. Placed only into water, broken they leave a water source. The client draws them as their
plant among the blocks and the faces of a cell of water among the liquids (`VoxelShape::in_water`,
`is_water_face`); a column of kelp sways as a whole.

`generation/caverns.rs` (`Caverns`) gives the deep caves of a deep world, from height -1 down to
-56, three biomes by two slow 3D noises (`biome_at`): damp caves (moss on the floors and the
roofs, clay and moss on the walls, pools in the pits, cave vines hanging from the roofs), crystal
caverns (a shell of geodestone with glowing crystal in it, clusters on the floors) and, below -18,
galleries of basalt (magma on the floors, lava in the pits). `decorate` changes the rock next to
the air of the caves (`Caves::carve`, the masks of the chunks around asked as needed) and the air
itself after the ores, so that a cell is the same whichever chunk is generated first. The
creatures: the Mossback, an animal, and the Shardling, a hostile, are born with the animals of their chunk
(`chunk_creatures`, `mob/birth.rs`); the Slagcrawler appears in the dark on basalt and magma (`spawn_kind`), as
the Shardling on geodestone; its bite burns (`inflicted_effect`), as magma does who stands on it
without sneaking (`fire::stands_on_magma`). The fish (`MobKind::is_aquatic`) live in
`server/src/mob/swim.rs`: no gravity in water, still a while, then a swim to a spot nearby or back
to the middle of their kind within 10 blocks (`school`), a dart away from a player within 4
blocks; out of the water they flop toward it. `/locate` finds the nearest wreck by region and the
nearest cell of a cave biome on a grid of 16 blocks at three heights.

The hostiles of the biomes (`server/src/mob/bestiary.rs`, handed their kinds by `hostile::act`)
appear by `spawn_kind` from the floor and the leaves around a dark spot, the biome having no
lookup of its own: the Dunelurker on sand, the Rimeback on snow, the Snatchling on grass by jungle
leaves (`Surroundings::jungle`), packs of Brinefangs in water `BRINEFANG_DEPTH` deep, and the
Gloomborer and the Hushstalker on gloomrock below 0. The Dunelurker buries itself on sand
(`MobAction::Lurk`, sunk to its back, floating, silent on the client) and springs at a prey within
3 blocks. The Snatchling keeps what it steals from the inventory in `ServerMob::pack`, dropped
where it dies (`pack::drop_pack`, without the chest of a donkey's). The Rimeback throws a
`MobKind::FrostShard`, flown by `cinder_system` as the embers, which slows and burns nothing. The
Brinefangs swim as the Drowner and share their prey within 24 blocks (`bestiary::rally`). The
Gloomborer, when the way it found does not reach its prey, bores the natural rock in its way:
the cells go to `Pathing::dug`, emptied after the step as the doors are opened. The Hushstalker
looks for its prey by ear (`bestiary::hear`): no line of sight, but a sneaking player is heard
only within 2 blocks.

### Furniture and decoration

`world/decor.rs` (shared) gives each block of the furniture a `Decor`: its kind (`DecorKind`), the
plain block it breaks, sounds and burns like (`base`) and its item, as `palette` does for the
builder's blocks; the hitboxes, the visibility, the drops and the shapes (`client/.../voxel.rs`,
`of_decor`) follow the kind. The bedroll of older worlds is the red one of sixteen
(`BlockId::is_bedroll`). A bedroll placed is a bed of two blocks (`decor::BED_HEAD`, the bit of
`level` that marks its head, one block beyond the foot away from the player, both turned toward the
foot): the simulation refuses it when the head has no room and breaks both halves together, dropping
one item; the client draws each half as Minecraft does (`VoxelShape::bed`, the look of the head
in `BlockLooks::states`): a mattress 6/16 thick on two legs 3/16 high at its end, 9/16 high in all
(`decor::BED_HEIGHT`), the pillow on the head and no face where the halves meet, its faces cut from
the bed sheets of Pixel Perfection by `tools/assetgen/generate_beds.py`. A lone bedroll, of older worlds,
is a bed of one block. `server/src/world/home.rs` keeps the beds: a click on either half makes its
foot the player's home at any time; at night or in a thunderstorm the player also lies down in it,
unless a monster is within 8 blocks (5 up or down) or another sleeps in it. Sleeping
(`players/sleeping.rs`) is a state of the movement, as sitting: `Player::sleeping`, a `Rest` (the
bed, and how long the player slept, counted by its inputs), part of the `MovementState`, so the
others see the player lying on its back in the bed (`model::lying_feet`) and its own camera is on
the pillow; the client darkens its screen as it falls asleep (`hud::sleep`, black in
`FALL_ASLEEP_MS`) and lights it again once it is up. It gets up beside the bed with the jump or the
sneak key or once the bed is broken (the simulation, predicted), when hurt or at the end of the
night or the storm (the server); a dead player is up. Once every player of the world sleeps, but the
dead and the spectators of a mini-game (`Mods::is_spectating`), and each has slept `SLEEP_MS`
(2.5 s), the time goes to the next dawn, the storm clears and all get up; each sleeper is told to
all with the count. A chair, a bedroll, a pot, a
frame and a canvas are used by a right click; a frame, a canvas and a banner hang on the side of a cell, as a vine, toward the wall they
were placed against. A canvas is a block per picture, one of four of one block or one of three of
two blocks (`SMALL_CANVASES`, `WIDE_CANVASES`): the simulation places the right half beside the left
one, breaks both together like a door, and shows the next canvas at a click, so the client predicts
it all.

Sitting (`players/sitting.rs`) is the passenger's seat of `riding` without a mob: `Player::sitting`,
part of the `MovementState`, holds the chair and the heading; the movement keeps the player on the
seat until the sneak key or the chair broken stands it up in front of it, and the model is drawn
seated as a rider.

What a frame or a pot shows and the patterns of a banner are not in the block. The simulation tells
the server of the frames and pots clicked (`BlockInteractions::displays`) and of the banners placed
with patterns (`banners`); `server/src/world/decor.rs`, after the maps, puts the held item in a frame
(only a plain one: a frame keeps no wear nor id) or turns it by an eighth, plants or takes back the
plant of a pot, drops what a broken frame or pot showed, and sends `Decorations` to every player when
any changed. They are kept in `places.ron` (`displays`, `banners`). A broken banner drops itself of
`ItemType::Banner` with its patterns, which stack to one. The patterns (`BannerPatterns`, six bytes:
pattern and colour) are dyed at the crafting grid by dyes of one colour laid in the shape of the
pattern around the banner (`dye_banner`, before the recipes); the client draws them as a picture
over the cloth (`client/src/world/decor.rs`), and the item framed or the plant potted with the look
of a dropped item.

### The signal

A machine's power is a number from 0 to 15, held by the blocks themselves: `world/signal.rs`
(shared) gives each block of the signal a `SignalBlock` (its kind, the block it breaks and sounds
like, its item) and keeps its state in `BlockData::level` (`signal::state`): the power of a wire or
of a daylight sensor, a lever on, a button or a plate pressed, a lever or a button on a wall, the
delay (1 to 4) and the output of a relay, the output of an inverter, the power (low four bits) and
the mode of a gauge, a ram out, an ejector triggered, the facing up or down of a ram, its head and
an ejector (their horizontal facing is the `direction`), and the last power a door, a trapdoor or a
fence gate received (`ON`). So the state is saved with its chunk and reaches the clients as any
block change; the client only draws it (`voxel.rs`, `of_signal`: `BlockLooks` keeps a look per
state of each block of the signal, a wire reaches out to what it is linked to, as a fence) and hears
it (`audio/blocks.rs`, `signal_sound`). A right click on a lever, a button, a sensor, a relay or a
gauge is simulated by both sides (`use_signal_block`), the ejector opens as a chest of nine slots
(`OpenContents::Ejector`). The blocks and items of the signal are engine blocks and items, named in
Rust because their behaviour is; their properties (break times, boxes, drops, light, flags) and their
recipes are in `assets/content/rustcraft/signal.ron`.

The rules: a wire carries the highest power around it, one less than a wire it is linked to (beside
it, or a block up or down where nothing blocks the way: `linked_wires`), and gives its power to the
components beside and below it; a source gives 15 (a sensor its level) to its six neighbours and
charges the whole block it is fixed on, as a relay, an inverter or a gauge charges the block it
points to; a charged block (`conducts`: whole, solid, not of the signal) passes that charge to its
neighbours, wires included, and the block a wire lies on passes the wire's power to the components
around it, not to wires. A relay gives 15 forward while it receives power from behind, after its
delay; an inverter gives 15 while it receives none; a gauge gives the power behind it (or the
fullness of the chest, barrel or ejector behind it, `fullness`) if not lower than the highest at its
sides, or the difference in subtract mode. A lamp lights while powered (`LitSignalLamp`, 15 of
light, which the light engine takes as any glowing block). A door, a trapdoor or a gate turns when
the power it receives comes on or goes off, so that a player may still open or shut it. A ram
receives from every side but its front, and pushes up to `MAX_PUSHED` (12) blocks into the first
free cell; what has no collision, a door or a block of the signal lying on another breaks, and
nothing moves past bedrock, obsidian, a block that holds something by its position (a chest, a
furnace, an ejector, a sign, a frame...) or a ram that is out. A grappling ram pulls the block in
front of its head back. An ejector throws the first stack of its nine slots: an arrow is shot, a
bucket of water or lava poured, an empty bucket filled, any other item thrown. `power_at(world,
pos)` is what any block at a position receives: what the powered rails and the logistics read.

The server simulates it (`server/src/world/signal.rs`, after the flow of the liquids): a
`SignalSim` keeps a queue of positions to evaluate and the actions to come by tick. Every block
changed in the tick (by a player, a fire, a flow) wakes the blocks the signal acts on within two
steps of it (`notify`), a chest whose contents changed the gauges beside it; a chunk loaded has all
its blocks of the signal evaluated again (`ChunkMap::take_loaded_chunks`), its pressed buttons
spring back in time and its sensors are followed, so the state of a world loaded is recomputed
deterministically. Each tick runs, in order, the plates (pressed by the feet of the players, the
mobs and the dropped items, let go 10 ticks after), the sensors every second (the daylight, 0 at
night, 15 at midday, of the cell under the open sky; inverted, 15 minus it), the actions whose tick
came (a relay's output after its delay of 2 to 8 ticks, a button let go, a ram pushing or drawing
back, an ejector throwing), then the queue: a wire changes at once and wakes its neighbours, so a
line of wires settles within the tick. The evaluations and the actions of a tick are capped at
`MAX_SIGNAL_UPDATES` (4096): the rest waits for the next tick, so that a large machine or a clock
never freezes the server. Everything runs in a fixed order (a queue, events by tick then order,
changes sorted), so a machine behaves the same each time. The server then drops the items of what
broke, throws what the ejectors threw, and lifts the players and the mobs standing where a ram
pushed a block, which makes lifts.

### The logistics

`world/logistics.rs` (shared) holds the rules of what moves the items of a base, and
`server/src/world/logistics.rs` runs them after the signal, every tick. The funnel, the conveyor
and the harvester are blocks of the signal (`SignalKind::Funnel`, `Conveyor`, `Harvester`): the
signal sets `state::LOCKED` on a funnel or a conveyor that receives power, which stops it, and has
a harvester act as an ejector does, once each time the power comes on (`Action::Harvest`). Their
state is in their block, and a funnel holds its items in a `Container` of which it uses the first
`FUNNEL_SLOTS` (5), as an ejector its first nine (`container_slots`): all of it is saved with the
world, and the client draws each block in its state (`voxel.rs`, `of_signal`).

- A funnel points down, or, placed against the side of a block, into it (`funnel_output`). Once in
  `FUNNEL_TICKS` (4) ticks, the funnels spread over them by position, each takes in the items lying
  on it (whole stacks, as they fit), passes one item of its first stack the target takes on
  (`insert`: a chest, a barrel, an ejector or a funnel in its slots, the two halves of a large chest
  one after the other; a furnace what it smelts from above and its fuel from a side; an alembic its
  ingredients from above, a fuel or an empty vial from a side), then takes one from the container
  above it (`extract_one`: the first stack of a container, what a furnace made, a potion an alembic
  is done with). The moves of a tick stop at `MAX_TRANSFERS` (512); the rest waits.
- A conveyor carries, at `CONVEYOR_SPEED` (1.5 blocks/s) toward its direction (away from who laid
  it), the items lying on it, drawn to the middle of the belt, and the mobs standing on it where
  they have room (the server); a player standing on it is carried by the movement both sides
  simulate (`conveyor_push`, in `apply_wished_direction`), so the client predicts it.
- A harvester reaps the ripe crops of the three cells in front of it (`harvest`, `growth::reaped`)
  and sets their sprout (a bush without its berries) in their place; the server rolls their drops,
  keeps a seed for the sprout, and puts the rest in the container behind it, or drops it where the
  crop stood (`signal.rs`, `gather`).
- An ejector plants a seed or a sapling it throws on the soil in front of it (`planted`), and the
  server feeds a food it throws to an animal in front of it that eats it (`breeding::feed`), which
  then wants a mate or grows up sooner; an animal not tamed is never tamed so.

The server notes where the funnels and the conveyors are (`Logistics`) from the chunks the signal
takes as loaded and the blocks changed in the tick. A chest placed beside a chest alone that faces
the same way, on its left or its right, joins it (`container::join_placed_chest`, in the placing
of a block): the `level` of each holds the side of the other (`container::joined_side`), which the
client draws as one chest two blocks wide, from the side as the chest sees it unturned
(`joined_side_unturned`, `VoxelShape::joined_chest`, then turned with the block), and a half removed or replaced leaves the other alone again
(`ChunkMap::set_block`, `remove_block`). The two are a large chest (`container::large_chest`):
they keep a container each, the player who opens either uses both, the first half in the slots
of a chest and the second in `second_half_slots` (after those of the anvil), and the server sends
the other half with the open chest (`PlayerUpdateEvent::open_chest_half`). The sort button of the panel
(`InventoryAction::Sort`) gathers the stacks of the open chest, or of the backpack, into full
stacks lined up by category and item; both sides simulate it.

The server counts the players who have each chest open, by the chest of its lid (the first half
of a large chest, `container::chest_lid`), and tells each player the lids open within 64 blocks
when they change (`world::chest_lids`, `ServerToClientMessage::ChestLids`): a player who closes
the chest, walks away from it or leaves no longer counts. The client (`world::chest_lids`) draws
such a chest as a model of its own, its body and its lid cut from its faces
(`BlockLooks::chest_meshes`), with the chunk material in the light of its cell; its cells go into
`ChunkMap::open_lids`, which the chunk meshes leave empty and see through, so its chunks are
meshed again once as it opens and once after it shut, never while its lid swings (90° in 0.25 s,
eased).

### The progress of a player

`players/progress.rs` (shared) is what a player achieved in a world, `Player::progress`, kept in its
save: 22 achievements, all earned through `Player::earn`, which ignores the creative mode: nothing
is earned there, though what was taken there is if held back in survival.
`world/progress.rs` (server) looks every 10 ticks at what a player holds and wears, where it is
(tiers, dungeons, lair) and the night it lives through; kills, trades, births, the bedroll and the
boss earn theirs where they happen, and so does an enchantment (`Player::enchant`). A player is told of its `Progress` alone, with what it has just earned, when it joins
and when it changes: the client shows toasts (`ui/hud/progress.rs`) and the Progress tab of the
Journal (`ui/menus/progress.rs`). `Progress::stats` counts the play time, the lowest height, the
blocks mined, the creatures beaten and the deaths, all but the time in survival only; it is sent
once a second at most, and shown on the same screen and in the credits.

`Progress::steps` holds the `FirstStep`s whose hint is over: `ui/hud/first_steps.rs` shows that of
the first one left, top left, with the keys bound, in survival, unless the Interface settings
turn the hints off, and never in a session of the official network (`SessionOrigin::network`).
The server sees the wood cut and the torch placed; the client tells
(`ClientToServerMessage::FirstStep`) the others, and those left after a while. The last points to
the achievements. A player saved before they were has them all done.

## One client frame

`GameSet` (`client/src/state.rs`) orders the in-game systems of `Update`; `game_plugin`
(`client/src/game.rs`) chains them:

1. **UiMode**: is a dialog open, or is the player typing?
2. **Input**: the camera, the selected hotbar slot and the view mode of the frame.
3. **Simulation**: block interactions, then movement, predicted on the local player; a
   crossed portal sets the camera's yaw and pitch.
4. **Reconciliation**: the states received from the server are applied.
5. **Camera**: the camera is placed on the player. Its eye, 0.8 above the centre that crosses
   the portals, goes into a ceiling portal before the centre does and comes out of a ceiling
   twin after it: while the segment from the centre to the eye goes into an open portal, the
   camera is drawn through that portal, from in front of the twin (`Portals::eye_through`,
   `draw_the_eye_through_portals`), never from inside the ceiling, and given back at the start
   of the next frame, for the inputs, the aim and the shots.
6. **Meshing** (in `PostUpdate`): the chunks are drawn by groups, cubes of 2 × 2 × 2 chunks
   (32 blocks a side, `GROUP_WIDTH`, `group_of`), each one entity with a mesh of its solid
   faces, and none when it has none: a frame costs the CPU for each entity, far more than for
   each face, but the GPU culls each mesh by its box, and a small box is culled more often
   (behind the camera, under the ground: about 21 000 groups with faces at a render distance
   of 64; looking at the sky, 0.7 million vertices drawn instead of 10 with the groups of
   4 × 4 whole columns before). The liquid faces of a group are kept on the CPU and drawn with those of the
   other groups of the same 4 × 4 columns, at every height, as one entity
   (`LIQUID_GROUP_WIDTH`, `LiquidRender`, `draw_stale_liquids`): blended, each liquid mesh seen
   is a draw of its own, sorted, which cost the render thread about 1 ms a frame with a liquid
   entity per cube. A group whose chunks changed gets a new mesh, built on the async compute
   pool, which has up to 8 threads (`app::task_pool_plugin`); the groups of the same columns
   taken together are one task, lit by one `LightVolume` (the light of a group reads the
   chunks one around it and the sky through those above: it is exact for a cube as for a
   column, since no light goes 16 blocks), with a task per chunk whose faces are put together
   when one group alone is meshed. A block that lets the sky through otherwise remeshes the
   groups under it down to the first chunk of solid rock (`lit_from_above`), as does a chunk
   that arrives or leaves above them. A chunk of air, or buried in stone, is not meshed. A group
   is meshed by how far it is from the player and the twins (`Shading`, in chunks along x or z,
   2 chunks of margin outward, at most 8 groups meshed again a frame): its dark faces merge
   across their ambient occlusion from 8 chunks, its faces are lit flat from 24, and from 32
   and 64 it is meshed from its blocks downsampled 2 and 4 times along each axis (`lod.rs`: a
   coarse cell is filled when half its blocks fill theirs, with the commonest block of its top
   layer), by the same mesher, drawn 2 or 4 times larger: about 5 and 20 times fewer
   triangles, the shape of a cliff or a shaft kept. A coarser group draws its faces against a
   finer neighbour as against air (a skirt, `skirts`), so that no gap opens where its ground is
   lower, and is meshed again when a neighbour turns finer. While
   chunks arrive, a group waits until its chunks and those of the columns along its sides are
   in, from the layer under it up (`WaitingChunks`; around the player and around each twin,
   `ChunkReach::areas`), which would each mesh it again, so that a group is meshed once; a
   chunk that arrives wakes the groups waiting under it (`WaitingChunks::woken_by`); at most
   1024 groups are meshed at once, the nearest columns to the player first, and about 200 000
   vertices are shown a frame. A vertex of a liquid or a dropped block holds its normal and colour in bytes and its
   atlas tile in a `u16` (`meshing.rs`), 32 bytes in all; a vertex of the solid faces of a group
   is packed in 16 (`meshing::PACKED`, `pack_vertex`: position and UV in 14 bits a coordinate,
   the UVs of each face shifted by whole blocks to start near 0, the light bytes as they are, an
   octahedral normal), which `chunk.wgsl` unpacks under `PACKED_VERTEX` for the prepass, the
   main pass and the shadows alike (`materials.rs`, `specialize`); its `Aabb` is computed with
   the mesh (`NoAutoAabb`). The CPU culls the groups out of each view's frustum, so that a view
   lists and batches only the few thousand in it, not all of the tens of thousands of entities
   (culled on the GPU only, with `NoCpuCulling`, every view batched every one: lot T7, a frame
   up to 3.8 ms shorter facing the sky at RD 64); then the GPU culls, for the player's
   camera when it has a depth prepass (Medium and up), those behind what the frame before drew in
   front of them (`OcclusionCulling`, `shaders.rs`; Bevy's two passes, the second testing what
   the first culled against this frame's depth, so that a turn drops nothing). A section has 16-bit indices
   while its vertices fit. The solid faces of a group are split by the side they face into
   buckets, an entity each (`meshing::BUCKETS`: the six sides, and one for the faces that face
   none or sway; a side with fewer than `MIN_BUCKET_TRIANGLES` goes with these, as each entity
   costs the CPU about 14 ns a frame; 1024 since lot T7): a bucket whose group lies wholly behind its faces as the
   player's camera sees them (`turned_away`, by the group the camera is in) moves to
   `TURNED_AWAY_LAYER`, which every camera but the player's draws and the sky light shadows
   (`SolidView`, `portal_chunks_layers_system`, when the camera changes group or the reach
   changes), so that the GPU no longer reads the faces it would cull one by one, a third of
   those in view on the rim. Only those within 12 chunks of the player
   and within its own reach cast shadows in every view, and those within 12 of the twin of a
   portal it approaches and within the reach the player will have there, but not of the player
   (`Approach`, `portal/approach.rs`, which follows the approach as the
   server reckons it and keeps a twin a chunk past the widest approach), in the views of the
   portal cameras only (`ShadowRole`): culled on the CPU, they are taken out of the shadow
   cascades of every other camera once Bevy has listed them
   (`keep_twin_shadows_to_portal_cameras`, after `CheckLightVisibility`; the meshing, which sets
   the roles, runs before `CheckVisibility`: `order_the_shadows`, `world/mod.rs`), so that around a close twin, among the player's
   own chunks at a render distance past 12, their long shadows at a low sun never reach the
   player's view. Bevy 0.19 filters the casters by the layers of the light, not
   of the view, but fits the cascades to each camera: the sky light shadows layer 3 too, the
   groups only portals show, so that through a far twin the portal camera draws the shadows the
   player sees after crossing (about 0.25 ms more of GPU at High and 0.5 ms at Ultra per portal
   view showing such a twin, linear up to 3 views: +0.76 and +1.43 ms; at 960×540 on an RTX 5060
   Ti, `bench_far_twin_shadows`; nothing without), and none of
   them ever casts in every view, as it would into the player's cascades from beyond its fog.
   And a fog of the colour of the sky hides the edge of the render distance:
   its colour (`sky_fog_color`, `camera/sky_fog.rs`), tonemapped by the materials, is the
   clear colour, which is not, so that a block wholly in the fog is the sky: it is found on
   the CPU, by Newton's method, from the LUT of TonyMcMapface that Bevy keeps in the main
   world (`ToneCurve`). The groups beyond the player's own reach
   (`ChunkReach::within`, the margin included), sent only for a portal, are on layer 3, which
   only the portal cameras draw: a group is spawned on its layer, and changes layer as the
   player moves (`portal_chunks_layers_system`, which goes through the groups only when the
   player's reach changes), culled on the CPU for that frame like a new view's chunks.
   The faces of the blocks a portal lies on, sides, tops or bottoms, are not meshed.

Then the portals are drawn (`client/src/portal/`, in `PostUpdate` before `GameSet::Meshing`
and the propagation of the transforms). A portal is a box hollowed half a block into its wall (or
floor, or ceiling), drawn by its inner faces, and a glowing rim, all built in the portal's frame
(right, up, normal): deeper than the near plane of the player's camera
reaches behind the portal while its eye is in the opening, and shallow enough that the boxes of
a pair on the two faces of a wall one block thick never meet. An open portal has a camera (`camera.rs`) that stands where the
player's camera would be if the space in front of the portal went on behind its twin
(`through · camera`), with the twin's plane as its near plane (Bevy's oblique `near_clip_plane`,
`projection.rs`), so that what lies between the twin and that camera is not drawn. It draws,
before the main camera, into an image the size of the window, which the portal's surface reads
where it is on the screen (`portal.wgsl`); it is on only while its portal is in view, from the
front, and within the player's fog: a portal wholly beyond it is not drawn and its camera is off
(`beyond_fog`). A portal seen again through itself, as two facing portals are, shows its view
too, down to three levels (`PORTAL_RECURSION`): its camera of level l + 1 stands where its
camera of level l would be through the portal, the player's camera being level 0, and draws
when that one draws and sees the portal's front, in front of the twin's plane (Bevy's frustum
leaves the oblique near plane out) and within its fog. The deepest level draws first (`order`
-l). Each open portal has two images: level l draws into image l % 2 and reads, on its own
portal, the image of level l + 1, so no camera reads the image it draws (wgpu forbids it). A
portal seen through another portal shows its colour. The main camera sees layers 0 and 1 (a
portal's view of level 1); the portal cameras see 0, the local player's body in first person
(2, `BODY_LAYER`: the player sees itself through a portal, not from inside its body; in third
person the body is on 0, and the sky light shadows both), the chunks only portals show (3,
which the sky light shadows too), never the arm and the item the player sees in its own hand
(4, `VIEW_MODEL_LAYER`, the main camera's alone: `player/hand.rs`),
and two of the three layers of each portal drawn (`camera_layers`): its stand-in in its colour,
or, for the portal's own cameras, the surface showing the next level when that level draws (its
colour at the deepest level, nothing past the camera's fog). A
lone portal shows its colour. The colours and the rims are not drawn for a camera behind their
portal's plane, from where the front of a portal cannot be seen: a portal camera always stands
behind the twin, inside its box when it is within 0.12 block of its plane, where it keeps the
plain projection. Its fog ends behind the twin where the chunks the client shows around it end
(`held_reach`), but never farther than the player's own fog, which under water it keeps
(`portal_fog`). The chunks shown around a twin are counted in shells, in the order they are
sent, as they arrive and their group's mesh is shown (`portal/held.rs`, `HeldAreas`): the
whole shells in front of the twin's plane are a box of chunks, and when the twin is among
them, the player's own chunks are another; each box reaches as far as its nearest face, a
face counting as far as the view can turn to it and not at all behind the twin. The fog opens
at `FOG_GROWTH` (96 blocks a second) and closes at once (`eased_reach`), so that a view
streaming in shows fog moving back, not holes nor terrain popping in.
The top and bottom of a box count only nearer than they are to the player at most, as the
player's own fog does not count them: the twin's box as high as the player's render distance
does not count them at all, so through an approached twin wholly shown the fog is the
player's own; a box reaching the bedrock (y = 0) has no bottom.
So looking down out of a far ceiling twin, the fog ends at the bottom of the chunks sent.
Through a close twin, the player's own chunks reach
past its fog, and the portal camera gets that fog as it is: crossing does not change it. The sun, the moon and the stars, parented to the local player, are drawn a
million blocks away (`CELESTIAL_DISTANCE`), on the far plane, unfogged and never
frustum-culled, so that every camera, a portal camera far from the player too, sees them in the
same direction; under water they are hidden. With the shaders, a portal camera gets what makes
the picture (HDR, the physical sky a frame after the player's camera, the rays of light, the
depth prepass) and leaves to the player's camera what it does to the whole screen, the portals
included: tonemapping, colour grading, bloom, SMAA or TAA; it shares the environment map of
the sky made for the player's camera. That map rests on two private internals of Bevy 0.19.1
(`give_portal_cameras_the_sky` in `world/rendering/shaders.rs`): `prepare_probe_textures`
takes once, for the camera of the map, the tables of the atmosphere (LUTs) of the first camera
with an atmosphere it finds (`AtmosphereProbeTextures`), and `TextureCache::get` hands the
textures of a descriptor to the cameras in the order they ask. So a portal camera gets its
atmosphere a frame after the map is made, and tables one texel wider (`portal_atmosphere`):
otherwise the player's sky could be drawn with a portal camera's tables, the ground of the
planet over the horizon. Switched off, the sky goes from the cameras a frame after its
atmosphere (Bevy's `extract_atmosphere` otherwise keeps it extracted, its medium gone, and
panics), the map is put aside (`put_the_sky_map_aside_while_off`), and its tables are taken
from the camera's render entity (`forget_the_sky_tables_while_off`, by the private name), so
that on again Bevy takes the camera's new ones; once off, the sky is shown again only after
every camera lost its atmosphere (`settle_the_sky`), however short the switch. The name needs
Bevy's `debug` feature, which `client/Cargo.toml` asks of `bevy_utils`. A test fails once Bevy is another version
(`the_sky_rests_on_the_internals_of_bevy_0_19_1`). Its image is in 16-bit floats at every quality, which hold
the colours before tonemapping with the shaders, and after it without. It draws the god-ray
haze, a layer 640 blocks wide of its own, centred under it (`follow_cameras_with_haze`): Bevy
draws every fog volume in every view, and its shader, changed, leaves out a volume tagged as
one camera's (`one_camera_offset`) in every view whose camera does not stand within half a
block of where it says along x, y and z and look within a degree of its way, so the player's
view never changes with the portals, not even under a floor portal stacked under a ceiling
portal, whose cameras stand straight above it, and a portal camera far off sees the haze the
player will see after crossing. Cameras that stand and look alike, as those of pairs side by
side whose twins are as far apart do, share one volume (`drawn_in`, the filter on the CPU):
each would draw the other's. The CPU's test of the look is stricter than the shader's by 1e-4
of cosine (`SHARED_LOOK` against `ONE_CAMERA_LOOK`), a hundred times what the sines and cosines
of desktop GPUs are off by, so that a camera never shares a volume its shader would leave out,
at the clamp of the pitch too; with looks 0.81° to 1.15° apart, it draws two hazes instead. Each view marches its own layer, about 0.6 ms of GPU at High and
1.3 ms at Ultra at 960×540 on an RTX 5060 Ti; leaving out another camera's volume costs a view
about 15 µs (`bench_portal_haze_per_pair`). If Bevy's shader text no longer matches, the game
logs an error and a unit test fails, and the haze is as before the portal cameras drew it: the
player's camera alone, with one volume, untagged (`HazePerCamera`). Out of the layer, above or under it, a portal camera's volume is stretched to hold
it (`haze_transform`), which Bevy then draws from inside: from outside it rasterizes the faces
of the volume, which the oblique near plane on the twin clips when the twin is in the layer, and
the view had no haze. The volume's offset carries the heights of the layer, and the changed
shader marches only between them (`START_IN_THE_LAYER`); the player's volume, which is the
layer, carries none (`one_camera_offset_uncut`), and its rays are marched as before. It draws it as the player's camera
does (same steps, no jitter: the player's TAA reaches its image only through the motion of the
portal surface; at level 2 and deeper, no more steps than High), through its oblique
near plane: Bevy's `volumetric_fog.wgsl` read the start depth of a ray with the near distance
only and ended the rays of the sky on the far plane, which the oblique matrix brings near, and
`world/rendering/volumetric_fog.rs` changes those two lines in Bevy's embedded shader before it
is loaded (the same result under a plain projection). It draws no ambient occlusion: Bevy's is
noisy and left to TAA, and through a close portal it measured as a seam. The horizon skirt, a ring closed at the bottom
so that no way under the horizon misses it, is drawn around each camera (`horizon.wgsl`), and
so is the overcast dome (`overcast.wgsl`). Under the weather, a portal camera copies the fog
and the clear colour of the player's camera, overcast and flashed, and its own fog behind a far
twin closes in as the player's does (`Overcast::fog_range`); the light, the exposure, the
grading and the wet ground are the same for every view. It is a `PrecipitationView` too: the
rain, the snow and the bolts are drawn around it, so they show through the portal around the
twin, clipped by its near plane. Its drops stop under the roofs by the twin: each twin of a
portal with cameras has an occlusion map of its own, centred on its opening
(`portal/weather.rs`, `ViewOcclusion`), and whether a view draws drops and bolts is its own
(`UnderWaterView`: the player's camera by its eye, a portal camera by the medium its twin opens
into; under water, neither). A strike within the shown reach of an approached twin draws its bolt, and each view
draws only the bolts struck within the shown reach of its own eye (`drawn_from`, cut in
`lightning.wgsl`): one by a far twin shows through the portal, not over the player's horizon.
A view that stops being a `PrecipitationView` loses the bind groups of both passes
(`forget_views_no_longer_drawn`), which would otherwise go on drawing it, and so does a view
in a frame that misses one of their bindings, rather than draw with last frame's. The systems of
the weather that follow one camera (the dome, the flash, the ears of the weather sounds) take
the camera of the world that is not a portal camera.
A shot is seen flying (`portal/shot.rs`): the prediction of the local player (its bolt 0.6
block ahead of its eye) and the server's `PortalShot` for the others write a `ShotFired`, from
which a bolt and its trail are spawned, moved at `BOLT_SPEED` (100 blocks a second) to the hit
point, where the bolt bursts into eight sparks (the fox's dust particles) and both are
despawned once the trail has shrunk into it. They are unlit and alpha-blended, brighter than
the portal's colour, four times more with HDR to bloom over the physical sky. What is drawn of
the portals is `ShownPortals`: while a placed shot's bolt flies, the client map's portals with
that portal as it was drawn (or none), else `None`, the map's as they are. `sync_portals`, the
portal cameras and the meshing of the chunks read it, so a portal, its opening sound and the
hole in its wall come when its bolt lands; the simulation, on the map, has it at once.
The rim fades out within 0.3 block of its plane, where only a player passing through stands,
and from where it would be a line down the screen. The aimed block is not outlined on the face
of an open portal. The chunks are culled on the CPU, per view, so a portal camera turned on
draws them from its first frame.

The sky follows the world clock (`ClientTime`): the sun and the moon turn around the player
(`celestial.rs`), and the clear colour and the fog go from `SKY_COLOR` at noon to a warm
colour at sunrise and sunset and a dark blue at night (`sky_color`, `camera/underwater.rs`;
the fog, `sky_fog_color`, shows as that colour once tonemapped);
under water the fog keeps the colour of the water. The clouds (`world/clouds/`) are cells of
12 × 12 blocks, 4 high, at y = 192, each with a density after a noise that repeats every 256
cells and has the same seed in every world, so that all the players of a server see the same clouds
with nothing sent. They drift east at half a block a second, from the clock, by the
`Transform` of their entity, so that culling and sorting see where they are; their mesh holds
the outer faces of a disk of cells around the camera, twice the render distance wide and at
most 1024 blocks, and is built again only when the camera enters another cell of the pattern;
it also holds a disk around the twin of each portal the player approaches (`Approach::twins`,
`quads_around`, each disk meshed on its own window, the faces of the cells two disks share
once), so that the clouds a portal camera shows there are those the player sees after
crossing.
Each face carries the densities of the two cells it lies between, and the shader shows it when
the threshold of the weather lies between them, so the clouds thicken without a new mesh;
under a clear sky the mesh holds only the cells full then, about a seventh of the faces, and is
built with the others as soon as the sky clouds over.
`clouds.wgsl` draws them unlit, tinted by the hour and by the side of each face, at 0.8
opacity and fading out at the edge; a child entity first writes their depth alone, so that
only the nearest face of a cloud is coloured and its opacity is the same from below, above
and inside. The player chooses Fancy, Fast (one flat layer) or Off in the Video tab
(`CloudStyle`, saved in `video.ron` with the render distance).
The seas of clouds of the veils (`world/clouds/veil.rs`) are drawn with the same material and
its depth-first child, one mesh per well with a veil, built only when `WorldSkyWells` changes:
cells of 4 blocks over the squares of the well lowered under the veil's bottom and those within
`SPREAD` (6) squares of them (hidden in the rock there, it meets the walls with no gap of sky:
one sample per square misses the air beside a wall), tops stepping
by 2 within 6 blocks of its top, sides down to a lower neighbour or to the bottom, a flat
underside. The `Transform` of a sea is the middle of its well, its mesh laid out around it, so
that culling and sorting see where it is. Its uniforms (`veil_uniforms_system`) take the tint of
the sky clouds, brightened by `cloud_brightness` under the physical sky, at
0.96 opacity, fading out over the last tenth of the render distance; the clouds of the sky
leave them alone (`VeilDrawing`). A camera inside a sea keeps the sky's fog: its clouds part
around the player's camera instead, in a bubble that only shows where it meets them
(`VeilParams::bubble`, `unparted` in `veil.wgsl`), which the portals' views see where it is.
A veil with a `flock` has that many birds, at most `Veil::MOST_BIRDS` (256: the server cuts a
mod's number in `ask_veil`, the client again in `flight_of`, as a step is quadratic in the
birds) (`world/flock.rs`): one entity per flock, its birds
dark V of two triangles drawn by one mesh whose positions are rewritten each frame. They fly as
boids (apart, aligned, together): one ball, drawn toward its own middle and wheeling around it,
one way then the other, while the ball roams in a slow loop over the covered cells
(`Flight::roaming`). They steer clear of an uncovered column within 10 blocks (the wall, a
needle), turn from the edge ahead, and slide along an edge rather than stepping out of a
covered cell, 20 to 110 blocks over the veil's top (`Flock::step`, pure and seeded). A flock
starts in the covered cell nearest a point at most 80 blocks from the camera toward that middle,
is despawned while the camera is over 256 blocks from the box it flies in, and spawned again
from its seed when it comes back.

A day lasts 20 minutes; a new world starts 75 s after sunrise (`NEW_WORLD_TIME`). The sun and the moon go round on a path that leans 30° from the
vertical, so they are never right overhead; `celestial.rs` draws them, and the stars, with
`CelestialMaterial` (`celestial.wgsl`) on the far plane: a square sun reddening near the
horizon, a square moon of 16 × 16 pixels that waxes and wanes over 8 days, and stars that turn
with the sky and show at night. The shaders (`world/rendering/shaders.rs`) are chosen in the Video
tab, Off, Low, Medium, High (the default) or Ultra (`ShaderQuality`, saved in `video.ron`), and
applied in game at once by inserting and removing Bevy's components on the camera and the
light of the sky: a physical sky (Bevy's atmosphere, in an HDR target, with an exposure that
follows the sun, bloom and colour grading), SMAA or TAA, water reflecting the screen
(`EFFECT_SSR` in `chunk.wgsl`), rays of light through a haze over the ground, ambient occlusion
in screen space and longer, sharper shadows. `bench_shaders` measures what each costs on the
GPU. The end-to-end tests draw without them unless a test asks (`Options::shaders`).

The weather the server tells (`ClientWeather`, `world/weather.rs`) is two levels, rain and
thunder, from 0 to 1, that ease towards it: each follows the smoothstep of a ramp that moves
linearly, 20 s from one end to the other, so that a storm rolls in and out gently and a
change turned back midway does not jump. A player who joins gets them at once, and they go
back to clear when the world is left. The debug overlay (F3) shows them. The wetness of the world is the client's
own too: it rises while drops fall, 40 s to soaked, and dries in 2 minutes.

Every effect reads these levels through its own curve, the sky leading the drops. The overcast
(`world/rendering/overcast.rs`) is `smoothstep(0, 0.5, rain)`, and a storm level darkens it
further. It greys and thickens the clouds, hides the sun, the moon and the stars, dims the sun,
turns the environment light down for a grey ambient light, lowers the saturation and closes the
fog in, never nearer than 48 blocks. What the shaders know of the weather is one storage buffer,
`WeatherShading` (`weather.wgsl`): the greys of the overcast at the horizon and the zenith, the
wind and how far it has carried what falls (summed on the CPU, `WindDrift`), the levels, the
wetness and the lightning, bound at 107 to every material that shows the sky (the chunks, for
their fog and the water's reflection, the horizon skirt and the overcast dome) and written in
place when it changes, so that no chunk's bind group is made again. The
dome is drawn on the far plane over the physical sky; without the shaders, the clear colour
and the fog take the same grey.

The rain and the snow (`world/precipitation/`) have no mesh and no entity: a render pass of
their own, in `Core3d` after the TAA and before the bloom and the tonemapping, builds every
drop, flake, splash and sheet of far rain from the vertex index and the time, and tests the
depth of the world by hand. Drawn before the TAA, thin blended streaks without motion vectors
would be smeared away. The climate map (`world/rendering/climate.rs`) tells each column's rain,
snow or nothing, from its biome, and the snow line turns rain to snow. The occlusion map
(`occlusion.rs`) is a 144 × 144 texture of the 9 × 9 chunk columns around the eye holding the
height at which what falls stops (any block but air and the decorations, water at its
surface), scanned again when chunks come and go and the same frame a block changes; a chunk
column not scanned yet, after a jump or in a new world, stops everything. The rain
rings the water in `chunk.wgsl`'s `water_normal`, in every preset that draws its waves.

In High and Ultra (`ShaderFeatures::wet`) the world gets wet; elsewhere the wetness reaches the
shaders as 0 and every wet term is skipped. The chunks bind the occlusion map at 108, so that
`chunk.wgsl` wets only the faces the rain reaches, and each block texture has a surface
(`WetSurface`, in the texture table) saying how much it darkens, how glossy it turns and
whether puddles gather on it. The sheen and the puddles reflect `sky_radiance`, not the world:
the ground is drawn before the frame the water's reflection reads.

A `LightningStrike` becomes a `Strike` (`world/lightning/`). Its bolt is grown from the seed by
a small PRNG of our own (`bolt.rs`), so every client draws the same, and flashes in two or
three strokes over half a second. A second pass after the TAA (`render.rs`, `lightning.wgsl`)
draws its channels, held in a storage buffer, as ribbons facing the camera, added to the frame
far brighter than white for the bloom; a strike beyond the render distance draws no bolt, only
its flash in the clouds, which fades out by 1,500 blocks, where the thunder is no longer heard.
The flash reaches the shaders through `WeatherShading` (the struck block and the direction of
the flash in the clouds) and lights the sky, the clouds and the faces open to it, and the
ambient light and the exposure jump with it. The strikes are aged in `PreUpdate`, before every
system that reads the flash.

The sounds of the weather (`audio/weather.rs`) play on their own Weather volume. The thunder
of a strike is delayed by its distance at 340 blocks a second, cracks within 48 blocks and
rumbles farther, and is not attenuated by Bevy's spatial sound, which would silence a strike
100 blocks away: its emitter is kept 2 blocks from the ears toward the strike, its volume set by
hand. Three loops, the rain in the open, the rain drumming on a roof and the wind, play all
along, their volumes following the weather, the share of rain and snow around, and how open the
player stands, found by rays read against the occlusion map; under water they are muffled.

A block may be heard by a loop (`ambience: "waterfall"`, `sounds/waterfall.ogg`). The meshing
counts such blocks per chunk and their centre where it reads the block ids (`AmbientBlocks`,
by a table of `BlockLooks`), and each group meshed replaces its sources in `AmbienceSources`,
which drops those of an unloaded chunk (`audio/ambience.rs`). Up to 4 loops play, on the
Effects volume, at the nearest sources within 64 blocks (`loops_to_play`), louder the nearer
and the more blocks, the loops of one sound softened together so that their sum is no louder
than the loudest of them (no clipping); a loop follows its sound to the next source rather than starting again,
fades in and out, and is kept 2 blocks from the ears toward its source, as the thunder.

The network is polled in `PreUpdate`, every frame, and the inputs are uploaded in
`FixedUpdate`. A message of chunks of 4 KiB or more is decoded on the compute pool, and the
messages are applied in the order they came (`DecodingChunkMessages`), about 1024 chunks a
frame at most.

The client has one plugin per domain, registered by `game_plugin`: `camera`, `input`, `mob`,
`network`, `player`, `portal`, `ui::hud` and `world`. The player's camera is the one with a
`CameraController`. The menus have their own plugin
(`ui::menus::menu_plugin`), and so do the sounds (`audio::audio_plugin`), heard in the menus
too. The gameplay sends messages (`BlockChanged`, `LocalPlayerMoved`, `PortalOpened`) that
`audio` turns into sounds, a portal that opens and a passing through one included, from files
of other sounds; the sound files in `assets/sounds/` are made by `tools/assetgen/generate_sounds.py`, and
mastered by family by `tools/assetgen/sound_master.py` (`just audio-lint` checks them). Each
creature has its voice (`audio/creatures.rs`): a `CreatureVoice` on each mob drawn times its
cries, and follows the actions the server sends: a hostile that starts to `Chase` is heard
approaching, again every few seconds while it hunts, and one that starts to `Attack` strikes;
`MobHurt` carries the kind, for its own hurt. The sounds of the later features (`audio/cues.rs`, files by
`tools/assetgen/generate_feature_sounds.py`) are read from what the server already sends, nothing
added to the protocol: the armour worn and the bow drawn of each player (put on, taken off, or
gone in a hurt: broken), the arrows that vanish (in flight near a player or a creature: a hit;
stuck near a player: picked up), `ItemPickedUp::orb`, the level, `TradeUpdated` (an offer left
that goes down was taken), a click on a disabled offer or enchantment (refused), `Mob::in_love`,
`Mob::tamed`, `Mob::born` (first seen in its first two seconds), a mob's feet going into water
after a second out of it, and the resources of the HUD (`DepthReached`, `JustEarned`, `NearBoss`,
a `Credits` spawned: the victory in a game). Each is rate-limited; the stings play on the Music
volume, the screens' on the Interface one, the first-step hints none. The music (`audio/music.rs`) is made by
`tools/assetgen/generate_music.py` into `assets/music/`: a `MusicScheduler` plays one piece at a time,
with minutes of silence between them, chosen for the mood of the moment it starts in (the title
in the menus, the day, the night, the underground below y 50). It fades a piece out early only
when the kind of moment changes: leaving the menus, or a boss fight, which later code asks for
with `MusicMoodOverride(Some(MusicMood::Boss))`. It plays on the Music volume. The sheep
model, `assets/models/animated/Sheep.glb`, is built in Blender by `tools/assetgen/generate_sheep.py`, and
those of the other animals by `tools/assetgen/generate_animals.py`. `GameState`
goes from `Menu` to `PreGameLoading` (connection and textures) to `Game`.

## UI widgets

`ui/theme.rs` holds the tokens of the visual system: colours, spacing, font sizes and bevels,
read from `assets/ui/theme.ron` at start-up (a copy built into the game stands in when the file is
missing) and through a function each, `theme::accent()`. A dev build reads the file again when it
is saved (`ui/theme/watch.rs`) and rebuilds the screens shown (`RebuildScreens`).
`ui/widgets/` holds one file per widget, plus `focus.rs` (Tab navigation, the focus ring, arrow
navigation) and `scale.rs` (the UI scale that follows the window height); `widgets_plugin` adds
them all, in `app::add_client`. A widget is a headless `bevy::ui_widgets` widget, or
`EditableText` for a text field, dressed with our visuals, a `TabIndex`, an accessibility role
and a label. A text field triggers `Submit` (Enter) and `Cancel` (Escape) on its input, after
`EditableTextSystems` has applied the edits of the frame. `UIMode::Typing` means that the focus
is on an `EditableText`. `slot.rs` is an item slot: its icon at twice the size of its texture,
its count, its number in the hotbar, the durability bar of a worn tool and its selection. `tooltip.rs` is the one tooltip by the
cursor, for any hovered entity with a `Tooltip`. The inventory is one panel whose bottom row is
the hotbar, and every change to it is an `InventoryAction` predicted by the client and applied
by the server. While a chest is open, its slots take the place of the crafting row. The
gestures that last longer than a press are in `ui/hud/inventory/gestures.rs`: the drag of the
held stack over cells, sent on its release with a preview of its counts from the shared
`drag_plan`, the double clicks, and the inventory tweaks of Mouse Tweaks, Shift+drag and the
wheel, all in the `CellGestures` resource. The item
browser (`ui/hud/item_browser/`) shows beside the open inventory, in `HudBottom` with it, every
item of the game: `catalog.rs` orders and searches them, `layout.rs` gives the columns that fit
the window (8 to 4, the panel sliding left to leave them room, else a drawer of up to 6 over the
right edge). In Creative, items come out of it: `creative.rs` decides what a gesture on the
catalog does, and `catalog_actions` sends it as an `InventoryAction`, as the inventory's clicks
are sent; the observers of the panel (Enter in the search, `+ Fill grid`) leave their request in
`BrowserRequests` for it, since an observer runs outside the frame's input. It is also the recipe
book: `view.rs` shows the
recipes or the uses of an item instead of the catalog, as cards built when the view changes, from
the read-only recipe API of `shared::world::crafting` (`recipes`, `recipes_for`, `uses_of`,
`missing`, which counts the inventory and the crafting grid), with a history in
`ItemBrowserState`; `recipes.rs` holds its texts. `bookmarks.rs` keeps the items the player bookmarked with A, for the world being played: read from `item_browser.ron` in the game folder when a world is entered (keyed by `SessionOrigin`: a world by its name, a server by its address as typed), written at each change, and shown as a row of slots above the catalog that are catalog slots too (`CatalogSlot` with `BookmarkSlot`), so that every gesture of the catalog works on them. R, U and A act on the same slot, `KeyedSlot`: the focused one while its ring shows, else the hovered one. Tab walks the panel and the browser together. `dialog.rs` is a modal over the screen: its focused action (Cancel, in a
confirmation) takes the focus, Escape closes it, the focus comes back where it was, and it
closes in `PostUpdate`. `hints.rs` is the key-hint bar at the bottom of a menu and its key caps,
whose arrows are drawn in Fira Mono. `tabs.rs` and `segmented.rs` are rows of options on a
`RadioGroup`; `slider.rs` moves by 5 % steps with the arrows and the wheel, which only moves the
slider under the cursor (`scroll.rs` turns the wheel and the trackpad into whole steps).
`list.rs` is a scroll list with its scrollbar, shown only while the items overflow, and its
selectable cards: a card is selected by taking the focus, the list is one tab stop (the selected
card), and ↑ ↓ Home End move between the cards. A notch of the wheel moves a list by its own
`WheelStep` rather than Bevy's 100 px: one card in the world and server lists, one row in the
controls, three lines in the chat; a trackpad's pixels pass through unchanged. `dialog.rs` also
builds form dialogs, with text fields above the buttons: Enter in a field or the primary action
triggers `DialogSubmit`, and the caller confirms the submission by closing the dialog with
`close_dialog`; Escape in a field closes the dialog. Once its fields hold their first values,
and after each change, a form dialog triggers `FormChanged` with their values and which ones
were touched; the screen checks them and hands the messages and whether the form can be
submitted to `apply_form_check`. A field built with `reserve_error` (`text_field.rs`) keeps the
room of its one-line error message, so that a message appearing moves nothing. The Singleplayer
screen (`ui/menus/solo/`) rebuilds its world list from the disk after every change, with
`list_worlds`. The Multiplayer screen
(`ui/menus/multi/`) rebuilds its server list from `servers.ron` after every change, and asks the
statuses and resolves the host names on threads (`InFlight`), so a frame never waits for the
network. A dialog and a key capture take Escape through `FocusedInput<KeyboardInput>` and finish
in `PostUpdate`; the handlers that read `ButtonInput<KeyCode>` in `Update` (the Escape of the
main menu, of the world and server lists, of the settings and of the pause menu, and the New
world opener, Ctrl+N) skip while a modal is open (`modal_open`: a dialog, or the quitting card),
a text field has the focus, a key is being captured or, for the pause menu, the settings are
open. The Skin screen (`ui/menus/skins.rs`) lists the skins of the game
(`shared::players::skin::BUILT_IN_SKINS`, drawn by `tools/assetgen/generate_skins.py`) and the PNGs of
the `skins/` folder of the game folder, where a file dropped on the window is copied
(`FileDragAndDrop`); a 64x32 skin is widened to 64x64 by mirroring its right arm and leg
(`player/skin.rs`). Its preview is the player's model (`spawn_player_model`) on a layer of its own
(`PREVIEW_LAYER`), drawn by a `Camera3d` into an image the screen shows; the main menu shows it too, beside its
column of buttons, between the player's name and the Skin button (`spawn_home_preview`). The choice is saved in
`skin.ron`; `ChosenSkin` holds it with the `PlayerSkin` sent in `AuthRegisterRequest`: a name, or
the 16 KiB of RGBA of an imported skin. The server keeps the validated skin on the `Player` (not
saved) and every `PlayerSpawnEvent` carries it, so a client builds the model of each player from
the asset of a skin of the game or from an image of the pixels. What a player holds is the item
of its selected hotbar slot (`Inventory::in_hand`), which the server puts in each
`PlayerUpdateEvent` so that the others see it: `player/hand.rs` draws it in the right hand of
every model, under the arm, with the meshes of the dropped items (a block as a small cube, any
other item as its thick picture), and, for the local player in first person, in a view model
hung from its camera: its right arm, cut from its skin, and the item in the lower right, which
bobs with the walk, swings with the strike of the arm, pushes forward when a block is placed or
an item used up and goes down and up again when the item changes. Its materials are unlit copies
dimmed with the ambient light, and its frame stretches with the field of view, so that a zoom
does not enlarge it. The connecting card reads Escape the same way: no dialog or field exists there. The
settings are one screen (`ui/menus/settings/`): a `MenuState` in the menus, an overlay above the
game from the pause menu. `progress.rs` is a progress bar: a sunken track whose `OK` fill
follows the value its screen sets on `ProgressBar`, told as a percentage to accessibility. The
connecting card (`ui/menus/connecting.rs`) and the error card (`ui/menus/connect_error.rs`)
share a width and the centre of the window, so that the one takes the place of the other; the
error card is a dialog spawned with `spawn_dialog_with_hints`, whose hints replace the dialog's
own (no `Tab Move` when the card has a single action). `button.rs` builds every button, and
`set_label` changes the text of one together with its accessible label. `toast.rs` shows short
messages at the top-right of the window (`show_toast`, an `Info` or an `Error`), which go by
themselves after 3 s, take no click and no focus, and outlive the screen that showed them.

The Account dialog (`ui/menus/account.rs`) is opened by the name button of the main menu, or the
name dialog when `--player-name` was given. Logged out, one form dialog has the Log in and Create
account tabs (`spawn_tabs`) over three fields, the confirmation being hidden on the first tab
(its `TabIndex` goes to -1); "Forgot password?" and "Play offline as..." close it with a `Follow`
screen, which opens on the next frame in `NextDialog`, once the focus is back. A call to the hub
(`account/hub.rs`) runs on a thread (`InFlight`) and `poll_call` takes its answer: the account
becomes `Account::LoggedIn`, is saved to `account.ron`, and the `Renewal` is asked for a
certificate at once (`ask_now`); the refusals of the hub go under their field (`FieldError`) or in
a toast. Making or recovering an account shows the recovery code in a dialog that Escape shows
again: only its button ends it. `EditableText` has no password masking in Bevy 0.19, so a password
field keeps its text transparent and a sibling `Text` draws one bullet per character over it.
Opening the dialog of a logged-in account asks the hub for `GET /v1/me`; a 401 logs the account
out. The end-to-end tests (`e2e/account.rs`) run it against the stand-in hub of
`account/test_hub.rs`, whose URL they give `Options::hub`.

The Multiplayer screen has two tabs, Servers and Hosted worlds, each a `MenuState` of its own
(`Multi`, `Hosted`) whose tab bar opens the other. The Hosted worlds tab
(`ui/menus/multi/hosted.rs`) asks the hub `GET /v1/me` then `GET /v1/realms` on a thread
(`HubCalls`, on the screen's root, which drops its calls and their answers with it) when it
opens, on Refresh (F5), when the account changes and after each change it made, and builds its
cards and its detail pane again from each answer; one listing at a time, the newest: a new one
forgets the one still waiting, and Refresh waits for it. Logged out, it offers the Account
dialog (`NextDialog`); a session the hub refuses (401) logs the account out through
`end_revoked_session`, as at start, and the dialogs of the tab (`HostedDialog`) close when the
account changes, without their action (`dismiss_dialog`, as Escape). The buttons follow what the player is to the world (`standing`): Join for
everyone but while the world stops, Members for the owner and the operators (read-only for
them), Stop and Delete for the owner, after a confirmation; Create a world shows when the
account has the `host` role and room in its `realm_quota`. The form and the Members dialog wait
for their call (`busy`), and say under their field why the hub refused. Its dialogs are in `hosted_dialogs.rs`: the form of a new world sends the
names of `GameMode`, `Difficulty` and `WorldPreset` (kebab-case, no single biome) as the
server's flags take them, which a test checks against the hub's allowlist
(`hub/agent-protocol/src/allowlist.rs`). Joining a hosted world (`network/hosted.rs`) opens a
session whose `SessionOrigin::Server` has its `realm`, and an empty `ip` and an unspecified
`address` until they are known: `HostedStart` asks the hub to start the world (`POST
/v1/realms/{id}/start`, which only says where a running world is; up to 200 s, above the 3
minutes the hub gives its agent), then asks its status port (`StatusProbe`) every 500 ms for 60 s
at most from the hub's answer, on a thread that stops asking once a cancel dropped
`HostedStart`, while the connecting card shows Starting the world...
(`ConnectStep::StartingHostedWorld`, the first row as for the closing of the last world). The
launch of a local server and the connection stand down meanwhile; `wait_for_hosted_world` then
hands the address over to `init_server_connection`, or ends the session with
`ConnectError::HostedWorldFailed` and the hub's message on the error card, whose Try again starts
the world again and whose way back is the Hosted worlds tab (`list_of`); a refused session ends
it with `ConnectError::HubSessionEnded`, which logs the account out and has no Try again. `TestHub::routes`
answers by method and path, for the end-to-end tests of the tab (`e2e/hosted.rs`).

The pause menu (`ui/menus/pause.rs`) is a modal, spawned when Escape opens it in the game and
despawned when it closes, so that it always opens on Back to game and Tab stays inside it. Its
title is "Game menu", not "Paused": the server keeps ticking beneath it. A world has Back to
game, Settings, Save now and Save and quit to title; a server has Back to game, Settings and
Disconnect, as a server is not the player's to save. The hotbar, its item name and the reticle
are hidden beneath it and beneath the settings it opens over the game. Save now sends the save
request and waits for the embedded server's `SaveCounter` to move, then says "World saved" in
a toast, or "Could not save the world" after a failure or 10 s; an autosave that fails says so
too, once. While the game is left, every button is disabled and the leaving one reads
"Saving...".

The top-right corner of the game is one column (`ui/hud/corner.rs`): the minimap, then the FPS
counter, so that they never overlap; the toasts keep below it (`ToastsBelow`). The minimap
(`ui/hud/minimap/`) is drawn on the CPU from `ClientWorldMap`, with no message of its own:
`MinimapSurface` keeps the top visible block of each column (glass and plants are seen through,
water keeps its depth over its floor), one tile of 16 × 16 per column of chunks. A column is
scanned again when one of its chunks arrives or goes (`ChunkLoadEvent`, written by
`network/world.rs`), at most `COLUMNS_PER_FRAME` columns a frame and the nearest to the player
first; a `BlockChanged` scans its own cell only. `compose` turns the surface into the 128 × 128
pixels of an `Image`, a block per pixel (or 2, or 4, zoomed out), north up, in the colours of the
top textures of the blocks (`MinimapColors`), the relief shaded from the north; it is drawn again
only when the player steps onto another column, the zoom changes or the surface does. The arrow
of the player, turned by the camera, the dots of the other players and of the mobs and the
coordinates are UI nodes over it. Like the hotbar, it hides under the pause menu and the
settings; the Interface tab shows or hides it (`InterfaceSettings::minimap`).

`ViewSettings` (`camera/settings.rs`, saved in `view.ron`) holds the mouse sensitivity, set on the
Controls tab, the field of view and the fullscreen, set on the Video tab. `fov_system`
(`player/stance.rs`) eases the camera to that field of view, which the sprint and the zoom
scale.

The Journal (`ui/menus/journal.rs`) is one screen over the game whose tabs are the progress
(`ui/menus/progress.rs`), the Codex (`ui/hud/codex`), the world map and the rules of the world
(`ui/menus/rules.rs`): each draws its content under the parent the Journal gives it. Its key
(`GameAction::OpenCodex`, F1) opens it on the tab seen last (`JournalState`) and closes it, and
the pause menu, the links of the item browser and anything else open it on a tab with the
command `OpenJournal`.

`M` opens the Journal on the world map (`ui/hud/minimap/world_map.rs`): the
same surface, all of it, drawn by `compose_world` tile by tile into one image at a block a pixel,
again at most every 250 ms while the surface changes. The UI scales that image (1 to 8 px a
block) and moves it, so that dragging, the wheel (around the cursor) and `=` / `-` never draw it
again; the arrow and the dots are its children, placed in percent of it. It follows the player
until dragged, and Space centres it again. It joins `Overlays`, so the HUD hides under it, and
closes on `M` or Escape.

The waypoints and the paper maps (`ui/hud/minimap/cartography.rs`) come from the server
(`Cartography`, filled by `network/world.rs`). The waypoints are marks over the minimap (home and
the last death held at its edge) and on the world map with their names: home (the bedroll, or the
spawn of the world), the last death, the villages, dungeons and lair found, and the markers named
by the player. A click on the world map that ends no drag (`WorldMap::dragged`) opens the editor of
a marker, a name and one of `MARKER_COLORS`, sent as `PlaceMarker`; a right click on a marker sends
`RemoveMarker`. Each paper map received is drawn into an image of 128 × 128 (`paper_pixels`: the
minimap's colours on paper), shown at the bottom right while it is in the selected slot, with the
arrow of the player, and on the front of the frames of maps as an unlit quad. The compass
(`player/compass.rs`, `HomeNeedle`) points home as the depths compass points to the lair.

The chat (`ui/hud/chat.rs`) is a log of the last 100 messages with their times, over the field
to write in, at the bottom-left above the hotbar; closed, the recent lines stay over the game
for 7 s, then fade. The pixel font lacks many accented letters (é, è...): a message with a
character the pixel font lacks is drawn whole in Fira Mono, never with a missing letter in the
middle, and so is the text being written (`font_for`, `match_the_field_font`).

A command being typed is completed (`ui/hud/chat_completion.rs`): a panel over the field shows
the usage of the command with the argument being typed, or what the server would answer to a
wrong line, and lists the values the word may become; the field shows the rest of the chosen
one, or the arguments left, in grey after the caret. Tab takes it, Up and Down choose another
while the panel lists some (else they recall the sent messages), and Escape hides the panel
before it closes the chat. The panel is spawned once and only written to: a node spawned in
`PostUpdate` is laid out a frame late, and the panel would flicker at each letter.

## Saves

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

## Hub

The hub is a service apart (`hub/`, its own Cargo workspace; `hub/README.md` has its routes, options
and the deployment). It builds from the same toolchain and shares `crates/protocol` with the game, and
no game crate depends on it: a game talks to it over HTTPS and JSON.

| Part | Files | Role |
|------|-------|------|
| The hub | `hub/src` (`accounts`, `sessions`, `certificates`, `admin`, `realms/`, `network/`, `hosting/`, `friends/`, `maintenance`) | axum over Postgres (`hub/migrations`, applied at start). Accounts with Argon2id passwords and recovery codes, bearer sessions, certificates of devices signed with the hub's Ed25519 key, the list of revoked ones, the hosted worlds, the official network and the friends. |
| The realm agent | `hub/realm-agent`, types in `hub/agent-protocol` | The only holder of `docker.sock`. It takes newline-delimited JSON requests (`start`, `stop`, `status`, `archive`, `purge`) on a Unix socket, checks them against the game's names (`allowlist.rs`) and runs one container per world. |
| In the game | `client/src/account` (`hub.rs` calls, `file.rs` is `account.ron`), `client/src/network/hosted.rs`, `ui/menus/account.rs`, `ui/menus/multi/hosted*.rs`; `server/src/hub.rs` | The Account dialog and the Hosted worlds tab, and the server's side of `--auth hub` and `--realm`. |

Three flows cross the hub:

- **Joining a server with an account.** The client logs in (`POST /v1/sessions`), then a
  `Renewal` thread asks `POST /v1/certificates` for a certificate of its device key, valid 7 days,
  and renews it in the background. The server (`--auth hub`) reads the hub's keys (`/.well-known/rustcraft-hub`) at its
  start and the revoked certificates every hour. A join carries the certificate and a signature
  of the server's challenge and of the address the player dialed; the server checks them alone.
  Changing the password, recovering the account or suspending it revokes its certificates.
- **Starting a hosted world.** `POST /v1/realms/{id}/start`: the hub takes the lowest free slot
  (at most `--max-running` at a time), renews the world's realm token (only its hash is stored),
  and asks the agent to start `rustcraft-realm-<uuid>`, which publishes the UDP ports
  `base_port + 2n` (game) and `+ 1` (status). The client then asks the status port of the
  world until it answers (`network/hosted.rs`) and connects as to any server. The hub's
  `realms::monitor` probes it too (`realms::probe`) and moves the world through `starting`,
  `running`, `stopping`, `stopped` or `failed`, and stops it after 10 minutes without players.
- **The members of a hosted world.** The server of a world (`--realm <uuid>`, the token in
  `RUSTCRAFT_REALM_TOKEN`) reads `GET /v1/realms/{id}/config` at its start and every minute: the
  owner and the members decide its whitelist and its operators, so a world has no `ops.ron`.
  A refused token (the world was stopped or deleted) ends the server after it saves.
- **The official network.** Its lobbies and game instances are realms of kind `lobby` and `game`
  (`realms.kind`), without an owner, run by `hub/src/network/` on a budget of their own
  (`--network-max-running`). `GET /v1/network`, on a session, answers the running lobby with the
  fewest players (`{lobby: {host, port}}`), or `{lobby: "starting"}` while one starts, which it
  does when none runs or all are full; and the games being played. Their config is `public`:
  no whitelist, the hub's admins as operators. The agent runs them with the profile of their kind
  (`[profiles.lobby]`, `[profiles.game]`), `--network-pack <pack> --ephemeral --world-type void`
  and a tmpfs for a game folder. The server's image (`deploy/docker/Dockerfile`) carries the network packs,
  their mods built and without their sources, in `/usr/local/share/rustcraft/network/`, beside
  the `content/` of its `--assets-folder-path`, where `--network-pack` looks for them; the
  deployment is `hub/README.md`, "Official network".
  Its servers call `/v1/network/{queue,lobby,phase,results}` with their realm token: the queue
  sends a player to the waiting game instance with the most players but full ones, or starts one;
  the results of a round, taken once per start of an instance, credit coins and records in
  `network_profiles` and `network_stats`, which `GET /v1/network/profile` shows. The games and
  their coins are a catalogue, `hub/network.example.toml` (`--network-config`).
  The config of each of their starts holds a netcode private key, and each place the hub gives
  a connect token for the account (the authenticated transport, "Network").
  Moderation (`hub/src/network/moderation.rs`): the config of a public realm lists the accounts
  muted (`network_mutes`), whose chat its server refuses (`Permissions::is_muted`, read again
  every minute), and `/report <player> <reason>` goes to `POST /v1/network/reports` from a thread
  (`network/realm.rs`), into `network_reports`; the web admin's Network page lists the instances,
  the reports and the mutes. Every server takes 5 chat messages in 10 s from a player at most
  (`ChatRate`, `server/src/network/broadcast_chat.rs`).
  Groups (`hub/src/network/parties.rs`): each server of the network tells
  `PUT /v1/network/parties` every 2 s who is connected (`server/src/network/party.rs`), and hands
  its players what the hub answers (their group, its notices, where their leader took them);
  `/party` goes to `POST /v1/network/parties/command` from a thread. The queue of a group's
  leader places the whole group in one instance (`docs/MINIGAMES.md`, "Groups"). The Game Night of
  a group (`hub/src/network/nights.rs`) moves on with the same poll, which places the group in
  its next game and tells each member the standings (`docs/MINIGAMES.md`, "Game Night").

`maintenance` runs the hourly and daily chores (old sign-ups and sessions, names of deleted
accounts, archiving and purging worlds). The deployment (`hub/compose.yaml`, `deploy/systemd`): Compose
with Postgres, the hub on `127.0.0.1:8080` behind Caddy, the agent with no network, and the worlds on
a Docker network of their own whose published UDP ports a `DOCKER-USER` rule is the only way in to.

## End-to-end tests

`main.rs` builds the `App` and hands the wiring of the client to `app::add_client`
(`client/src/app.rs`). The end-to-end tests (`client/src/e2e/`, compiled for tests only) call
the same function on an `App` with a surfaceless window, so they run the client that players
run: a `Harness` finds elements by their text, `Name`, marker or accessibility role, injects the
mouse (including the window events of picking) and keyboard as messages, and draws the cameras
into an image for the golden screenshots and the review snapshots. In game, the tests go through
the integrated server, on wall-clock time; it runs no mod but those a test puts in the `packs/`
folder of its game folder (`GameFolder::with_probe`, or a `pack` line of the file of
`e2e/places.rs`, which takes pictures of any place of a seed). How to write one is in the README.

## Known limits

- Outside of the official network the transport is not authenticated
  (`ServerAuthentication::Unsecure`): a client announces its own id, which is the hash of its
  player name, and the save of a player is found by that id. This is fine among friends, not for
  a server open to anyone: such a server runs with `--auth hub`, where the id must be the one of
  the account the player proves. Even then only the handshake is checked: the packets after it
  are not authenticated, so someone who can forge the player's UDP address can speak for it,
  and since a client picks its own id, someone who connects in a loop with a player's id keeps
  the player out (each attempt is dismissed after 5 s, `AuthTimeout`). The servers of the
  official network run netcode's secure connect tokens, issued by the hub ("Network"); hosted
  worlds and dedicated servers could take them the same way, from a hub that issues tokens for
  them.
- Block interactions are processed once per input, so once per rendered frame of the client:
  a client with a higher frame rate breaks blocks faster.
- A rider is not saved on its mount: a player who joins again stands where it sat. The passenger of a
  boat is carried by the server, a tick behind its rower. A horse's coat and gifts are rolled by the
  server, so a horse of an older save gets them the first tick it moves.
- A player is not held back by the mobs it pushes; the animals of a chunk are born once, as a
  player first comes near: a herd led away is gone for good.
- What `/give` finds no room for falls at the feet of the player up to a backpack of it (36 stacks);
  the rest is lost, and the answer says so. The item browser of creative puts into the inventory
  what fits of a stack taken from it, and forgets the rest.
- A name given at an anvil is checked by nobody: a server shows any word a player writes on its items.
- A player who dies loses its inventory for good unless it comes back
  for it within the 5 minutes its items lie there, which count on even where no player is.
- The Gnawer and the Stumpling find their way to their prey (`mob::path`, an A* of at most 400
  nodes within 24 blocks, looked for again every second or when the prey moves 2 blocks, 1600
  nodes a tick for all), but a prey farther round than that is walked at straight, toward the
  nearest cell met. The Roller still rolls straight, the Drowner keeps to the water, and the
  flyers fly straight. A Stumpling opens doors and leaves them open; no hostile breaks a block.
  The spawning ignores the game mode, so hostiles still spawn around a creative player, though
  they leave it alone.
- Nothing proves who a player is: a server knows its operators, bans and whitelist by name
  only, and a player may join under the name of an operator.
- A world still loading 10 s after the quit is stopped with the process: its server cannot be
  told to stop before it accepts the player. Its files are written atomically, so the save stays
  readable.
- Chinese, Japanese and Korean characters and emoji are in neither font, the pixel font nor Fira
  Mono: they show as missing glyphs in the chat.
- An accented letter pasted into the chat field may show for one frame in the pixel font, as a
  missing glyph, before the field switches to Fira Mono.
