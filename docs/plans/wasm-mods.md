# Wasm Mods Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Run the behaviour of new content as Rust mods compiled to WebAssembly, hot-reloaded into the running server, and prove it with a small "Abyss" content pack.

**Architecture:** The server embeds wasmtime and loads, for each pack of `data/content/<pack>/`, a `gameplay.wasm` (one instance, called from `FixedUpdate` systems with the world swapped into its store) and a `worldgen.wasm` (pure, one instance per generation thread). Both are built from a cargo workspace inside the pack against a WIT contract and a guest SDK in `crates/modapi`. The engine keeps physics, pathfinding, bulk block queries and the network; mods decide.

**Tech Stack:** Rust nightly-2026-10-01, Bevy 0.19.1, wasmtime 51 + wasmtime-wasi 51 (Component Model, Cranelift), wit-bindgen 0.63, target `wasm32-wasip2`, postcard + serde in guests.

**Spec:** `docs/design/wasm-mods.md`. Read the sections a task names before starting it. The lab that proved the runtime choices is described in the spec's decisions; its host is the model for Task 2.

## Global Constraints

- Work only in `/home/user/Code/rustcraft/feat-wasm-mods` (branch `feat/wasm-mods`). Never touch `main/` or another worktree, never push, never merge. `/home/user/Code/rustcraft/feat-ombilic` is read-only: copy asset files from it, never commit there.
- Commits: one or more per task, `type(scope): a sentence that says what the change does` (see `git log`). No `Co-Authored-By` trailer, ever. Code, comments and docs in English, doc comments in full sentences, in the repository's style.
- CPU: at most 16 cores. Prefix every cargo or just command with `CARGO_BUILD_JOBS=16 taskset -c 0-15`. The machine is shared (load 20-140 happens): rerun a failing timing-based test alone once before concluding.
- Never open a game window. Run the game only through `scripts/headless.sh SECONDS <command>` or `just brp` (see `CLAUDE.md`, "Running the game").
- Long commands run in the background; wait for the completion notification. No `sleep`, `until` or `pgrep -f` loops.
- Tests: targeted tests while iterating (`cargo test -p <crate> <filter>`; the client is a bin: `cargo test -p client --bin client <filter>`), `just test-fast` before a commit, `just check` once at the end of the task after the last edit. Every task ends with `just check` green.
- WIT package: `rustcraft:modapi@0.1.0`, one file, `crates/modapi/wit/modapi.wit`. Never name a package `mod`. Names of the spec's section 4 are binding. Each task adds only the interfaces it implements.
- Host crates, in `server/Cargo.toml`: `wasmtime = { version = "51", default-features = false, features = ["runtime", "cranelift", "component-model", "std"] }`, `wasmtime-wasi = "51"`. If a feature name does not exist in 51, use wasmtime's default features and say so in the report.
- Engine config, exactly: `Config::concurrency_support(false)`, `epoch_interruption(true)`, `cranelift_nan_canonicalization(true)`. Linker: `wasmtime_wasi::p2::add_to_linker_sync` with `WasiCtxBuilder::new().build()` (nothing inherited).
- Guest crates: `wit-bindgen = "0.63"`, `serde = { version = "1", features = ["derive"] }`, `postcard = { version = "1", default-features = false, features = ["alloc"] }`. Target `wasm32-wasip2`. Profiles `release` (`opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`) and `mod-dev` (`inherits = "release"`, `opt-level = 1`, `lto = false`, `codegen-units = 256`, `incremental = true`, `strip = false`). Never build a guest in `dev` (the repo's Cranelift backend cannot emit wasm).
- Guest builds always use `CARGO_TARGET_DIR=<repo>/target/mods`. Built files: `<pack>/gameplay.wasm`, `<pack>/worldgen.wasm`, never committed.
- Limits (`ModLimits::default()`): epoch tick 1 ms; 20 ms of calls per pack per tick (hard, disables); 2 ms average over 200 ticks (warns, at most once a minute); 1000 ms for `init`, `load-state`, `save-state`; 100 ms per `generate`; memory 64 MiB (gameplay) and 32 MiB (worldgen instance); state at most 1 MiB; `think` every 4 ticks; `find-nearest` radius at most 24; `find-in-box` at most 262 144 cells and 1024 results; `flood-remove` at most 4096 cells; sounds heard within 48 blocks.
- `PROTOCOL_ID` (`crates/protocol/src/lib.rs`) is 64: Task 5 sets it to 65, and no other task changes it. `FORMAT_VERSION` (`server/src/world/format.rs`) is 7: Task 7 sets it to 8, and no other task changes it. New `ServerToClientMessage` variants are appended after `Content`; the tests that pin variant indices gain the new ones.
- UI goldens (`client/tests/golden/`) stay byte-identical except in Task 10, which says which change and why.
- The game must keep working in solo, in multiplayer and in the release build (`cargo build --release --no-default-features`).
- Operator messages use the exact wordings of the spec's section 10.

## Review Focus

Inputs no single task's happy path exercises; each has its test in the task named.

1. A pack folder with `mod/Cargo.toml` but no built `.wasm` (a fresh clone): the server starts, the operators read `Mod <pack> is not built: run just build-mods`. Test in Task 2.
2. A `.wasm` saved half-written, or one that is not a component: the old instance keeps running and answers its command. Test in Task 4.
3. A mod state written by an older layout of the mod: `load-state` drops it with a warning and the mod runs from `init`; the reload does not fail. Test in Task 4.
4. A player clicks a `Scripted` block whose pack is disabled or absent: the click is consumed, nothing happens, no panic, on client and server alike. Test in Task 5.
5. A world saved with a pack mob, loaded without the pack: the world loads, the mob is left out, the log says how many. Test in Task 7.

## File Structure

```
crates/modapi/Cargo.toml, wit/modapi.wit, src/{lib,gameplay,worldgen,state}.rs   contract + guest SDK
scripts/build-mods.sh                                  builds every pack's mods
server/src/mods/mod.rs        `Mods` resource, systems, what the rest of the server calls
server/src/mods/runtime.rs    engine, epoch ticker, `ModLimits`, load and instantiate, budget
server/src/mods/host.rs       the imports: `HostState`, world swap, outbox, bulk queries
server/src/mods/reload.rs     watch, swap with state, state files, operator messages
server/src/mods/worldgen.rs   `WorldgenMods`, thread-local instances
server/src/mods/testing.rs    paths of built fixtures, `ModLimits` for tests
server/src/mob/scripted.rs    carries out a scripted mob's intent
server/tests/fixtures/packs/probe/{probe.ron, mod/...}  the probe pack
server/tests/mods_*.rs, server/tests/abyss_pack.rs
client/src/ui/hud/title.rs    the generic title
data/content/abyss/{abyss.ron, mod/{Cargo.toml, common/, gameplay/, worldgen/}}
docs/MODS.md
```

---

### Task 1: The contract, the SDK and the mod build

Spec: sections 4 (SDK), 11.

**Files:**
- Create: `crates/modapi/Cargo.toml`, `crates/modapi/wit/modapi.wit`, `crates/modapi/src/{lib.rs,gameplay.rs,state.rs}`, `scripts/build-mods.sh`
- Create: `server/tests/fixtures/packs/probe/probe.ron`, `server/tests/fixtures/packs/probe/mod/{Cargo.toml,Cargo.lock,gameplay/Cargo.toml,gameplay/src/lib.rs}`
- Modify: `rust-toolchain.toml`, `Cargo.toml` (root), `.gitignore`, `Justfile`, `scripts/check.sh`, `.github/workflows/ci.yml`

**Interfaces:**
- Produces: WIT with `types`, `log`, `content`, `registry` (`command` only), `players` (`name`, `position`, `tell` only), `world` (`get-block`, `set-block`, `now` only) and world `gameplay` exporting `init`, `command`, `save-state`, `load-state`.
- Produces (SDK): `trait Gameplay { fn init(reg: &mut Registry) -> Self; fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String>; fn save(&self) -> Vec<u8>; fn load(&mut self, state: &[u8]); }` (all but `init` defaulted), macro `rustcraft_modapi::gameplay!(Type)`, `Registry::command(&mut self, name: &str, usage: &str)`, modules `log`, `content`, `world`, `players`, `state::{to_bytes, from_bytes}`, `prelude`.
- Produces: `scripts/build-mods.sh [--dev] [pack]`; `just build-mods *args`; `server/tests/fixtures/packs/probe/gameplay.wasm` once built.

- [ ] **Step 1:** Add `targets = ["wasm32-wasip2"]` to `rust-toolchain.toml`; add `"crates/modapi"`, `"data/content"` and `"server/tests/fixtures"` to the root workspace's `exclude`; add `data/content/*/*.wasm` and `server/tests/fixtures/packs/*/*.wasm` to `.gitignore`.
- [ ] **Step 2:** Write `modapi.wit` (the part listed above, with the spec's names and doc comments) and the SDK. `gameplay!` implements the generated `Guest` for a private type, keeps the mod in a `thread_local! { RefCell<Option<M>> }`, sets a panic hook that calls `log::error` with the message and location, and rejects registrations after `init` returned.
- [ ] **Step 3:** Write the probe mod: registers `/probe`; `probe count` returns how many times `/probe` ran (kept in its state, serialized with `state::to_bytes`); `probe set x y z block` calls `world::set_block`; `probe where` returns the caller's block position; `probe loop` never returns; `probe panic` panics with `"probe panicked"`; `probe alloc n` allocates `n` MiB and returns `ok`. `probe.ron` defines one block, `probe_block: (like: "stone")`.
- [ ] **Step 4:** Write `scripts/build-mods.sh` as the spec's section 11 says: for each `mod/Cargo.toml` found (or the one of `pack`), `cargo build --manifest-path <it> --target wasm32-wasip2 --release` (or `--profile mod-dev` with `--dev`), then for each `*.wasm` of the profile's output folder, copy to `<pack>/<name>.wasm.tmp` and `mv` over `<pack>/<name>.wasm`. Add `build-mods *args: scripts/build-mods.sh {{args}}` to the `Justfile`.
- [ ] **Step 5:** In `scripts/check.sh`, before `cargo clippy`: run `scripts/build-mods.sh`; then for `crates/modapi/Cargo.toml` and each `mod/Cargo.toml`: `cargo fmt --manifest-path <it> --all -- --check` and `cargo clippy --manifest-path <it> --target wasm32-wasip2 --release -- -D warnings`, all with `CARGO_TARGET_DIR=target/mods`. In its `test-fast` branch and in `just test`, run `scripts/build-mods.sh` first. In `ci.yml`, add a step "Build the mods" (`sh scripts/build-mods.sh`) before the clippy step.
- [ ] **Step 6: Verify**

Run: `CARGO_BUILD_JOBS=16 taskset -c 0-15 just build-mods && ls -la server/tests/fixtures/packs/probe/gameplay.wasm && git status --short`
Expected: the file exists (tens of KiB), and `git status` does not list it.
Run: `CARGO_BUILD_JOBS=16 taskset -c 0-15 just check`
Expected: green; the output shows the clippy of `crates/modapi` and of the probe.

- [ ] **Step 7: Commit** `build(mods): a WIT contract, a guest SDK and a script that builds the mods of the packs to wasm`

---

### Task 2: The wasmtime host replaces the Luau mods

Spec: sections 3, 5 (commands), 10 (budget, errors). Model: the lab host (`Config`, `bindgen!`, `WasiView`, epoch ticker).

**Files:**
- Create: `server/src/mods/{mod.rs,runtime.rs,host.rs,testing.rs}`, `server/tests/mods_commands.rs`, `server/tests/mods_limits.rs`
- Delete: `server/src/mods.rs`, `examples/mods/`
- Modify: `server/Cargo.toml` (remove `mlua`, add the two wasmtime crates), `server/src/init.rs:254-256`, `server/src/network/handlers.rs` (the three uses of `mods`), `shared/src/lib.rs` (`GameServerConfig`), `server/src/main.rs`, `client/src/network/setup.rs:337-353`, `README.md:244` and `docs/ARCHITECTURE.md:481` (the Luau mentions)

**Interfaces:**
- Consumes: Task 1's WIT and `probe/gameplay.wasm`.
- Produces: `pub enum ModSource { Off, Packs }` and `GameServerConfig::mods: ModSource` (`Off` under `cfg!(test)` in the client and in every existing test config; `Packs` for the dedicated server and solo).
- Produces: `pub struct ModLimits { pub tick_ms: u64, pub average_ms: f64, pub load_ms: u64, pub generate_ms: u64, pub gameplay_bytes: usize, pub worldgen_bytes: usize, pub state_bytes: usize }` with the defaults of Global Constraints.
- Produces: `impl Mods { pub fn start(packs_dir: Option<&Path>, limits: ModLimits) -> Self; pub fn load_pack(&mut self, name: &str, dir: &Path) -> Result<(), String>; pub fn run_command(&mut self, line: &str, player: PlayerId, world_map: &mut ServerWorldMap) -> Option<String>; pub fn command_names(&self) -> Vec<String>; pub fn is_disabled(&self, pack: &str) -> bool; pub fn take_notices(&mut self) -> Vec<Notice>; }` and `pub struct Notice { pub text: String, pub operators_only: bool }`.
- Produces (crate-private, for later tasks): `Pack::call<R>(&mut self, world_map: &mut ServerWorldMap, f: impl FnOnce(&Gameplay, &mut Store<HostState>) -> wasmtime::Result<R>) -> Option<R>`: swaps the world in and out, sets the epoch deadline from what is left of the tick's 20 ms, adds the elapsed time to the tick's sum, and on a trap or an overrun disables the pack and pushes the notice. `HostState { world: ServerWorldMap, outbox: Vec<Outgoing>, .. }`. `mods::flush_system` sends the outbox and the notices (operators through `content::operators`, which becomes `pub(crate)`).
- Produces: `mods::testing::fixture(pack: &str, file: &str) -> PathBuf`, which panics with `"<path> is not built: run just build-mods"`.

- [ ] **Step 1: Write the failing tests**, `server/tests/mods_commands.rs` (a server on a temp assets folder holding a copy of `data/content/rustcraft` and the probe pack; reuse the `TestClient` pattern of `server/tests/new_block_live.rs`):

```rust
#[test] fn a_mod_command_answers_and_changes_the_world() {
    // "/probe set 0 80 0 probe_block" -> the client receives a BlockUpdate of probe_block at (0, 80, 0)
    // "/probe where" -> the chat answer is the player's block position
    // "/probe count" -> "3"
}
#[test] fn a_pack_with_sources_and_no_wasm_is_told_to_the_operator() {
    // pack folder with mod/Cargo.toml only -> chat: "Mod ghost is not built: run just build-mods"
}
#[test] fn a_command_of_the_game_cannot_be_registered() { /* unit, in runtime.rs: load fails naming "/give" */ }
```

and `server/tests/mods_limits.rs`:

```rust
#[test] fn a_mod_that_never_returns_is_disabled_and_the_server_goes_on() {
    // limits.tick_ms = 20; "/probe loop" -> within 2 s the operator reads
    // "Mod probe disabled: it ran over 20 ms in a tick"; then "/list" is still answered
    // and "/probe count" answers as an unknown command
}
#[test] fn a_mod_that_panics_is_disabled_with_its_message() { /* notice contains "probe panicked" */ }
#[test] fn a_mod_cannot_allocate_past_its_memory() { /* gameplay_bytes = 8 MiB; "/probe alloc 64" -> disabled */ }
```

- [ ] **Step 2:** Run them: `cargo test -p server --test mods_commands --test mods_limits`. Expected: do not compile (`Mods::start` missing).
- [ ] **Step 3:** Implement `runtime.rs` (engine with the exact config, a ticker thread stopped by a flag dropped with `Mods`, `StoreLimits`, `bindgen!({ path: "../crates/modapi/wit", world: "gameplay" })`, load: read, `Component::from_binary`, instantiate, `init` under `load_ms`, check the registrations), `host.rs` (the imports of Task 1 on `HostState`), `mod.rs` (`Mods`, pack discovery: every folder of `packs_dir` with a `gameplay.wasm`, in the order of their names; the not-built notice). A link error that names an import of `rustcraft:modapi` is reworded `built for another version of the mod API: rebuild it`.
- [ ] **Step 4:** Wire: `init.rs` builds `Mods::start(content parent folder when config.mods == Packs, ModLimits::default())`; `handlers.rs` passes the player id; add `mods::flush_system` at the end of `ServerSet::Receive`. Remove `mlua`, `server/src/mods.rs`, `examples/mods/`, and reword the two doc mentions (the full docs come in Task 12).
- [ ] **Step 5:** Run the tests of Step 1. Expected: PASS. Run `grep -rn "mlua\|luau" --include='*.rs' --include='*.toml' server shared client` : no match.
- [ ] **Step 6:** `just check`. Expected: green.
- [ ] **Step 7: Commit** `feat(mods): the server runs the mods of the packs as wasm components, within a time and memory budget, in place of the Luau scripts`

---

### Task 3: The content registry reads every pack

Spec: section 5 (packs in the content).

**Files:**
- Modify: `shared/src/content/files.rs` (`load_telling`), `shared/src/content/mod.rs` (`start`, `start_from_source`, `check`, `files_folder`), `server/src/content.rs`, `server/src/main.rs` (`--check-content`), `docs/CONTENT.md` ("Where the files are")
- Test: in `shared/src/content/files.rs` and `server/tests/content_reload.rs`

**Interfaces:**
- Produces: `Content::load_packs(base: &Path, previous: Option<&Content>) -> Result<(Content, Vec<NewName>, Vec<Replaced>), ContentError>`: the `*.ron` of `base` in the order of their names, then those of each other folder beside `base`, folders in the order of their names. `load_telling(folder, ..)` keeps reading one folder. The process start, the server's reload and `--check-content` without a folder use `load_packs`; `--check-content DIR` keeps checking `DIR` alone.
- Produces: `shared::content::pack_folders(base: &Path) -> Vec<(String, PathBuf)>` (name and folder of each pack but the base), which `Mods` uses in place of its own listing.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn a_pack_beside_the_base_adds_its_blocks_after_the_base() {
    // temp content/ with a copy of rustcraft/ and zeta/z.ron defining "zeta_rock": (like: "stone")
    // load_packs(rustcraft) -> block_named("zeta_rock") is Some, numbered after every base block
}
#[test] fn a_block_two_packs_define_is_an_error_naming_both_files() {}
#[test] fn an_error_in_a_pack_names_its_file() { /* error.file ends with "zeta/z.ron" */ }
```

- [ ] **Step 2:** Run `cargo test -p shared content::files::tests::a_pack`. Expected: FAIL (`load_packs` missing).
- [ ] **Step 3:** Implement `load_packs` by collecting the paths of every folder and running the existing pipeline over them (factor the body of `load_telling` to take the list of paths). Point the three callers at it. The engine check still names the base folder.
- [ ] **Step 4:** Add to `server/tests/content_reload.rs`: saving a `.ron` in a second pack folder reloads the content (the watcher already watches `content/` recursively).
- [ ] **Step 5:** Run both test sets. Expected: PASS. `just check-content` prints the same summary as before (no pack yet). `just check`: green.
- [ ] **Step 6: Commit** `feat(content): the files of every folder of content/ are read, the base game's first`

---

### Task 4: Hot reload, state and `just mod-dev`

Spec: section 10.

**Files:**
- Create: `server/src/mods/reload.rs`, `server/tests/mods_reload.rs`, `scripts/mod-dev.sh`
- Modify: `server/src/content.rs` (watcher, `ContentFiles`), `server/src/mods/{mod.rs,runtime.rs}`, `server/src/network/dispatcher.rs`, `server/src/world/save.rs`, `server/src/world/load_from_file.rs`, `server/src/main.rs` (`--check-content`), `Justfile`, probe mod (a `PROBE_VERSION` constant returned by `/probe version`)

**Interfaces:**
- Consumes: `Pack::call`, `Notice`, `pack_folders`.
- Produces: `ContentFiles::take_mods_due(&mut self, now: Instant) -> bool` (a `.wasm` changed and settled for 200 ms, or `/reload`); `mods::reload_mods_system` in `ServerSet::Receive` after `reload_content_system`; `Mods::reload_all(&mut self, world_map: &mut ServerWorldMap)`; `Mods::save_states(&mut self, world_map) -> Vec<(String, Vec<u8>)>` and `Mods::load_states(&mut self, world_dir: &Path, world_map)`; state files `<world>/mods/<pack>.state`.
- Produces: `just mod-dev PACK` (runs `scripts/mod-dev.sh`: `build-mods.sh --dev PACK` once, then again at each change under `<pack>/mod/` and `crates/modapi/`, with `inotifywait -r -e close_write,move,create,delete`; says how to install `inotify-tools` when it is missing).
- Produces: `--check-content` loads each pack's components and runs `init`, printing `error: mod <pack>: <reason>` and exiting 1 on a failure.

- [ ] **Step 1: Write the failing tests**, `server/tests/mods_reload.rs` (the test copies the built probe to a temp pack folder, and a second build of it, made by the test with `scripts/build-mods.sh` run on a copy of the probe sources whose `PROBE_VERSION` is `2`, into a temp target dir under `target/mods`):

```rust
#[test] fn a_new_wasm_replaces_the_old_and_keeps_its_state() {
    // "/probe count" x3; replace gameplay.wasm with version 2 (tmp + rename)
    // within 5 s chat says "Mod probe reloaded"; "/probe version" -> "2"; "/probe count" -> "4"
}
#[test] fn a_broken_wasm_keeps_the_old_instance() {
    // overwrite with 100 bytes of garbage -> operators read "Mod probe not reloaded: ..."; "/probe count" still answers
}
#[test] fn a_state_the_new_mod_cannot_read_is_dropped_not_fatal() {
    // version 3 of the probe has another state type -> reloaded, a warning in the log, "/probe count" -> "1"
}
#[test] fn the_state_survives_a_restart_of_the_server() { /* count 2, stop (save), start, "/probe count" -> "3" */ }
#[test] fn a_disabled_mod_starts_again_on_reload() { /* "/probe panic"; "/reload"; "/probe count" -> "1" */ }
```

- [ ] **Step 2:** Run `cargo test -p server --test mods_reload`. Expected: FAIL.
- [ ] **Step 3:** Implement the watcher change (`.ron` and `.wasm` tell two different channels of `ContentFiles`; a `.wasm.tmp` tells nothing), `reload.rs` with the four steps of the spec in their order, `ModCommands` is not sent yet (Task 6), the state files (written by the world writer with the save, read at start), the 1 MiB cap, and the check.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5: Verify the dev loop by hand**, headless: start `scripts/headless.sh 120 cargo run -p server -- <args of the README's dedicated server> ` with the probe pack copied under a scratch `content/`, run `just mod-dev probe` against it, edit `PROBE_VERSION`, and check the server log says `Mod probe reloaded` within 2 s of the save. Put the two log lines in the report.
- [ ] **Step 6:** `just check`. Expected: green.
- [ ] **Step 7: Commit** `feat(mods): a saved .wasm is loaded into the running server with the state of the one it replaces, which is also saved with the world`

---

### Task 5: Block hooks and the world API (protocol 65)

Spec: sections 4 (`registry`, `world`, `players`), 5 (scheduling), 6.

**Files:**
- Modify: `crates/modapi/wit/modapi.wit`, `crates/modapi/src/*`, `crates/protocol/src/lib.rs` (65), `shared/src/content/look.rs`, `shared/src/players/blocks.rs`, `server/src/world/data.rs`, `server/src/world/simulation.rs`, `server/src/world/ticks.rs`, `server/src/network/{commands.rs,handlers.rs,dispatcher.rs}`, `server/src/mods/{mod.rs,host.rs}`, probe mod and `probe.ron`, `docs/CONTENT.md` (`behaviour`)
- Test: `shared/src/players/blocks.rs`, `server/src/mods/host.rs`, `server/tests/mods_hooks.rs`

**Interfaces:**
- Produces (WIT): the rest of `registry` but `think`; all of `world`, `players`, `terrain`; exports `use-block`, `random-ticks`, `tick`, `locate`.
- Produces (shared): `Behaviour::Scripted`; `pub struct UsedBlock { pub pos: IVec3, pub slot: u32 }`; `BlockInteractions::used: Vec<UsedBlock>`.
- Produces (server): `ServerWorldMap::mod_uses: Vec<(PlayerId, UsedBlock)>`; `ServerWorldMap::mod_ticks: Vec<(IVec3, BlockId)>`; `Mods::ticks_block(&self, id: BlockId) -> bool`; systems `mods::use_system` (after `handle_player_inputs_system`) and `mods::tick_system` (after `block_ticks_system`); `Mods::locate(&mut self, place: &str, from: IVec3, world_map) -> Option<Option<IVec3>>` (outer `None`: no pack has the place).
- Produces (SDK): `Gameplay::{use_block(&mut self, UseEvent), random_ticks(&mut self, &[TickEvent]), tick(&mut self, now: u64), locate(&mut self, place: &str, from: BlockPos) -> Option<BlockPos>}`; `Registry::{on_use, on_random_tick, locate_place, every}`; `world::{now, is_loaded, get_block, set_block, find_nearest, find_in_box, flood_remove, drop_item}`, `players::{all, name, position, nearest, count_item, take_item, give_item, tell}`, `terrain::{seed, surface_height, sea_level, bottom}`, `const AIR: BlockId = 0xFFFF`.

- [ ] **Step 1: Write the failing shared tests** in `shared/src/players/blocks.rs`:

```rust
#[test] fn a_scripted_block_takes_the_click_and_changes_nothing_for_both_callers() {
    // content with "probe_seal": (behaviour: Scripted); player aims at it holding stone
    // for caller in [CallerType::Client, CallerType::Server]: outcome.used == [UsedBlock { pos, slot }],
    // the world and the inventory are unchanged, nothing is placed
}
#[test] fn sneaking_places_a_block_against_a_scripted_block() {}
```

- [ ] **Step 2:** Run `cargo test -p shared scripted`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement `Behaviour::Scripted` and the branch in `use_block` (after the `next_canvas` getter, before the `match`). Set `PROTOCOL_ID` to 65 with a line in its doc comment. Run the tests: PASS.
- [ ] **Step 4: Write the failing host tests.** Unit, in `host.rs`, on a hand-made `ChunkMap`:

```rust
#[test] fn find_nearest_gives_the_closest_of_the_listed_blocks_and_clamps_its_radius() {}
#[test] fn find_in_box_stops_at_its_limit() {}
#[test] fn flood_remove_takes_the_connected_cells_only_and_at_most_its_limit() {
    // a 3x3 disc of seal + one seal two cells away: returns 9, the far one stays
}
#[test] fn take_item_takes_what_the_player_has_and_says_how_many() {}
```

Integration, `server/tests/mods_hooks.rs`, with the probe extended (`probe_seal` is `Scripted`: a use with `stone` held takes one and flood-removes the seal; the probe registers a random tick on `torch` that replaces it with `probe_block`, `every(20)` that counts, the place `probe` located at `(123, 64, -45)`):

```rust
#[test] fn a_click_on_a_scripted_block_runs_the_hook_and_the_client_sees_the_result() {
    // the BlockUpdates remove the seal; the player's inventory, as the client is told it, has one stone less
}
#[test] fn a_click_on_a_scripted_block_of_a_disabled_pack_does_nothing() {}
#[test] fn a_registered_block_gets_its_random_ticks_in_one_call() { /* Mods::tick_system fed two cells by hand */ }
#[test] fn locate_of_a_mod_place_answers_like_the_games() { /* "/locate probe" -> the answer holds "123" and "-45" */ }
#[test] fn the_timer_runs_every_twenty_ticks() {}
```

- [ ] **Step 5:** Run them. Expected: FAIL.
- [ ] **Step 6:** Implement the WIT additions, the SDK, the host functions (clamped to the limits of Global Constraints; `set-block` goes through `chunks.set_block` so that the change is logged), the two queues and systems, `ticks.rs` pushing the drawn cells whose block `ticks_block`, the `["locate", place]` fall-through to `Mods::locate`, and the registration checks (`on-use` on a block that is not `Scripted` fails the load).
- [ ] **Step 7:** Run all the tests of the task. Expected: PASS. `just check`: green.
- [ ] **Step 8: Commit** `feat(mods): a mod hooks the use and the random ticks of blocks, timers and /locate, and reads and changes the world in bulk (protocol 65)`

---

### Task 6: Generic client channels

Spec: section 9.

**Files:**
- Create: `client/src/ui/hud/title.rs`
- Modify: `shared/src/messages/mod.rs`, `client/src/network/world.rs`, `client/src/audio/{playback.rs,sounds.rs,mod.rs}`, `client/src/ui/hud/mod.rs`, `client/src/network/setup.rs` (`ModCommands`), `crates/modapi` (WIT `client`, SDK `client::{play_sound, show_title}`), `server/src/mods/{host.rs,mod.rs,reload.rs}`, probe mod
- Test: `shared/src/messages/mod.rs`, `client/src/ui/hud/title.rs`, `client/src/audio/playback.rs`, `server/tests/mods_hooks.rs`

**Interfaces:**
- Produces: `ServerToClientMessage::{ModSound { name: String, at: Vec3, volume: f32 }, ModTitle { title: String, subtitle: String }, ModCommands(Vec<String>)}` appended after `Content`.
- Produces (client): `pub fn is_sound_name(name: &str) -> bool` (non-empty, `[a-z0-9_/]` only, no leading `/`, no `//`); message `PlayNamedSound { name: String, at: Vec3, volume: f32 }`; resource `ModTitle(Option<(String, String)>)` shown by `title.rs` with the fade of `hud/depths.rs` (0.6 s in and out, 4 s shown), the title at `top: 22%`, the subtitle under it in the next smaller font.
- Produces (server): `Outgoing::{Sound, Title}` flushed by `flush_system`: a sound to the players within 48 blocks of `at`, a title to its player; `ModCommands` to everyone when a reload changed `command_names()`.

- [ ] **Step 1: Write the failing tests**

```rust
// shared: the indices of the three new variants are pinned after Content's
// client/src/audio/playback.rs
#[test] fn a_sound_name_is_a_plain_path() {
    for ok in ["abyss/seal_open", "ui/depth"] { assert!(is_sound_name(ok)); }
    for bad in ["", "../x", "/abs", "a//b", "A", "a.ogg", "a b"] { assert!(!is_sound_name(bad)); }
}
// client/src/ui/hud/title.rs
#[test] fn a_title_that_is_a_language_key_is_translated_and_another_is_shown_as_is() {}
#[test] fn a_new_title_replaces_the_one_on_screen() {}
// server/tests/mods_hooks.rs: "/probe show" -> the client receives ModTitle { title: "Probe", subtitle: "sub" }
// and ModSound { name: "ui/depth", .. } at the player's position
```

- [ ] **Step 2:** Run them (`cargo test -p shared messages`, `cargo test -p client --bin client title`, `... sound_name`, `cargo test -p server --test mods_hooks show`). Expected: FAIL.
- [ ] **Step 3:** Implement. The client loads `sounds/<name>.ogg` through the asset server on first use, keeps the handle by name, plays it spatially as `PlaySound::at` does, and logs an unknown name once.
- [ ] **Step 4:** Run the tests: PASS. `just check`: green (no golden changes: the title shows nothing until a server sends one).
- [ ] **Step 5: Commit** `feat(mods): a mod plays a sound of the assets at a position and shows a title to a player`

---

### Task 7: Mob kinds defined by a pack (format 8)

Spec: section 8 ("Kinds in data"). The largest task: read `shared/src/world/mobs.rs`, `shared/src/content/mobs.rs` and `docs/CONTENT.md` ("Mobs") first.

**Files:**
- Modify: `shared/src/world/mobs.rs`, `shared/src/content/{mobs.rs,mod.rs,files.rs}`, `shared/src/messages/mod.rs` (index tests), `server/src/world/{format.rs,save.rs,load_from_file.rs,block_numbers.rs}`, `server/src/mob/behavior.rs`, `client/src/mob/{models.rs,sync.rs}`, `client/src/audio/{sounds.rs,creatures.rs}`, `client/src/i18n.rs`, `data/lang/{en,fr}.ron` (one generic death line), `docs/CONTENT.md` ("Mobs"), `probe.ron`
- Test: in those files, and `server/tests/mods_mobs.rs`

**Interfaces:**
- Produces: `MobKind::Pack(u16)`; `MobKind::index(self) -> usize` (`ALL.len() + n` for a pack kind); `MobKind::from_index(index: usize) -> Option<MobKind>` (against the content of the process); `MobKind::name(self) -> String`; `MobKind::named(name: &str) -> Option<MobKind>`; `MobKind::is_scripted(self) -> bool`; `MobKind::flies(self) -> bool`. `is_animal` is false for a scripted kind.
- Produces: `Content::mob_names: Vec<String>` (every kind, engine kinds first); `MobProps::{flies: bool, display: Option<DisplayName>}`; `MobDef::{body: Body, name: Option<..>}` with `enum Body { Walker, Flyer }`, an error when an engine kind sets either.
- Produces: `WorldMeta::mob_names: Option<Vec<String>>` (the pack kinds by number), `FORMAT_VERSION = 8`, with its paragraph in the doc comment.

- [ ] **Step 1: Write the failing shared tests**

```rust
#[test] fn a_file_defines_a_new_kind_of_mob_numbered_after_the_engines() {
    // content with "probe_moth": (health: 4, size: (0.6, 0.4, 0.6), walk_speed: 1.6, body: Flyer, model: .., clips: [Idle, Walk], sounds: "fox")
    // MobKind::named("probe_moth") == Some(MobKind::Pack(0)); its index is 33; props().flies; is_scripted; !is_animal; !is_hostile
}
#[test] fn a_reload_keeps_the_number_of_a_pack_kind() {}
#[test] fn a_pack_kind_round_trips_through_bincode_and_ron() {}
#[test] fn an_engine_kind_cannot_be_given_a_body() { /* error names "body" */ }
#[test] fn every_engine_kind_is_still_required() {}
```

- [ ] **Step 2:** Run `cargo test -p shared mob`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement in `shared`. Revisit every `impl MobKind` function: `index` (no `as usize` any more), the `matches!` classifiers (a pack kind is in none of them), `Debug`-based names (`mob_name`, the language keys) which must not print `Pack(0)`. Let the compiler list the exhaustive matches in the three crates and give a pack kind the neutral arm.
- [ ] **Step 4:** Server: in `behavior.rs`, a scripted kind skips gravity when it `flies` and `act` returns at once for it (Task 8 gives it its step); saving lists the pack kinds' names in `WorldMeta::mob_names`, loading maps them and leaves out the mobs of a kind no pack defines, logging `<n> mobs of kinds no pack defines were left out`. Test:

```rust
#[test] fn a_world_with_a_pack_mob_loads_under_other_numbers() { /* saved as Pack(0) "b_moth", loaded where "a_moth" is Pack(0): the mob is Pack(1) */ }
#[test] fn a_mob_of_a_kind_no_pack_defines_is_left_out() {}
#[test] fn a_format_7_world_reads_as_one_without_pack_mobs() {}
```

- [ ] **Step 5:** Client: `clip_for` and `MobAnimations` already read the props; `Sound::Creature` of a pack kind is loaded when the content is applied (`CreatureCall::of` gives it `Cry` and `Hurt`), `i18n::mob_name` gives its `display` in the language, else its name; the death messages use a generic line, `death.mob.other` (`"{mob} was the end of you"` / `"{mob} a eu raison de vous"`). Tests: `mob_name(MobKind::Pack(0))` under both languages; the sounds of a pack kind are those of its folder.
- [ ] **Step 6:** `server/tests/mods_mobs.rs`: `/probe spawn` (the probe gains `mobs::spawn(mob("probe_moth"), at)`; add WIT `mobs` and SDK `mobs::{spawn, remove, count}` here) makes the client receive a `MobUpdate` whose kind is `MobKind::Pack(0)` and whose content names it `probe_moth`.
- [ ] **Step 7:** Run every test of the task: PASS. `just check`: green; the goldens are unchanged.
- [ ] **Step 8: Commit** `feat(content): a pack defines kinds of mobs, sent and saved like the engine's (format 8)`

---

### Task 8: The `think` hook

Spec: section 8 ("Behaviour").

**Files:**
- Create: `server/src/mob/scripted.rs`
- Modify: `shared/src/world/mobs.rs` (`ServerMob::intent`), `server/src/mob/{mod.rs,behavior.rs,hostile.rs}`, `server/src/mods/{mod.rs,host.rs}`, `server/src/network/dispatcher.rs`, `crates/modapi` (WIT `registry.think`, `mob-view`, `intent`, export `think`; SDK), probe mod
- Test: `server/src/mob/scripted.rs`, `server/tests/mods_mobs.rs`

**Interfaces:**
- Consumes: `MobKind::is_scripted`, `MobKind::flies`, `Pack::call`.
- Produces: `#[derive(Default)] pub enum MobIntent { #[default] Stand, Wander, WalkTo(Vec3), FlyTo(Vec3), Attack(PlayerId) }`; `#[serde(default)] pub intent: MobIntent` on `ServerMob`.
- Produces: `pub(super) fn scripted::act(mob: &mut ServerMob, chunks: &ChunkMap, players: &mut HashMap<PlayerId, Player>, delta: f32, rng: &mut impl Rng, pathing: &mut Pathing)`; `pub const THINK_INTERVAL: u64 = 4`; `mods::think_system`, first in the mob chain of `dispatcher.rs`.
- Produces (SDK): `Gameplay::think(&mut self, kind: MobKind, mobs: &[MobView]) -> Vec<(MobId, Intent)>`; `Registry::think(kind)`.

- [ ] **Step 1: Write the failing tests**, `scripted.rs`:

```rust
#[test] fn a_flyer_told_to_fly_to_a_point_reaches_it_in_a_straight_line() { /* 10 blocks at walk_speed 2.0: within 0.3 of it after 110 ticks, never lower than its start */ }
#[test] fn a_flyer_stops_against_a_wall() {}
#[test] fn a_walker_told_to_walk_to_a_point_goes_around_a_block() {}
#[test] fn a_mob_told_to_stand_does_not_move() {}
#[test] fn a_mob_told_to_attack_strikes_its_player_within_reach() { /* a kind with strike: the player loses health */ }
```

and in `server/tests/mods_mobs.rs` (the probe's `think` sends each `probe_moth` to the nearest `probe_block` with `world::find_nearest`, and counts its calls in `/probe thinks`):

```rust
#[test] fn the_mod_thinks_five_times_a_second_and_the_engine_moves_the_mob() {
    // place probe_block 6 blocks away, "/probe spawn": within 10 s the MobUpdates put the moth within 1.5 of it;
    // "/probe thinks" after 40 ticks is between 8 and 12
}
#[test] fn the_mobs_of_a_disabled_pack_stand() {}
```

- [ ] **Step 2:** Run them. Expected: FAIL.
- [ ] **Step 3:** Implement `scripted::act` with the engine's own helpers (`behavior::wander`, `hostile::chase_to`, `may_move_to` for the flight; the mob faces where it goes; `MobAction::Walk` while it moves, `Idle` otherwise, `Attack` on a strike), call it from `behavior::act` for a scripted kind, and `think_system`: on ticks where `now % 4 == 0`, for each pack and each kind it registered, one call with the mobs of the kind whose terrain is loaded; unknown ids in the answer are ignored.
- [ ] **Step 4:** Run the tests: PASS. `just check`: green.
- [ ] **Step 5: Commit** `feat(mods): a mod decides what the mobs of its kinds do five times a second, and the engine moves them`

---

### Task 9: Worldgen mods

Spec: section 7.

**Files:**
- Create: `server/src/mods/worldgen.rs`, `crates/modapi/src/worldgen.rs`, `server/tests/fixtures/packs/probe/mod/worldgen/{Cargo.toml,src/lib.rs}`, `server/tests/mods_worldgen.rs`
- Modify: `crates/modapi/wit/modapi.wit` (world `worldgen`), `server/src/world/generation.rs` (`WorldGenerator`, `generate_chunk`), `server/src/init.rs`, `server/src/mods/{mod.rs,reload.rs,host.rs}` (the `terrain` and `content` imports shared by both worlds), `server/src/main.rs` (check), probe `mod/Cargo.toml`

**Interfaces:**
- Produces: `pub struct WorldgenMods` (`Send + Sync`); `WorldgenMods::load(engine, packs: &[(String, PathBuf)], terrain: Arc<TerrainNoises>, seed: u32, limits: &ModLimits) -> (Arc<Self>, Vec<Notice>)`; `WorldgenMods::apply(&self, chunk_pos: IVec3, chunk: &mut Chunk)`; `WorldgenMods::replace(&self, pack: &str, wasm: &Path) -> Result<(), String>` (a new process-unique id; interior `RwLock`); `WorldgenMods::take_notices(&self) -> Vec<Notice>`.
- Produces: `WorldGenerator::with_mods(self, mods: Arc<WorldgenMods>) -> Self`; `generate_chunk` calls `apply` on the chunk it made.
- Produces (SDK): `trait Worldgen { fn init() -> (Self, Vec<Region>); fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; 4096]) -> bool; }`, macro `worldgen!(Type)`, `fn cell_index(x: usize, y: usize, z: usize) -> usize`.

- [ ] **Step 1: Write the failing tests**, `server/tests/mods_worldgen.rs` (the probe's worldgen claims the region of chunk `(4, 4, 4)` only and fills its cells where `x == z` with `probe_block`):

```rust
#[test] fn a_worldgen_mod_changes_the_chunks_of_its_regions_and_no_other() {
    // generator.with_mods(..): chunk (4,4,4) has probe_block at local (3, 0, 3), and equals the plain generator's elsewhere;
    // chunk (5,4,4) equals the plain generator's
}
#[test] fn the_same_seed_gives_the_same_chunk_on_every_thread() { /* 16 threads generate (4,4,4): all equal */ }
#[test] fn a_cell_the_mod_leaves_keeps_its_direction() {}
#[test] fn a_worldgen_mod_that_loops_is_disabled_and_the_chunk_is_the_engines() { /* generate_ms = 20 on a looping fixture */ }
#[test] fn a_replaced_worldgen_is_used_by_the_next_chunk() {}
```

- [ ] **Step 2:** Run `cargo test -p server --test mods_worldgen`. Expected: FAIL.
- [ ] **Step 3:** Implement: a second `bindgen!` for the world `worldgen`; a probe instance at load asks the regions; `apply` filters by region, then uses `thread_local! { static INSTANCES: RefCell<HashMap<String, (u64, Store<WorldgenState>, Worldgen)>> }`, making or replacing the thread's instance when the id differs; `chunk.map_cells` to the `Vec<u16>` (air is `0xFFFF`), write back the changed cells with `BlockData::new(id, BlockDirection::Front)`; an unknown number in the answer is left as it was and counted in a notice. Wire in `init.rs` (the generator of the server and of `/locate`) and in the reload (a changed `worldgen.wasm` calls `replace`).
- [ ] **Step 4:** Run the tests: PASS. Run the generation bench before and after to check that a world without worldgen mods costs the same: `cargo test -p server --release world::bench -- --ignored` (report both figures). `just check`: green.
- [ ] **Step 5: Commit** `feat(mods): a pure wasm module of a pack dresses the chunks of its regions, on the generation threads`

---

### Task 10: The Abyss pack: data and the shaft

Spec: section 12 (data, worldgen).

**Files:**
- Create: `data/content/abyss/abyss.ron`, `data/content/abyss/mod/{Cargo.toml,Cargo.lock,common/,worldgen/,gameplay/}` (gameplay: `/locate abyss` only in this task)
- Create (copies from `/home/user/Code/rustcraft/feat-ombilic/data/`, renamed): `graphics/base_textures/blocks/{AbyssSlate (Tuff), AbyssGlassrock (Calcite), AbyssSeal (EmberSeal), AbyssSealTop (EmberSealTop), AbyssLamp (AmberLantern), AbyssLampDim (LitAmethyst), AbyssMothNest (LivingAmber)}.png`, `graphics/base_textures/items/AbyssKey.png` (Prism), `models/animated/GlassMoth.glb`, `sounds/mob/glass_moth/*`
- Modify: `data/lang/{en,fr}.ron` only if a name cannot be given in the `.ron`; `client/tests/golden/*` (item browser and inventory); `docs/ressources.txt` if a copied file needs a credit it lacks
- Test: `data/content/abyss/mod/common/src/lib.rs` (native), `server/tests/abyss_pack.rs`

**Interfaces:**
- Produces (`common`, a plain `rlib`, no SDK dependency, so that it tests natively): `pub struct Site { pub x: i32, pub z: i32, pub top: i32 }`; `pub fn site(seed: u64, surface: impl Fn(i32, i32) -> i32) -> Site`; `pub enum Stratum { Drizzle, Glass }`; `pub fn stratum(site: &Site, x: i32, y: i32, z: i32) -> Option<Stratum>`; `pub enum Cell { Keep, Air, Rock(Stratum), Seal, Lamp, Nest }`; `pub fn cell(site: &Site, x: i32, y: i32, z: i32) -> Cell`; `pub fn region(site: &Site) -> ([i32; 3], [i32; 3])`; constants `AIR_RADIUS = 6`, `WALL = 2`, `MOUTH_SEAL = 1` (below `top`), `DRIZZLE = 2..=25`, `SECOND_SEAL = 26`, `GLASS = 27..=50`, `FLOOR = 51`.
- Produces: content names `abyss_slate`, `abyss_glassrock`, `abyss_seal`, `abyss_lamp`, `abyss_lamp_dim`, `abyss_moth_nest`, `abyss_key`, mob `glass_moth`.

- [ ] **Step 1: Write the failing native tests** in `common`:

```rust
#[test] fn the_site_is_a_function_of_the_seed_160_to_320_blocks_from_the_origin() {
    let flat = |_, _| 70; let a = site(1, flat); assert_eq!(a, site(1, flat)); assert_ne!((a.x, a.z), { let b = site(2, flat); (b.x, b.z) });
    let d = ((a.x * a.x + a.z * a.z) as f64).sqrt(); assert!((160.0..=320.0).contains(&d)); assert_eq!(a.top, 70);
}
#[test] fn a_candidate_under_the_sea_or_on_a_peak_is_passed_over() { /* surface 50 for candidate 0, 70 after: the site is not candidate 0 */ }
#[test] fn the_shaft_is_air_inside_rock_around_and_sealed_twice() {
    // at the centre: Seal at top-1 and top-26, Air at top-10 and top-40, Rock(Glass) at top-51
    // at radius 7: Rock(Drizzle) at top-10, Rock(Glass) at top-40; at radius 9: Keep
}
#[test] fn every_level_has_a_step_one_lower_than_the_last() { /* walking the 16 sectors down from top-2 never drops more than 1 */ }
#[test] fn the_glass_has_lamps_and_its_floor_has_nests() {}
```

- [ ] **Step 2:** Run `CARGO_TARGET_DIR=target/mods cargo test --manifest-path data/content/abyss/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release`. Expected: FAIL. Add this command to `scripts/check.sh` after the clippy of the mods.
- [ ] **Step 3:** Implement `common` (the hash is a fixed integer mix written in the crate, no dependency; the stair is the ring `4 <= r < 6` cell whose sector of 16 equals `(top - y) % 16`; 4 lamps per 8 levels on the wall of the Glass; 2 nests in the floor), `worldgen` (`init` resolves the six block numbers, computes the site from `terrain`, returns `region`; `generate` maps `cell` over the chunk), and `gameplay` (registers the place `abyss`; `locate` returns the site at `top`).
- [ ] **Step 4:** Write `abyss.ron`: the six blocks (`abyss_seal` without `break`, `behaviour: Scripted`; `abyss_lamp` light 14; `abyss_lamp_dim` `like: "abyss_lamp"`, light 6, `drops: [(1, "abyss_lamp", 1)]`; rocks `like: "stone"` dropping themselves; the nest light 3), `abyss_key` (stack 16, `Materials`), recipes (key: `["GDG"]` gold ingot, diamond; lamp: glass around a torch), all with `name: (en:, fr:)`, and the mob `glass_moth` as in the spec. Copy the assets. Run `just check-content`. Expected: valid, the new names listed as notes.
- [ ] **Step 5: Write the failing integration tests**, `server/tests/abyss_pack.rs` (a server on the repository's `data`, `ModSource::Packs`, a new world of seed 7):

```rust
#[test] fn locate_abyss_points_at_a_sealed_shaft() {
    // "/locate abyss" -> (x, z); the chunks there, generated: abyss_seal at (x, top-1, z), air at (x, top-10, z),
    // abyss_slate at (x+7, top-10, z), abyss_glassrock at (x+7, top-40, z), at least one abyss_lamp and one abyss_moth_nest
}
#[test] fn two_generations_of_the_seed_make_the_same_shaft() {}
#[test] fn the_surface_above_the_shaft_is_untouched() { /* the cell at (x, top, z) is what the plain generator makes */ }
```

- [ ] **Step 6:** Run them: PASS after `just build-mods`. Update the goldens the new items change: `UPDATE_GOLDEN=1 cargo test -p client --bin client golden`, then check with `git status` that only goldens of the item browser and the inventory changed, look at each, and name them in the commit message.
- [ ] **Step 7:** `just check`: green.
- [ ] **Step 8: Commit** `feat(abyss): a pack of blocks and a worldgen module that carves a sealed shaft of two strata, found with /locate abyss`

---

### Task 11: The Abyss pack: seals, drizzle, moths, evidence

Spec: sections 12 (gameplay, creature), 13 (evidence).

**Files:**
- Modify: `data/content/abyss/mod/gameplay/src/lib.rs` (split into `seals.rs`, `drizzle.rs`, `moth.rs` if it passes 300 lines), `server/tests/abyss_pack.rs`
- Create: `data/sounds/abyss/seal_open.ogg` (a copy of a fitting existing sound), `docs/images/wasm-mods/*.png`

**Interfaces:**
- Consumes: everything of Tasks 5 to 8, `common`.
- Produces: state `struct Abyss { keys: [u32; 2], strata: Vec<(PlayerId, u8)>, moths: Vec<(MobId, Moth)> }`, `struct Moth { light: Option<BlockPos>, settled: u32, dimmed: u32 }`; constants `KEYS_NEEDED = [1, 3]`, `MOTH_SIGHT = 10`, `SETTLE_THINKS = 50`, `NEST_RADIUS = 24.0`, `NEST_MOTHS = 3`. Texts: titles `"The Drizzle"` / `"Torches do not last here"`, `"The Glass"` / `"Something loves the light"`, `"The seal gives way"`; chat `"The seal wants {n} more key(s)"`.

- [ ] **Step 1: Write the failing tests**, added to `server/tests/abyss_pack.rs` (the player is teleported to the place under test and given items with `/give`):

```rust
#[test] fn the_mouth_opens_with_one_key_and_not_with_an_empty_hand() {
    // click the seal empty-handed: it stays, chat "The seal wants 1 more key"
    // click holding abyss_key: the key is taken, every abyss_seal of the disc is gone (BlockUpdates),
    // ModSound "abyss/seal_open" and ModTitle "The seal gives way" arrive
}
#[test] fn the_second_seal_counts_three_keys_across_a_reload() { /* 2 keys, replace gameplay.wasm with itself (touch + rename), 1 key: open */ }
#[test] fn a_torch_goes_out_in_the_drizzle_and_not_above() { /* tick_system fed the cell of a torch in the Drizzle, and of one at top + 2 */ }
#[test] fn entering_a_stratum_shows_its_title_once() {}
#[test] fn a_nest_keeps_three_moths_near() { /* ticks fed to a nest 5 times: 3 glass_moth within 24 blocks */ }
#[test] fn a_moth_flies_to_the_nearest_lamp_dims_it_and_remembers_across_a_reload() {
    // a lamp 8 blocks from a moth: within 15 s the moth is within 1.5 of it; reload mid-way: it keeps flying to the same lamp
    // (it does not return to wandering); 10 s after settling the block is abyss_lamp_dim; "/abyss" then tells "moths: 1, dimmed: 1"
}
```

- [ ] **Step 2:** Run `cargo test -p server --test abyss_pack`. Expected: the new ones FAIL.
- [ ] **Step 3:** Implement the gameplay mod: `use_block` on the seal (which seal: above or below `top - 10`); `random_ticks` on `torch` and `wall_torch` (in the Drizzle: `set_block(AIR)` and `drop_item(stick)`) and on `abyss_moth_nest`; `every(20)` for the titles; `think` for `glass_moth` (forget the mobs no longer in the list); `/abyss`; `locate`.
- [ ] **Step 4:** Run the tests: PASS.
- [ ] **Step 5: Evidence, headless.** `just brp 240 --seed 7` (or the client's own argument for a seed; a scratch `--game-folder-path`) in the background, enter a new world as `CLAUDE.md` says, then with chat commands through BRP key messages: `/locate abyss`, `/tp` there, `/give` keys and lamps. Save to `docs/images/wasm-mods/`: `mouth.png` (the sealed mouth), `seal-open.png` (the title on screen), `drizzle.png`, `glass-moth.png` (a moth on a lamp), `reload.png` (the chat line `Mod abyss reloaded` after `just mod-dev abyss` and an edit of a title, with the new title shown). Look at each image before keeping it.
- [ ] **Step 6:** `just check`: green.
- [ ] **Step 7: Commit** `feat(abyss): seals that open with keys, a drizzle that puts torches out, and glass moths that dim the lamps`

---

### Task 12: Packaging and documentation

Spec: section 11, and the whole document for the docs.

**Files:**
- Create: `docs/MODS.md`
- Modify: `Justfile` (`generate-release-folder`, `generate-release-folder-server`, `play`, `debug`, `brp`, `release`), `Dockerfile`, `.github/workflows/release.yml` (archive check), `CLAUDE.md`, `docs/ARCHITECTURE.md`, `docs/CONTENT.md`, `README.md`, `CHANGELOG.txt`

- [ ] **Step 1:** `Justfile`: `play`, `debug`, `release` and `brp` depend on `build-mods`; both release recipes run `build-mods` before copying, then remove `release/data/content/*/mod`. `Dockerfile`: run `sh scripts/build-mods.sh` in the builder (inside the cache mounts, copying `data/content` to `/content` afterwards without the `mod/` folders) and `COPY --from=builder /content /usr/local/share/rustcraft/content` in place of the copy from the context. `release.yml`: add `data/content/abyss/gameplay.wasm` and `data/content/abyss/worldgen.wasm` to the names checked in both archives.
- [ ] **Step 2: Verify the packaging.**

Run: `CARGO_BUILD_JOBS=16 taskset -c 0-15 just generate-release-folder-server && ls release/data/content/abyss && rm -rf release`
Expected: `abyss.ron gameplay.wasm worldgen.wasm`, no `mod`.
Run: `docker build -t rustcraft-server:wasm-mods . && docker run --rm --entrypoint ls rustcraft-server:wasm-mods /usr/local/share/rustcraft/content/abyss`
Expected: the same three files. (If Docker is not available on the machine, say so in the report; do not skip silently.)

- [ ] **Step 3:** Write `docs/MODS.md`, for someone who writes a mod: what a pack is; a first mod in twenty lines (the `gameplay!` example); the hooks and the API by module, each with its limits; worldgen and its rules (pure, regions, cell order); mob kinds and `think`; state (what to keep, never content numbers); `just build-mods`, `just mod-dev`, `/reload`; the budget and what disables a mod; the messages an operator reads; what a mod cannot do (the spec's section 14). Every Rust example is a file of the Abyss or the probe, named.
- [ ] **Step 4:** `CLAUDE.md`: a "Mods" section under "Content" (where packs and their mods are, `just build-mods` before the tests of the server that load mods, `just mod-dev <pack>`, guests are never built in `dev`, the probe pack for host tests). `docs/ARCHITECTURE.md`: a "Mods" section after "Content registry" (the runtime, the systems and their place in the tick, worldgen threads, reload, the three messages, `MobKind::Pack`), and the lines that describe mobs, messages, the save format and `/locate` brought up to date. `docs/CONTENT.md`: packs, `behaviour: Scripted`, pack mobs (the `schema-only` example becomes a loaded one). `README.md`: the commands of the mods, building from source needs the wasm target. `CHANGELOG.txt`: the feature, protocol 65, format 8.
- [ ] **Step 5:** Run `cargo test -p shared docs_examples_validate`. Expected: PASS (the new `ron` examples of `docs/CONTENT.md` load). `just check`: green.
- [ ] **Step 6: Commit** `docs(mods): how to write a mod, and the release folder and the server image carry the built mods`

---

## Self-review notes

- Spec coverage: sections 3-4 → Tasks 1, 2; 5 → Tasks 2-9; 6 → Task 5; 7 → Task 9; 8 → Tasks 7, 8; 9 → Task 6; 10 → Tasks 2, 4; 11 → Tasks 1, 12; 12 → Tasks 10, 11; 13 → every task; `--check-content` for mods → Tasks 4, 9.
- The probe pack grows with the host (Tasks 1, 4, 5, 6, 7, 8, 9); each task that extends it says what it adds, and its tests are the only users.
- Tasks 5 to 9 depend on Task 2's `Pack::call` and on each other only where their Interfaces say so; 7 must precede 8, and 5-9 must precede 10-11.
