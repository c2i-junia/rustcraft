# Architecture

This is the map of the repository: where things are, and what must stay true. It says where to
look, not how each part works; that is in [docs/reference/architecture/](docs/reference/architecture/README.md),
one page per part, and in the doc comments of the files named there. Read this page before your
first change, and again when a change crosses a frontier named below.

## Bird's-eye view

Rustcraft is a voxel sandbox: one server holds the world and simulates it, clients draw it and
predict their own player. Solo and multiplayer run the same code: in Singleplayer the game's
binary starts the server in a thread of its own process and the client talks to it over UDP on
the loopback interface. A separate service, the hub, holds accounts, device certificates,
hosted worlds (realms) and the official network; the game talks to it over HTTPS and JSON.

What the world contains is mostly data: blocks, items, recipes, mobs and biomes are read from
`.ron` files at run time, and new behaviour comes from WASM mods loaded by the server. Rust is
for the engine.

## Code map

### The root workspace

| Path | What it is |
|------|------------|
| `shared/` | What client and server must agree on: network messages and their encoding, chunks and the block containers, the player simulation run by both sides, worldgen, the content registry, the syntax of the chat commands. |
| `server/` | The authority on the world, as a library plus the `server` binary (a dedicated server). Systems of the tick in `network/`, `world/`, `mob/`; the mod host in `mods/`. |
| `client/` | The game window, as a library: menus and HUD (`ui/`), rendering (`world/rendering/`), inputs, audio, prediction, end-to-end tests (`e2e/`). It does not depend on `server`. |
| `crates/game/` | The game's binary (`client`): hands the client the server it embeds for Singleplayer, then runs it. The only crate that embeds the commit. |
| `crates/protocol/` | What the game and the hub share, with no Bevy: hub API types, identity, status packets, `DEFAULT_HUB`, and the protocol version counted from `changes/`. |
| `crates/codex/` | The Codex, the in-game wiki: its markup, guides and tables. Read by the client only. |
| `tools/xtask/` | `cargo xtask`: changelog, releases, generated reference pages, the size budget. Standard library only. |

### Workspaces of their own

| Path | What it is |
|------|------------|
| `hub/` | The hub (axum, Postgres): accounts, realms, the official network, the web admin's API. Its own `Cargo.lock` and `target/`; see `hub/README.md`. |
| `crates/modapi/` | The mod API: the WIT world in `wit/modapi.wit` and the Rust bindings a mod uses. |
| `crates/minigame-kit/` | The kit the mini-games of the official network are written with (rounds, teams, bots). |
| `crates/habitants/` | The habitants, the AI players of the official network. |
| `assets/content/*/mod/`, `games/*/mod/` | The mods of the packs, built to `.wasm` for `wasm32-wasip2` by `just build-mods`. |

### Everything else

