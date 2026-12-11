# Electricity: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. Owner rules of this machine (`../../CLAUDE.md` above the
> checkout) win over `AGENTS.md`: never a full `just check`, `just test-fast` or `just test`; run
> the targeted tests, `cargo clippy -p <crate>` on the crates edited, `cargo fmt`, `just prepush`
> before a push, and build the `play` profile at the end of each lot.

**Goal:** electricity in Rustcraft, as `docs/rfcs/electricity.md` designs it: generators,
batteries, cables, overhead lines and machines in one network model, playable in survival and
multiplayer.

**Architecture:** a pure shared model (`shared/src/world/power/`: kinds, specs, cells, the
networks and their balance, the devices, the world conditions, the lines, the messages) that runs
on any `&mut ChunkMap`; a server module (`server/src/world/power/`) that feeds it what changed in
the tick, runs it once per world tick between the funnels and the TNT, and applies what needs the
server (drops, mobs, messages, saving); a client (`client/src/world/power/`) that draws the
blocks, rotors, lines and arcs, and the multimeter's card.

**Tech stack:** Rust, Bevy (ECS, `FixedUpdate` server ticks), bincode + lz4 per-chunk files,
renet, the `Feature` message envelope (`shared::features::FeatureCodec`), Python (uv) asset
generators in `tools/assetgen/`.

**Spec:** `docs/rfcs/electricity.md` (decisions D1–D12 settled; do not reopen them). Read both.

## Calls made in this plan

Where the RFC leaves a choice, this plan makes it. The owner of the design should check these:

1. **Ids.** Module `rustcraft:electricity` (`ids::ELECTRICITY`), appended to `OFFICIAL_MODULES`,
   `full.ron` and `survival.ron` (the two experiences that have engineering), with
   `requires = ["rustcraft:engineering"]`. Its feature messages use `FEATURE =
   "rustcraft:electricity"`, as the disasters use their module's id, rather than a bare `power`.
2. **Engine lists, frozen in lot 1.** 16 blocks: `PowerCable, PowerPole, Breaker,
   CombustionGenerator, LitCombustionGenerator, SolarPanel, WindTurbine, WaterWheel,
   LightningRod, HotLightningRod, Battery, InductionFurnace, LitInductionFurnace, Drill,
   DrillPipe, TeslaCoil`. 15 items: one per block that has an item (the 12 that are not lit, hot
   or pipe), plus `Multimeter, WireSpool, CopperCoil`. An engine item needs `item.X` keys in both
   languages (`every_item_has_a_name_in_every_language`), so names live in the lang files, not in
   `name:` of the content.
3. **The `power:` field** is `power: (watts: W, capacity: kJ, cost: kJ)`, all three optional. It is
   held as `BlockProps::power: Option<PowerProps>` in mJ per world tick and mJ. `watts` is what a
   producer makes, a consumer draws, or a battery takes and gives at most; for the water wheel it
   is per point. `capacity` is a battery's store, a Tesla coil's buffer, or a rod's strike.
   `cost` is a smelt or a dug block. The drill's 1.5 kJ per point of hardness is a Rust constant
   (`DRILL_KJ_PER_HARDNESS`).
4. **Balance order.** The RFC is taken literally. Free producers give first, then generators.
   Generators also charge batteries with what is left over. Batteries discharge only once every
   producer gives its full offer.
5. **Which devices hold a `PowerCell`.** Only kinds with state: Battery, Generator, Induction,
   Drill, Tesla and Rod. A player who places one creates its cell. The sim creates a default cell
   for any such device found without one, which covers mods, saved maps, `/fill` and generated
   blocks.
6. **Only topology rebuilds.** A changed block seeds a rebuild only when its node signature
   changed. The signature is whether it is a node, its `PowerKind`, and whether it conducts. A
   `LIVE`, bars, lit or hot change made by the sim itself therefore never dissolves a network.
7. **Cable arms reach every power block, whatever its state**, an open breaker included. Opening
   a breaker then re-meshes only the breaker.
8. **Hysteresis.** A cable is `LIVE` at once when its network moves energy. It goes off after
   2 s without flow, and never sooner than 5 s after it turned on. A battery's bars change only
   once its fullness is 5 % of capacity past the boundary between two stages. The drill's
   `WORKING` bit (lot 4) follows the `LIVE` rule.
9. **The induction furnace dialog** reuses the `Furnace` fields. `burn_left`/`burn_total` carry
   its satisfaction (0..=100 out of 100), which the client draws as a bolt where the flame was.
   `cook` carries its progress, scaled to `INDUCTION_COOK_TICKS` (100). No new message is needed.
10. **The generator's burn.** A fuel holds `FUEL_JOULES_PER_TICK` (20 J) per furnace tick
    (`fuel_ticks`): a coal 32 kJ whatever the generator's rated power (1.5 kW). Its ticks drain one
    per 20 J delivered, the remainder kept in `PowerCell::work`, so an idle generator keeps its
    flame paused. It is lit while `burn_left > 0`, as a furnace is. (Retuned 2026-12-11: the RFC's
    table now gives 1.5 kW, 150 W, 1.2 kW, 80 W a point, 400 kJ, 800 W, a 2 kJ Tesla buffer at
    2 kW; the content file follows the RFC.)
11. **Funnels.** A generator takes fuel from the sides only, nothing from above, and gives
    nothing below. An induction furnace takes its input from above, nothing from the sides, and
    gives its output below.
12. **Rams.** A ram no longer pushes a block that holds a furnace (alembic included) or a power
    cell.
