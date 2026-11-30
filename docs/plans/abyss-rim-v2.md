# The Abyss, first layer v2 (the precipice) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The Abyss's first layer becomes a precipice over a cloud sea, with needles, curtains of water, a broken arch, a path in the cliff and menhirs, as the approved vision shows, in the game.

**Architecture:** The shape stays a pure function in the pack's plain library `common`, now built once per world into a `Shape` from the site and the engine's ground, tested and drawn natively. The engine gains generic pieces in two lots (Tasks 7 and 8): worldgen veils (mod API 0.3.0, protocol 80) drawn as a cloud sea, flocks, and looping block ambience. Task 9 looks at the game with `e2e::places` from the views of the vision.

**Tech Stack:** Rust; Bevy (client); wasmtime and the component model (`crates/modapi`, `wasm32-wasip2`); RON content; Python for the sound and textures.

**Spec:** `docs/design/abyss-rim-v2.md`. Read it first: its tables hold the numbers.

## Global Constraints

- Worktree `/home/user/Code/rustcraft/abyss-rim-v2`, branch `feat/abyss-rim-v2`. No push. No `Co-Authored-By` trailer. Repository text in English; Conventional Commits.
- Heavy commands are prefixed `CARGO_BUILD_JOBS=16 taskset -c 0-15` and run in the background; never wait with `sleep`, `until` or `pgrep` loops; never kill another process.
- `$NATIVE` = `CARGO_TARGET_DIR=target/mods/abyss cargo test --manifest-path data/content/abyss/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release`.
- `$PREVIEW` = `CARGO_TARGET_DIR=target/mods/abyss cargo run --manifest-path data/content/abyss/mod/Cargo.toml -p common --example preview --target x86_64-unknown-linux-gnu --release` (PNGs in `target/mods/abyss/preview/`; look at them before committing a shape task).
- The game (`shared`, `server`, `client`) is rebuilt only in Tasks 6 to 9. Tasks 1 to 5 touch `data/content/abyss/mod/common` only (they may leave `worldgen` failing to build until Task 6: run `$NATIVE`, not `just build-mods`).
- `common` stays a plain library with no dependency. A worldgen is pure: no `HashMap` iteration, no clock; randomness only from hashes of the site (`draw`, `mix`).
- Shape constants (exact, in `common`): `LIP_REF = 78`, `VEIL_TOP = -40`, `VEIL_BOTTOM = -90`, `FLOOR_Y = -256`, `LAKE_TOP = -252`, `REGION_TOP = 255`, `REACH = 340`, `SKIN = 4`, `LIQUID_MARGIN = 4`, `LEDGE_TOPS = [-104, -144, -184, -224]`, `GALLERY_TOP = -72`; site `DRY_REACH = 300`, `KEEP_OUT = 350.0`; `DOIGT_TOP = 104`, `ARCH_DECK = 50`.
- `PROTOCOL_ID` 79 -> 80 and mod API `0.2.0` -> `0.3.0`, both in Task 7 only.
- Textures follow CLAUDE.md (Pixel Perfection first; credit in `docs/ressources.txt` and in the commit message).
- Before each commit of Tasks 1-5: `$NATIVE` green and `cargo fmt` of the pack (`cargo fmt --manifest-path data/content/abyss/mod/Cargo.toml`). Tasks 6-9: `just test-fast` before committing; `just check` at the end of Tasks 7, 8 and 9.

## Review Focus

