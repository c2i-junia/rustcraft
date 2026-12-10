# Wasm mods: content behaviour as Rust compiled to WebAssembly

Status: design approved by the owner, 2026-11-28. Branch `feat/wasm-mods`, from `main` d69b9dd3.

## 1. Goal and scope

The properties of the content are data since the content registry (`docs/reference/content-format.md`). Its
*behaviour* is still Rust in the engine: a new rule recompiles `shared`, `server` and `client`.
This feature moves the behaviour of **new** content into mods: Rust crates compiled to
WebAssembly components, loaded by the server with wasmtime, and replaced while it runs, their
state kept. The engine stays Rust. A small content pack, **Abyss**, proves every part of it.

In scope:

- a WIT contract, `rustcraft:modapi@0.2.0`, with two worlds: `gameplay` and `worldgen`;
- a wasmtime host in the server (solo embeds a server, so solo has mods);
- a guest SDK crate, so that a mod is plain Rust;
- hot reload with state, a time and memory budget, errors told to the operators;
- packs: `assets/content/<pack>/`, data and mods side by side;
- mob kinds defined by a pack, driven by a `think` hook;
- three generic messages for the client (sound, title, mod commands);
- the Abyss pack, and the removal of the Luau proof of concept.

Out of scope (section 14): mods on the client, prediction of mod behaviour, porting vanilla
content, a stable public API, pack-local assets, other guest languages.

## 2. Decisions

