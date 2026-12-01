# The Abyss, the life of the precipice: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The first layer of the Abyss gains its plants, blocks and creatures (bracket
staircases, cliff beard, plumes, leaning trees, lantern fruits, nests; swifts, parasols,
wyverns and la Vieille), as the third vision shows, in the game.

**Architecture:** The flora is more of the shape, a pure function in the pack's plain library
`common`. The creatures are pack mobs: their behaviours are pure functions in a new module
`common::life`, tested natively, which the gameplay mod calls from `think` and `tick`. The engine
gains three generic pieces: cushioning and climbable blocks (content), and the flight attitude
of pack flyers (client). Models are voxel `.glb` built in Blender by a script.

**Tech Stack:** Rust; Bevy (client); wasm mods (`crates/modapi`, `wasm32-wasip2`); RON content;
Python (Blender 5.3 `bpy`, PIL) for models, textures and sounds.

**Spec:** `docs/design/abyss-life.md`. Read it first: its tables hold the numbers. The shape it
builds on is `docs/design/abyss-rim-v2.md`.

## Global Constraints

- Worktree `/home/user/Code/rustcraft/abyss-life-game`, branch `feat/abyss-life-game`. No push.
  No `Co-Authored-By` trailer. Repository text in English; Conventional Commits.
- Never touch the worktrees `../abyss-rim-v2` or `../abyss-life`.
- At most 16 cores: heavy commands are prefixed `CARGO_BUILD_JOBS=16 taskset -c 0-15`, Blender
  runs with `-t 16`; long commands run in the background; never wait with `sleep`, `until` or
  `pgrep` loops; never kill a process you did not start (the owner's Blender may be running).
- `$NATIVE` = `CARGO_TARGET_DIR=target/mods/abyss cargo test --manifest-path data/content/abyss/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release`.
- `$PREVIEW` = `CARGO_TARGET_DIR=target/mods/abyss cargo run --manifest-path data/content/abyss/mod/Cargo.toml -p common --example preview --target x86_64-unknown-linux-gnu --release` (PNGs in `target/mods/abyss/preview/`; look at them before committing a shape task).
- `common` stays a plain library with no dependency. A worldgen is pure: no `HashMap`
  iteration, no clock; randomness only from hashes of the site (`draw`, `mix`). The behaviours of
  `common::life` take the clock (`now: u64`) as an argument and draw their randomness from
  hashes of the mob's id and the clock.
- Spec constants (exact): day 24000 ticks, night `t < 12000`, dusk `t >= 21600`; `VEIL_TOP =
  -40`, `LIP_REF = 78`, `DOIGT_TOP = 104`, arch deck y 50. Mob numbers: the spec's Mobs table.
- Content names exactly as the spec's tables (`abyss_bracket`, `abyss_cliff_beard`,
  `abyss_plume`, `abyss_leaning_log`, `abyss_leaning_leaves`, `abyss_leaning_planks`,
  `abyss_lantern_fruit_pod`, `abyss_lantern_fruit`, `abyss_nest`, `abyss_wyvern_egg`,
  `abyss_wyvern_scale`, `abyss_parasol_silk`; mobs `abyss_wyvern`, `abyss_matriarch`,
  `abyss_swift`, `abyss_parasol`).
- Textures follow CLAUDE.md (Pixel Perfection first; credit in `docs/ressources.txt` and in the
  commit message). Models and sounds are our own designs.
- Shape tasks: `$NATIVE` green and `cargo fmt --manifest-path data/content/abyss/mod/Cargo.toml`
  before each commit. Game tasks: `just test-fast` before committing; `just check` at the end of
  Tasks 2, 6, 9 and 10.
- A slow `generate` disables the pack (100 ms a chunk): the native perf gates
  (`filling_a_thousand_*`, ignored) are run by hand after each shape task and must still pass.

## Review Focus

- A flora cell put outside the declared region, or over a cell the engine keeps, is never
  generated or breaks the lip. Pinned by extending `every_changed_cell_is_in_the_region`
  (Task 3) and `a_face_never_fills_the_air` (Task 3) to the new flora.
- A staircase that has a gap a player cannot drop through, or a shelf with no air over it (a
  player would land in rock): pinned in Task 3 (`each_shelf_has_four_air_cells_over_it`,
  `each_staircase_reaches_the_veil`).
- A population that grows without bound across restarts (pack mobs never despawn, and are saved):
  pinned in Tasks 8 and 9 (`no_more_wyverns_than_the_nests_ask_after_a_reload`,
  `parasols_are_capped_around_a_player`).