- A site on a slope (ground 64 on one side, 90 on the other): the skin never puts stone over the engine's air, the lip keeps its grass, no river water rests on air. Pinned in Task 1 (`a_face_never_fills_the_air`, with a sloped ground) and Task 4 (`no_water_of_the_pack_touches_air`).
- An engine liquid within 4 blocks of any carved air (wall, Vire notch, river gorge) pours into the shaft the first time it is touched. Pinned in Tasks 1, 4, 5 (`no_cell_left_to_the_engine_is_within_four_blocks_of_the_air`, extended with each carving), and on the real generator in Task 6.
- A slow `generate` disables the pack (100 ms a chunk). Native gate in Task 5 (`filling_a_thousand_chunks_takes_under_two_seconds`, ignored, run by hand in Tasks 5 and 6) with the ground cache of Task 6.
- A cell changed outside the declared region is silently never generated. Pinned in Task 5 (`every_changed_cell_is_in_the_region`).
- A client without veils (older protocol excluded by the bump) or a world whose pack exports no veil draws nothing and fogs nothing. Pinned in Task 7 (`no_veil_draws_no_cloud_sea`).

---

### Task 1: `common`: the Shape, the noise, the new wall and lip

Build: native only.

**Files:**
- Create: `data/content/abyss/mod/common/src/noise.rs`, `data/content/abyss/mod/common/src/wall.rs`, `data/content/abyss/mod/common/src/shape.rs`
- Modify: `common/src/lib.rs`, `common/src/chunk.rs`, `common/src/site.rs`, `common/src/woods.rs` (its `wall_radius` goes; it reads `wall::wall_radius`), `common/examples/preview.rs`
- Delete: `common/src/rim.rs` (tiers, ramps, falls) and the Act I falls in `woods.rs`/`ledges.rs` (basins, `fall_ends`, `under_lip_fall`, `fall_walls`, `on_fall`), with their tests