13. **The wire spool reuses `Player::cable_from`** (the zipline cable's first post). Using the
    spool on two poles already linked takes that line down and gives the spool back. This is how
    the RFC's "a line used with the spool again" is read.
14. **Lines.** `LINE_REACH` (32) is measured between the pole tops; at most `MAX_LINES_PER_POLE`
    (4). Sight uses a `Vec3` form of the zipline's test (`lines::clear_path`), which the Tesla
    coil reuses.
15. **The drill.** It digs a 3×3 layer in a fixed order, the centre last, then lays the pipe
    there and goes down. Its layer is found from its pipe (`PowerCell::depth` only caches it), so
    a broken pipe segment is dug again. It stops at:
    - a block without hardness, or with blast resistance ≥ `BLAST_PROOF`: "Unbreakable";
    - a liquid or a submerged block: "Flooded";
    - a container, a furnace or a power cell: "Hit a container";
    - a shielded cell: "Shielded";
    - outputs that all exist and are all full: "Full";
    - `ChunkMap::floor()`: "Reached the bottom".

    The drill pipe is breakable, drops nothing and has no item.
16. **The Tesla coil** strikes the nearest `is_hostile()` mob that has no `owner`, within 8
    blocks, in clear sight of its top. It goes through `spells::bodies::hurt_mob`, re-exported
    `pub(crate)` from `spells`, as the striker `NO_SHOOTER`. Its buffer is spent only when it strikes.
17. **Lightning rods.** The sim keeps an index of rods. A strike takes the nearest rod within 64
    blocks (3D) that `ticks::sees_sky`. `weather_system` reads the sim as
    `Option<ResMut<Power>>`, so the hook does nothing while the module is off.
18. **The sim's home.** It lives in a server resource `Power` (as `Signal`), not in
    `ServerWorldMap`.
19. **The multimeter.** A probe is answered only within `INTERACTION_DISTANCE` + 1, at the end of
    the world tick. The card shows only while `UIMode::Closed`. Its labels and statuses are lang
    keys. The unit symbols (W, J, k, M, G) are SI and stay in Rust.
20. **Messages.** `PowerMsg` declares its four variants in lot 2, at version 1, never bumped
    within this branch. One protocol file, `crates/protocol/changes/electricity.md`, is written in
    lot 1 and extended in lot 2.
21. **Recipes.** Every recipe is in lot 1, with the content. Devices of later lots can be crafted
    before they run; they show "Idle".
22. **Glow and particles.** Glow is per texture name (`materials::glows`), so only textures
    whose unlit pixels are dark glow: the live cable, the two lit fronts and the hot rod. The
    battery bars do not. Particles need `simulate_particles`, today run only with portals on;
    lot 6 runs it whenever in game, which also lets the vehicles' smoke move with portals off.
23. **Sounds.** The hum is a loop of its own near lit generators and induction furnaces, as the
    crystals' `hum`, not `ambience:`, whose reach is fixed. One-shots are `ModSound` from the
    server, and the client's block sounds for the breaker.
24. **Rotors** are untextured coloured cuboid meshes (white blades, oak paddles); no texture
    file.
25. **Textures.** The concept tiles are copied into `tools/assetgen/sources/power/`, a new
    convention: no generator read hand-made tiles before. `generate_power_blocks.py` writes every
    game texture from them. It derives the unlit variants from the `*_emit.png` masks and draws
    what the concept lacks.
26. **The file split of `shared/src/world/power/`.** The RFC's `net.rs` is split into `net.rs`
    (networks), `balance.rs` (the pure split) and `devices.rs`, plus `drill.rs`, `status.rs`,
    `units.rs` and `msg.rs`.
27. **D12** is `WorldManifest::adopt_new_modules`. A manifest that lists no
    `rustcraft:electricity` key (saved before it) gets it on exactly when engineering is on. It
    runs in the server's `open_world` and in the menus' `world_manifest`.

## Global constraints

- Units (D3): players read **W** and **J** with k/M prefixes; the engine counts integer
  **millijoules** (`u64`) per world tick (20 Hz); content gives W and kJ. 1 W = 50 mJ per tick.
- "energy amounts never live in `BlockData::level`; only coarse visual stages do, with
  hysteresis" (D6).
- "nothing explodes, catches fire or breaks because of a wiring mistake."
- "a device that does not run always says why (multimeter status)."
- "the work of a tick is bounded, the cost grows with devices, not with cable length":
  `MAX_REBUILD_NODES` = 65 536 node visits started per tick, `MAX_NET_NODES` = 32 768 per
  network.
- "Everything is in a fixed order (sorted seeds, BTree where order shows)".
- New engine blocks and items go at the end of `engine_blocks!` / `engine_items!`, all in lot 1;
  later lots never touch these lists, `LEGACY_BLOCK_NAMES` or `LEGACY_ITEM_NAMES`.
- New messages go in the `Feature` envelope only (D10); a client never trusts its own probe:
  the server answers.
- No literal player text in code: lang keys in `assets/lang/{en,fr}.ron`, the same set of keys
  in both (`every_language_has_the_keys_of_english_and_no_other`).
- Look: 16-px pixel art; "cyan for electricity, never the signal's copper red"; arcs violet-white.
- Tests follow "Writing tests" in `AGENTS.md`: behaviour, relations not tuned values, no golden,
  no literal count of content, no literal player text, ticks not time.
- Cargo through `cargo gc` when installed (`cargo gc test -p server --lib <filter>`), as
  `AGENTS.md` says; `cargo run` stays plain. Never `cargo clean`.
- Commits: Conventional Commits (`feat(electricity): ...`), no `Co-Authored-By`, no line naming
  an agent; the configured git identity.
- Each lot ends with: its targeted tests, `cargo clippy -p` on the crates edited, `cargo fmt`,
  `cargo build --profile play --package rustcraft-game --bin client`, and `just build-mods` when
  `crates/modapi` changed (lot 8 only). The report names the checks run, says the full suite did
  not run, and gives the worktree path
  (`/home/user/Code/rustcraft/main-worktrees/electricity`) for `just play`.

## Review focus

Inputs the spec implies and no happy-path test reaches, most likely first. Each has its test in
the task named.

1. **A network across a chunk that unloads or loads mid-play.** The half left must keep
   balancing. A node whose chunk vanished between a rebuild and a step must never panic or be
   written to. Test: Task 1.9,
   `a_battery_stops_charging_once_its_generators_chunk_is_unloaded`.
2. **A device broken while its network runs.** A battery broken mid-charge loses its charge, and
   the next battery placed there starts empty. No cell comes back, and no energy goes to a
   missing cell. Test: Task 1.8, `a_broken_battery_loses_its_charge_and_a_new_one_starts_empty`.
3. **A long line placed at once** (`/fill` of thousands of cables, or a pasted saved map). The
   flood spreads over ticks, nothing stalls, and a network over the cap says "Network too big".
   Tests: Task 1.7, `a_flood_stops_at_its_budget_and_resumes_the_next_tick` and
   `a_network_over_the_node_cap_moves_nothing_and_says_so`.
4. **A generator or induction furnace open in a dialog while the sim changes it.** No item may
   be duplicated or lost, a fuel goes only to the fuel slot, and nothing goes into a slot the
   block does not use. Test: Task 1.10,
   `a_generator_takes_only_fuel_and_an_induction_furnace_no_fuel`.
5. **An old world.** A world saved before electricity, without `power/` or `power_lines`, loads.
   With engineering on, it gets electricity; a world that turned electricity off keeps it off.
   Tests: Task 1.2, `a_world_saved_before_electricity_gets_it_with_engineering`; Task 1.5,
   `a_world_without_a_power_folder_reads`.

---

## Lot 1 — Foundation

Every block and item of v1 declared at once; the model; generator, battery, induction furnace,
cables; the signal bridge. Playable: burn coal, charge a battery, smelt.

### Task 1.1: Textures from the concept tiles

**Files:**
- Create: `tools/assetgen/sources/power/*.png` (copied tiles)
- Create: `tools/assetgen/generate_power_blocks.py`
- Modify: `tools/assetgen/assetgen/manifest.toml` (new `[targets.power_blocks]`)
- Create: the PNGs below in `assets/graphics/base_textures/blocks/` and `.../items/`, and
  `blocks/PowerCableLive.anim.ron`

**Interfaces:**
- Produces, used by Tasks 1.2 and 1.4. Block textures:
  - `PowerCable`, `PowerCableLive` (a vertical strip of 4 frames, with
    `PowerCableLive.anim.ron`: `(frame_time: 4, interpolate: false)`)
  - `PowerPole`, `PowerPoleInsulator`
  - `Breaker`, `BreakerFront`, `BreakerFrontOpen`
  - `CombustionGenerator`, `CombustionGeneratorTop`, `CombustionGeneratorFront`,
    `CombustionGeneratorFrontLit`
  - `SolarPanel`, `SolarPanelSide`
  - `WindTurbine`, `WindTurbineFront`
  - `WaterWheel`, `WaterWheelFront`
  - `LightningRod`, `HotLightningRod`
  - `Battery`, `BatteryTop`, `BatteryFront0` … `BatteryFront4`
  - `InductionFurnace`, `InductionFurnaceTop`, `InductionFurnaceFront`,
    `InductionFurnaceFrontLit`
  - `Drill`, `DrillTop`, `DrillBottom`, `DrillPipe`
  - `TeslaCoil`, `TeslaCoilBase`, `TeslaCoilTop`

  Item textures: `Multimeter`, `WireSpool`, `CopperCoil`, `PowerCable`, `PowerPole`,
  `LightningRod`, `TeslaCoil`.

- [ ] **Step 1: Copy the concept tiles.** The source folder is
  `/tmp/claude-1000/-home-user-Code-rustcraft/e3d4bb55-f2b1-4d32-8d49-9dd7560076e5/scratchpad/concept/renders/parts/`.
  It is read only, and another session may still be adding to it. Copy these 16×16 tiles, with
  their `_emit.png` mask where one exists, into `tools/assetgen/sources/power/`:
  - `Cable`, `CableV`, `CableOff`, `CableOffV`, `CableJoint`
  - `Wire`, `Porcelain`, `Steel`, `SteelPlain`
  - `BreakerFront`, `GenFront`, `GenTop`
  - `CoilH`, `CoilV`, `CoilHWarm`
  - `SolarTop`, `SolarSide`
  - `NacelleSide`, `Blade`, `BladeTip`, `MastPaint`
  - `WheelHousing`, `WheelHub`
  - `BatteryFront0`–`4`, `BatterySide`, `BatteryTop`
  - `InductionFront`, `InductionSide`, `InductionTop`
  - `DrillSide`, `DrillTop`, `DrillPipe`, `DrillBit`, `Hazard`
  - `CopperHot`, `Multimeter`

  Leave out the vehicles' leftovers (`Keel*`, `Engine*`, `Envelope*`, …) and what v1 does not
  have (`Charger*`, `JetpackItem`, `WindowLit`). Tiles added to the concept later need not be
  waited for.
- [ ] **Step 2: Write `generate_power_blocks.py`.** Model it on `generate_vehicle_parts.py`: a
  `Tex` helper, palettes as hex lists, a `TEXTURES` table and `main()`.
  - It reads `tools/assetgen/sources/power/` and writes every output above, deterministically
    (seeded noise only).
  - Most outputs are a source tile as it is (table: `GenFront`→`CombustionGeneratorFrontLit`,
    `InductionSide`→`InductionFurnace`, …).
  - Unlit variants (`CombustionGeneratorFront`, `InductionFurnaceFront`) are the lit tile with
    its `_emit` pixels darkened to the body colour.
  - `PowerCable` merges `CableOff` and `CableOffV`, so its line runs through the middle both ways
    and reads right on arms along x, y and z. `PowerCableLive` is 4 frames of `Cable`/`CableV`
    with a brighter cyan pulse moving one quarter along each frame. Its non-line pixels stay
    dark, because the whole texture will glow (lot 6).
  - `BreakerFrontOpen` is `BreakerFront` with the lamp red and the lever down.
  - Drawn where the concept has nothing: `PowerPole` (spruce-brown post), `PowerPoleInsulator`
    (from `Porcelain`), `WindTurbineFront` (`NacelleSide` with a cone hub), `LightningRod`
    (copper, the `CopperBlock` palette), `TeslaCoilBase` (stone), `TeslaCoilTop` (iron toroid
    from `Steel`), and the item icons `WireSpool` (black wire on an oak reel), `CopperCoil`
    (from `CoilH`), `PowerCable`, `PowerPole`, `LightningRod` and `TeslaCoil` (silhouettes).
  - Palette: cyan `#7FE8FF` core and `#2FB8FF` halo for power, never copper red. The docstring
    says how to run it alone.
- [ ] **Step 3: Add `[targets.power_blocks]`** to the manifest: `kind = "texture"`, `outputs` =
  every file above (the `.anim.ron` included), and `note = "reads the hand-drawn tiles of
  tools/assetgen/sources/power/ (the concept art of docs/rfcs/electricity.md)"`.
- [ ] **Step 4: Run it and check.**
  Run: `just assetgen run power_blocks && just assetgen check`
  Expected: every output is written; `check` reports no file listed but gone and no file
  written twice. Open several PNGs with the Read tool and look at them.
- [ ] **Step 5: Commit**
  `git add tools/assetgen assets/graphics/base_textures && git commit -m "feat(electricity): textures of the power blocks, from the concept tiles"`

### Task 1.2: Ids, content, names and the module

**Files:**
- Modify: `shared/src/world/blocks.rs` (end of `engine_blocks!`, after `VehicleGyroscope`)
- Modify: `shared/src/world/items.rs` (end of `engine_items!`, after `VehicleCore`)
- Create: `shared/src/world/power/mod.rs`, `shared/src/world/power/kinds.rs`
- Modify: `shared/src/world/mod.rs` (`pub mod power;`)
- Create: `assets/content/rustcraft/electricity.ron`
- Modify: `assets/content/rustcraft/pack.toml` (a `[[modules]]` at the end)
- Modify: `shared/src/features.rs` (`ids::ELECTRICITY`, `OFFICIAL_MODULES: [&str; 15]`,
  `WorldManifest::adopt_new_modules`)
- Modify: `assets/experiences/full.ron`, `assets/experiences/survival.ron`
- Modify: `server/src/world/load_from_file.rs` (`open_world`, after the great-structures
  backfill), `client/src/ui/menus/worlds.rs` (`world_manifest`)
- Modify: `assets/lang/en.ron`, `assets/lang/fr.ron`
- Create: `crates/protocol/changes/electricity.md`

**Interfaces:**
- Produces:
  - The `BlockId` and `ItemId` constants of call 2.
  - `pub enum PowerKind { Cable, Pole, Breaker, Generator, Solar, Wind, WaterWheel, Rod,
    Battery, Induction, Drill, Tesla }` and `pub enum Role { Conductor, Producer, Storage,
    Consumer }`, both deriving `Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
    Serialize, Deserialize`.
  - `impl BlockId { pub fn power(self) -> Option<PowerKind>; pub fn holds_power_cell(self) ->
    bool }`. The lit and hot variants map to their kind; `DrillPipe` has no kind.
  - `impl PowerKind { pub fn role(self) -> Role; pub fn is_free(self) -> bool /* Solar, Wind,
    WaterWheel */; pub fn holds_cell(self) -> bool /* Battery, Generator, Induction, Drill,
    Tesla, Rod */ }`.
  - `pub mod state { pub const LIVE: u8 = 1; pub const WORKING: u8 = 1; pub const MANUAL_OPEN:
    u8 = 1; pub const SIGNAL_OPEN: u8 = 2; pub const BARS: u8 = 7; pub const LEVELS: u8 = 8; }`.
  - `pub fn is_open(level: u8) -> bool` (a breaker with either open bit).
  - `pub fn conducts(block: &BlockData) -> bool`: a power block, but an open breaker.
  - `pub fn cable_reaches(world: &ChunkMap, pos: IVec3, step: IVec3) -> bool`: the block at
    `pos + step` has a `power()`, whatever its state (call 7).
  - `shared::features::ids::ELECTRICITY` and `impl WorldManifest { pub fn
    adopt_new_modules(&mut self) }`, driven by `const ADOPTED_MODULES: [(&str, &str); 1] =
    [(ids::ELECTRICITY, ids::ENGINEERING)]`.

- [ ] **Step 1: Write the failing tests.** In `kinds.rs`:
  ```rust
  #[test]
  fn every_engine_block_of_power_has_a_kind_and_an_item_or_a_variant_that_has_one() {
      for id in BlockId::ENGINE.into_iter().filter(|id| id.power().is_some()) {
          // the lit and hot variants drop their base block's item
          let item = id.get_drop_table().first().map(|(_, item, _)| *item);
          let placed = item.map(|item| item.get_default_type());
          assert!(matches!(placed, Some(ItemType::Block(b)) if b.power() == id.power()), "{id:?}");
      }
  }
  #[test]
  fn an_open_breaker_conducts_nothing_and_every_other_power_block_does() { /* every engine power block at level 0 conducts; Breaker with MANUAL_OPEN or SIGNAL_OPEN does not */ }
  #[test]
  fn only_the_kinds_with_state_hold_a_cell() { /* holds_power_cell == power().is_some_and(holds_cell) for every engine block */ }
  ```

  In `shared/src/features.rs`:
  ```rust
  #[test]
  fn a_world_saved_before_electricity_gets_it_with_engineering() {
      let mut manifest = WorldManifest::all_default();
      manifest.modules.remove(ids::ELECTRICITY);
      manifest.adopt_new_modules();
      assert_eq!(manifest.modules.get(ids::ELECTRICITY), Some(&true));
      let mut without = WorldManifest::all_default();
      without.modules.remove(ids::ELECTRICITY);
      without.modules.insert(ids::ENGINEERING.into(), false);
      without.adopt_new_modules();
      assert_eq!(without.modules.get(ids::ELECTRICITY), Some(&false));
  }
  #[test]
  fn a_world_that_turned_electricity_off_keeps_it_off() { /* key present and false stays false */ }
  ```
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power:: features::`
  Expected: compile errors (unknown `BlockId::PowerCable`, `power()`, `ELECTRICITY`).
- [ ] **Step 3: Declare everything.**
  - Append the blocks and items, in the order of call 2, each with a one-line doc.
  - Write `kinds.rs`. `power()` is a `match` over the engine ids, as `BlockId::signal()` is.
  - Write `electricity.ron`, one entry per block, item and recipe. Blocks (hardness as the
    furnace's 3.5 for machines, 1.5 for posts, 0.5 for the cable; tools Pickaxe, or Axe for the
    pole and the wheel):

    | Block | Look | Faces (`top`/`bottom`/`front`/`all`) | Other |
    |---|---|---|---|
    | `power_cable` | Decoration | all `PowerCable` | `collision: None`, outline the centre box 6/16–10/16 |
    | `power_pole` | Decoration | all `PowerPole` | collision box x, z 6/16–10/16 |
    | `breaker` | Solid | all `Breaker`, front `BreakerFront` | `usable: true` |
    | `combustion_generator` | Solid | sides `CombustionGenerator`, top `CombustionGeneratorTop`, bottom `FurnaceBottom`, front `CombustionGeneratorFront` | `usable: true`, `power: (watts: 400)` |
    | `lit_combustion_generator` | `like: "combustion_generator"` | front `CombustionGeneratorFrontLit` | `light: 13`, drops `combustion_generator` |
    | `solar_panel` | Decoration | all `SolarPanelSide`, top `SolarPanel` | collision 0–8/16 high, `power: (watts: 60)` |
    | `wind_turbine` | Solid | all `WindTurbine`, front `WindTurbineFront` | `power: (watts: 500)` |
    | `water_wheel` | Solid | all `WaterWheel`, front and back `WaterWheelFront` | `power: (watts: 40)` (per point) |
    | `lightning_rod` | Decoration | all `LightningRod` | collision x, z 7/16–9/16, `power: (capacity: 500)` |
    | `hot_lightning_rod` | `like: "lightning_rod"` | all `HotLightningRod` | `light: 10`, drops `lightning_rod` |
    | `battery` | Solid | all `Battery`, top `BatteryTop`, front `BatteryFront0` | `power: (watts: 2000, capacity: 200)` |
    | `induction_furnace` | Solid | sides `InductionFurnace`, top and bottom `InductionFurnaceTop`, front `InductionFurnaceFront` | `usable: true`, `power: (watts: 1000, cost: 5)` |
    | `lit_induction_furnace` | `like: "induction_furnace"` | front `InductionFurnaceFrontLit` | `light: 13`, drops `induction_furnace` |
    | `drill` | Solid | all `Drill`, top `DrillTop`, bottom `DrillBottom` | `power: (watts: 2000, cost: 1)` |
    | `drill_pipe` | Decoration | all `DrillPipe` | `drops: []`, collision x, z 5/16–11/16, hardness 2 |
    | `tesla_coil` | Decoration | all `TeslaCoil`, top `TeslaCoilTop`, bottom `TeslaCoilBase` | `power: (watts: 1000, capacity: 5)` |

    The `power:` field is parsed only from Task 1.3. Until then, write these entries in that
    task's step 3, or keep them commented here, so that `just check-content` passes at each
    commit.

    Items: each block item `category: Stations`. `multimeter` is `(stack: 1, category: Tools)`,
    `wire_spool` `(stack: 16, category: Tools)`, `copper_coil` `(category: Materials)`.

    Recipes (starting tuning; key letters as in the existing files):

    | Out | Pattern | Key |
    |---|---|---|
    | `copper_coil` | `WWW W·W WWW` with `I` in the middle | W `copper_wire`, I `iron_ingot` |
    | `power_cable` ×8 | `CCC / LLL` | C `copper_ingot`, L `#wool` |
    | `power_pole` ×2 | `GPG / ·P· / ·P·` | G `glass`, P `#planks` |
    | `wire_spool` | `·W· / WSW / ·W·` | W `copper_wire`, S `stick` |
    | `breaker` | `ILI / C·C / III` | L `lever`, C `power_cable`, I `iron_ingot` |
    | `combustion_generator` | `SSS / KFK / SSS` | S `#cobble`, K `copper_coil`, F `furnace` |
    | `solar_panel` ×2 | `GGG / SWS / III` | G `glass`, S `crystal_shard`, W `copper_wire`, I `iron_ingot` |
    | `wind_turbine` | `PIP / IKI / PIP` | P `#planks`, I `iron_ingot`, K `copper_coil` |
    | `water_wheel` | `PPP / PKP / PPP` | P `#planks`, K `copper_coil` |
    | `lightning_rod` | `C / C / C` | C `copper_ingot` |
    | `battery` | `IGI / SKS / III` | G `glass`, S `crystal_shard`, K `copper_coil`, I `iron_ingot` |
    | `induction_furnace` | `IKI / KFK / IKI` | I `iron_ingot`, K `copper_coil`, F `furnace` |
    | `drill` | `IKI / IPI / ·D·` | I `iron_ingot`, K `copper_coil`, P `iron_pickaxe`, D `diamond` |
    | `tesla_coil` | `·I· / ·K· / SKS` | I `iron_ingot`, K `copper_coil`, S `#cobble` |
    | `multimeter` | `·G· / IWI / ·I·` | G `glass`, W `copper_wire`, I `iron_ingot` |

  - `pack.toml`: add a `[[modules]]` entry:
    - `id = "rustcraft:electricity"`
    - name `{ en = "Electricity", fr = "Électricité" }`
    - summary `{ en = "Generators, batteries, cables, overhead lines and the machines they run.",
      fr = "Génératrices, batteries, câbles, lignes aériennes et les machines qu'ils font
      tourner." }`
    - `files = ["electricity.ron"]`, `features = ["electricity"]`,
      `requires = ["rustcraft:engineering"]`, `settings = []`
    - `default_enabled = true`, `locked = false`, `extra_keybinds = 0`, `extra_hud_gauges = 0`
  - Add `ids::ELECTRICITY` and append it to `OFFICIAL_MODULES`; add it to `full.ron` and
    `survival.ron`.
  - Write `adopt_new_modules`. For each `(new, with)` of `ADOPTED_MODULES`, when
    `self.modules` has no key `new`, insert `new` = `self.modules.get(with) == Some(&true)`.
  - Call it in `open_world`: `if let Some(manifest) = world_data.manifest.as_mut() {
    manifest.adopt_new_modules(); }`. Call it in `world_manifest` before returning the manifest.
  - Lang, `en.ron` and `fr.ron`, in key order beside the existing `item.*` and `summary.*`
    keys:
    - `item.X` for the 15 items. English: Power Cable, Power Pole, Breaker, Combustion
      Generator, Solar Panel, Wind Turbine, Water Wheel, Lightning Rod, Battery, Induction
      Furnace, Drill, Tesla Coil, Multimeter, Wire Spool, Copper Coil. French: Câble électrique,
      Poteau électrique, Disjoncteur, Génératrice à braise, Panneau solaire, Éolienne, Roue à
      aubes, Paratonnerre, Batterie, Four à induction, Foreuse, Bobine Tesla, Multimètre, Touret
      de câble, Bobine de cuivre.
    - `summary.X` for each, one plain sentence on what it is for.
  - `crates/protocol/changes/electricity.md`: one paragraph naming the new engine blocks and
    items, the `power` block property (lot 1, Task 1.3), and the official module
    `rustcraft:electricity`.
- [ ] **Step 4: Run the tests and the content check.**
  Run: `cargo test -p shared --lib power:: features:: content::` then `just check-content`
  Expected: PASS. Among them `the_engine_blocks_cannot_leave_the_files`,
  `the_modules_of_the_base_game_own_every_file_and_every_rule` and
  `the_experiences_of_the_game_are_sound`. `check-content` reports no error.
  Then run: `cargo test -p client --lib -- i18n materials::tests::every_item_has_an_icon`
  Expected: PASS (names in both languages, an icon for each engine item from Task 1.1).
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): the blocks, items, recipes and module of electricity"`
  (`git add` the new files first.)