- A wyvern diving at a creative player, or at one far from its nest by day: pinned in Task 9.
- A mob told to fly to a point that is not finite (division by a zero radius, an empty set of
  nests): pinned in Task 7 (`every_order_is_finite`, a property over many clocks and positions).

---

### Task 1: Engine: cushioning and climbable blocks

**Files:**
- Modify: `shared/src/content/files.rs` (`BlockDef`: `cushion: bool`, `climb: bool`, both
  `#[serde(default)]`), the resolved block properties, `shared/src/players/movement.rs` (`climb`
  and the landing), `data/content/rustcraft/*.ron` (the ladder: `climb: true`), `docs/CONTENT.md`
  (the two fields, in the blocks' field list, with an example that the doc test loads),
  `shared/src/constants.rs` (`PROTOCOL_ID` + 1 only if the block properties are sent to clients).

**Interfaces:**
- Produces: block properties `cushion` and `climb`, read by the shared movement code.

- [ ] **Step 1: Tests** (in `shared/src/players/movement.rs`'s tests, on a small `ChunkMap`):
  - `a_fall_onto_a_cushion_deals_no_damage`: a player dropped from 40 blocks over a block with
    `cushion: true` lands with no damage (its fall distance is 0 when it lands); the same fall
    onto stone deals `40 - 3` give or take one.
  - `a_climbable_block_is_climbed_as_a_ladder`: a player falling past a column of a
    `climb: true` block (not the ladder) falls at the ladder's speed and its fall distance is
    reset; sneaking holds it still.
  - `the_ladder_is_still_climbed`: the existing ladder tests keep passing unchanged.
- [ ] **Step 2: Run them, see them fail** (`cargo test -p shared cushion climb`).
- [ ] **Step 3: Implement.** The landing code (where `fall_distance` turns into damage, around
  `shared/src/players/movement.rs:455-475`) resets the fall when the block under the feet has
  `cushion`; `climb` reads `climb` instead of `block.id == BlockId::Ladder`.
- [ ] **Step 4:** the tests pass; `just check-content` passes; `just test-fast` passes.
- [ ] **Step 5: Commit** `feat(content): cushioning and climbable blocks`.

### Task 2: Engine: the flight attitude of pack flyers

**Files:**
- Modify: `client/src/mob/sync.rs` (or a new `client/src/mob/attitude.rs` registered beside it).

**Interfaces:**
- Produces: `pub fn flight_attitude(velocity: Vec3, yaw_rate: f32) -> (f32, f32)` (pitch, roll in
  radians), and the system that applies it, eased, to the model of every mob whose kind is a
  pack kind with `flies`.

- [ ] **Step 1: Tests** (unit, in the new code):
  - `a_climb_pitches_the_nose_up_and_a_dive_down`: `flight_attitude((0, 4, 4), 0)` gives pitch
    `π/4`; `(0, -10, 1)` gives `-0.6` (clamped); `(3, 0, 0)` gives 0.
  - `a_turn_banks_into_it`: yaw rate `1.0` gives roll `-0.35`; `5.0` gives `-0.6`.
  - `standing_still_levels_out`: velocity 0 gives `(0, 0)`.
- [ ] **Step 2: Run them, see them fail** (`cargo test -p client flight_attitude`).
- [ ] **Step 3: Implement.** The velocity is the smoothed difference of the drawn position frame
  to frame; the yaw rate, that of the drawn yaw. The model's own rotation (the child the glb
  scene hangs from, under `model_transform`) gets pitch about its local X and roll about its
  local Z, eased toward the target with a time constant of 0.25 s. Engine kinds and walkers are
  untouched; the glass moth of the shaft fixture tilts (it is a pack flyer).
- [ ] **Step 4:** the tests pass; `just test-fast`; `just check` (end of the engine lot).
- [ ] **Step 5: Commit** `feat(client): pack flyers pitch and bank as they fly`.

### Task 3: `common`: the bracket staircases, the cliff beard and the plumes

Build: native only (the worldgen may fail to build until Task 6).

**Files:**
- Create: `data/content/abyss/mod/common/src/brackets.rs`
- Modify: `common/src/lib.rs` (`Material::Bracket`, `CliffBeard`, `Plume`; `Column::cell`
  consults the brackets before the hangers; `Column::surface` treats `CliffBeard` and `Plume`
  as not hiding the sky), `common/src/shape.rs` (the `Shape` holds the staircases' plan),
  `common/src/chunk.rs` (`Palette::bracket`, `cliff_beard`, `plume`), `common/src/wall.rs` (the
  plumes over the wall's moss), `common/src/needles.rs` and the lip (plumes on grass),
  `common/examples/preview.rs` (a view of one staircase from the void).

**Interfaces:**
- Produces: `pub struct Staircase { pub angle: f32, pub shelves: Vec<Shelf> }`, `pub struct
  Shelf { pub x: f32, pub z: f32, pub y: i32, pub radius: f32 }` (the wall point and the shelf's
  `ρ`), `pub fn staircases(shape: &Shape) -> &[Staircase]`.

- [ ] **Step 1: Tests** (in `brackets.rs`, over the 6 `SITES` of `lib.rs`):
  - `six_staircases_apart_from_each_other_and_the_curtains`: 6, 0.5 rad apart, 0.15 rad from
    each river's ray and from the Vire's start.
  - `each_staircase_reaches_the_veil`: the first shelf at `LIP_REF - 6`, the last within 8 over
    `VEIL_TOP + 3`, each step 4 to 8 down and 1.5 to 4 along, sides alternating.
  - `each_shelf_has_four_air_cells_over_it`: every bracket cell has `Air` or `CliffBeard`-free air
    in the four cells over it, and at least one bracket cell of each shelf is out past
    `Rw(θ, y + 1)` (a player falling along the wall can land on it).
  - `the_beard_hangs_under_the_shelves`: under each shelf, at least one column of `CliffBeard`, 3
    to 9 long, each cell over air or beard.
  - `plumes_stand_on_moss_or_grass`: every `Plume` cell's cell under it is `Face(Moss)`,
    `Put(Grass)` or the engine's ground (`Keep`/`Dam` at `ground`), and none is under the Veil's
    top.
  - Extend `every_changed_cell_is_in_the_region` and `a_face_never_fills_the_air` to the new
    materials.
- [ ] **Step 2: Run `$NATIVE`, see them fail.**
- [ ] **Step 3: Implement** per the spec's "Bracket staircases" and "Plumes". A shelf's cells
  are the air cells of the bare shape within `ρ` of the wall point horizontally; the beard is
  put only where the bare cell is air.
- [ ] **Step 4:** `$NATIVE` green; the perf gates pass (run the ignored `filling_a_thousand_*`
  by hand); `$PREVIEW` and look at the staircase view.
- [ ] **Step 5: Commit** `feat(abyss): bracket staircases down the wall, cliff beard and plumes`.

### Task 4: `common`: the leaning trees, the lantern fruits and the nests

Build: native only.

**Files:**
- Create: `data/content/abyss/mod/common/src/leaning.rs`, `common/src/nests.rs`
- Modify: `common/src/lib.rs` (`Material::LeaningLog`, `LeaningLeaves`, `LanternFruit`, `Nest`,
  `WyvernEgg`; `pub use nests::{nests, Nest}`), `common/src/trees.rs` (the pods under the
  giants' crowns), `common/src/shape.rs`, `common/src/chunk.rs` (palette fields
  `leaning_log`, `leaning_leaves`, `lantern_fruit`, `nest`, `wyvern_egg`),
  `common/examples/preview.rs` (le Doigt's top from above), `common/examples/plan.rs` (prints the
  nests and the staircases).

**Interfaces:**
- Produces: `pub struct Nest { pub x: i32, pub y: i32, pub z: i32, pub matriarch: bool }` (the
  centre cell of its floor), `pub fn nests(shape: &Shape) -> &[Nest]` (le Doigt's first).

- [ ] **Step 1: Tests:**
  - `twelve_leaning_trees_lean_over_the_void`: 12, 0.3 rad apart, clear of rivers, Bornes and
    the Vire's start; each trunk's tip is nearer the centre than its root, at 35 to 55 degrees
    from the vertical; its crown's centre is over air of the shaft (`r < Rw` at that height).
  - `the_doigt_has_lantern_fruits`: under le Doigt's crown, at least 8 `LanternFruit` cells, each
    with a leaf cell right over it and air under it.
  - `nests_on_the_highest_needles`: le Doigt's nest first with `matriarch`; then 1 to 5 more,
    each on a needle whose top is 20 or more over `VEIL_TOP`; each ring's cells are on the top's
    grass; 1 to 3 `WyvernEgg` cells on each floor; no ring cell is a tree's or a pool's cell.
  - Extend the region and lip tests to the new materials.
- [ ] **Step 2: Run `$NATIVE`, see them fail.**
- [ ] **Step 3: Implement** per the spec's "Leaning trees", "Lantern fruits" and "Nests".
- [ ] **Step 4:** `$NATIVE` green; the perf gates pass; `$PREVIEW`, look at le Doigt's top.
- [ ] **Step 5: Commit** `feat(abyss): leaning trees at the lip, lantern fruits and wyvern nests`.

### Task 5: The pack's new blocks and items

**Files:**
- Modify: `data/content/abyss/abyss.ron` (the blocks and items of the spec's table, a recipe
  log -> 4 planks), `scripts/abyss_textures.py` (the textures Pixel Perfection has none of),
  `data/graphics/base_textures/blocks/` and `items/` (the textures), `docs/ressources.txt`.

**Interfaces:**
- Consumes: `cushion`, `climb` (Task 1).
- Produces: the content names of the Global Constraints, which Task 6's palette resolves.

- [ ] **Step 1:** Look for each texture in Pixel Perfection first (candidates: a mushroom block
  or shroomlight for the bracket's faces, `hanging_roots` or `glow_lichen` for the beard, a
  white flower for the plume, `birch_log` and `birch_planks` recoloured for the leaning tree,
  `hay_block` for the nest, `sniffer_egg` or `turtle_egg` for the egg, `glow_berries` for the
  pod). Fetch what fits; draw the rest with fixed seeds in `scripts/abyss_textures.py`. Every
  texture is 16x16.
- [ ] **Step 2:** Add the entries; `just check-content` passes.
- [ ] **Step 3:** Test in `server/tests/abyss_pack.rs`: `the_bracket_cushions_and_the_beard_is_climbed`
  (the pack's content gives `abyss_bracket` `cushion` and `abyss_cliff_beard` `climb`), and
  `a_leaning_log_makes_four_planks` (the recipe is in the content).
- [ ] **Step 4:** `just test-fast`.
- [ ] **Step 5: Commit** `feat(abyss): the blocks and items of the life of the precipice` (name
  the Pixel Perfection textures in the message).

### Task 6: The worldgen puts the new flora

**Files:**
- Modify: `data/content/abyss/mod/worldgen/src/lib.rs` (the palette's new fields from the
  content names), `server/tests/abyss_pack.rs`.

- [ ] **Step 1: Tests** in `server/tests/abyss_pack.rs`, on the real generator of the seed:
  - `a_staircase_of_brackets_goes_down_the_wall`: walking down the first staircase from
    `common::staircases`, each shelf's wall point has an `abyss_bracket` within 3 blocks.
  - `le_doigt_has_its_nest_its_eggs_and_its_fruits`: at `common::nests(..)[0]`, `abyss_nest`
    around and an `abyss_wyvern_egg` on its floor; an `abyss_lantern_fruit_pod` under the crown.
  - `the_pack_is_not_disabled_after_300_chunks` still passes.
- [ ] **Step 2:** `just build-mods abyss`, run them, see them fail, then wire the palette.
- [ ] **Step 3:** They pass; `just test-fast`; `just check` (end of the flora lot).
- [ ] **Step 4: Commit** `feat(abyss): the worldgen grows the flora of the precipice`.

### Task 7: The creatures' models, sounds and kinds

**Files:**
- Create: `scripts/generate_abyss_creatures.py`, `data/models/animated/AbyssWyvern.glb`,
  `AbyssMatriarch.glb`, `AbyssSwift.glb`, `AbyssParasol.glb`,
  `data/sounds/mob/abyss_wyvern/`, `abyss_matriarch/`, `abyss_swift/`, `abyss_parasol/`
  (`cry1.ogg`, `cry2.ogg`, `hurt.ogg`; extend the bestiary's sound script or write
  `scripts/generate_abyss_sounds.py`).
- Modify: `data/content/abyss/abyss.ron` (the four mob kinds of the spec's Mobs table),
  `docs/ASSETS.md` (the new models and sounds, as the others are listed).

**Interfaces:**
- Produces: the four mob kinds, their models and sounds.

- [ ] **Step 1:** Write the script on the model of `scripts/generate_bestiary.py` (it reuses
  `generate_hostiles`'s `box`, `mirror`, `swing`, `bob`, `keys`, `build`, `export`), with a voxel
  size per creature (wyvern 1/5, matriarch 1/4, parasol 1/8, swift 1/16) so that one unit is one
  block; port the shapes of `scripts/abyss_life/creatures.py` (`vouivre`, `vouivre(old=True)`,
  `piqueroc`, `ombrelle`) into rigid parts with pivots (wings in two parts each, so they fold).
  The clips of the spec's model table; Attack, Idle, Walk.
- [ ] **Step 2:** Render each model with `--render` and look at it (front, side, a frame of each
  clip). It must read at once as what the vision shows.
- [ ] **Step 3:** The sounds: short, our own synthesis (a wyvern's cry is a low rasping call, la
  Vieille's lower and longer, the swift's a high chirp, the parasol's a soft glassy chime).
- [ ] **Step 4:** The kinds in `abyss.ron`; `just check-content`; a test in `abyss_pack.rs`,
  `the_pack_defines_its_four_creatures` (kinds, `flies`, healths and strikes of the spec).
- [ ] **Step 5:** `just test-fast`; **Commit** `feat(abyss): the wyvern, la Vieille, the swift and the parasol`.

### Task 8: The life: the clock, the swifts and the parasols

**Files:**
- Create: `data/content/abyss/mod/common/src/life/mod.rs`, `life/clock.rs`, `life/swifts.rs`,
  `life/parasols.rs`
- Modify: `common/src/lib.rs` (`pub mod life`), `data/content/abyss/mod/gameplay/src/lib.rs`
  (build the `Shape` in `init`, `think` for `abyss_swift` and `abyss_parasol`, the populations in
  `tick`, the memory in the state), `server/tests/abyss_pack.rs`.

**Interfaces:**
- Produces (in `common::life`, plain types):
  - `pub type P3 = [f32; 3];`
  - `pub enum Order { Keep, Stand, FlyTo(P3), Attack(u32), Remove }` (`Attack` names a player by
    its index in the list of players the call was given).
  - `pub struct View { pub id: u64, pub at: P3, pub health: u32 }` (the gameplay packs `MobId`'s
    `hi`, `lo` into `id`).
  - `pub struct Seen { pub at: P3, pub prey: bool }` for each player (`prey`: survival or
    adventure, alive).
  - `clock::is_night(now) -> bool`, `clock::is_dusk(now) -> bool`, `clock::day_time(now) -> u64`.
  - `swifts::colonies(shape: &Shape) -> Vec<P3>`; `pub struct Swift { colony: u16, phase: f32 }`
    (serde-free: the gameplay copies it into its saved state);
    `swifts::think(shape, now, swifts: &mut Vec<(u64, Swift)>, views: &[View]) -> Vec<(u64, Order)>`;
    `swifts::spawns(shape, now, players: &[Seen], count_near: impl Fn(P3, f32) -> u32) -> Vec<P3>`.
  - `parasols::think(shape, now, parasols: &mut Vec<(u64, Parasol)>, views: &[View], players: &[Seen]) -> Vec<(u64, Order)>`;
    `parasols::spawns(shape, now, players: &[Seen], count_near, is_air: impl Fn([i32; 3]) -> bool) -> Vec<P3>`.

- [ ] **Step 1: Native tests** (`$NATIVE life`):
  - `night_is_the_first_half_and_dusk_the_last_two_minutes`.
  - `swifts_loop_in_front_of_their_colony_by_day_and_roost_at_night`: over 600 thinks by day,
    every `FlyTo` is within 60 of its colony and in the air side of the wall; at night every order
    is `FlyTo(colony)` or, there, `Stand`.
  - `a_colony_keeps_seven_while_a_player_is_near`: `spawns` gives none with no player within 96,
    up to 2 a call while fewer than 7 are counted near.
  - `parasols_rise_by_night_and_sink_by_day`: a parasol's orders go up toward its height at night;
    by day straight down, and `Remove` once under `VEIL_TOP - 3` or after 60 s of day.
  - `parasols_are_capped_around_a_player`: `spawns` stops at 30 counted within 96; none by day;
    none for a player out of the shaft or under the Veil; none in a column that is not air.
  - `every_order_is_finite`: over 10 000 random clocks, positions and memories, every point is
    finite (the Review Focus).
- [ ] **Step 2: Run them, see them fail; implement per the spec's "Swifts" and "Parasols".**
- [ ] **Step 3: Pack tests** (`server/tests/abyss_pack.rs`, with the pack harness as
  `shaft_pack.rs`'s `a_nest_keeps_three_moths_near`): `swifts_appear_at_a_colony_near_a_player`,
  `parasols_rise_at_night_around_a_player_in_the_shaft_and_go_by_day`, and
  `the_creatures_are_remembered_across_a_reload` (the mod's state keeps their memory).
- [ ] **Step 4:** `just build-mods abyss`; the tests pass; `just test-fast`.
- [ ] **Step 5: Commit** `feat(abyss): swifts along the wall, parasols out of the Veil at night`.

### Task 9: The wyverns and la Vieille

**Files:**
- Create: `data/content/abyss/mod/common/src/life/wyverns.rs`
- Modify: `common/src/life/mod.rs`, `gameplay/src/lib.rs` (`think` for `abyss_wyvern` and
  `abyss_matriarch`, the nests' populations in `tick`, `on_blocks` for the eggs, the memory in
  the state), `server/tests/abyss_pack.rs`.

**Interfaces:**
- Consumes: `common::nests`, `common::arch` (the deck's plan), `life::{View, Seen, Order,
  clock}`.
- Produces: `pub struct Wyvern { nest: u16, state: State, since: u64, health: u32, prey: Option<u32>, … }`,
  `pub enum State { Soar, Roost, Ring, Guard, Climb, Defend, Wrath }`;
  `wyverns::think(shape, now, matriarch: bool, wyverns: &mut Vec<(u64, Wyvern)>, views: &[View], players: &[Seen]) -> Vec<(u64, Order)>`;
  `wyverns::spawns(shape, now, matriarch: bool, players: &[Seen], known: &[(u64, Wyvern)], count_in_shaft: u32) -> Vec<P3>`;
  `wyverns::egg_broken(shape, wyverns: &mut [(u64, Wyvern)], matriarchs: &mut [(u64, Wyvern)], at: [i32; 3], breaker: u32, now: u64)`.

- [ ] **Step 1: Native tests:**
  - `wyverns_soar_over_the_void_beside_their_nest`: by day, each `FlyTo` is within 25 to 70 of
    the thermal's centre horizontally and between the nest's `y - 10` and `y + 50`; the points go
    round (the angle advances one way).
  - `they_roost_at_night_and_ring_le_doigt_at_dusk`.
  - `a_wyvern_dives_at_a_prey_near_its_nest_by_day_only`: a prey 10 from the nest gets `Attack`;
    the same at night does not; a non-prey (creative) never; a prey 60 away never; after 4 s it
    climbs, then attacks again while the prey stays.
  - `a_prey_on_the_arch_deck_is_dived_at`.
  - `a_hurt_wyvern_defends_itself`: a view with less health than remembered gives `Attack` of the
    nearest player within 24, also at night.
  - `a_broken_egg_sends_la_vieille_after_the_breaker_until_dusk`.
  - `each_nest_keeps_two_and_no_more`: `spawns` never brings the shaft over 2 per nest (la Vieille:
    1), none with no player within 160, and a lost wyvern is adopted by the nest with fewest.
- [ ] **Step 2: Run them, see them fail; implement per the spec's "Wyverns".**
- [ ] **Step 3: Pack tests:** `a_player_near_le_doigt_meets_la_vieille_and_a_wyvern`,
  `no_more_wyverns_than_the_nests_ask_after_a_reload` (spawn, save, reload, tick: the count holds),
  `breaking_an_egg_sends_la_vieille_at_the_breaker`.
- [ ] **Step 4:** `just build-mods abyss`; the tests pass; `just test-fast`; `just check`.
- [ ] **Step 5: Commit** `feat(abyss): wyverns nest on the needles, la Vieille guards le Doigt`.

### Task 10: The life in the game, seen

**Files:**
- Modify: `data/content/abyss/mod/places.txt` (views: le Doigt by day with its wyverns, a
  staircase from the lip, the shaft at night with the parasols), `docs/MODS.md` or the pack's
  doc comment of `abyss.ron` (what the pack now holds), `docs/design/abyss-life.md` (what the
  views showed, and what is left).

- [ ] **Step 1:** Take the views with `e2e::places` (`UI_SNAPSHOTS=1
  RUSTCRAFT_PLACES=$PWD/data/content/abyss/mod/places.txt cargo test -p client e2e::places --
  --ignored`, on the real GPU via `scripts/headless.sh`), with enough time after the join for the
  creatures to appear (extend `places` with a wait if it has none). Look at every picture.
- [ ] **Step 2:** Fix what reads wrong (a model too small or too large at its distance, a
  staircase not readable from the lip, parasols too dim or too bright at night), each fix its
  own commit.
- [ ] **Step 3:** Keep the final pictures in `target/abyss-life-shots/` (not committed).
- [ ] **Step 4:** `just check`; **Commit** `docs(abyss): the life of the precipice, seen in the game`.