**Interfaces (produced):**
- `noise::circle(site: &Site, salt: u64, k: usize, angle: f32) -> f32` in [-1, 1], periodic; `noise::plane(site: &Site, salt: u64, spacing: f32, u: f32, v: f32) -> f32` in [-1, 1].
- `pub struct Shape { pub site: Site, … }` with `pub fn Shape::new(site: Site, ground: &dyn Fn(i32, i32) -> i32) -> Shape` (it holds every plan: outline, beds, spurs, and from later tasks needles, rivers, traces, ledges, galleries; the Rc/thread_local cache of `ledges::plan` goes, `Shape` holds the `Plan`).
- `pub fn wall_radius(shape: &Shape, y: i32, angle: f32) -> f32` (spec: `Rw`), `pub fn outline(shape: &Shape, angle: f32) -> f32` (`R0`), `pub fn bed_stone(shape: &Shape, y: i32, angle: f32) -> Stone`.
- `pub enum Stone { Limestone, WhiteTerracotta, LightGrayTerracotta, OrangeTerracotta, BrownTerracotta, Slate }`; `Material` gains `Stone(Stone)`, `Moss`, `Grass`, `Dirt`, `OakLeaves` (Turf goes: `Grass` is the engine's `grass`).
- `pub fn column(shape: &Shape, x: i32, z: i32, ground: i32) -> Column<'_>`; `Column::cell(y)` and `Column::surface(engine_surface)` as today.
- `pub fn fill_chunk(shape: &Shape, chunk: [i32; 3], cells: &mut [u16; 4096], palette: &Palette, ground: &dyn Fn(i32, i32) -> i32) -> bool`; `Palette` gains `stones: [u16; 6]` (in `Stone` order), `moss`, `grass`, `dirt`, `oak_leaves` (and the later tasks' fields, listed there); `turf` goes.
- Tests' fixtures: `TEST_SITE` (the old `TEST` site), `fn test_shape() -> Shape` (flat ground 76), `fn sloped_shape() -> Shape` (ground `64 + (x + 340) * 26 / 680`, 64 at x -340 to 90 at x 340).

- [ ] **Step 1: Tests** (in `wall.rs` and `lib.rs`):
  - `the_outline_is_irregular_and_bounded`: over 3600 angles of 5 sites, `R0` in [170, 252]; no two angles 10 degrees apart differ by less than 0.3 everywhere (not a circle); `outline` equals itself at `angle` and `angle + TAU`.
  - `the_wall_recedes_under_the_lip`: at 360 angles, the mean of `Rw(θ, -60) - Rw(θ, 78)` is in [8, 13].
  - `the_beds_dip_and_change_stone`: along y at one angle, at least 12 changes of `bed_stone` between y 78 and y -90; the y of a change moves between two angles 1 rad apart.
  - `the_wall_is_air_then_four_blocks_of_stone`: at 8 angles, for y 40 and -60, the cells from `Rw - 1` outward are `Air`, then `Face(Stone(_))` or `Face(Moss)` for 4, then `Dam`, then `Keep`.
  - `the_lip_keeps_the_engines_top`: on `test_shape`, at the first column out of the air at y 75 (ground 76), cells y 74..=76 are `Dam` or `Keep`, never a `Face`.
  - `a_face_never_fills_the_air` (rewritten): `fill_chunk` over chunks of the lip of `sloped_shape` with every cell `AIR` leaves them `AIR` and returns false.
  - `no_cell_left_to_the_engine_is_within_four_blocks_of_the_air` (rewritten from `lib.rs` for the new wall, 24 angles, r 150..=300, y FLOOR_Y..=REGION_TOP, both shapes).
  - `moss_tops_the_ledges_of_the_beds`: at 24 angles, every `Face(Stone)` cell with an `Air` cell above at the same column is `Face(Moss)` instead.
  - `lianas_hang_from_overhangs`: at least 200 `Put(Liana)` cells between y 78 and -40 over 72 angles; each has `Air`, `Put(Liana)` or rock above, never on the ground, and the run above it ends under a non-air cell within 20.
- [ ] **Step 2:** Run `$NATIVE`; expected: the new tests fail to compile or fail.
- [ ] **Step 3: Implement.** `noise.rs` (lattice values from `draw`, smoothstep easing). `wall.rs`: the outline, bays (4, by rejection 50 degrees apart), beds (from y 160 down to -300, thickness, offset and stone by weights from the spec), the dip, flutes `193` and `74` turns, spurs (the Belvédère first, `d` 46, then two in [18, 30], clear of bays by 0.3 rad); the per-column `WallColumn` caching the angle-only terms so that `Rw(y)` is a bed lookup plus `bell(y)` plus one `plane` noise. The cell rule of the spec, with a dam bound: `max Rw` over `y ± 4` plus `SKIN + LIQUID_MARGIN + 2` (the angular drift; state the bound in a comment as `woods::WALL_DRIFT` did). Moss per the spec (ledge tops, the skin within 14 of the ground where `V > 0.15`, patches where `V > 0.55`). Lianas: per column, the overhang undersides over the chunk's y range plus 20, the length `3 + hash % 18`, one underside in ten. Shrubs: `Put(OakLeaves)` mounds of radius 1-2 on 1.2 % of the moss ledges above `VEIL_TOP` (a hash of the ledge's top cell; the mound must fit in the air of the ledge). `site.rs`: `regions(site) -> [Box3; 1]` (`± REACH`, `FLOOR_Y..=REGION_TOP`), `band` per the spec, `DRY_REACH`, `KEEP_OUT`. `woods.rs` calls `wall_radius(shape, …)`, keeps the floor and lake, drops the Act I waver and falls.
- [ ] **Step 4:** `$NATIVE` green (the Act I tests of removed features are deleted, those of ledges/galleries/flora are left failing only if Task 2 owns them: mark them `#[ignore = "Task 2"]`).
- [ ] **Step 5:** `$PREVIEW` updated: slices at y 78, 60, 30, 0, -30, -60, -100, -150, -224, -254; sections through the centre at 5 angles; a third kind, the wall unrolled (angle across, y down, 1 px per block, at the outline + 2) for 360 degrees. Look at them.
- [ ] **Step 6:** Commit `feat(abyss): the precipice: an irregular lip over a banded, fluted wall`.

### Task 2: `common`: the Hanging Woods under the Veil

Build: native only.

**Files:** Modify `common/src/ledges.rs`, `common/src/galleries.rs`, `common/src/flora.rs`, `common/src/woods.rs`, `common/src/lib.rs`.

**Interfaces:** Consumes `Shape`, `wall_radius`. Produces `Shape::plan` (the `Plan` of ledges, bridges and galleries, built in `Shape::new`); `ledges(shape: &Shape) -> Vec<Ledge>`, `galleries(shape: &Shape) -> Vec<Gallery>`.

- [ ] **Step 1: Tests:** `the_ledges_are_four_levels_under_the_veil` (12 ledges, tops `LEDGE_TOPS`, each reach in [40, 60] from its wall, no ledge cell above `VEIL_BOTTOM`); `a_gallery_behind_every_ledge` (12, chambers 280 or more out, within 309 along x and z, under `GALLERY_TOP`); `bridges_join_neighbouring_ledges` (each bridge's cells are within 2 of both of its ledges' tips' mean radius plus 2; walkable: consecutive columns differ by at most 1 in top); the Act I flora tests un-ignored and passing.
- [ ] **Step 2:** `$NATIVE`, fails.
- [ ] **Step 3:** Ledge levels from `LEDGE_TOPS`; galleries `FIRST = 0`; tip `wall - reach`, `reach` in [40, 60]; bridge radius per level = mean tip radius + 2; no basins; the `Plan` moves into `Shape`.
- [ ] **Step 4:** `$NATIVE` green; `$PREVIEW`, look at the slices -104 to -254.
- [ ] **Step 5:** Commit `feat(abyss): the Hanging Woods move under the Veil`.

### Task 3: `common`: the needles

Build: native only.

**Files:** Create `common/src/needles.rs`, `common/src/trees.rs`. Modify `lib.rs`, `shape.rs`, `chunk.rs` (palette), `examples/preview.rs`.

**Interfaces:** Produces `pub struct Needle { pub x: f32, pub z: f32, pub base: f32 /* rb */, pub top: i32, pub lean: [f32; 2], pub pool: bool, pub tree: NeedleTree }`, `pub enum NeedleTree { Giant { trunk_height: i32, crown: f32 }, Small, None }`, `pub fn needles(shape: &Shape) -> &[Needle]` (world coordinates); `Material` gains `Water` (exists), `Cascade`, `OakLog`, `JungleLog`, `JungleLeaves`; `Palette` gains `cascade`, `oak_log`, `jungle_log`, `jungle_leaves`. Column holds its needle hits (needles whose plan disc, axis lean and skirt included, holds it).

- [ ] **Step 1: Tests:** `eleven_needles_apart_and_clear_of_the_wall` (count 11; exactly one with top `DOIGT_TOP` and base 26; centres `r` in [40, 175]; pairwise `≥ rb_i + rb_j + 18`; `≥ rb + 14` from `Rw` at their top; 3 pools, 2 giant trees, over 20 sites); `a_needle_is_stone_of_its_bed_under_grass` (the axis column of each needle at its top is `Put(Grass)`, 3 under it `Put(Dirt)` then `Put(Stone(s))` with `s == bed_stone` at that y); `a_needle_widens_into_the_veil` (its solid radius at -100 exceeds that at `VEIL_TOP + 10` by at least `0.5 rb`); `a_pool_spills_into_a_cascade_to_the_lake` (each pool needle: water cells at top-2..top-1; a run of `Put(Cascade)` cells from top-2 down to `LAKE_TOP + 1` along its notch ray, each cell's column within 2 of the needle's surface); `no_water_of_the_pack_touches_air` (for every `Put(Water)` of the needles, the 4 neighbours and the cell below are not `Air`).
- [ ] **Step 2:** `$NATIVE`, fails.
- [ ] **Step 3:** The spec's needle rule. Trees (`trees.rs`): small trees (oak log 3-5, leaves radius 2-3) on 1 in 40 of the grass cells of a needle top over the Veil; a giant (jungle log 3×3, jungle leaves ellipsoid) at the top's centre offset 4-6 from the axis. The pool notch: 5 wide on the ray to the centre of the shaft, the rim lowered by one there, cascade cells in the void within 2 of the surface on that ray, `±2.5` across.
- [ ] **Step 4:** `$NATIVE` green; `$PREVIEW` (slices show the needles; add a section through the Doigt).
- [ ] **Step 5:** Commit `feat(abyss): eleven needles rise out of the Veil`.

### Task 4: `common`: the rivers and their curtains

Build: native only.

**Files:** Create `common/src/rivers.rs`. Modify `shape.rs`, `lib.rs`, `examples/preview.rs`.

**Interfaces:** Produces `pub struct River { pub angle: f32, pub width: f32, pub length: f32, pub level: i32, pub curtain: f32 /* rs */ }`, `pub fn rivers(shape: &Shape) -> &[River]`; `Palette` gains nothing new (water, limestone, cascade).

- [ ] **Step 1: Tests:** `three_rivers_at_the_deepest_bays` (3; each angle within 0.05 of a bay's; widths in [8, 14]; lengths in [60, 90]); `a_river_lies_under_the_ground` (on `sloped_shape`, every water cell is at or under the ground minus 1 of its column); `a_river_falls_as_a_curtain_to_the_lake` (on each ray, `Put(Cascade)` at every y from `level` to `LAKE_TOP + 1` at `rs - 1`); `no_water_of_the_pack_touches_air` extended to rivers (both shapes); the dam test extended to the gorges.
- [ ] **Step 2:** `$NATIVE`, fails.
- [ ] **Step 3:** The spec's rivers: centre line samples every block of `r` from `R0 - 2` to `R0 + length`; `level` from the ground at those samples (`Shape::new` reads `ground`); the curtain radius `rs` = the least `Rw` on the ray from `level` to `LAKE_TOP`, minus 1.5; cascade fills the void cells of the river's band between the curtain and the wall for y in `level - 3..=level` and the 2-thick curtain below.
- [ ] **Step 4:** `$NATIVE` green; `$PREVIEW`.
- [ ] **Step 5:** Commit `feat(abyss): three rivers fall as curtains into the Veil`.

### Task 5: `common`: the Bornes, the Vire, the broken Arch; the gates

Build: native only.

**Files:** Create `common/src/traces.rs`. Modify `shape.rs`, `lib.rs`, `chunk.rs`, `examples/preview.rs`.

**Interfaces:** Produces `pub struct Borne { pub x: i32, pub z: i32, pub height: i32 }`, `pub struct Vire { pub start: f32, pub top: i32 }` with `pub fn vire_floor(shape: &Shape, angle: f32) -> Option<i32>`, `pub struct Arch { pub from: [f32; 2], pub to: [f32; 2], pub deck: i32, pub gap: (f32, f32) }`; accessors `bornes(&Shape)`, `vire(&Shape)`, `arch(&Shape)`. `Material` gains `HewnStone`, `PolishedBasalt`, `Basalt`, `Lantern`, `Glyph`, `Chain`; `Palette` gains `hewn_stone`, `polished_basalt`, `basalt`, `lantern`, `glyph`, `chain`.

- [ ] **Step 1: Tests:** `nine_bornes_on_the_ground_off_the_rivers`; `the_vire_goes_down_one_in_five_with_headroom` (for every arc block of the path, a `Put(HewnStone)` floor with 4 `Air` above; floors of neighbouring arc blocks differ by at most 1; it ends under `VEIL_BOTTOM`; posts every 9, lanterns every 27); `the_arch_reaches_the_doigt_and_is_broken` (deck cells at y 50 near both ends, none in the gap; at least 8 chain runs of 30 or more under the gap's edges); `every_changed_cell_is_in_the_region` (a lattice of 2000 cells around the region: none out of it differs from `Keep`); the dam test extended to the Vire; `filling_a_thousand_chunks_takes_under_two_seconds` (ignored; 1000 chunks spread over the region of `test_shape`, release).
- [ ] **Step 2:** `$NATIVE`, fails.
- [ ] **Step 3:** The spec's traces. The Doigt is `needles[0]`; the arch's wall end at `θd ± [0.15, 0.3]`, 12 into the rock.
- [ ] **Step 4:** `$NATIVE` green, and the ignored gate: `$NATIVE -- --ignored filling_a_thousand` under 2 s. `$PREVIEW`.
- [ ] **Step 5:** Commit `feat(abyss): the Bornes, the Vire and the broken Arch`.

### Task 6: The pack: wasm, content, server tests

Build: wasm, the server's test binaries.

**Files:** Modify `data/content/abyss/mod/worldgen/src/lib.rs`, `mod/gameplay/src/lib.rs`, `data/content/abyss/abyss.ron`, `server/tests/abyss_pack.rs`, `data/content/abyss/mod/places.txt`. Create textures `data/graphics/base_textures/blocks/AbyssCascade.png` + `AbyssCascade.anim.ron`, `AbyssGlyph.png`, `AbyssChain.png`; `scripts/abyss_textures.py` if a texture is drawn.

**Interfaces:** Consumes everything above. The worldgen keeps `Shape` and a ground cache: `HashMap<(i32, i32), Box<[i32; 256]>>` keyed by chunk column, bounded to 4096 entries (cleared when full; lookups only, never iterated).

- [ ] **Step 1:** `abyss.ron`: `abyss_cascade` (spec table; texture: Pixel Perfection's `water_flow` strip if it reads as falling water at 16×16 with `tint: Water`, else drawn by `scripts/abyss_textures.py`), `abyss_glyph`, `abyss_chain`. `just check-content` passes.
- [ ] **Step 2:** worldgen: palette of every material, `Shape::new(site, &terrain::surface_height)`, the ground cache, `generate` and `surface` through it. gameplay: `Shape`-free (site and `band` only), titles "The Rim" / "The Hanging Woods" from the new `band`, `LOCATE_Y = 80`.
- [ ] **Step 3:** `server/tests/abyss_pack.rs`: keep every test, numbers updated (`the_shaft_is_open_from_the_sky_to_a_lake_on_rootstone` at the centre column and at a needle-free column; the 4-block liquid test over the new region; `the_site_keeps_350_blocks_from_the_lair`); add `the_lip_has_a_cascade_and_the_vire_a_floor` (the real generator, seed of the tests: a `abyss_cascade` block somewhere on each river ray at y 0, a `hewn_stone` at the Vire's start floor).
- [ ] **Step 4:** `CARGO_BUILD_JOBS=16 taskset -c 0-15 just build-mods abyss`, then `cargo test -p server --test abyss_pack`; then the native gate again with `$NATIVE -- --ignored`.
- [ ] **Step 5:** `places.txt`: centre from `/locate abyss` of seed 42 (it moves with `DRY_REACH`/`KEEP_OUT`); shots `hero`, `apres`, `belvedere`, `vire`, `dessus`, `needles`, as the vision's cameras relative to the centre (positions found with the preview's unrolled wall and slices: the south lip, the Belvédère's tip, the Vire at y 43). `just test-fast`.
- [ ] **Step 6:** Commit `feat(abyss): the pack generates the precipice` (texture credits in the message).

### Task 7: The engine: veils (API 0.3.0, protocol 80), the cloud sea, the white-out

Build: the game.

**Files:** Modify `crates/modapi/wit/modapi.wit`, `crates/modapi/src/lib.rs` (SDK default `veil` = none), `server/src/mods/worldgen.rs` (keep the veil with the well), `shared/src/world/sky_wells.rs` (`pub struct Veil { pub top: i16, pub bottom: i16, pub flock: u16 }`, `SkyWell::veil: Option<Veil>`), `crates/protocol/src/lib.rs` (80), `client/src/world/clouds/mod.rs`; create `client/src/world/clouds/veil.rs`; modify `client/src/camera/underwater.rs` (the white-out), the probe and shaft fixtures (rebuild for 0.3.0), `docs/MODS.md`, `data/content/abyss/mod/worldgen/src/lib.rs` (`veil()` returns `top -40, bottom -90, flock 60`).

**Interfaces:** Produces `client::world::clouds::veil::{VeilSea, veil_sea_mesh(well: &SkyWell, veil: &Veil) -> Mesh, in_veil(wells: &WorldSkyWells, at: Vec3) -> bool}`.

- [ ] **Step 1: Tests:** `server`: `the_join_answer_carries_the_veil` (probe pack exporting a veil; fixture extended); `client` unit: `veil_sea_mesh_covers_the_lowered_cells_only` (a 4×4-cell well, 2 lowered: quads only over those, tops within `top ± 6`, underside at `bottom`), `in_veil_is_true_between_bottom_and_top_over_a_lowered_cell`, `no_veil_draws_no_cloud_sea` (wells without veil: no `VeilSea` entity).
- [ ] **Step 2:** Run them; they fail.
- [ ] **Step 3:** Implement as the spec says; the sea's entity is rebuilt when `WorldSkyWells` changes; `CloudParams` for it: opacity 0.96, `fade_start`/`fade_end` at 0.9/1.0 of the render distance edge. The white-out in `underwater_fog_system`: colour `#e9eef2` linear, 0.5..10.
- [ ] **Step 4:** Tests green; `just test-fast`; one headless look with `e2e::places` (`hero`, `vire`): the sea is there and white.
- [ ] **Step 5:** `just check`. Commit `feat(world): a worldgen can lay a cloud sea over its sky well (protocol 80, mod API 0.3.0)`.

### Task 8: The engine: block ambience, the waterfall sound, flocks

Build: the game.

**Files:** Modify `shared/src/content/files.rs` (block field `ambience: Option<String>`), `docs/CONTENT.md`, the client's chunk meshing (count and centre of ambience blocks per chunk: the module that builds chunk meshes, `client/src/world/rendering/meshing.rs`), `client/src/audio/` (create `ambience.rs`); create `client/src/world/flock.rs`; `scripts/make_waterfall_sound.py` -> `data/sounds/waterfall.ogg` (8 s seamless loop: pink/brown noise, low-passed, slow amplitude swell); `data/content/abyss/abyss.ron` (`ambience: "waterfall"`).

**Interfaces:** Produces `audio::ambience::AmbienceSources` (per chunk: `(sound, count, centre)`), `world::flock::Flock`.

- [ ] **Step 1: Tests:** `a_block_declares_its_ambience` (content parse); `the_four_nearest_sources_within_64_play` (pure fn over sources and a listener: picks and volumes); `a_bird_stays_over_the_veil_in_the_well` (1000 steps of the flock's update from random starts: every bird in a lowered cell, between `top + 20` and `top + 110`).
- [ ] **Step 2:** Fail; implement; pass.
- [ ] **Step 3:** `just test-fast`; headless look (`hero`) with birds; `just check`. Commit `feat(world): looping block ambience, a waterfall sound, and flocks over veils`.

### Task 9: The game, looked at; tuning; docs

Build: the game, release (`just play` profile for the pictures).

- [ ] **Step 1:** `UI_SNAPSHOTS=1 RUSTCRAFT_PLACES=$PWD/data/content/abyss/mod/places.txt cargo test -p client e2e::places -- --ignored` (headless). Put each picture beside the vision's render of the same view.
- [ ] **Step 2:** Tune within the spec's ranges only where a picture shows a defect (colours of beds, density of moss and lianas, the sea's tops); every change rerun through `$NATIVE`.
- [ ] **Step 3:** Docs: `docs/design/abyss-act1.md` says the Rim is superseded by this spec; `docs/MODS.md` (veils, API 0.3.0), `docs/CONTENT.md` (`ambience`), `docs/ressources.txt` (textures).
- [ ] **Step 4:** `just check`. Commit `docs(abyss): the precipice, looked at in the game`.