### Task 1.3: The `power:` field and the specs

**Files:**
- Modify: `shared/src/content/files.rs`. Add a field `power: Option<PowerDef>` to `BlockDef`
  with `#[serde(default, deserialize_with = "present")]`. Also update `BlockDef::build`,
  `impl Texts for BlockDef` (`power: _`), and `or_like` (`power: power.or(base.power)`), as
  `density` is.
- Modify: `shared/src/content/blocks.rs` (add `pub power: Option<PowerProps>` to `BlockProps`)
- Create: `shared/src/world/power/specs.rs`
- Modify: `docs/reference/content-format.md` (a `power` row in the Blocks table)

**Interfaces:**
- Consumes: `PowerKind` (Task 1.2).
- Produces:
  - `#[derive(Deserialize)] pub struct PowerDef { watts: Option<f32>, capacity: Option<f32>,
    cost: Option<f32> }` (`deny_unknown_fields`).
  - `#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)] pub struct
    PowerProps { pub rate: u64 /* mJ per tick */, pub capacity: u64 /* mJ */, pub cost: u64 /*
    mJ */ }`.
  - In `specs.rs`:
    - `pub const MJ_PER_TICK_PER_WATT: u64 = 50;`
    - `pub const MJ_PER_KJ: u64 = 1_000_000;`
    - `pub const DRILL_KJ_PER_HARDNESS: f32 = 1.5;`
    - `pub const INDUCTION_COOK_TICKS: u16 = 100;`
    - `impl PowerKind { pub fn default_props(self) -> PowerProps }` (the table of Task 1.2 in
      mJ).
    - `impl BlockId { pub fn power_props(self) -> PowerProps }` (the content's, else the
      kind's default, else zero).
    - `pub fn props_of(def: &PowerDef) -> Result<PowerProps, String>`.

- [ ] **Step 1: Write the failing tests** (in `specs.rs`):
  - `a_watt_is_fifty_millijoules_a_tick_and_a_kilojoule_a_million`. It asserts
    `props_of(watts: 400)` gives `rate == 400 * MJ_PER_TICK_PER_WATT` and `capacity: 200` gives
    `200 * MJ_PER_KJ`. These are unit definitions, not tuning.
  - `a_negative_or_absurd_power_is_refused` asserts `props_of` errs on −1 W and on
    `f32::INFINITY`.
  - `a_block_like_another_takes_its_power`: the lit generator's `power_props()` equals the
    generator's.
  - `every_device_but_the_conductors_has_a_rate_or_a_capacity`, over the engine power blocks
    (a property).
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power::specs`
  Expected: FAIL (no `power_props`).
- [ ] **Step 3: Implement.**
  - Convert with `(watts * 50.0).round()` and `(kJ * 1e6).round()`. Refuse values that are not
    finite or below 0.
  - Set the `power:` fields of `electricity.ron` (Task 1.2 table).
  - Add the content-format row: "`power: (watts, capacity, cost)` | What an electrical block
    makes, draws or stores: W, kJ, kJ (`docs/rfcs/electricity.md`) | the kind's default".
- [ ] **Step 4: Run the tests and the content check.**
  Run: `cargo test -p shared --lib power:: content::` and `just check-content`
  Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): a power field for the blocks, in watts and kilojoules"`

### Task 1.4: Client looks

**Files:**
- Modify: `client/src/world/rendering/voxel.rs`
  - `create_from_block`: a branch after `of_signal`.
  - New `fn of_power(block: &BlockData, kind: PowerKind) -> Option<VoxelShape>`.
  - `arm_side`: the cable's six sides.
- Modify: `client/src/world/rendering/meshing.rs`
  - `BlockLooks::new`: the states of the power blocks.
  - `BlockLooks::of`: add `|| block.id.power().is_some()`.
  - The arm test: `cable_reaches` for `BlockId::PowerCable`.

**Interfaces:**
- Consumes: `power::{state, is_open, cable_reaches}` (Task 1.2); textures (Task 1.1).
- Produces: the look of every power block in every state `0..state::LEVELS`.

- [ ] **Step 1: Write the failing test** in `voxel.rs`, beside
  `every_face_of_the_signal_in_every_state_and_every_icon_of_it_has_its_texture`:
  `every_face_of_a_power_block_in_every_state_has_its_texture`. For every engine block with
  `power()` and every level in `0..state::LEVELS`, each face texture is a file in
  `graphics/base_textures/blocks/`, and its item (from `ItemId::from_name(id.name())`, when there
  is one) has an icon in `items/` or `blocks/`. Also add:
  - `a_cable_has_an_arm_toward_each_of_its_six_sides`: `arm_side(BlockId::PowerCable, i)`
    covers ±X, ±Y and ±Z once each over the faces of the shape.
  - `a_battery_shows_more_bars_as_its_level_rises`: the front texture of bars `n` differs from
    `n + 1`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p client --lib -- every_face_of_a_power_block a_cable_has_an_arm a_battery_shows`
- [ ] **Step 3: Implement `of_power`.** It returns `None` for the full cubes whose content faces
  suffice (generator, induction, turbine, wheel, drill). It draws:
  - Cable: a centre box 6/16–10/16, and six arm boxes to the faces in the order `[NEG_Z, Z,
    NEG_X, X, Y, NEG_Y]`, textured `PowerCableLive` when `level & LIVE` and `PowerCable`
    otherwise. `arm_side` gives `PowerCable` 6 faces per side over those six sides. The meshing
    arm test calls `power::cable_reaches(world_map, block_pos, step)`.
  - Pole: post 6/16–10/16, crossarm at 13/16–15/16, two `PowerPoleInsulator` cubes on it.
  - Breaker: a full cube with front `BreakerFrontOpen` when `is_open(level)`, else
    `BreakerFront`.
  - Battery: a full cube with front `BatteryFront{level & BARS}`, capped at 4.
  - Solar panel: a slab 0–8/16, top `SolarPanel`, sides `SolarPanelSide`.
  - Rod: a thin rod 7/16–9/16 with a 6/16–10/16 ball at the top, in its block's own texture
    (`LightningRod` or `HotLightningRod`).
  - Drill pipe: a column 5/16–11/16.
  - Tesla coil: a `TeslaCoilBase` slab 0–3/16, a `TeslaCoil` column 5/16–11/16 up to 12/16, and
    a `TeslaCoilTop` ring 2/16–14/16 at 12/16–16/16.

  Faces turn with the block's direction, as the furnace's.
- [ ] **Step 4: Run the tests.** Same command as step 2. Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): the looks of the power blocks in each state"`

### Task 1.5: Power cells and their saving

**Files:**
- Create: `shared/src/world/power/cell.rs`
- Modify: `shared/src/world/chunk_map.rs`
  - field `power_cells: Held<PowerCell>`
  - dropped in `set_block` (when `!block.id.holds_power_cell()`), `remove_block` and
    `remove_chunk`
  - accessors
  - field `power_loaded: Option<Vec<IVec3>>`, pushed by `insert_chunk`, and its three methods
- Modify: `shared/src/players/blocks.rs` (where a placed furnace gets its `Furnace`: also
  `if block_id.holds_power_cell() { world_map.insert_power_cell(position, PowerCell::default()) }`)
- Modify: `server/src/world/container_files.rs`
  - `POWER_DIR = "power"`
  - `impl Stored for PowerCell`
  - a field `power: ChunkContainers<PowerCell>` in `ChunkContents`
  - `insert_with_contents` and `read_chunk_contents`
- Modify:
  - `server/src/world/save.rs` (`queue_save`: `power: by_local_pos(chunks.power_cells_of_chunk(pos))`)
  - `server/src/world/writer.rs` (`write_region_files`: `write_held` and `without_containers`
    for `POWER_DIR`; `remove_interrupted_writes` of `POWER_DIR`)
  - `server/src/world/broadcast_world.rs` (`take_changed_power_cells()` among the changed
    contents)
  - `server/src/world/block_numbers.rs` (`map_contents` carries `power` unchanged)
  - the test literals of `ChunkContents` in `container_files.rs`, `block_numbers.rs` and
    `writer.rs`

**Interfaces:**
- Produces:
  - `#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)] pub struct
    PowerCell { pub energy: u64, pub work: u64, pub depth: u16, pub timer: u16 }`
  - `ChunkMap::{power_cell(&self, pos) -> Option<&PowerCell>, power_cell_mut(&mut self, pos) ->
    Option<&mut PowerCell>, insert_power_cell(&mut self, pos, PowerCell), take_power_cell(&mut
    self, pos) -> Option<PowerCell>, power_cells_of_chunk(&self, chunk_pos) -> impl Iterator<Item
    = (IVec3, &PowerCell)>, take_changed_power_cells(&mut self) -> Vec<IVec3>}`.
    `insert_power_cell` does nothing unless the block there `holds_power_cell()`.
  - `ChunkMap::{keep_power_loaded_chunks(&mut self), keeps_power_loaded_chunks(&self) -> bool,
    take_power_loaded_chunks(&mut self) -> Vec<IVec3>}`, a second log beside the signal's
    `take_loaded_chunks`, which neither empties.

- [ ] **Step 1: Write the failing tests.**
  - In `chunk_map.rs`:
    - `a_power_cell_goes_with_its_block_and_stays_through_a_lit_swap`: insert at a generator;
      `set_block` to the lit generator keeps it; `set_block` to stone drops it.
    - `the_power_log_of_loaded_chunks_is_its_own`: after `keep_loaded_chunks` and
      `keep_power_loaded_chunks`, `insert_chunk`, then `take_loaded_chunks`, the power log
      still has the chunk.
  - In `container_files.rs`:
    - `a_power_cell_reads_back_as_written`
    - `a_world_without_a_power_folder_reads`, as the furnace's test does for `furnaces/`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib chunk_map` and `cargo test -p server --lib container_files`
- [ ] **Step 3: Implement.** `PowerCell::MAX_ENCODED_ENTRY_BYTES` is `16 + 4 * 10`; `LOST` is
  `"its batteries and machines will be found empty"`; `NAME` is `"power device"`. Mirror the
  furnace at every site of the list.
- [ ] **Step 4: Run the tests.** Same as step 2, plus `cargo test -p server --lib writer
  block_numbers save`. Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): the state of the power devices, saved per chunk in power/"`