| Path | What it is |
|------|------------|
| `assets/` | What the game reads at run time: `content/` (the `.ron` content of the base game and of each pack), `lang/`, `codex/`, `graphics/`, `sounds/`, `music/`, `fonts/`, `ui/`. A release puts it in `data/` beside `bin/`. |
| `games/` | The packs of the official network (lobby, bedwars, skyblock...), each a folder with its content and its mod. A release puts them in `data/network/`. |
| `tools/dev/` | Development scripts (`headless.sh`, `build-mods.sh`, `prepush.sh`, `test-hygiene.sh`...). `tools/assetgen/` draws assets; `tools/bench-rim/` and `tools/perf-viewer/` measure. |
| `web/` | `site/` (rustcraft.dev), `wiki/`, `admin/` (the hub's web admin). |
| `deploy/` | Docker images, systemd units, the AUR package, Linux desktop files. |
| `docs/` | The documentation; `docs/reference/` is exact and partly generated (`cargo xtask docs`). |
| `changelog.d/` | One fragment per visible change, assembled at release by `cargo xtask release`. |

## One server tick

The server ticks at 20 Hz; its loop turns every 4 ms so the transport never waits for a tick.
`ServerSet` (`server/src/network/dispatcher.rs`) orders each tick:

1. **Receive**: connection events, then each client's messages, one handler per kind
   (`network/handlers.rs`); chat commands in `network/commands.rs`.
2. **Simulate**: inputs applied through the same simulation the client predicted with
   (`shared/src/players`), chunks loaded and generated, mobs, damage, furnaces, liquids, the
   signal, weather.
3. **Broadcast**: block changes, chunks, mobs and player snapshots sent to each client.
4. **Save**: on request or every 60 s, the changed chunks, the players and the metadata.

Details and the full order of the systems: [server-tick.md](docs/reference/architecture/server-tick.md).
The rules of the game those systems apply: [gameplay-combat.md](docs/reference/architecture/gameplay-combat.md)
and [gameplay-world.md](docs/reference/architecture/gameplay-world.md).

## One client frame

`GameSet` (`client/src/state.rs`) chains the in-game systems of a frame:

1. **UiMode**: is a dialog open, or is the player typing?
2. **Input**: camera, selected slot, view mode.
3. **Simulation**: block interactions and movement, predicted on the local player.
4. **Reconciliation**: the states received from the server are applied; a mismatch replays
   the inputs not yet acknowledged.
5. **Camera**: placed on the player, through portals when its eye crosses one.
6. **Meshing** (`PostUpdate`): chunks meshed by groups on the async compute pool.

Details: [client-frame.md](docs/reference/architecture/client-frame.md); prediction and
reconciliation: [prediction.md](docs/reference/architecture/prediction.md); the UI:
[ui-widgets.md](docs/reference/architecture/ui-widgets.md).

## Invariants

These hold everywhere; a change that breaks one needs a decision, not a patch.

- **The server is the authority.** A client predicts its own player only, and takes the
  server's state when they differ. The server checks every request a client sends.
- **One simulation, two sides.** `shared/src/players` gives the same result from the same
  input on the client and the server. Anything that feeds it (blocks, physics constants, game
  rules) must be known to both.
- **Solo is multiplayer.** Singleplayer goes through UDP on the loopback like any server; the
  only difference is `GameServerConfig::is_solo`. Do not add a shortcut that skips the network.
- **The protocol is versioned by files.** A change of a network message, or of an enum sent in
  one, adds a file to `crates/protocol/changes/`; the build counts them into `PROTOCOL_ID` and
  hashes them into `PROTOCOL_HASH`. Enums that travel are append only: their position is
  their encoding. See [protocol.md](docs/reference/protocol.md).
- **Content is data.** Blocks, items, recipes, smelting, tags, families and mobs are `.ron`
  files ([content-format.md](docs/reference/content-format.md)); `BlockId` and `ItemId` are
  numbers given by name at load, the process's own, and saves store names, never numbers.
- **Old saves load.** A world saved by an older version is converted when a newer one loads
  it; a format change adds a version and its conversion
  ([saves.md](docs/reference/architecture/saves.md)).
- **Mods see the WIT only.** A mod reaches the engine through `crates/modapi/wit/modapi.wit`
  ([modapi.md](docs/reference/modapi.md)) and nothing else.

## Frontiers

The dependencies point one way; keeping them so keeps builds short.

- `client` and `server` never depend on each other: an edit of one does not rebuild the other.
  Only `crates/game` links both. The client's tests take `server` as a dev-dependency.
- `shared` and `crates/protocol` sit under both: an edit there rebuilds `server`, `client` and
  `codex`. Keep them small, and group their edits.
- `crates/protocol` has no Bevy: the hub depends on it, and on nothing else of the game.
  No game crate depends on the hub.
- Mods, the mod API, the minigame kit and the habitants build in workspaces of their own, for
  `wasm32-wasip2` (the hub uses the habitants natively).
- `tools/xtask` depends on nothing: it reads the sources and data as text, so that it builds
  in seconds and leaves `Cargo.lock` alone.

## Cross-cutting concerns

| Concern | Where |
|---------|-------|
| Network ports, transport, authentication | [network.md](docs/reference/architecture/network.md), `shared/src/channels.rs`, `server/src/network/` |
| The hub as the game sees it | [hub.md](docs/reference/architecture/hub.md), `hub/README.md` |
| The content registry and the mods | [content-and-mods.md](docs/reference/architecture/content-and-mods.md), `docs/MODS.md` |
| Feature modules and toggles | `docs/FEATURES.md` |
| Multiplayer modes and the names the code gives them | [docs/play/multiplayer.md](docs/play/multiplayer.md) |
| The habitants | [habitants.md](docs/reference/architecture/habitants.md) |
| Paths of the repository and of an install | `shared/src/paths.rs` |
| Performance reports and telemetry | `client/src/perf_report/`, `server/src/perf/` |
| End-to-end tests | [tests-and-limits.md](docs/reference/architecture/tests-and-limits.md), [docs/how-to/write-an-e2e-test.md](docs/how-to/write-an-e2e-test.md) |
| Known limits | [tests-and-limits.md](docs/reference/architecture/tests-and-limits.md#known-limits) |

## Generated reference

These pages are written by `cargo xtask docs` from the code; never edit them by hand:

- [cli.md](docs/reference/cli.md): the command-line options of the game and of the server.
- [commands.md](docs/reference/commands.md): the chat commands, from `shared::commands::COMMANDS`.
- [modapi.md](docs/reference/modapi.md): the mod API, from `crates/modapi/wit/modapi.wit`.
- [protocol.md](docs/reference/protocol.md): the protocol version and its changes
  (`cargo xtask protocol`).

`cargo xtask size` lists the source files over 1 500 lines: candidates to split.
