# Architecture reference

The detailed architecture of Rustcraft, one page per part. The short map of the repository,
where to look first, is [ARCHITECTURE.md](../../../ARCHITECTURE.md) at the root.

Rustcraft's root Cargo workspace has seven member crates: `shared`, `server`, `client`,
`crates/protocol`, `crates/codex`, `crates/rc_modhost` and `crates/game`. Beside it, separate Cargo workspaces build
on their own: `hub`, `crates/modapi`, `crates/minigame-kit`, `crates/habitants`, and the WASM
mods of the packs (`assets/content/*/mod`, `games/*/mod`). These pages say what each crate
holds, how a client and a server talk, and in which order things happen. The details live in
the doc comments of the files named here.

[FEATURES.md](../../FEATURES.md) maps every gameplay feature to its code, its content data and
its toggles, and defines the three modular tiers (core engine, built-in feature modules, data
packs and WASM mods) that new features must respect.

The ways to play with others (inviting friends, servers, realms, the official server), the hub
behind them and the names the code gives them (`realm`, `network`, `hosting`) are laid out in
[docs/play/multiplayer.md](../../play/multiplayer.md). A realm is what these pages call a hosted world.

| Page | What it covers |
|------|----------------|
| [crates.md](crates.md) | Each crate, its role and its dependencies; solo against dedicated; what `shared` holds. |
| [content-and-mods.md](content-and-mods.md) | The content registry (`Content`, the `.ron` files, `/reload`) and the WASM mods of the packs. |
| [network.md](network.md) | Ports, netcode, the status requests, the authenticated transport, the messages. |
| [prediction.md](prediction.md) | The player simulation shared by both sides, prediction and reconciliation, portals, lag compensation. |
| [server-tick.md](server-tick.md) | One server tick: the loop, the systems of `FixedUpdate` in order, chunks, mobs, liquids. |
| [gameplay-combat.md](gameplay-combat.md) | Damage, death, armour, combat, effects, alchemy, hostile mobs, villagers, experience, enchantments, the anvil. |
| [gameplay-world.md](gameplay-world.md) | Lost items, mounts, companions, the farm, the depth tiers, the lair, dungeons, maps, seas, furniture, the signal, logistics, progress. |
| [client-frame.md](client-frame.md) | One client frame: `GameSet`, inputs, meshing, rendering, sky, sound. |
| [ui-widgets.md](ui-widgets.md) | The theme, the widgets, the screens and dialogs of the UI. |
| [saves.md](saves.md) | The folder of a world, its files and their formats. |
| [hub.md](hub.md) | The hub, its accounts, realms and the official network, seen from the game. |
| [habitants.md](habitants.md) | The habitants, the AI players of the official network (`crates/habitants`). |
| [tests-and-limits.md](tests-and-limits.md) | How the end-to-end tests run the real client, and the known limits. |