### Task 1.6: The balance

**Files:**
- Create: `shared/src/world/power/balance.rs`

**Interfaces:**
- Produces:
  ```rust
  /// What a network has this tick, each list in node order.
  pub struct Supply { pub free: Vec<u64>, pub fuel: Vec<u64>, pub wants: Vec<u64>, pub can_take: Vec<u64>, pub can_give: Vec<u64> }
  /// What moved: per producer, consumer and battery, and the free energy lost.
  pub struct Flow { pub free_used: Vec<u64>, pub fuel_used: Vec<u64>, pub got: Vec<u64>, pub charged: Vec<u64>, pub discharged: Vec<u64>, pub lost: u64 }
  pub fn balance(supply: &Supply) -> Flow;
  /// `total` split in proportion to `caps` by the largest remainder, ties to the first; each share ≤ its cap. Panics in debug if total > Σcaps.
  pub fn share(total: u64, caps: &[u64]) -> Vec<u64>;
  impl Flow { pub fn satisfaction_permille(&self, wants: &[u64]) -> u16 /* 1000 when nothing is wanted */ }
  ```
- [ ] **Step 1: Write the failing tests.** Random cases come from a `StdRng::seed_from_u64`
  loop of 1000.
  - `no_millijoule_is_made_or_lost_over_random_networks`: Σfree_used + Σfuel_used + Σdischarged
    == Σgot + Σcharged, and Σfree == Σfree_used + lost.
  - `every_consumer_gets_the_same_share_of_its_want_when_power_is_short`: each `got[k] *
    Σwants` is within `Σwants` of `wants[k] * Σgot`.
  - `free_producers_give_before_generators_burn`: with Σfree ≥ Σwants and no battery room,
    every `fuel_used` is 0.
  - `generators_charge_the_batteries_with_what_is_left`: with Σfree = 0, fuel ≥ wants and room,
    Σcharged > 0.
  - `batteries_discharge_only_once_every_producer_gives_all`: whenever Σdischarged > 0,
    `free_used == free` and `fuel_used == fuel`.
  - `batteries_share_in_proportion_to_their_room` (and `..._to_what_they_can_give`), as ratios.
  - `a_share_never_exceeds_its_cap_and_adds_up`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power::balance`
- [ ] **Step 3: Implement `balance`.** The algorithm (the RFC's step 4; call 4):
  ```text
  F=Σfree G=Σfuel W=Σwants R=Σcan_take D=Σcan_give
  if F+G >= W:
      got = wants;  charge = min(F+G-W, R);  charged = share(charge, can_take)
      from_free = min(F, W+charge);  free_used = share(from_free, free)
      fuel_used = share(W+charge-from_free, fuel);  lost = F-from_free;  discharged = 0
  else:
      give = min(W-F-G, D);  discharged = share(give, can_give)
      free_used = free;  fuel_used = fuel;  got = share(F+G+give, wants);  charged = 0; lost = 0
  ```
  Products go through `u128`.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): the balance of a network, exact to the millijoule"`

### Task 1.7: Networks

**Files:**
- Create: `shared/src/world/power/net.rs`, `shared/src/world/power/status.rs`

**Interfaces:**
- Consumes: `conducts`, `PowerKind::role` (Task 1.2); `ChunkMap::chunk`, `Chunk::may_hold`,
  `Chunk::iter`.
- Produces:
  - `pub type NetId = u32;`
  - `pub const MAX_REBUILD_NODES: usize = 65_536;`
  - `pub const MAX_NET_NODES: usize = 32_768;`
  - `pub enum PowerStatus { Working, Idle, Starved, StoppedBySignal, NoFuel, NoSky, Night,
    NoWind, Blocked, NoWater, Full, Flooded, Unbreakable, HitContainer, Shielded,
    ReachedBottom, Charging, Discharging, Open, NotConnected, NetworkTooBig }` (`Serialize,
    Deserialize, Clone, Copy, Debug, PartialEq, Eq`), with `pub fn lang_key(self) -> &'static
    str` returning `power.status.<snake_case>`.
  - `pub struct Net { pub nodes: Vec<IVec3>, pub producers: Vec<IVec3>, pub storages:
    Vec<IVec3>, pub consumers: Vec<IVec3>, pub chunks: BTreeSet<[i32; 3]>, pub too_big: bool
    }`, each list sorted.
  - `impl PowerSim` (`#[derive(Default)]`):
    - `pub fn notify(&mut self, world: &ChunkMap, pos: IVec3)`: seeds the position only when
      its node signature changed (call 6), and dissolves the nets of `pos` and its six
      neighbours.
    - `pub fn load_chunk(&mut self, world: &ChunkMap, chunk_pos: IVec3)`.
    - `pub fn check_unloaded(&mut self, world: &ChunkMap)`.
    - `pub fn rebuild(&mut self, world: &ChunkMap) -> usize` (nodes visited).
    - `pub fn net_of(&self, pos: IVec3) -> Option<NetId>`.
    - `pub fn net(&self, id: NetId) -> Option<&Net>`.
    - `pub fn nets(&self) -> impl Iterator<Item = (NetId, &Net)>`, in id order.
    - `pub fn pending(&self) -> usize` (seeds left).