| # | Decision | Why |
|---|---|---|
| D1 | wasmtime 51, Component Model, Cranelift; `Config::concurrency_support(false)`, `epoch_interruption(true)`, `cranelift_nan_canonicalization(true)` | Measured in the lab: 75 ns per call instead of 450 ns without concurrency support; epochs cost 0-2 ns per call; canonical NaNs make worldgen the same on every machine |
| D2 | WIT package `rustcraft:modapi@0.2.0` | `rustcraft:mod` makes `bindgen!` emit `pub mod mod` |
| D3 | Guests target `wasm32-wasip2`; the host links `wasmtime-wasi` with an empty context | rustc emits the component itself, with no extra tool (no `wasm-tools`), on Linux and Windows. `std` imports WASI even when unused, so the host must provide it; the context grants nothing (no files, no environment, no network, no stdio) |
| D4 | Two worlds, two components per pack: `gameplay.wasm` and `worldgen.wasm` | The purity of worldgen is in its types: its world imports nothing of the live world, so its instances can run on any thread. One component with both would need a stub of every gameplay import on the worker threads |
| D5 | The `.wasm` files are **built, not committed** (`just build-mods`, ignored by git) | One source of truth, no stale or unreviewable binary in the history. The cost is one rustup target, installed from `rust-toolchain.toml` wherever the game is built. Section 11 says who builds them |
| D6 | A mod is a standalone cargo workspace inside its pack (`assets/content/<pack>/mod/`), excluded from the root workspace, built into `target/mods/` | `cargo build`, `clippy` and `test` of the root workspace never see the guests; a third-party pack is a folder to copy |
| D7 | Server-side only. A block with a mod `on_use` is declared in data (`behaviour: Scripted`): the shared `use_block` consumes the click on both sides and predicts no change | The client and the server still compute the same thing from the same input; the effect comes back one round trip later |
| D8 | Mob kinds are data-definable: `MobKind::Pack(u16)`, defined in a pack's `.ron`, always scripted (option (a) of the study) | A pack that cannot add a creature proves little, and `MobKind` growth caused 4 of Ombilic's 15 protocol bumps. The cost is bounded by giving pack kinds no engine behaviour at all: a body (walker or flyer) and a `think` hook |
| D9 | The API is coarse: bulk queries run in the engine, `think` and random ticks are batched | A boundary crossing costs 60-140 ns; a loop over cells in the guest would cost a call per cell |
| D10 | Ids, not WIT resources, for everything a mod may keep (mobs, players, blocks) | A resource handle dies with its instance; an id survives a reload |
| D11 | Mod state is an opaque blob: `save-state` / `load-state`, carried across a reload and saved with the world | The seal's count of keys and the moths' memory must survive a reload *and* a restart |
| D12 | A mod that traps is disabled until its next reload; the server goes on. A mod over its time budget is never cut nor disabled: the operators are warned | A call cut in the middle leaves what it changed half done, and a pack disabled mid-session leaves its world half run; wall time is unreliable on a loaded machine (December 2026: the Abyss's worldgen was disabled on a busy machine). A mod that never returns holds its thread, and the log names it every 10 s |
| D13 | One `PROTOCOL_ID` bump (64 to 65) and one `FORMAT_VERSION` bump (7 to 8) for the whole feature | The branch is unreleased: the first task that changes the wire bumps, the next ones do not |

## 3. Architecture

```
assets/content/abyss/                    server process (FixedUpdate, 20 Hz)
  abyss.ron  ----------------------->  Content (shared/src/content/)  --Content msg-->  clients
  mod/ (cargo workspace)
    gameplay/  --cargo-->  gameplay.wasm  -->  Mods (server/src/mods/): 1 Store per pack,
    worldgen/  --cargo-->  worldgen.wasm  -->  WorldgenMods: 1 instance per pack per
    common/                                    generation thread (thread-local)
crates/modapi/
  wit/modapi.wit        the contract: host `bindgen!` and guest `wit-bindgen` both read it
  src/                  the guest SDK (`rustcraft-modapi`)
```

- **Engine and ticker**: one `wasmtime::Engine` per server, and one thread that calls
  `increment_epoch()` every millisecond while the server lives; past a deadline, a call is not
  interrupted, the log says it still runs (`runtime::watch`).
- **Gameplay**: one `Store` and one instance per pack, owned by the `Mods` resource, called
  only from systems of the server's `FixedUpdate`, on its thread, with exclusive access to
  the world.
- **Worldgen**: one `InstancePre` per pack, shared; each thread that generates chunks keeps
  its own `Store` and instance. It never touches the live world.
- **The world during a call**: the store's data holds a `ServerWorldMap`. Around each call the
  host swaps the world resource into it and back (`std::mem::swap`, the struct is a few
  hundred bytes of maps): no `unsafe`, no borrow held across the boundary. What a mod asks of
  the network (sounds, titles, chat lines) goes to an outbox the calling system sends after
  the call.

## 4. The contract (WIT)

One file, `crates/modapi/wit/modapi.wit`. Sketch (the plan grows it task by task; names here
are binding):

```wit
package rustcraft:modapi@0.2.0;

interface types {
  record block-pos { x: s32, y: s32, z: s32 }
  record vec3 { x: f32, y: f32, z: f32 }
  record region { min: block-pos, max: block-pos }     // inclusive, in blocks
  record mob-id { hi: u64, lo: u64 }                   // the engine's u128
  type player-id = u64;
  type block-id = u16;                                 // 0xFFFF is air
  type item-id = u16;
  type mob-kind = u16;                                 // `MobKind::index`
}

interface log { enum level { info, warn, error }  log: func(level: level, message: string); }

interface content {            // names to numbers; stable while the process lives
  block: func(name: string) -> option<block-id>;
  item: func(name: string) -> option<item-id>;
  mob: func(name: string) -> option<mob-kind>;
}

interface terrain {            // pure functions of the seed and the settings of the world
  seed: func() -> u64;
  surface-height: func(x: s32, z: s32) -> s32;
  sea-level: func() -> s32;
  bottom: func() -> s32;
  reserved: func() -> list<region>;   // 0.2.0: the lair of the Ember Mother, kept away from
}

interface registry {           // callable during `init` only
  on-use: func(block: block-id);                 // the block must be `behaviour: Scripted`
  on-random-tick: func(block: block-id);         // any block, vanilla included
  think: func(kind: mob-kind);                   // a pack kind
  command: func(name: string, usage: string);    // `/name`, operators only
  locate-place: func(name: string);              // `/locate name`
  every: func(ticks: u32);                       // `tick` is called every `ticks` ticks
}

interface world {
  now: func() -> u64;                                            // the server's tick
  is-loaded: func(pos: block-pos) -> bool;
  get-block: func(pos: block-pos) -> block-id;                   // air where not loaded
  set-block: func(pos: block-pos, block: block-id) -> bool;      // false where not loaded
  find-nearest: func(from: vec3, radius: u32, blocks: list<block-id>) -> option<block-pos>;
  find-in-box: func(box: region, blocks: list<block-id>, limit: u32) -> list<block-pos>;
  flood-remove: func(start: block-pos, blocks: list<block-id>, limit: u32) -> u32;
  drop-item: func(item: item-id, count: u32, at: vec3);
}

interface players {
  all: func() -> list<player-id>;
  name: func(player: player-id) -> option<string>;
  position: func(player: player-id) -> option<vec3>;
  nearest: func(from: vec3, radius: f32) -> option<player-id>;
  count-item: func(player: player-id, item: item-id) -> u32;
  take-item: func(player: player-id, item: item-id, count: u32) -> u32;   // how many it took
  give-item: func(player: player-id, item: item-id, count: u32);          // the rest is dropped
  tell: func(player: player-id, message: string);                         // a chat line
}

interface mobs {
  spawn: func(kind: mob-kind, at: vec3) -> option<mob-id>;
  remove: func(mob: mob-id);
  count: func(kind: mob-kind, around: vec3, radius: f32) -> u32;
}

interface client {             // the generic channels, section 9
  play-sound: func(name: string, at: vec3, volume: f32);
  show-title: func(player: player-id, title: string, subtitle: string);
}

world gameplay {
  import log; import content; import terrain; import registry;
  import world; import players; import mobs; import client;

  use types.{block-pos, vec3, mob-id, player-id, block-id, item-id, mob-kind};
  record use-event { pos: block-pos, block: block-id, player: player-id, held: option<item-id> }
  record tick-event { pos: block-pos, block: block-id }
  record mob-view { id: mob-id, position: vec3, health: u32, on-ground: bool }
  variant intent { keep, stand, wander, walk-to(vec3), fly-to(vec3), attack(player-id) }

  export init: func();
  export use-block: func(event: use-event);
  export random-ticks: func(events: list<tick-event>);            // one call per tick
  export think: func(kind: mob-kind, mobs: list<mob-view>) -> list<tuple<mob-id, intent>>;
  export command: func(name: string, args: list<string>, player: player-id) -> result<string, string>;
  export locate: func(place: string, from: block-pos) -> option<block-pos>;
  export tick: func(now: u64);
  export save-state: func() -> list<u8>;
  export load-state: func(state: list<u8>);
}

world worldgen {
  import log; import content; import terrain;
  use types.{block-pos, block-id, region};

  /// The regions the pack changes; an empty list is every chunk.
  export init: func() -> list<region>;
  /// The 4096 cells of the chunk at `chunk` (chunk coordinates), indexed `(x * 16 + y) * 16 + z`
  /// as the engine's, as it generated them. Returns them changed, or none to leave the chunk.
  export generate: func(chunk: block-pos, cells: list<block-id>) -> option<list<block-id>>;
  /// 0.2.0: the height of the surface block of the column once the pack changed its chunks,
  /// none where it is the engine's; sampled every 8 blocks at load into a sky well.
  export surface: func(x: s32, z: s32) -> option<s32>;
}
```

Rules of the contract:

- **Coarse**: nothing is called per cell. `find-nearest` (radius at most 24), `find-in-box`
  (at most 262 144 cells, 1024 results) and `flood-remove` (at most 4096 cells, 6-connected,
  through the listed blocks only) loop in the engine. Arguments above a limit are clamped.
- **Registration is declarative and total**: `init` registers everything; the host builds
  the pack's tables from it and swaps them with the instance on a reload. A registration
  that names nothing known (a number `content` did not give, a block that is not
  `Scripted` for `on-use`, a command of the game) fails the load with a message naming it.
- **No re-entrance**: a host function never calls back into the guest.
- **Cells of worldgen** carry a block number only. Where the module changes a number, the
  host writes that block facing front; the cells it leaves keep their direction and level.
- **0.2.0** (the Abyss, Act I, `docs/rfcs/abyss-act1.md`) added `terrain::reserved` and the
  worldgen export `surface` (the SDK defaults it to none). A gameplay mod's `init` reads the
  ground of the world (its seed, settings and lair), the same as its worldgen's; under 0.1.0 it
  read the ground of seed 0 until the server made its generator.
- **Versioning**: v0.x is internal and free to change. The version is in every import name
  (`rustcraft:modapi/world@0.2.0`), so a mod built for another version fails to link, and the
  host tells it as "built for another version of the mod API: run just build-mods <pack>".

### The guest SDK (`crates/modapi`, package `rustcraft-modapi`)

Wraps `wit-bindgen` 0.63 so that a mod never sees the generated code:

```rust
use rustcraft_modapi::prelude::*;

#[derive(Default, Serialize, Deserialize)]
struct Abyss { keys: [u32; 2] }

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self { reg.on_use(block("abyss_seal")); Self::default() }
    fn use_block(&mut self, event: UseEvent) { /* players::take_item, world::flood_remove... */ }
}
rustcraft_modapi::gameplay!(Abyss);
```

- Traits `Gameplay` and `Worldgen`, every hook with a default that does nothing; macros
  `gameplay!` and `worldgen!` export them and keep the mod's value in a `thread_local`.
- `save-state` / `load-state` default to `postcard` over `serde` when the type is
  `Serialize + DeserializeOwned` (`state::{to_bytes, from_bytes}`); a blob that does not
  decode (the layout changed) is dropped with a warning and the mod starts from `init`.
- A panic hook sends the message and location through `log` before the trap.
- Modules mirror the interfaces: `world::`, `players::`, `mobs::`, `client::`, `terrain::`,
  `content::{block, item, mob}` (which panic with the name when it is unknown).

## 5. Host integration points

| What | Where | How |
|---|---|---|
| Runtime | new `server/src/mods/` (`mod.rs` the `Mods` resource and its systems, `runtime.rs` engine, ticker, limits, `host.rs` the imports, `reload.rs`, `worldgen.rs`, `testing.rs`) | replaces `server/src/mods.rs` (Luau) |
| Start | `server/src/init.rs` (where `Mods::new` is today), after `ContentFiles::start` | loads every pack's components; a mod that fails to load is told, the server starts |
| Packs in the content | `shared/src/content/mod.rs`, `files.rs` | `Content::load_packs`: the files of `content/rustcraft/` first, then those of each other folder of `content/`, in the order of their names; names stay global (a pack prefixes its own: `abyss_seal`) |
| `on_use` | `shared/src/content/look.rs` (`Behaviour::Scripted`), `shared/src/players/blocks.rs` (`use_block`, `BlockInteractions::used`), `server/src/world/simulation.rs` (queues), `mods::use_system` | section 6 |
| Random ticks | `server/src/world/ticks.rs` (`block_ticks_system`) | the cells drawn whose block a pack registered are collected; `mods::tick_system` hands each pack its list in one call. The engine's own rule still runs |
| Timers | `mods::tick_system` | `tick(now)` when `now % every == 0` |
| Commands | `server/src/network/handlers.rs` (where `mods.run_command` is called), `commands.rs` | a line the game does not parse goes to the pack that registered its first word; operators only, as today |
| `/locate <place>` | `server/src/network/commands.rs` (`["locate", place]`), `handlers.rs` | a place a pack registered calls its `locate`; the answer is worded as the game's |
| Mob kinds | `shared/src/world/mobs.rs`, `shared/src/content/mobs.rs`, `server/src/world/format.rs`, `client/src/mob/`, `client/src/audio/sounds.rs`, `client/src/i18n.rs` | section 8 |
| `think` | new `server/src/mob/scripted.rs`, `server/src/mob/behavior.rs` (`step_mob`, `act`), `mods::think_system` | section 8 |
| Worldgen | `server/src/world/generation.rs` (`WorldGenerator::generate_chunk`), `mods/worldgen.rs` | section 7 |
| Reload | `server/src/content.rs` (the watcher also tells `.wasm` changes; `/reload`), `mods/reload.rs` | section 10 |
| State on disk | `server/src/world/save.rs`, `load_from_file.rs` | `<world>/mods/<pack>.state` |
| Client channels | `shared/src/messages/mod.rs`, `client/src/network/world.rs`, `client/src/audio/`, new `client/src/ui/hud/title.rs` | section 9 |
| Check | `server/src/main.rs` (`--check-content`) | also loads each pack's components and runs their `init` |

### Scheduling (server `FixedUpdate`, `server/src/network/dispatcher.rs`)

| System | Where in the tick | Calls |
|---|---|---|
| `mods::think_system` | first of the mob chain before `ServerSet::Receive`, before `mob_behavior_system` | `think`, every 4th tick, one call per registered kind with every loaded mob of the kind |
| `mods::reload_mods_system` | `Receive`, after `reload_content_system` (new names resolve first) | load, swap |
| chat commands, `/locate` | `Receive`, in `handle_client_messages_system` | `command`, `locate` |
| `mods::use_system` | `Simulate`, right after `handle_player_inputs_system` | `use-block`, one per click queued by the inputs of the tick |
| `mods::tick_system` | `Simulate`, right after `world::ticks::block_ticks_system` | `random-ticks`, `tick` |
| state | `Save`, in `save_world_system` | `save-state` |

A block a mod changes is logged like any other change, so the broadcast and the save of the
same tick carry it.

## 6. Use hooks and prediction

`use_block` runs on the client (prediction, every frame) and on the server, and both must get
the same result from the same input. A mod runs on the server only. So the *fact* that a
block has a mod hook is data, in the `Content` both sides share:

```ron
"abyss_seal": (faces: (all: "AbyssSeal"), behaviour: Scripted),
```

In `use_block`, after the sneak check and the door and toggle getters, a `Scripted` block
pushes `UsedBlock { pos, slot }` to `BlockInteractions::used` and returns `true`: the click
is consumed (nothing is placed against it, the held item is not used), and nothing changes.
The client predicts exactly that, the "neutral prediction". The server queues the click
(`ServerWorldMap::mod_uses`) and `mods::use_system` calls the pack. What the hook changes
(blocks, the inventory) reaches the client as any server-side change does (`/give`, a trade).
Sneaking skips the hook, as it skips a chest, so a block can be placed against a seal.

Room left for later: a `Scripted(prediction: ...)` variant that names a declared prediction
(toggle to another block, take one of the held item), or the same component run by the
client. Neither is built now.

## 7. Worldgen

- `WorldGenerator` (`server/src/world/generation.rs`) holds `Option<Arc<WorldgenMods>>`:
  for each pack with a `worldgen.wasm`, its `InstancePre`, a process-unique id, its regions
  (asked once from a probe instance when it is loaded) and a `disabled` flag.
- `generate_chunk` first makes the chunk as today, then, for each pack whose regions meet the
  chunk (or that has none), in the order of the pack names: copies the chunk to a
  `Vec<u16>` of 4096 numbers, calls `generate`, and writes back the cells whose number
  changed. Two copies of 8 KiB per call; the Abyss touches about 30 chunks of a world.
- **Threads**: chunks are made on the `generation_pool` (`server/src/world/pool.rs`, up to 16
  threads, shared by every server of the process) and, for the first chunks of a join, on the
  server's thread. Each thread keeps `thread_local! { HashMap<pack, (id, Store, Worldgen)> }`
  and makes its instance on first use (31 µs measured). An entry whose id is not the pack's
  (a reload, another session) is dropped and made again.
- **Purity**: the world imports `log`, `content` and `terrain` only. `terrain` reads the
  generator's own noises, which are already shared between threads. The mod must be a pure
  function of the seed and the chunk; the WASI context gives no clock that matters to it and
  the SDK exposes none, but nothing *forbids* a guest from calling `wasi:random` (a risk,
  section 15).
- **The client derives nothing**: the shaft is in the chunks the server sends. The Abyss is
  sealed at the surface and lies wholly underground, so the client's terrain prior for the
  sky light ("ground below the surface") stays right until a player opens the mouth, and by
  then the chunks above the player are loaded. No client code knows the shaft.
- **Reload**: a new `worldgen.wasm` gets a new id; chunks made from then on use it, chunks
  already made keep what they hold.
- **Failure**: a trap or a 100 ms overrun disables the pack's worldgen (the chunk stays as the
  engine made it) and is told to the operators through a channel the server's thread reads.