- [ ] **Step 1: Write the failing tests** (in `net.rs`, on
  `ChunkMap::with_loaded_region` worlds):
  - `touching_power_blocks_form_one_network_and_apart_two`
  - `an_open_breaker_splits_a_network` (place a breaker with `state::MANUAL_OPEN`; two nets
    on either side)
  - `a_flood_stops_at_its_budget_and_resumes_the_next_tick`: with a line of more cables than
    `MAX_REBUILD_NODES` as separate segments, `pending() > 0` after one `rebuild` and 0 after
    enough. A test-only `PowerSim::with_budget(n)` keeps the world small.
  - `a_network_over_the_node_cap_moves_nothing_and_says_so`: through a test-only cap;
    `net.too_big`.
  - `a_level_change_of_a_cable_does_not_rebuild_its_network`: set `LIVE` on a cable, `notify`;
    `net_of` keeps its id and `pending() == 0`.
  - `a_net_whose_chunk_is_gone_is_rebuilt_from_what_is_left`: `remove_chunk`, `check_unloaded`,
    `rebuild`; the nodes of the other chunk have a net, those of the gone chunk none.
  - `the_same_world_gives_the_same_networks`: two sims on clones give equal nets in order.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power::net`
- [ ] **Step 3: Implement.**
  - The index: `HashMap<IVec3, (NetId, NodeSig)>`, where `NodeSig = (PowerKind, bool
    /*conducts*/)`.
  - Seeds: a `BTreeSet<[i32; 3]>`, flooded in order. A flood is a BFS over the six faces
    (overhead lines are added in lot 5). It completes once started, up to `MAX_NET_NODES`; the
    budget is checked before each new flood.
  - `NetId`s come from a counter.
  - A net over the cap keeps the nodes it reached, marked `too_big`.
  - Device state (Task 1.8) keyed by position is dropped with its node.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): power networks, rebuilt where their blocks change, within a budget"`

### Task 1.8: Generator, battery, induction furnace and the step

**Files:**
- Create: `shared/src/world/power/devices.rs`
- Modify: `shared/src/world/power/net.rs` (`PowerSim::step`)
- Modify: `shared/src/world/blocks.rs` (`holds_furnace`: also the generator and the induction
  furnace, lit or out)
- Modify: `shared/src/world/furnace.rs`
  - `Station::Induction`, whose `work_ticks()` is `INDUCTION_COOK_TICKS` and which smelts as
    `Station::Furnace` does
  - `pub fn light_fuel(&mut self) -> bool`: the private `burn_fuel`, saying whether it lit
- Modify: `shared/src/world/signal.rs`
  - `fullness`: a battery's from `power::battery_fullness`
  - `is_pushable`: `holds_furnace() || holds_power_cell()` in place of `is_furnace()` (call 12)

**Interfaces:**
- Consumes: `balance` (1.6), nets (1.7), `PowerCell` (1.5), `power_props` (1.3),
  `signal::power_at`.
- Produces:
  - `pub struct PowerContext { pub tick: u64, pub daylight: u8, pub weather: WeatherKind }`.
    Lot 4 adds `pub shields: Vec<(IVec3, IVec3)>`.
  - `#[derive(Default)] pub struct PowerEffects { pub gauges: Vec<IVec3> }`: the batteries
    whose 0–15 fullness changed. Lots 4 and 6 add fields.
  - `PowerSim::step(&mut self, world: &mut ChunkMap, ctx: &PowerContext) -> PowerEffects`.
  - `PowerSim::status(&self, pos: IVec3) -> Option<PowerStatus>`.
  - `pub fn battery_fullness(world: &ChunkMap, pos: IVec3) -> Option<u8>`: 0 when empty, else
    `1 + energy * 14 / capacity`, as `signal::fullness` counts a chest.
  - `pub const LIVE_OFF_TICKS: u64 = 40; pub const LIVE_HOLD_TICKS: u64 = 100; pub const
    BAR_MARGIN_PERMILLE: u64 = 50;`

- [ ] **Step 1: Write the failing tests** (in `devices.rs`; worlds built with a generator and
  its `Furnace`, cables, batteries and induction furnaces placed by hand, then `rebuild` and
  `step` N times):
  - `a_generator_with_coal_charges_a_battery_and_burns_only_what_is_used`: the battery's energy
    rises. With the battery full and nothing else, `burn_left` stops falling.
  - `a_coal_yields_the_same_energy_at_any_load`: the energy delivered over one coal at a full
    load equals that at a half load, within one tick's rate.
  - `a_battery_never_holds_more_than_its_capacity_nor_takes_more_than_its_rate`
  - `a_starved_induction_furnace_smelts_slower_than_a_fed_one` (one generator against three)
  - `taking_the_input_out_of_an_induction_furnace_loses_its_progress`
  - `the_signal_stops_a_generator_and_its_loss_starts_it`: a lever at `signal::state::ON`
    beside it; `status == StoppedBySignal`.
  - `a_cable_is_live_while_its_network_moves_energy_and_goes_off_after_a_while`: `LIVE` set at
    once; still set `LIVE_OFF_TICKS` after the flow stops while within `LIVE_HOLD_TICKS`; unset
    later.
  - `a_battery_shows_more_bars_as_it_fills_and_does_not_flicker_at_a_boundary`: energy set just
    around a boundary, ± less than the margin, changes no bar.
  - `a_broken_battery_loses_its_charge_and_a_new_one_starts_empty` (review focus 2)
  - `a_device_without_a_cell_gets_one` (`set_block` of a battery without `insert_power_cell`,
    then `step`)
  - `a_lone_device_says_it_is_not_connected`
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power::`
- [ ] **Step 3: Implement.** Per live net in id order:
  1. Collect the supply. For a producer or a consumer with `signal::power_at(world, pos) > 0`:
     nothing, status `StoppedBySignal`.
     - Generator: offers `rate` when `burn_left > 0` or its fuel slot holds a fuel; else
       `NoFuel`.
     - Induction furnace: wants `rate` when its input smelts and its output has room; else
       `Idle`.
     - Battery: can take `min(rate, capacity - energy)` and give `min(rate, energy)`.
  2. `balance`.
  3. Apply:
     - Generator: lights a fuel when `used > 0 && burn_left == 0`; `work += used`; one
       `burn_left` tick per `rate` of work (call 10); lit swap to `LitCombustionGenerator` while
       `burn_left > 0`, else back.
     - Induction furnace: `work += got`. `cook = work * INDUCTION_COOK_TICKS / cost`.
       `burn_left = satisfaction / 10`, `burn_total = 100` (call 9). At `work >= cost`, the
       product goes out and `work -= cost`. Lit swap while `got > 0`.
     - Battery: `energy += charged - discharged`; the bars with the margin.
     - Cables: `LIVE` by the rule of call 8.
     - Statuses: `Starved` below 1000 ‰, `Charging`/`Discharging`/`Full`, `Working`/`Idle`.
  4. Push the batteries whose `battery_fullness` changed to `effects.gauges`.

  Write a cell or a furnace only when its value changes, so that `Held::get_mut` does not mark
  every chunk dirty. The device state (statuses, live timers, the last flip) is a
  `HashMap<IVec3, DeviceState>` in the sim, never saved.
- [ ] **Step 4: Run the tests.** Same as step 2, plus `cargo test -p shared --lib signal
  furnace logistics`. Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): generators burn, batteries store, induction furnaces smelt"`

### Task 1.9: The server: module, system, signal bridge, funnels

**Files:**
- Create: `server/src/world/power/mod.rs`
- Modify: `server/src/world/mod.rs` (`pub mod power;`); `server/src/lib.rs` (`pub use
  world::power;`, beside `pub use world::disasters;`)
- Modify: `server/src/network/dispatcher.rs`
  - `FeatureSet::Power`
  - `.init_resource::<world::power::Power>()` beside `Signal`
  - `world::power::power_system.in_set(FeatureSet::Power)` in the BlockChanges chain between
    `logistics_system` and `tnt_system`
  - `FEATURE_MODULES: [(FeatureSet, &str); 15]` with `(FeatureSet::Power, ids::ELECTRICITY)`
- Modify: `server/src/modules/mod.rs` (`official_modules()` adds `Arc::new(crate::world::power::PowerModule)`)
- Modify: `server/src/world/furnaces.rs` (`tick_furnaces` skips any block with `power()`)
- Modify: `shared/src/world/logistics.rs` (`insert` and `extract_one`: the generator and
  induction furnace rules of call 11)
- Create: `server/tests/power.rs`; modify `server/tests/it.rs` (`#[path = "power.rs"] mod power;`)

**Interfaces:**
- Consumes: `PowerSim` (1.7, 1.8), `Signal` (`server/src/world/signal.rs`), `ServerWeather`,
  `ServerTime`, `ServerWorldMap::day_tick`, `signal::daylight`.
- Produces:
  - `#[derive(Resource, Default)] pub struct Power { pub sim: PowerSim, pub probes: Vec<(u64 /* client id */,
    IVec3)> }`. `probes` is used from lot 2.
  - `pub struct PowerModule;`, implementing `ServerModule` by hand:
    - `id` "electricity"
    - `feature` `Some(ids::ELECTRICITY)`
    - `sets` `[FeatureSet::Power]`
    - `depends_on` `["engineering"]`
    - `build` gates its sets
    - `handle_feature_message` returns `false` until lot 2
  - `pub fn power_system(power: ResMut<Power>, world_map: ResMut<ServerWorldMap>, time:
    Res<ServerTime>, weather: Res<ServerWeather>, signal: Option<ResMut<Signal>>)`. Later lots
    add parameters.

- [ ] **Step 1: Write the failing tests** in `server/tests/power.rs`. Build on `tick_app` over a
  stone floor, as `server/tests/world_rules.rs` does, with helpers `put(app, pos, id)`,
  `cell(app, pos)` and `furnace(app, pos)`.
  - `a_generator_burning_coal_charges_a_battery_through_cables`
  - `a_starved_induction_furnace_smelts_slower_than_a_fed_one`: after N ticks, `smelted(one
    generator) < smelted(three)` and `> 0`.
  - `a_signal_stops_a_generator`: a lever on; the battery stays empty; lever off; it charges.
  - `a_gauge_behind_a_battery_lights_a_lamp_once_it_holds_energy`: battery, gauge facing away
    from it, signal lamp in front. The lamp is `LitSignalLamp` once charged, and `SignalLamp`
    once an induction furnace has drained it.
  - `a_funnel_feeds_a_generator_from_a_side_but_not_from_above`
  - `a_battery_stops_charging_once_its_generators_chunk_is_unloaded` (review focus 1): the
    generator in one chunk, the battery in the next. `remove_chunk` of the generator's;
    20+ ticks later the battery's energy is flat.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p server --test it power::`
- [ ] **Step 3: Implement `power_system`.**
  1. A map that does not keep the power log: reset the sim, `keep_power_loaded_chunks`, and
     `load_chunk` every chunk, sorted. Otherwise `load_chunk` each of
     `take_power_loaded_chunks`.
  2. `notify` every `changed_blocks()`, sorted.
  3. Every 20th tick, `check_unloaded`.
  4. `rebuild`.
  5. `step` with `PowerContext { tick: time.0, daylight: signal::daylight(map.day_tick(time.0)),
     weather: weather.kind }`.
  6. For each `effects.gauges`, `signal.sim.notify_container(chunks, pos)`.
- [ ] **Step 4: Run the tests.**
  Run: `cargo test -p server --test it power::` and `cargo test -p server --lib furnaces
  modules dispatcher`
  Expected: PASS, `the_registry_holds_every_official_module` included.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): the server runs the power networks each world tick"`

### Task 1.10: The dialog of the generator and the induction furnace

**Files:**
- Modify: `shared/src/players/inventory.rs`
  - `furnace_in_reach`: the four blocks
  - `OpenContents::{Generator, Induction}(&mut Furnace)` from `of_furnace`
  - `Lent::{Generator, Induction}`: their quick-move ranges, `is_lent`, and `takes`
- Modify: `shared/src/players/data.rs` (`Inventory`: what is lent, beside `alembic_lent`)
- Modify: `shared/src/players/blocks.rs` (a placed block that `holds_furnace()` gets its
  `Furnace`, in place of the `Furnace || Alembic` test)
- Modify: `client/src/player/interactions.rs` (`opened`: the four blocks open
  `InventoryAction::OpenFurnace`)
- Modify: `client/src/ui/hud/inventory/furnace.rs`
  - the title: `power.generator.title`, `power.induction.title`
  - the generator hides the input, the arrow and the output
  - the induction furnace hides the fuel slot and draws a bolt gauge from `burn_left /
    burn_total`
- Modify: `assets/lang/{en,fr}.ron` (the two titles)

**Interfaces:**
- Consumes: `holds_furnace` (1.8), call 9's use of the `Furnace` fields.
- Produces: `pub fn bolt_rows(furnace: &Furnace) -> u32` in `furnace.rs`, as `flame_rows`.

- [ ] **Step 1: Write the failing tests.** In `shared/src/players/inventory.rs`:
  - `a_generator_takes_only_fuel_and_an_induction_furnace_no_fuel` (review focus 4): a
    quick-move of coal into an open generator goes to `FURNACE_FUEL_SLOT`, and sand stays put;
    with an induction furnace, sand goes to the input and coal stays put.
  - `a_generator_and_an_induction_furnace_open_within_reach`

  In `client/src/player/interactions.rs`, extend
  `a_right_click_opens_a_container_but_with_the_portal_gun_held` with the four blocks.

  In `furnace.rs`: `a_bolt_is_full_at_full_power_and_empty_without`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib inventory` and `cargo test -p client --lib -- interactions furnace`
- [ ] **Step 3: Implement**, following the alembic at each site.
- [ ] **Step 4: Run the tests.** Same as step 2. Expected: PASS.
- [ ] **Step 5: Commit**
  `git commit -am "feat(electricity): the dialogs of the generator and the induction furnace"`

### Task 1.11: Close lot 1

- [ ] Run the lot's tests:
  `cargo test -p shared --lib power:: features:: inventory signal logistics furnace chunk_map`,
  `cargo test -p server --lib container_files writer block_numbers save furnaces modules`,
  `cargo test -p server --test it power::`,
  `cargo test -p client --lib -- every_face_of_a_power_block interactions furnace i18n`
  and `just check-content`. Expected: PASS.
- [ ] `cargo clippy -p shared -p server -p client` → no warning; `cargo fmt`.
- [ ] `cargo build --profile play --package rustcraft-game --bin client` → builds.
- [ ] Report: the checks run, the full suite not run, the worktree path. Playable: craft or `/give`
  a combustion generator, cables, a battery and an induction furnace; burn coal; watch the bars.

---

## Lot 2 — Multimeter

### Task 2.1: Readings and units

**Files:**
- Create: `shared/src/world/power/units.rs`
- Modify: `shared/src/world/power/net.rs` (the averages of the last second per net and device)
- Create: `shared/src/world/power/msg.rs` (the reading types only; the messages come in 2.2)

**Interfaces:**
- Produces:
  - `pub struct PowerReading { pub at: IVec3, pub device: DeviceReading, pub net:
    Option<NetReading> }`
  - `pub struct DeviceReading { pub kind: PowerKind, pub status: PowerStatus, pub rate: i64
    /* mJ/tick, + made, − used */, pub stored: u64, pub capacity: u64 }`
  - `pub struct NetReading { pub made: u64, pub asked: u64, pub delivered: u64, pub charged:
    u64, pub discharged: u64, pub lost: u64, pub stored: u64, pub capacity: u64, pub
    satisfaction: u16 /* ‰ */, pub producers: u32, pub storages: u32, pub consumers: u32, pub
    conductors: u32, pub too_big: bool }`. Rates are mJ per tick, averaged over the last 20
    ticks. All the types are `Serialize, Deserialize, Clone, Debug, PartialEq`.
  - `PowerSim::reading(&self, world: &ChunkMap, at: IVec3) -> Option<PowerReading>`.
  - `pub enum Prefix { None, Kilo, Mega, Giga }`, `Prefix::symbol(self) -> &'static str`.
  - `pub fn watts(mj_per_tick: u64) -> f64`, `pub fn joules(mj: u64) -> f64`.
  - `pub fn scaled(value: f64) -> (f64, Prefix)` (1 ≤ |mantissa| < 1000 but under 1).
- [ ] **Step 1: Write the failing tests.**
  - `a_reading_adds_up_its_network`: `made == delivered + charged + lost` (averages over a
    full second), and `producers + storages + consumers + conductors == nodes`.
  - `a_reading_of_a_starved_network_says_so`: satisfaction under 1000 and the consumer
    `Starved`.
  - `scaling_keeps_the_value_and_grows_the_prefix_with_it`: `m * 1000^p == v`, prefix
    monotone in `v`.
  - `nothing_is_read_where_no_device_stands`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power::`
- [ ] **Step 3: Implement.** A 20-entry ring of sums per net and per device, filled in `step`.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(electricity): readings of a device and its network, in watts and joules`

### Task 2.2: Messages and the probe

**Files:**
- Modify: `shared/src/world/power/msg.rs`
- Modify: `server/src/world/power/mod.rs`
  - `PowerModule::handle_feature_message` pushes `(client_id, at)` to `Power::probes`
  - `power_system` answers them at its end; it adds `mut server: ResMut<RenetServer>`
- Modify: `crates/protocol/changes/electricity.md` (the paragraph gains the messages)

**Interfaces:**
- Produces:
  - `pub const POWER_FEATURE: &str = "rustcraft:electricity";`
  - `#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] pub enum PowerMsg { Probe { at:
    IVec3 }, Reading(PowerReading), Lines(Vec<PowerLine>), Arc { from: Vec3, to: Vec3 } }`. The
    variants come in at once (call 20). `PowerLine` is declared here as
    `pub struct PowerLine { pub a: IVec3, pub b: IVec3 }` (moved to `lines.rs` in lot 5).
  - `impl FeatureCodec for PowerMsg { const FEATURE: &'static str = POWER_FEATURE; }`.
- [ ] **Step 1: Write the failing tests.**
  - `msg.rs`: `every_power_message_reads_back_as_written`.
  - `server/tests/power.rs`: `a_probe_within_reach_is_answered_and_one_out_of_reach_is_not`.
    Route a `PowerMsg::Probe` through `FeatureMessageRouter`, or push to `Power::probes`
    directly. Connect with `server::testing::connect_local`. Carry the packets and decode the
    `ServerToClientMessage::Feature` with `PowerMsg::decode`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p shared --lib power::msg` and `cargo test -p server --test it power::`
- [ ] **Step 3: Implement.** The reach is `INTERACTION_DISTANCE + 1.0` from the player's eye to
  the block's centre. The answer is `server.send_game_message(id,
  ServerToClientMessage::Feature(PowerMsg::Reading(r).encode()?))`. A probe of no device is
  dropped.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(electricity): the multimeter's probe and the server's reading`

### Task 2.3: The multimeter's card

**Files:**
- Create: `client/src/world/power/mod.rs` (`pub fn power_plugin(app: &mut App)`: receives
  `IncomingFeatureMessage` of `POWER_FEATURE`; gated by `feature_enabled(ids::ELECTRICITY)`, in
  state `GameState::Game`)
- Create: `client/src/world/power/meter.rs`
- Modify: `client/src/world/mod.rs` (`pub mod power;`, `power::power_plugin` in the second
  plugin tuple)
- Modify: `client/src/ui/hud/debug/setup.rs` (`Fonts`, `card`, `labelled`, `bar`, `bevel`,
  `row` become `pub(crate)`)
- Modify: `assets/lang/{en,fr}.ron`:
  - `power.status.<snake>` for every `PowerStatus`
  - `power.card.{made,asked,delivered,stored,satisfaction,devices,history,no_reading}`

**Interfaces:**
- Consumes: `PowerMsg`, `units::scaled`, `PowerStatus::lang_key`.
- Produces:
  - `#[derive(Component)] pub struct MeterCard;`
  - `#[derive(Resource, Default)] pub struct MeterReadings { pub last: Option<(PowerReading,
    f64 /*secs*/)>, pub history: VecDeque<(f64, u64 /*made*/, u64 /*asked*/, u64
    /*stored*/)> }`, holding `HISTORY_SECONDS = 30.0` seconds.
  - `pub const PROBE_PERIOD_SECS: f32 = 0.5;` (10 world ticks).
- [ ] **Step 1: Write the failing tests** (`meter.rs`):
  - `the_history_forgets_what_is_older_than_its_span`
  - `a_reading_of_another_block_starts_a_new_history`
  - `the_card_is_shown_only_with_the_multimeter_held_aiming_at_a_device_with_the_inventory_closed`,
    on a pure `fn card_shown(held: Option<ItemId>, aimed: Option<BlockId>, mode: UIMode) ->
    bool`.
- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test -p client --lib -- power::meter`
- [ ] **Step 3: Implement.**
  - Probe: aim as `ui::hud::debug::cards::write_target` does (`raycast::raycast`, within
    `INTERACTION_DISTANCE`). Read what is held as `photo::viewfinder::holds_camera` does. Send
    with `SendGameMessageExtension::send_game_message(ClientToServerMessage::Feature(..))` every
    `PROBE_PERIOD_SECS`.
  - Card: built with the F3 helpers at the top right, hidden unless `card_shown`. Its rows are
    the device (kind, status, rate, charge) and the network (made, asked, delivered, stored /
    capacity, satisfaction, devices by role). The sparkline draws `made` and `asked` over the
    history, as `spawn_graph_bars` does.
- [ ] **Step 4: Run the tests.** Expected: PASS. Then take review snapshots with
  `UI_SNAPSHOTS=1` if an e2e harness is at hand, and look at them. Add no golden.
- [ ] **Step 5: Commit** `feat(electricity): the multimeter's card, with a 30-second history`

### Task 2.4: The Codex guide

**Files:**
- Create: `assets/codex/guides/electricity.en.md`, `assets/codex/guides/electricity.fr.md`
  (first line `module: rustcraft:electricity`, then `# Electricity` / `# Électricité`)
- Modify: `crates/codex/src/guides.rs` (`"electricity"` in `SLUGS`, after `"vehicles"`)

- [ ] **Step 1:** Write the guide. It covers what a network is, producers, storage and
  consumers, the multimeter, each lot 1–2 device with `[[Item]]` links, and the statuses.
- [ ] **Step 2:** Run `cargo test -p codex` and `cargo test -p client --lib -- every_text_of_the_codex_reads`.
  Expected: PASS.
- [ ] **Step 3: Commit** `docs(codex): a guide to electricity`

### Task 2.5: Close lot 2

- [ ] `cargo test -p shared --lib power::`, `cargo test -p server --test it power::`,
  `cargo test -p client --lib -- power:: codex`, `cargo test -p codex`.
- [ ] `cargo clippy -p shared -p server -p client -p codex`; `cargo fmt`.
- [ ] `cargo build --profile play --package rustcraft-game --bin client`. Then report as in 1.11.

---

## Lot 3 — Renewables

### Task 3.1: World conditions

**Files:**
- Create: `shared/src/world/power/world.rs`

**Interfaces:**
- Produces:
  - `pub fn sun_factor(daylight: u8, weather: WeatherKind, sees_sky: bool) -> f32`: `daylight
    / 15` × (Clear 1, Rain 0.5, Thunder 0.25), 0 without sky.
  - `pub fn wind_factor(y: i32, weather: WeatherKind, tick: u64, pos: IVec3) -> f32`: the
    height `((y - SEA_LEVEL) / 64).clamp(0, 1)` × (Clear 0.6, Rain 0.9, Thunder 1.2) ×
    `gust(tick, pos)`.
  - `pub fn gust(tick: u64, pos: IVec3) -> f32`: within `1 ± GUST` (`GUST = 0.2`), smooth, its
    period about 30 s, a hash of the position for the phase.
  - `pub fn water_score(world: &ChunkMap, axle: IVec3, facing: IVec3) -> u32`: the 8 cells
    around the axle in the plane across `facing`. Water at `1..=MAX_FLOW_LEVEL` scores 1, at
    `FALLING_LEVEL` 2.
  - `pub fn rotor_blocked(world: &ChunkMap, nacelle: IVec3, facing: IVec3) -> bool`: the disk of
    radius `ROTOR_RADIUS = 3`, centred one block ahead, holds a block that is not replaceable,
    or overlaps the disk of another turbine within `2 * ROTOR_RADIUS`.
  - `pub const SKY_REFRESH_TICKS: u64 = 100; pub const ROTOR_CHECK_TICKS: u64 = 40;`