## 8. Mob kinds and `think`

**Kinds in data.** A pack's `.ron` may define a mob under a name no engine kind has:

```ron
mobs: {
    "glass_moth": (
        name: (en: "Glass Moth", fr: "Phalène de verre"),
        health: 4, size: (0.6, 0.4, 0.6), walk_speed: 1.6, body: Flyer,
        // in the order of the model's animations
        model: "models/animated/GlassMoth.glb", clips: [Attack, Idle, Walk], sounds: "glass_moth",
    ),
},
```

`clips` follow the order of the animations in the `.glb`: `GlassMoth.glb` holds Attack, Idle
and Walk, in that order, so `[Idle, Walk]` would play the wrong ones.

- `MobKind::Pack(u16)`: the place of the kind among the pack kinds. `MobKind::index` is
  `ALL.len() + n`; `Content::mobs` grows past the 33 engine kinds and `Content::mob_names`
  names every kind. A reload keeps the numbers, as for the blocks; a kind the files drop
  keeps its last properties until the process ends.
- A pack kind is always **scripted**: `MobKind::is_scripted`. It is neither hostile nor an
  animal (`is_animal` is false): the engine does not spawn it, breed it, tame it, leash it
  or make it graze. It has health, takes blows, drops its `drops`, and is saved.
- `body: Walker | Flyer` (default `Walker`): a flyer has no gravity.
- **Network**: the kind is still sent by variant index; `Pack` is variant 33 followed by its
  `u16`. The client reads the model, clips, size, sounds and name of the kind in the
  `Content` it was sent, as it already does for the engine kinds. No message changes.