- [ ] **Step 1: Write the failing tests:**
  - `a_panel_makes_nothing_at_night_or_under_a_roof_and_most_at_noon`
  - `a_panel_makes_less_in_rain_than_in_clear_weather`
  - `a_turbine_higher_up_makes_more_and_one_at_sea_level_nothing`
  - `a_turbine_makes_more_in_a_storm_than_in_clear_weather`
  - `the_gust_stays_within_its_bounds_and_moves_slowly` (bounds from `GUST`; the step of one
    tick ≪ `GUST`)
  - `falling_water_turns_a_wheel_more_than_flowing_water_and_still_water_not_at_all`
  - `a_rotor_with_a_block_in_its_disk_is_blocked`
  - `two_turbines_whose_disks_overlap_block_each_other`
- [ ] **Step 2:** Run `cargo test -p shared --lib power::world` → FAIL.
- [ ] **Step 3: Implement** (pure functions; `ticks::sees_sky` for the sky).
- [ ] **Step 4:** Same command → PASS.
- [ ] **Step 5: Commit** `feat(electricity): sun, wind and water as the power devices read them`

### Task 3.2: Solar panels, wind turbines, water wheels in the sim

**Files:**
- Modify: `shared/src/world/power/devices.rs`, `net.rs` (a sky cache and a rotor cache per
  device in `DeviceState`)
- Modify: `server/tests/power.rs`

**Interfaces:**
- Consumes: Task 3.1; `PowerContext::{daylight, weather, tick}`.
- [ ] **Step 1: Write the failing tests.**
  - Shared: `a_free_producer_says_why_it_makes_nothing` (`Night`, `NoSky`, `NoWind`,
    `Blocked`, `NoWater`).
  - Server: `a_solar_panel_charges_a_battery_by_day_and_not_by_night` (`ServerTime` set to noon,
    then midnight, from `DAY_DURATION_IN_TICKS`).
- [ ] **Step 2:** Run `cargo test -p shared --lib power::` and `cargo test -p server --test it power::` → FAIL.
- [ ] **Step 3: Implement.**
  - Solar: `rate × sun_factor`, its sky refreshed every `SKY_REFRESH_TICKS`.
  - Wind: `rate × wind_factor`, 0 while `rotor_blocked` (checked every `ROTOR_CHECK_TICKS`).
  - Wheel: `rate × min(water_score, 16)`.

  The facing comes from `BlockDirection`. The offers are rounded down to mJ.
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): solar panels, wind turbines and water wheels`

### Task 3.3: Lightning rods

**Files:**
- Modify: `shared/src/world/power/net.rs`
  - a rod index
  - `pub fn nearest_rod(&self, world: &ChunkMap, at: IVec3, reach: f32) -> Option<IVec3>`
  - `pub fn strike(&mut self, world: &mut ChunkMap, rod: IVec3) -> u64` (the mJ stored): it
    fills the batteries of the rod's net in proportion to their room, past their rate, up to
    their capacity; the rest is lost. The rod turns `HotLightningRod` with `timer =
    HOT_ROD_TICKS` (100).
  - the cooling in `step`
- Create: `server/src/world/power/strikes.rs` (`pub fn rod_takes_strike(map: &mut
  ServerWorldMap, power: &mut Power, at: IVec3) -> Option<IVec3>`, `pub const ROD_REACH: f32 = 64.0`)
- Modify: `server/src/world/weather.rs`. `weather_system` gains `power:
  Option<ResMut<crate::world::power::Power>>`. In the branch of `draw_strike`, once past the
  veil test, `let at = power.as_deref_mut().and_then(|p| rod_takes_strike(&mut world_map, p,
  at)).unwrap_or(at);`. Then send `ModSound { name: "power/strike", .. }` there (lot 6 makes
  the sound).
- [ ] **Step 1: Write the failing tests** (`server/tests/power.rs`):
  - `a_rod_takes_a_strike_near_it_and_charges_its_battery`
  - `a_rod_under_a_roof_takes_no_strike`
  - `a_strike_charges_past_the_battery_rate_but_never_past_its_capacity`
  - `a_rod_glows_hot_after_a_strike_and_cools_down`
- [ ] **Step 2:** Run `cargo test -p server --test it power::` → FAIL.
- [ ] **Step 3: Implement** as in the interfaces.
- [ ] **Step 4:** Same → PASS, plus `cargo test -p server --lib weather`.
- [ ] **Step 5: Commit** `feat(electricity): lightning rods catch the strikes and fill the batteries`

### Task 3.4: Rotors on the client

**Files:**
- Create: `client/src/world/power/rotors.rs` (registered in `power_plugin`)

**Interfaces:**
- Consumes: `wind_factor`, `water_score`, `rotor_blocked` (3.1); `ClientWeather::kind`,
  `ClientTime`.
- Produces:
  - `pub const ROTOR_DISTANCE: f32 = 96.0; pub const MAX_ROTORS: usize = 64;`
  - systems `find_rotors` (every 1 s or on `BlockChanged`; chunks skipped by `Chunk::may_hold`),
    `sync_rotors` and `turn_rotors`, modelled on `client/src/world/crystals.rs`.
- [ ] **Step 1: Write the failing test:**
  `a_rotor_turns_faster_in_a_storm_and_not_at_all_when_blocked`, on a pure `fn rotor_speed(...)
  -> f32`.
- [ ] **Step 2:** Run `cargo test -p client --lib -- power::rotors` → FAIL.
- [ ] **Step 3: Implement.**
  - Blades: three white cuboids of radius `ROTOR_RADIUS` ahead of the nacelle.
  - Wheel: eight oak paddles in the plane across the axle.
  - Above a speed, the blades swap to a translucent disk (the blur).
  - Entities carry `DespawnOnExit(GameState::Game)`.
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): turbine and wheel rotors turn as the client reads the wind and the water`

### Task 3.5: Close lot 3

- [ ] Run `cargo test -p shared --lib power::`, `cargo test -p server --test it power::`,
  `cargo test -p server --lib weather` and `cargo test -p client --lib -- power::`.
- [ ] Run clippy on shared, server and client, then `cargo fmt`.
- [ ] Build the play profile. Report.

---

## Lot 4 — Machines

### Task 4.1: The drill

**Files:**
- Create: `shared/src/world/power/drill.rs`
  - `pub fn next_cell(world: &ChunkMap, drill: IVec3, shields: &[(IVec3, IVec3)]) ->
    Result<IVec3, PowerStatus>`
  - `pub fn cost(props: PowerProps, block: &BlockData) -> u64`
  - `pub fn outputs_full(world: &ChunkMap, drill: IVec3) -> bool`
  - `pub fn layer(world: &ChunkMap, drill: IVec3) -> i32` (the first layer under the drill
    whose centre is not `DrillPipe`)
- Modify:
  - `shared/src/world/power/devices.rs`
  - `net.rs` (`PowerEffects::dug: Vec<Dug>` with `pub struct Dug { pub drill: IVec3, pub at:
    IVec3, pub block: BlockData }`; `PowerEffects::drills_gone: Vec<IVec3>`, reported by
    `notify` where a drill was indexed and is no more; `PowerContext::shields`)
- Create: `server/src/world/power/drill.rs`
  - `pub fn deliver(map: &mut ServerWorldMap, dug: &Dug, rng)`: drops from
    `block.id.get_drops(1)`, put with `logistics::insert` into the container above, then N, E,
    S and W, the rest spawned on top
  - `pub fn pull_pipe(map, drill)`: removes the `DrillPipe` straight under it

**Interfaces:** the drill wants `rate` while `next_cell` is `Ok` and the outputs are not full.
Its `work` pays `cost` per cell. The centre cell is dug last, then turns `DrillPipe`. The
`WORKING` bit follows the rule of call 8. Stopped, it shows the status of call 15.
- [ ] **Step 1: Write the failing tests.**
  - Shared:
    - `a_drill_digs_its_layer_before_going_down_and_lays_its_pipe_in_the_middle`
    - `harder_blocks_cost_a_drill_more`
    - `a_drill_stops_at_water_at_bedrock_at_a_chest_and_in_a_shield`, one per status
  - Server:
    - `a_drill_digs_into_the_chest_above_it`
    - `a_drill_with_its_chest_full_stops`
    - `a_broken_drill_takes_its_pipe_away`
    - `a_drill_stops_at_a_liquid`
- [ ] **Step 2:** Run `cargo test -p shared --lib power::drill` and `cargo test -p server --test it power::` → FAIL.
- [ ] **Step 3: Implement** as in the interfaces. `power_system` passes `map.tnt.shields.clone()`
  and applies `dug` and `drills_gone`.
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): the drill digs a shaft and fills a chest`

### Task 4.2: The Tesla coil

**Files:**
- Modify: `shared/src/world/power/devices.rs` (a coil wants `min(rate, capacity - energy)`; full
  and `timer == 0` → `PowerEffects::tesla_ready: Vec<IVec3>`)
- Create: `shared/src/world/power/lines.rs`, with only `pub fn clear_path(world: &ChunkMap, from:
  Vec3, to: Vec3, except: impl Fn(IVec3) -> bool) -> bool` for now. It steps as
  `zipline::in_sight` does. Lot 5 adds the lines.
- Create: `server/src/world/power/tesla.rs`
  - `pub const TESLA_RANGE: f32 = 8.0; pub const TESLA_DAMAGE: u32 = 6; pub const
    TESLA_PERIOD_TICKS: u16 = 20; pub const ARC_REACH: f32 = 64.0;`
  - `pub fn zap(map: &mut ServerWorldMap, server: &mut RenetServer, coil: IVec3, rng) -> bool`
- Modify: `server/src/spells/mod.rs` (`pub(crate) use bodies::hurt_mob;`)

**Interfaces:** `zap` picks the target of call 16 and calls `hurt_mob(map, id, NO_SHOOTER,
TESLA_DAMAGE, push, rng)` with a small push away from the coil. On a strike it empties the
buffer, sets `timer = TESLA_PERIOD_TICKS`, and sends `PowerMsg::Arc { from: coil top, to: mob
centre }` to the players within `ARC_REACH`. Without a target it changes nothing.
- [ ] **Step 1: Write the failing tests** (server):
  - `a_tesla_coil_hurts_a_zombie_in_sight`
  - `a_tesla_coil_never_hurts_a_player_a_villager_or_a_tame_wolf` (a wolf with an `owner`)
  - `a_tesla_coil_behind_a_wall_does_not_strike`
  - `a_tesla_coil_spends_its_charge_only_when_it_strikes`
- [ ] **Step 2:** Run `cargo test -p server --test it power::` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): the Tesla coil strikes the hostile mobs near it`

### Task 4.3: Arcs on the client

**Files:**
- Create: `client/src/world/power/arcs.rs`. A jagged violet-white bolt (`#E8D8FF` core,
  `#9A7BFF` halo) for 0.25 s per `PowerMsg::Arc`. It draws through the lightning pass, with
  `lightning::bolt`'s private `channel` made `pub(crate)` and added to `bolt_vertices`, or as a
  gizmo-free mesh of its own if the pass resists.
- [ ] **Step 1: Write the failing test:** `an_arc_fades_after_its_time` (a pure ageing function).
- [ ] **Step 2:** Run `cargo test -p client --lib -- power::arcs` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): the Tesla coil's arcs are drawn`

### Task 4.4: Close lot 4

- [ ] Run the tests of 4.1–4.3, then clippy on shared, server and client, then `cargo fmt`.
- [ ] Build the play profile. Report.

---

## Lot 5 — Distance and control

### Task 5.1: Lines, and stringing them

**Files:**
- Modify: `shared/src/world/power/lines.rs`
  - `PowerLine` moved here from `msg.rs`, with `new`/`ends`/`length` as `Zipline`
  - `pub struct PowerLines`
  - `pub enum LineRefusal`
  - `pub fn may_link(world: &ChunkMap, from: IVec3, to: IVec3) -> Result<PowerLine, LineRefusal>`
  - `pub const LINE_REACH: f32 = 32.0; pub const MAX_LINES_PER_POLE: usize = 4;`
- Modify: `shared/src/world/chunk_map.rs` (field `power_lines: PowerLines`, `power_lines()`,
  `power_lines_mut()`)
- Modify: `shared/src/players/blocks.rs`
  - `Some(ItemId::WireSpool)` beside `Some(ItemId::ZiplineCable)` → `string_line(...)`, using
    `Player::cable_from` (call 13); the server `touch()`es the lines on a refusal
  - `Refusal::{NotAPole, Line(LineRefusal)}`
- Modify: `shared/src/players/data.rs` (the doc of `cable_from` names both uses)

**Interfaces:**
- `PowerLines` has the API of `Ziplines`: `iter`, `insert`, `remove`, `remove_pole`,
  `replace`, `take_changed`, `touch`. It adds `of_pole(pos) -> impl Iterator<Item = IVec3>` and
  `version(&self) -> u64` (+1 per change).
- `may_link` refuses: not two poles, too near, too far, not in sight (`clear_path` between the
  tops), more than `MAX_LINES_PER_POLE` on either pole. A line already there is not refused:
  `string_line` takes it down and gives the spool back.
- [ ] **Step 1: Write the failing tests** (shared):
  - `a_spool_strings_a_line_between_two_poles_in_reach_and_sight`
  - `a_line_beyond_reach_or_out_of_sight_is_refused`
  - `a_fifth_line_on_a_pole_is_refused`
  - `a_spool_used_on_two_linked_poles_takes_their_line_down_and_comes_back`
- [ ] **Step 2:** Run `cargo test -p shared --lib power::lines players::blocks` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): power lines strung between poles with a wire spool`

### Task 5.2: Lines in the networks, saved and sent

**Files:**
- Modify: `shared/src/world/power/net.rs` (a flood from a pole also links the other end of each
  line whose block is a loaded pole; when `power_lines().version()` changed, the ends of the
  lines added or removed are seeded)
- Modify: `shared/src/world/meta.rs` (`#[serde(default)] pub power_lines: Vec<PowerLine>` in
  `WorldMeta`), `server/src/world/format.rs` (`WorldData::power_lines`),
  `server/src/world/save.rs`, `server/src/init.rs` (`chunks.power_lines_mut().replace(..)` beside
  the ziplines)
- Create: `server/src/world/power/lines.rs`
  - `pub fn cut_power_lines_system(world_map: ResMut<ServerWorldMap>)`: a pole broken drops
    one spool per line, as `cut_ziplines_system` does
  - `pub fn broadcast_power_lines_system(server, world_map)`
  - `pub fn all_power_lines(chunks: &ChunkMap) -> FeatureMessage`
- Modify: `server/src/network/dispatcher.rs` (the cut in `AfterBlockChanges`, the broadcast in
  the Broadcast list beside `broadcast_ziplines_system`, both `in_set(FeatureSet::Power)`),
  `server/src/network/handlers.rs` (`auth_register_request`: all the lines at join, beside
  `all_ziplines`)
- [ ] **Step 1: Write the failing tests:**
  - Server it:
    - `a_line_joins_two_networks_and_its_pole_broken_splits_them_and_drops_its_spool`
    - `a_line_over_an_unloaded_pole_carries_nothing`
  - Server lib (`save.rs`): `power_lines_survive_a_save_and_a_load`
  - Shared (`meta.rs`): `a_world_ron_without_power_lines_reads`
- [ ] **Step 2:** Run `cargo test -p server --test it power::` and `cargo test -p server --lib
  save` and `cargo test -p shared --lib meta` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): power lines link networks, are saved and sent`

### Task 5.3: Lines on the client

**Files:**
- Create: `client/src/world/power/lines.rs`: `PowerMsg::Lines` →
  `world.blocks.power_lines_mut().replace(..)`; black sagging wire drawn as
  `client/src/player/zipline.rs` draws cables (`pieces` made `pub(crate)`; a pool of pieces of
  its own, thinner, black).
- [ ] **Step 1: Write the failing test:** `the_lines_told_replace_the_lines_known` (the receiver
  as a pure function on a `ChunkMap`).
- [ ] **Step 2:** Run `cargo test -p client --lib -- power::lines` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): overhead lines are drawn sagging between their poles`

### Task 5.4: The breaker

**Files:**
- Modify: `shared/src/world/power/kinds.rs` (`pub fn use_power_block(block: &BlockData) ->
  Option<BlockData>`: a breaker toggles `MANUAL_OPEN`)
- Modify: `shared/src/players/blocks.rs` (`use_block`: after `use_signal_block`, `if let
  Some(used) = power::use_power_block(&block) { world_map.set_block(pos, used); return true; }`)
- Modify: `shared/src/world/power/devices.rs` (each tick a breaker sets or clears `SIGNAL_OPEN`
  from `signal::power_at > 0`; the change is a topology change and seeds a rebuild; status
  `Open`)
- [ ] **Step 1: Write the failing tests:**
  - Shared: `a_right_click_opens_and_closes_a_breaker`
  - Server:
    - `a_breaker_opened_by_hand_splits_its_network`
    - `a_signal_opens_a_breaker_and_its_loss_closes_it`
    - `a_breaker_opened_by_hand_stays_open_without_signal`
- [ ] **Step 2:** Run `cargo test -p shared --lib power:: players::blocks` and
  `cargo test -p server --test it power::` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Same → PASS.
- [ ] **Step 5: Commit** `feat(electricity): breakers, opened by hand or by the signal`

### Task 5.5: Close lot 5

- [ ] Run the tests of 5.1–5.4 and `cargo test -p server --lib save`, then clippy on shared,
  server and client, then `cargo fmt`.
- [ ] Build the play profile. Report.

---

## Lot 6 — Feel and finish

### Task 6.1: Sounds

**Files:**
- Modify: `tools/assetgen/generate_feature_sounds.py`. It gains `build_power_hum` (a seamless
  loop, as `build_gravity_hum`), `build_power_swish` (loop), `build_power_zap`,
  `build_power_clack` and `build_power_strike`, written as `power/hum`, `power/swish`,
  `power/zap`, `power/clack` and `power/strike`.
- Modify: `tools/assetgen/assetgen/manifest.toml` (`"assets/sounds/power/*.ogg"` in
  `[targets.feature_sounds]`)
- Create: `client/src/world/power/sound.rs`
  - hum: loudest within 16 blocks, from the nearest lit generators and induction furnaces,
    modelled on `crystals::hum`
  - swish: from the nearest turbine by its rotor speed
  - zap: on each arc
- Modify: `client/src/audio/blocks.rs` (a breaker's open bit flipping plays `power/clack`, as
  `signal_sound`)
- [ ] **Step 1:** Run `just assetgen run feature_sounds -- --only power`, then `just assetgen
  check`. Listen by reading the waveforms' stats if no ears are at hand; keep them quiet.
- [ ] **Step 2:** Write the test `the_hum_is_louder_nearer` on a pure volume function, then
  `cargo test -p client --lib -- power::sound` → PASS.
- [ ] **Step 3: Commit** `feat(electricity): the hum, swish, zap, clack and strike of electricity`

### Task 6.2: Particles and glow

**Files:**
- Create: `client/src/world/power/effects.rs`
  - smoke over lit generators within 32 blocks (as `vehicles/effects.rs` `throw_particles`)
  - dust and sparks at the lowest pipe of a drill with `WORKING`
  - sparks at a `HotLightningRod`
- Modify: `client/src/portal/mod.rs` (`particles::simulate_particles` no longer gated by
  `feature_enabled(ids::PORTALS)`; call 22)
- Modify: `client/src/world/rendering/materials.rs` (`glows`: `PowerCableLive`,
  `CombustionGeneratorFrontLit`, `InductionFurnaceFrontLit`, `HotLightningRod`)
- [ ] **Step 1:** Write the test `particles_move_and_go_with_portals_off` (an app with
  `ActiveFeatures` lacking portals: a spawned particle despawns after its lifetime), then run
  `cargo test -p client --lib -- particles power::effects` → FAIL, then implement → PASS.
- [ ] **Step 2: Commit** `feat(electricity): smoke, dust and sparks, and the glow of live power`

### Task 6.3: Codex, docs, changelog

**Files:**
- Modify: `assets/codex/guides/electricity.{en,fr}.md` (every device, lines, breakers, the
  signal bridge, the statuses; French complete)
- Modify: `assets/lang/{en,fr}.ron` (`codex.item.X` for the 15 items)
- Modify: `docs/reference/architecture/gameplay-world.md` (a section "Electricity" after "The
  logistics": the model, the files, the tick order, the saving)
- Modify: `docs/FEATURES.md`: a row `` `electricity` (power networks) | 2 | shared:
  `shared/src/world/power/` / server: `server/src/world/power/` / client:
  `client/src/world/power/` | `electricity.ron` | none | module ``
- Create: `changelog.d/<date>-electricity.md` (`kind: feature`, `area: electricity`,
  `protocol: true`, a paragraph for the players)
- [ ] **Step 1:** Run `cargo test -p codex`, `cargo test -p client --lib -- codex i18n`, and
  `just xtask changelog` → PASS.
- [ ] **Step 2: Commit** `docs(electricity): the Codex, the architecture page, the features table and the changelog`

### Task 6.4: End-to-end smoke test

**Files:**
- Create: `client/src/e2e/power.rs`; modify `client/src/e2e/mod.rs` (`mod power;`)

- [ ] **Step 1: Write the test**
  `a_multimeter_aimed_at_a_battery_shows_its_card`. Model it on
  `client/src/e2e/zipline.rs`:
  - `GameFolder::new().with_peaceful_world(..).with_items(.., &[(0, ItemId::Multimeter, 1)])
    .with_probe()`
  - `h.command("/probe fill ...")` clears a box and stands a battery in it, as the zipline
    test's `POSTS` stands its posts (a lone battery reads "Not connected"; the card shows all
    the same)
  - `h.aim_at(..)` the battery
  - `h.wait_for(&L::marker::<MeterCard>(), ..)`
  - `h.assert_layout_sane()`
- [ ] **Step 2:** Run `just build-mods probe` (the probe pack's wasm), then `cargo test -p
  client --lib -- e2e::power` → PASS.
- [ ] **Step 3: Commit** `test(electricity): a smoke test of the multimeter's card`

### Task 6.5: Tuning and close lot 6

- [ ] Build `cargo build --profile play --package rustcraft-game --bin client`. Run the game
  headless only through `tools/dev/headless.sh` when a look is needed. Tune the numbers in
  `electricity.ron`, never in tests. Record any change of the RFC's starting numbers in the
  changelog fragment.
- [ ] Run every targeted test of lots 1–6 named above, then clippy on shared, server, client
  and codex, then `cargo fmt`, then `just prepush` before any push.
- [ ] Build the play profile again. Report: the checks, the full suite not run, the worktree
  path.

---

## Lot 7 — (If time) On-board power: outline

- Run `PowerSim` on each vehicle's own grid (`shared::vehicles`, `vehicle.grid: ChunkMap`): a
  sim per vehicle in `server::vehicles`, stepped in `FeatureSet::Vehicles` after the world's.
- An electric motor part (a new content block of `vehicles.ron`; no new engine id, read by its
  `power:` field and `PartKind`) that draws power to thrust. Solar panels and batteries aboard
  work unchanged.
- Tests: a vehicle's battery powers its motor; a vehicle grid's networks never join the world's.

## Lot 8 — (If time) The mods' API: outline

- A WIT `power` interface in `crates/modapi`: the network at a position (a `NetReading`), and
  `draw`/`feed` of energy for a mod's own block declared with a `power:` field (a content block
  with no `PowerKind`, which the sim treats as a consumer or producer by its declared role).
- Host side in `crates/rc_modhost` and `server/src/mods/host.rs`; `just docs` for
  `docs/reference/modapi.md`.
- Tests in `server/tests/mods_*.rs` with the probe pack; `just build-mods` (modapi changed).