- **Saves**: `world.ron` lists the names of the pack kinds by number
  (`WorldMeta::mob_names`, format 8), and a load maps them to the numbers of the process. A
  mob whose kind no pack defines any more is not loaded, and the log counts them.
- Not for pack kinds in v0: spawn eggs (`spawned_mob` still names an engine kind), codex
  pages, death messages of their own (a generic one names the mob).

**Behaviour.** `think_system` calls the pack every 4th tick (5 Hz) with the views of the
loaded mobs of each registered kind, and stores the intents it returns in
`ServerMob::intent` (`keep` leaves it). Every tick, `mob::scripted::act` carries the intent
out with the engine's own code: `Stand`, `Wander` (`behavior::wander`), `WalkTo` (path and
walk, `hostile::chase_to`), `FlyTo` (a straight flight at `walk_speed`, stopped by blocks),
`Attack` (go to the player, strike with the kind's `strike`). Physics, collisions, portals,
pushing and pathfinding stay native. What a mob remembers lives in the mod, keyed by the
mob's id, and so in `save-state`.

## 9. Client channels and protocol

Appended to `ServerToClientMessage` (`shared/src/messages/mod.rs`):

```rust
/// A sound of the assets, by name (`abyss/seal_open` is `sounds/abyss/seal_open.ogg`), heard from `at`.
ModSound { name: String, at: Vec3, volume: f32 },
/// A title in the upper part of the screen, and a line under it, for a few seconds.
ModTitle { title: String, subtitle: String },
/// The commands of the mods, when a reload changed them (`AuthRegisterResponse::mod_commands`).
ModCommands(Vec<String>),
```

- Sound: sent to the players within 48 blocks. The client takes names of `[a-z0-9_/]` only,
  loads the file on first use and keeps its handle; an unknown name is logged once.
- Title: `client/src/ui/hud/title.rs`, generalising the banner of `hud/depths.rs` (same
  fade). A text that is a key of the language files is translated; any other is shown as is.
- Assets are not sent: sounds, textures and models are in the client's `data/`, as today.

`PROTOCOL_ID` 64 to 65, once, for: `Behaviour::Scripted`, `MobKind::Pack`, the new fields of
`Content` and `MobProps`, `ServerMob::intent`, and the three messages. `FORMAT_VERSION` 7 to
8 for `WorldMeta::mob_names`; the state files are new files an older game ignores.

## 10. Hot reload, state, budget, errors

**Dev loop.** `just mod-dev abyss` builds the pack's mods at each save of their sources
(profile `mod-dev`: 0.2 s measured) and replaces the `.wasm` atomically. The server's content
watcher (`server/src/content.rs`, on `content/`, 200 ms settle) now also sees `.wasm` files,
and `/reload` reads content and mods at once.

**A reload of a gameplay mod**, at a tick boundary, in `reload_mods_system`:

1. compile the new component and instantiate it (12 ms measured for 50 KiB);
2. `init` on the new instance: its registrations are checked against the content;
3. `save-state` on the old instance, `load-state` on the new one;
4. swap instance and tables; send `ModCommands` if the commands changed.

A failure at any step keeps the old instance running, untouched. A pack whose `.wasm`
disappeared is unloaded. State also goes to `<world>/mods/<pack>.state` at each save of the
world and is given to `load-state` when the server starts. A state above 1 MiB is refused.

**Budget.**

| Limit | Value | Effect |
|---|---|---|
| Epoch tick | 1 ms | |
| Calls of a gameplay mod in a tick | 20 ms per pack | a warning to the operators, at most one a minute |
| Average, gameplay | 2 ms per tick over 200 ticks | a warning to the operators, at most one a minute |
| `init`, `load-state`, `save-state`, a worldgen's load | 2000 ms | a warning to the operators |
| `generate` | 100 ms per chunk | a warning to the operators, once per load of the pack |
| A call that has not returned | every 10 s | a line in the log; the call goes on |
| Memory | 64 MiB per gameplay instance, 64 MiB per worldgen instance (`StoreLimits`) | the allocation fails, the guest traps |

The limits are fields of `ModLimits`, so that tests can tighten or loosen them. No time limit
cuts a call or disables a mod (D12).

**Errors**, worded like the content's (`server/src/content.rs`), to the log and to the chat
of the operators only:

- `Mod abyss not loaded: <reason>` (start; kept for the first operator who joins, as
  `ContentFiles::untold`), `Mod abyss not reloaded: <reason>` (the old one keeps running);
- `Mod abyss disabled: <trap, with the guest's panic message>`; a disabled pack's hooks are skipped, its blocks and mobs stay, inert, and the next
  reload of its `.wasm` (or `/reload`) starts it again from `init`, without its state;
- `Mod abyss is not built: run just build-mods` when a pack has `mod/Cargo.toml` and no
  `.wasm`;
- everyone is told `Mod abyss reloaded`, as for the content.

The implementation added these, worded the same way: `Mod abyss: the state was dropped: it does
not decode (<error>)` (a state of another layout), `Mod abyss: its state is not saved: <reason>`
(the save of the world keeps the state saved before), `Mod abyss is slow: <x> ms per tick over
the last 200 ticks` (the average), `Mod abyss: its generate gave <n> numbers of no block in chunk
<pos>, left as they were`, and, to the log only, `Mod abyss loaded`, `Mod abyss unloaded: its
gameplay.wasm is gone` and `Mod abyss: its worldgen reloaded`. The reasons (registrations,
states, traps, worldgen), the `/locate` answers (`No <place> was found`) and the Abyss's own
lines are listed in `docs/MODS.md`, "What the operators read".

A trap leaves what the call had already changed in the world: there is no rollback.

## 11. Packaging and build

Layout:

```
crates/modapi/                  WIT + SDK; not a member of the root workspace
assets/content/abyss/
  abyss.ron
  gameplay.wasm, worldgen.wasm  built, ignored by git
  mod/Cargo.toml                [workspace] members = gameplay, worldgen, common
  mod/Cargo.lock                committed
```

- `rust-toolchain.toml` gains `targets = ["wasm32-wasip2"]`: rustup installs it with the
  toolchain on a developer's machine, in CI, in the Docker builder and on the Windows runner.
- The root `Cargo.toml` excludes `crates/modapi`, `assets/content` and `server/tests/fixtures`; the repo's
  `.cargo/config.toml` still applies to the guests, and its `[profile.dev] codegen-backend =
  "cranelift"` cannot build wasm, so guests are never built in `dev`: `release` (opt `s`,
  LTO, `panic = "abort"`, stripped) and `mod-dev` (inherits `release`; opt 1, no LTO,
  incremental).
- `tools/dev/build-mods.sh [--dev] [pack]` (POSIX sh): for each `mod/Cargo.toml` under
  `assets/content/*/` and `server/tests/fixtures/packs/*/`, `cargo build --target
  wasm32-wasip2` with `CARGO_TARGET_DIR=target/mods`, then copies each `cdylib` to
  `<pack>/<crate>.wasm` through a temporary name. `just build-mods` runs it.
- **Who builds**: `just check` and `just test` (before the tests: the server's tests load
  the Abyss), `ci.yml` (a step before the tests), `just generate-release-folder` and
  `generate-release-folder-server` (before `cp -r data`, so the archives of Linux and
  Windows carry the `.wasm`; the `mod/` sources are left out of the copy), the `Dockerfile`
  (in the builder; the final image copies `content/` with its `.wasm`), `just play` /
  `debug` / `brp` (as a dependency, about 1 s when nothing changed).
- `just check` also runs `cargo fmt --check` and `cargo clippy --target wasm32-wasip2 -- -D
  warnings` on `crates/modapi` and on every pack's `mod/`.
- Players never build: a release has the `.wasm`. A `.wasm` is portable; nothing
  precompiled (`.cwasm`) is shipped or accepted.
- Cost for the game: wasmtime with Cranelift adds about 12 MB to the server and to the
  client (which embeds the server), and about 2.5 min to a clean build.

## 12. The Abyss pack (acceptance)

Small on purpose; every part of the API is used once.

- **Data** (`assets/content/abyss/abyss.ron`): blocks `abyss_slate`, `abyss_glassrock`,
  `abyss_seal` (unbreakable, `Scripted`), `abyss_lamp` (light 14), `abyss_lamp_dim` (light
  6, drops the lamp), `abyss_moth_nest`; item `abyss_key` and its recipe; a lamp recipe; the
  mob `glass_moth`. Textures, the model and the sounds are copies of files of `feat/ombilic`
  (`Tuff`, `Calcite`, `EmberSeal`, `AmberLantern`, `LivingAmber`, `Prism`, `GlassMoth.glb`,
  `sounds/mob/glass_moth/`), renamed after the content names.
- **Worldgen**: a shaft whose centre is a function of the seed (`common::site`): the first
  of 16 hashed candidates, 160 to 320 blocks from the origin, whose surface is between 64
  and 110. With `top` the surface there: a seal disc at `top - 1`; the **Drizzle**, slate,
  `top - 2` down to `top - 25`; a seal disc at `top - 26`; the **Glass**, glassrock, `top -
  27` to `top - 50`, with lamps on its wall and moth nests in its floor hall; a floor at
  `top - 51`. Air of radius 6, a wall 2 thick, and a stair of one step per sixteenth of a
  turn along the wall.
- **Gameplay**: a seal opens when given keys with a right click (1 for the mouth, 3 for the
  second): `take-item`, then `flood-remove`, a sound and a title; torches go out on their
  random tick in the Drizzle; a timer shows a stratum's title to a player who enters it; a
  nest's random tick spawns a moth while fewer than 3 are near; `/locate abyss`; `/abyss`
  tells the state of the seals.
- **Creature**: the glass moth flies to the nearest `abyss_lamp` within 10 blocks
  (`find-nearest`), settles, and after 10 s on it dims it (`set-block` to `abyss_lamp_dim`),
  then looks for another, else wanders. Its light and its count are in the mod's state.
  (Dimming is a block swap, not a `level`: light by `level` was an engine and client change
  of Ombilic, which this pack must not need.)

## 13. Testing

- **SDK and guests**: `cargo clippy` for wasm; `assets/content/abyss/mod/common` (the site and
  the strata, pure) has native unit tests, run by `just check`.
- **Host, unit** (`server/src/mods/`): limits, tables, clamping, the bulk queries against a
  hand-made `ChunkMap`.
- **Host, integration** (`server/tests/mods_*.rs`, each alone in its process) with a probe
  pack, `server/tests/fixtures/packs/probe/`, whose commands loop forever, panic, allocate,
  count calls: command round trip, trap and overrun disable the pack and the server answers
  the next message, memory limit, reload keeps the counter, a broken `.wasm` keeps the old
  one, a wrong API version is told, state survives a restart.
- **Abyss, integration** (`server/tests/abyss_pack.rs`): loads the built components; the
  shaft is where `/locate abyss` says and the same on two generations of a seed; the mouth
  opens with one key and not with none; a torch in the Drizzle goes out; a moth reaches a
  lamp and dims it, and keeps its target across a reload.
- **Shared**: `use_block` on a `Scripted` block gives the same outcome for the client and
  the server callers; `MobKind::Pack` round trips through bincode and RON; a world with a
  pack kind loads under other numbers.
- **Client**: unit tests for the title and the sound name check; the goldens of the item
  browser and the inventory follow the new items.
- **Evidence**: headless runs through BRP (`CLAUDE.md`), screenshots in
  `docs/images/wasm-mods/`: the mouth, the Drizzle, an open seal with its title, a moth on a
  lamp, and a hot reload seen in the chat.
- A test that needs a `.wasm` that is not built fails with `run just build-mods`.

## 14. Out of scope

- Mods run by the client; prediction of a hook's effect; UI, particles, shaders from a mod.
- Porting vanilla behaviour; hooks on break, place, death, pickup, damage; item-use hooks.
- A stable or public API, API versions side by side, a mod registry, signatures.
- Pack-local assets and sending assets to clients; namespaced content names.
- Other guest languages (the contract allows them; nothing is tested).
- Spawn eggs, codex pages, natural spawning rules for pack kinds.
- Rollback of a failed call; persistence of a disabled pack's state.
- The `feat/ombilic` branch: untouched, and not ported.

## 15. Risks

| Risk | Mitigation |
|---|---|
| wasmtime adds build time and size to the client | Measured in the lab (155 s, 12 MB); features cut to runtime, Cranelift and components. Accepted |
| `MobKind::Pack` touches many matches (844 lines name `MobKind`) | Pack kinds are scripted only; most code matches engine variants and falls to a wildcard. The task lists the functions to revisit, and the compiler finds the exhaustive ones |
| Wall-time budgets misfire on a loaded machine | They only warn; tests use `ModLimits` of their own |
| A worldgen mod that is not pure breaks the "same seed, same world" rule | Canonical NaNs, no host state in its world, a test that generates twice; WASI's clock and random are reachable and only forbidden by the docs |
| A reload compiles on the server's thread (12 ms for the Abyss, more for a large mod) | Accepted for v0; compiling off-thread is a later change inside `reload.rs` |
| The shaft cuts a village, a dungeon or a cave | Accepted for the test pack; candidates only avoid the sea and the peaks |
| Thread-local worldgen instances outlive a session on the shared pool | Keyed by a process-unique id; a stale one is dropped on its next use (about 30 KiB each until then) |
| Content numbers differ between two runs | Mods resolve names in `init`, never store numbers in their state (the SDK's docs say so; the Abyss stores positions and counts) |
| A hook changes the inventory the client predicted | Same path as `/give`; an integration test reads the key count back on the client side |
