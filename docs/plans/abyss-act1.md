# The Abyss, Act I (worldgen of the Rim and the Hanging Woods) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The Abyss pack generates a shaft 400 blocks across from the land down to y -256, the Rim and the Hanging Woods, lit by the sky to its bottom, with the game compiled once.

**Architecture:** The shape is a pure function in the pack's plain library `common` (`data/content/abyss/mod/common`), tested and drawn to PNG natively; `worldgen.wasm` and `gameplay.wasm` are thin wrappers around it. The engine changes once, in Task 7: mod API 0.2.0 (`terrain::reserved`, the `worldgen` export `surface`), sky wells sent to the client for its light prior, a world floor per world. The old test pack moves to a fixture and stays the worked example of `docs/MODS.md`.

**Tech Stack:** Rust; Bevy (engine); wasmtime and the component model (`crates/modapi`, `wasm32-wasip2`); RON content.

**Spec:** `docs/design/abyss-act1.md`. Read it first: its tables hold the numbers of the shape.

## Global Constraints

- Worktree `/home/user/Code/rustcraft/feat-abyss-mod`, branch `feat/abyss-mod`. No push. No `Co-Authored-By` trailer. Repository text in English.
- Compile budget: the game (`shared`, `server`, `client`) is rebuilt in **Task 7 only**. Tasks 2, 4, 5, 6 touch only `data/content/abyss/mod/common` (native tests, seconds). Tasks 1, 3, 8 build wasm and one server test binary. A task that finds it needs an engine edit outside Task 7 stops and reports.
- Heavy commands are prefixed `CARGO_BUILD_JOBS=16 taskset -c 0-15` and run in the background; never kill another process; never wait with `sleep` or `pgrep` loops.
- `$NATIVE` below stands for `CARGO_TARGET_DIR=target/mods/abyss cargo test --manifest-path data/content/abyss/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release`.
- `$PREVIEW` stands for `CARGO_TARGET_DIR=target/mods/abyss cargo run --manifest-path data/content/abyss/mod/Cargo.toml -p common --example preview --target x86_64-unknown-linux-gnu --release`.
- Before a commit: Tasks 2, 4, 5, 6 run `$NATIVE`, then (from Task 3 on) `just build-mods abyss` and `cargo test -p server --test abyss_pack`; Tasks 1, 3, 7, 8, 9 run `just test-fast`. `just check` runs twice in all: at the end of Task 7 and of Task 9. (The pack's sources are outside the root workspace: `just test-fast` after a `common`-only change reruns unchanged binaries.)
- The game is run by agents only through `scripts/headless.sh` or the e2e harness, and only in Task 9.
- `PROTOCOL_ID` 65 -> 66 (Task 7). `FORMAT_VERSION` stays 8. Mod API `rustcraft:modapi@0.1.0` -> `0.2.0` (Task 7).
- Shape constants (in `common`, exact): `TIER_HEIGHT = 6`, `TIER_WIDTH = 4`, `LIP_RADIUS = 152`, `MOUTH_MAX = 232`, `VOID_RADIUS = 90`, `REACH = 320`, `FLOOR_Y = -256`, `LAKE_TOP = -252`, `GALLERY_TOP = -72`, `REGION_TOP = 255`, `WAVER = 12.0`, `LIQUID_MARGIN = 4`, `LEDGE_TOPS = [-24, -64, -104, -144, -184, -224]`, `BRIDGE_RADIUS = 108`; site: `ATTEMPTS = 200`, `NEAREST = 800`, `FARTHEST = 1100`, `DRY_REACH = 216`, `KEEP_OUT = 264` (Euclidean, in x and z, to the nearest point of a reserved box). The shaft's region is `x, z ± 236` (`MOUTH_MAX + LIQUID_MARGIN`).
- Radii are compared on whole blocks from the centre column: `dx * dx + dz * dz < R * R`. The waver reads the world angle `atan2(dz, dx)`; ramps, waterfalls and ledges are placed from `Site::turn`.
- `common` stays a plain library with no dependency. A worldgen is pure: no `HashMap` iteration, no clock, no randomness but hashes of the seed and the position (`mix`, SplitMix64, as the old `common`).
- Textures follow CLAUDE.md (Pixel Perfection first, credit in `docs/ressources.txt` and in the commit message).

## Review Focus

- Land lower than the tiers (a site on a slope, surface 64 on one side): no turf, limestone or step may float in the air; the Rim only faces what the engine made (`Cell::Face`). Pinned in Task 2 (`a_face_never_fills_the_air`).
- A cell changed outside the declared regions is silently never generated: the hole would have slabs of untouched bedrock. Pinned in Task 5 (`every_changed_cell_is_in_a_region`), rerun in Task 6.
- A liquid left beside the carved air pours into the shaft the first time a player places a block near it. Pinned in Task 2 (dam, native) and Task 3 (real generator, the engine's liquids only, `no_liquid_of_the_engine_stands_within_four_blocks_of_the_air`).
- A slow `generate` or `surface` disables the whole pack (100 ms a chunk, 1000 ms at load) and the world has no Abyss, with one line in the operators' chat. The gate is native, with a margin of 5 under the limits: Task 6 (`filling_a_thousand_chunks_takes_under_two_seconds`, ignored, run by hand in Tasks 6 and 8). The server test `the_pack_is_not_disabled_after_300_chunks` (Tasks 3 and 8) is a smoke test.
- The first player of a fresh server joins before the worldgen mods are loaded and gets no sky wells: a dark shaft for them only. Fixed and pinned in Task 7 (probe pack, `the_first_join_answer_carries_the_sky_wells`), checked for the pack in Task 8 (`the_first_player_to_join_is_sent_the_sky_well`).
- A gameplay mod that reads another ground than its worldgen (the seed or the lair unknown at `init`) sends `/locate abyss` away from the hole. Fixed in Task 7 (`a_gameplay_mod_reads_the_ground_of_the_world_from_its_init`), pinned for the pack in Tasks 3 and 8 (`locate_abyss_points_at_the_middle_of_the_carved_shaft`).

---

### Task 1: The test shaft becomes the fixture pack `shaft`

Build: wasm (cold `target/mods/shaft`) and one server test binary. No game rebuild.

**Files:**
- Move: `data/content/abyss/` -> `server/tests/fixtures/packs/shaft/` (`abyss.ron` -> `shaft.ron`; `mod/Cargo.toml`: `rustcraft-modapi = { path = "../../../../../../crates/modapi" }`, as the probe's)
- Move: `server/tests/abyss_pack.rs` -> `server/tests/shaft_pack.rs`
- Create: `server/tests/pack_harness/mod.rs`
- Modify: `scripts/check.sh:67-70`, `docs/MODS.md`, `CLAUDE.md` (the Mods paragraph), `docs/ressources.txt:71`

**Interfaces:**
- Produces (in `pack_harness`, whose first line is `#![allow(dead_code)]`: each test binary uses a part of it): every helper of the old test file that is not the body of a test, moved with its body unchanged but for the parameters named here. `pub fn source_content() -> PathBuf`; `pub fn game_folder(source: &Path, pack: &str) -> (tempfile::TempDir, GameFolderPaths)` (copies `rustcraft/*.ron` as today, and the `.ron` and the two `.wasm` of `source` into `content/<pack>`); `pub struct TestClient` with all its methods (`join`, `send`, `pump`, `wait_for`, `wait_for_chat`, `ask`, `wait_for_world`, `input`, `right_click`, `exit` and the others) and its fields `pub`; `pub fn start_server(paths: &GameFolderPaths, seed: u32)`, `pub fn generator(paths: &GameFolderPaths, seed: u32) -> WorldGenerator`, `pub fn locate(paths: &GameFolderPaths, seed: u32, place: &str) -> IVec3` (the old `locate_abyss`), `pub fn put_player`, `pub fn join_at`, `pub fn block_at`, `pub fn named`, `pub fn block_of`, `pub fn camera`, `pub fn reload_gameplay`, `pub fn wait_for_reload`, `pub fn abyss_and_world` (renamed `pack_and_world`), each taking the seed where the old constant `SEED` was read; the world name `WORLD` and `CLIENT_ID` stay constants of the harness. What only the shaft's tests mean (`shaft_cells`, `in_shaft`, `disc`, `titles_for`, `count_after`, `take_moths`) stays in `shaft_pack.rs`, with `const SEED: u32 = 7;`.

- [ ] **Step 1:** `git mv` the pack and the test file; rename `abyss.ron`; fix the path of `rustcraft-modapi`. Content names, the command `/abyss` and the place `abyss` stay as they are.
- [ ] **Step 2:** Move the harness to `server/tests/pack_harness/mod.rs` (`mod pack_harness;` in `shaft_pack.rs`). `shaft_pack.rs` calls `game_folder(&fixtures.join("shaft"), "abyss")`, with `fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs")`: the temporary pack folder keeps the name `abyss`, so the lines `Mod abyss ...` the tests wait for do not change.
- [ ] **Step 3:** `scripts/check.sh`: the native test of `common` runs for `server/tests/fixtures/packs/shaft/mod/Cargo.toml` (the line for `data/content/abyss` comes back in Task 2).
- [ ] **Step 4:** Docs. `docs/MODS.md`: every path `data/content/abyss/` of a quoted source becomes `server/tests/fixtures/packs/shaft/`, `abyss.ron` there becomes `shaft.ron`, and the introduction says the shaft pack is the first Abyss kept as the worked example and that the game's pack is `data/content/abyss/`; the commands `just build-mods abyss` stay. `CLAUDE.md`: name `shaft_pack.rs` beside `abyss_pack.rs`. `docs/ressources.txt`: the path of the pack.
- [ ] **Step 5: Verify**

Run: `CARGO_BUILD_JOBS=16 taskset -c 0-15 just build-mods shaft`, then `CARGO_TARGET_DIR=target/mods cargo test --manifest-path server/tests/fixtures/packs/shaft/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release` (5 passed), then `CARGO_BUILD_JOBS=16 taskset -c 0-15 cargo test -p server --test shaft_pack`.
Expected: 9 passed. `grep -rn "data/content/abyss" docs/MODS.md` shows only the lines about the game's pack.

- [ ] **Step 6:** `just test-fast`. The tests read every pack of `data/content/`, so the goldens that showed the old pack's blocks (inventory, item browser, chest, furnace and the like, as commit a19fc212 rewrote them) differ: rewrite those that differ only by the removed blocks with `UPDATE_GOLDEN=1` on their tests, and look at them. Then commit: `refactor(mods): the test shaft becomes the fixture pack shaft`.

### Task 2: `common`: the site, the bare shaft, the picture tool

Build: native only.

**Files:**
- Create: `data/content/abyss/mod/Cargo.toml` (as the shaft's, members `["common"]` for now, the same profiles), `data/content/abyss/mod/common/Cargo.toml`, `data/content/abyss/mod/common/src/lib.rs`, `data/content/abyss/mod/common/src/site.rs`, `data/content/abyss/mod/common/src/rim.rs`, `data/content/abyss/mod/common/src/woods.rs`, `data/content/abyss/mod/common/src/chunk.rs`, `data/content/abyss/mod/common/examples/preview.rs`
- Modify: `scripts/check.sh` (add the native test of `data/content/abyss/mod/Cargo.toml` beside the shaft's)

**Interfaces:**
- Produces (all re-exported from `lib.rs`; `Site`, `Cell`, `Material`, `Band`, `Palette` derive `Clone, Copy, Debug, PartialEq`):

```rust
pub struct Site { pub x: i32, pub z: i32, pub phases: [f32; 2], pub turn: f32 }
pub type Box3 = ([i32; 3], [i32; 3]); // min and max, both included
pub fn site(seed: u64, surface: impl Fn(i32, i32) -> i32, sea_level: i32, reserved: &[Box3]) -> Site;
pub fn regions(site: &Site) -> [Box3; 2];
pub enum Band { Rim, HangingWoods }
pub fn band(site: &Site, x: i32, y: i32, z: i32) -> Option<Band>;
pub enum Material { Limestone, Turf, Rootstone, Root, Leaves, Liana, HangingRoots, Amber, Water }
pub enum Cell {
    Keep,           // out of the shaft: what the engine made
    Dam,            // what the engine made, but limestone where it made a liquid
    Air,
    Face(Material), // over what the engine made, air excepted, which stays air (liquids are replaced)
    Put(Material),  // whatever the engine made
}
pub fn rim_radius(y: i32) -> i32;                           // y >= 0
pub fn wall_radius(site: &Site, y: i32, angle: f32) -> f32; // y < 0
pub struct Column<'a> { /* the site, dx, dz, r², the angle: worked out once per column */ }
pub fn column(site: &Site, x: i32, z: i32) -> Column<'_>;
impl Column<'_> {
    pub fn cell(&self, y: i32) -> Cell;
    /// The highest cell at or under `engine_surface` that hides the sky (not `Air`, and no
    /// `Water`, `Leaves`, `Liana` or `HangingRoots`, faced or put), when it is lower than
    /// `engine_surface`.
    pub fn surface(&self, engine_surface: i32) -> Option<i32>;
}
pub fn cell(site: &Site, x: i32, y: i32, z: i32) -> Cell; // column(site, x, z).cell(y)
pub struct Palette { pub air: u16, pub water: u16, pub lava: u16, pub limestone: u16, pub turf: u16,
    pub rootstone: u16, pub root: u16, pub leaves: u16, pub liana: u16, pub hanging_roots: u16, pub amber: u16 }
/// Changes the 4096 cells of the chunk `chunk` (in chunks), indexed `(x * 16 + y) * 16 + z`;
/// returns whether any changed.
pub fn fill_chunk(site: &Site, chunk: [i32; 3], cells: &mut [u16; 4096], palette: &Palette) -> bool;
```

- [ ] **Step 1: Write the failing tests** (in the modules' `#[cfg(test)]`; `TEST` and `PALETTE` in `lib.rs` under `#[cfg(test)]`, shared by the later tasks)

```rust
/// Centred on the origin, its +x axis 62.5 degrees from ramp 0: clear of every ramp (45 k),
/// waterfall (22.5 + 90 k) and ledge (40 m) by 17.5 degrees or more.
pub const TEST: Site = Site { x: 0, z: 0, phases: [0.0, 0.0], turn: -1.0908 };
pub const PALETTE: Palette = Palette { air: 0xFFFF, water: 1, lava: 2, limestone: 3, turf: 4,
    rootstone: 5, root: 6, leaves: 7, liana: 8, hanging_roots: 9, amber: 10 };
fn at(dx: i32, y: i32) -> Cell { cell(&TEST, dx, y, 0) }

#[test]
fn the_rim_steps_back_four_blocks_every_six() {
    use {Cell::*, Material::*};
    assert_eq!((rim_radius(0), rim_radius(5), rim_radius(6), rim_radius(66), rim_radius(71)), (156, 156, 160, 200, 200));
    assert_eq!((rim_radius(72), rim_radius(114), rim_radius(250)), (204, 232, 232));
    assert_eq!([at(199, 70), at(200, 70), at(200, 71), at(200, 72)], [Air, Face(Limestone), Face(Turf), Air]);
    assert_eq!([at(201, 70), at(203, 70), at(204, 70)], [Dam, Dam, Keep]);
    assert_eq!([at(155, 0), at(156, 0), at(155, -1), at(0, -1)], [Air, Face(Limestone), Face(Turf), Air]);
    // the Rim's rule wins over the wall's skin at y -1; the lip's air is dammed 4 blocks down too
    assert_eq!([at(157, -2), at(159, -4), at(160, -2), at(157, -5)], [Dam, Dam, Keep, Keep]);
    assert_eq!([at(231, 200), at(236, 200), at(0, 255), at(0, 256)], [Air, Keep, Air, Keep]);
}

#[test]
fn the_wall_of_the_woods_narrows_and_wavers_under_four_blocks_of_rootstone() {
    use {Cell::*, Material::*};
    assert!((wall_radius(&TEST, -128, 0.0) - 146.21).abs() < 0.05);
    assert!((wall_radius(&TEST, -256, 0.0) - 131.77).abs() < 0.05);
    assert!((wall_radius(&TEST, -1, 0.0) - 152.0).abs() < 0.6); // the waver grows from the lip
    assert_eq!([at(0, -128), at(146, -128), at(147, -128), at(149, -128), at(152, -128)],
        [Air, Air, Face(Rootstone), Face(Rootstone), Keep]);
}

#[test]
fn the_bottom_is_a_lake_four_deep_on_rootstone() {
    use {Cell::*, Material::*};
    assert_eq!([at(0, -251), at(0, -252), at(0, -255), at(0, -256), at(0, -257)],
        [Air, Put(Water), Put(Water), Put(Rootstone), Keep]);
    assert_eq!([at(131, -254), at(133, -254)], [Put(Water), Face(Rootstone)]);
}

#[test]
fn the_bands_and_the_regions() {
    let b = |x, y| band(&TEST, x, y, 0);
    assert_eq!([b(0, 10), b(231, 10), b(233, 10), b(300, 10)], [Some(Band::Rim), Some(Band::Rim), None, None]);
    assert_eq!([b(0, -1), b(300, -100), b(321, -100), b(0, -257)], [Some(Band::HangingWoods), Some(Band::HangingWoods), None, None]);
    assert_eq!(regions(&TEST), [([-236, -256, -236], [236, 255, 236]), ([-320, -256, -320], [320, -72, 320])]);
}

#[test]
fn the_surface_of_a_column_is_where_the_sky_stops() {
    let s = |dx, engine| column(&TEST, dx, 0).surface(engine);
    assert_eq!([s(0, 70), s(199, 76), s(204, 70), s(240, 70)], [Some(-256), Some(65), None, None]);
}

#[test]
fn a_chunk_is_carved_faced_and_dammed() {
    // the chunk of x 192..=207, y 64..=79, z 0..=15
    let fill = |engine: u16| { let mut c = [engine; 4096]; let changed = fill_chunk(&TEST, [12, 4, 0], &mut c, &PALETTE); (c, changed) };
    let i = |x: usize, y: usize| ((x - 192) * 16 + (y - 64)) * 16;
    let (stone, changed) = fill(42);
    assert!(changed);
    assert_eq!([stone[i(199, 70)], stone[i(200, 70)], stone[i(200, 71)], stone[i(201, 70)], stone[i(204, 70)]], [0xFFFF, 3, 4, 42, 42]);
    for liquid in [PALETTE.water, PALETTE.lava] {
        let (wet, _) = fill(liquid);
        assert_eq!([wet[i(201, 70)], wet[i(203, 70)], wet[i(204, 70)]], [3, 3, liquid]);
    }
}

#[test]
fn a_face_never_fills_the_air() {
    let mut c = [0xFFFF; 4096];
    assert!(!fill_chunk(&TEST, [12, 4, 0], &mut c, &PALETTE));
    assert!(!fill_chunk(&TEST, [100, 0, 100], &mut [42; 4096], &PALETTE));
}

#[test]
fn the_site_is_800_to_1100_blocks_out_dry_and_away_from_what_is_reserved() {
    let flat = |_: i32, _: i32| 70;
    for seed in 0..200 {
        let s = site(seed, flat, 62, &[]);
        assert_eq!((s.x, s.z), candidate(seed, 0));
        let d = f64::from(s.x * s.x + s.z * s.z).sqrt();
        assert!((799.0..=1101.0).contains(&d), "{seed}: {d}");
    }
    assert_eq!(site(7, flat, 62, &[]), site(7, flat, 62, &[]));
    // a candidate with water within 216 blocks, or a reserved box within 264, is passed over
    let (x0, z0) = candidate(3, 0);
    let wet = |x: i32, z: i32| if (x - x0).abs() <= 216 && (z - z0).abs() <= 216 { 61 } else { 70 };
    let s = site(3, wet, 62, &[]);
    assert_ne!((s.x, s.z), (x0, z0));
    let lair = ([x0 + 200, -66, z0 - 36], [x0 + 272, -36, z0 + 36]);
    let s = site(3, flat, 62, &[lair]);
    assert_ne!((s.x, s.z), (x0, z0));
    // a surface at the sea level holds no water
    assert_eq!({ let s = site(3, |_, _| 62, 62, &[]); (s.x, s.z) }, (x0, z0));
}
```

- [ ] **Step 2:** Run `$NATIVE`. Expected: does not compile (`cell` not found).
- [ ] **Step 3: Implement.** `site.rs`: `fn candidate(seed: u64, i: u64) -> (i32, i32)` from `mix(seed ^ mix(i))` (angle from the low 16 bits, distance `800 + (hash >> 16) % 301`); wetness on the 9 by 9 grid 54 apart, the points farther than 216 left out; keep-out is the Euclidean distance, in x and z, from the candidate to the nearest point of the box (`hypot(max(0, |dx| - half), ..)`), under 264; `phases` and `turn` from `mix(seed ^ mix(ATTEMPTS + n))`, each in `[0, TAU)`. `rim.rs`: the tiers; a cell that is not air is `Face(Turf)` when the cell above it is air and `y >= -1` (at y -1 this rule is asked before the wall's skin), else `Face(Limestone)` when `r < R(y) + 1`, else `Dam` when `r < R(y) + 4`, else `Keep`. `woods.rs`: the wall (`Face(Rootstone)` for `wall <= r < wall + 4`), then `Dam` for `y >= -4 && r < 160` (the engine's liquids within 4 blocks of the lip's air), the floor and the lake. `regions`: the shaft's box is `± 236`, which holds the `Dam` ring of the highest tiers. `chunk.rs`: `fill_chunk` builds the 256 columns once, skips a chunk out of both regions, and maps `Dam` to `palette.limestone` only over `palette.water` or `palette.lava`.
- [ ] **Step 4:** Run `$NATIVE`. Expected: 8 passed.
- [ ] **Step 5: The picture tool.** `examples/preview.rs` (an example, not a test: it asserts nothing) writes to `$ABYSS_PREVIEW` (default `target/mods/abyss/preview/`), for the site `Site { x: 0, z: 0, phases: [1.0, 2.0], turn: 0.3 }` and a flat engine surface of 76: top-down slices 660 by 660 at y 71, 36, 0, -24, -64, -105, -150, -224, -254 (`slice_y<y>.png`), and vertical sections 660 wide by 340 high (y 80 down to -259) through the centre along the turn angles 0, 22.5 and 60 degrees (`section_<deg>.png`). One colour per `Cell` variant and material; `Keep` and `Dam` drawn as rock under the engine surface. The PNG encoder is in the example's file, with no crate: stored (uncompressed) deflate blocks, CRC-32 and Adler-32 by hand. (`cargo build` for wasm and the clippy of `scripts/check.sh` build no example.)

Run: `$PREVIEW`, then Read `slice_y71.png` and `section_0.png`.
Expected: a disc 400 across ringed by tiers; a section with 12 steps on each side, straight walls wavering under y 0, a flat bottom with a blue band.

- [ ] **Step 6:** Commit: `feat(abyss): the site and the bare shaft of the Abyss, with a native picture tool`.

### Task 3: The pack: `worldgen.wasm`, `gameplay.wasm`, `abyss.ron`, the first server tests

Build: wasm and one server test binary. No game rebuild: after this task `just play` shows a raw hole (dark under y -128 or so, deadly under y -114, until Task 7).

**Files:**
- Create: `data/content/abyss/abyss.ron`, `data/content/abyss/mod/worldgen/{Cargo.toml,src/lib.rs}`, `data/content/abyss/mod/gameplay/{Cargo.toml,src/lib.rs}`, `server/tests/abyss_pack.rs`
- Modify: `data/content/abyss/mod/Cargo.toml` (members `["common", "gameplay", "worldgen"]`, the workspace dependencies of the shaft's)

**Interfaces:**
- Consumes: Task 2's `site`, `regions`, `fill_chunk`, `Palette`, `band`; Task 1's `pack_harness`.
- Produces: the blocks `abyss_rootstone`, `abyss_root`, `abyss_hanging_leaves`, `abyss_liana`, `abyss_hanging_roots`, `abyss_amber` (all six now, so that the palette never changes; provisional looks: each `faces: (all: ..)` of an existing texture, `AbyssSlate`, `JungleLeaves`, `CaveVine`, `Limestone`); the place `abyss` of `/locate`, answered `(site.x, 72, site.z)`, the site being the worldgen's; the titles `The Rim` and `The Hanging Woods`.

- [ ] **Step 1: Write the failing tests** in `server/tests/abyss_pack.rs` (`const SEED: u32 = 7;`; `game_folder(&source_content().join("abyss"), "abyss")`; `at(d)` is `centre + d` with `centre = locate(&paths, SEED, "abyss").with_y(0)`; `engine` is `WorldGenerator` of the same seed and settings without mods)

```rust
#[test]
fn locate_abyss_points_at_a_mouth_800_to_1100_blocks_out() {
    let top = locate(&paths, SEED, "abyss");
    assert_eq!(top.y, 72);
    let d = top.xz().as_vec2().length();
    assert!((799.0..=1101.0).contains(&d), "{d}");
}

#[test]
fn the_shaft_is_open_from_the_sky_to_a_lake_on_rootstone() {
    for y in [200, 60, 0, -64, -128, -251] { assert_eq!(block_at(&generator, at(IVec3::new(0, y, 0))), None, "{y}"); }
    assert_eq!(block_at(&generator, at(IVec3::new(0, -253, 0))), Some(named("water")));
    assert_eq!(block_at(&generator, at(IVec3::new(0, -256, 0))), Some(named("abyss_rootstone")));
    assert_eq!(block_at(&generator, at(IVec3::new(0, -257, 0))), Some(BlockId::Bedrock));
    assert_eq!(block_at(&generator, at(IVec3::new(340, -100, 0))), Some(BlockId::Bedrock));
}

#[test]
fn two_generations_of_the_seed_make_the_same_chunks() { /* 8 chunks around at((150, -8, 0)), two generators, equal cells */ }

#[test]
fn locate_abyss_points_at_the_middle_of_the_carved_shaft() {
    // the lake is round about the centre: water at at((±125, -254, 0)) and at((0, -254, ±125)),
    // none at at((±156, -254, 0)) and at((0, -254, ±156))
}

#[test]
fn no_liquid_of_the_engine_stands_within_four_blocks_of_the_air() {
    // the chunks meeting 140 <= r <= 240, y -64..=79, on the 8 compass directions from the centre,
    // from `generator` and from `engine`. A cell that holds water or lava in both (the pack's own
    // water is not the engine's) has, within 4 cells along x, y and z, no cell that is air in the
    // pack's chunk and was not in the engine's.
}

#[test]
fn the_pack_is_not_disabled_after_300_chunks() {
    // a smoke test, the gate is Task 6's native timing: the 300 chunks of x -5..5 by z -5..5 (10 by 10,
    // in chunks, from the centre's) at y -16, -8 and 3, generated;
    // then `mods.take_notices()` holds no line starting with "Mod abyss disabled"
}
```

- [ ] **Step 2:** Run `cargo test -p server --test abyss_pack`. Expected: FAIL, `gameplay.wasm is not built: run just build-mods`.
- [ ] **Step 3: Implement.** `worldgen/src/lib.rs`: `init` works out the site (`common::site(terrain::seed(), terrain::surface_height, terrain::sea_level(), &[])`, the reserved boxes come in Task 8), the palette from `block(..)` (`grass` for turf), and returns the two regions; `generate` calls `common::fill_chunk`. `gameplay/src/lib.rs`: `reg.locate_place("abyss")`, `reg.every(20)`; the site is worked out at the first `tick` or `locate`, as the old pack's, because until Task 7 a gameplay's `init` reads the ground of seed 0 (`server/src/init.rs:270`, `runtime.rs:207`); it moves to `init` in Task 8. `tick` shows `The Rim` / `The Hanging Woods` (`client::show_title(player, title, "")`) to a player whose block is in a band it was not shown yet; state `Vec<(PlayerId, u8)>` saved with `state`, and a state that does not decode (the old pack's) is the default. `abyss.ron`: `abyss_rootstone` `like: "stone"`; `abyss_root` `break: 20, tools: [Axe]`; `abyss_hanging_leaves` `like: "jungle_leaves"`, `drops: []`, `tint: None`; `abyss_liana` and `abyss_hanging_roots` `like: "cave_vine"`; `abyss_amber` `like: "stone"`, `light: 12`; names in `en` and `fr`, drops of themselves where not said.
- [ ] **Step 4:** Run `CARGO_BUILD_JOBS=16 taskset -c 0-15 just build-mods abyss && just check-content && CARGO_BUILD_JOBS=16 taskset -c 0-15 cargo test -p server --test abyss_pack`. Expected: 6 passed.
- [ ] **Step 5:** `just test-fast` (goldens of the inventory or the item browser that differ only by the six new blocks are rewritten with `UPDATE_GOLDEN=1` on those tests, and looked at), then commit: `feat(abyss): the pack carves the bare shaft, and /locate abyss finds it`.

### Task 4: `common`: the ramps and the waterfalls of the Rim

Build: native only.

**Files:**
- Modify: `data/content/abyss/mod/common/src/rim.rs`, `data/content/abyss/mod/common/src/woods.rs` (the fall under the lip), `data/content/abyss/mod/common/examples/preview.rs` (a slice zoomed 4 times on ramp 0 and on waterfall 0)

**Interfaces:**
- Produces: `pub fn ramp_angle(site: &Site, k: usize) -> f32` (k in 0..8: `turn + k * TAU / 8`), `pub fn fall_angle(site: &Site, k: usize) -> f32` (k in 0..4: `turn + TAU / 16 + k * TAU / 4`). Flight cells are `Face(Limestone)`; the water of the Rim (y >= 0) is `Face(Water)`, a source only where the engine made ground, so that none floats over land lower than a tier; the column under the lip is `Put(Water)`. `fill_chunk` writes `Face(Water)` as `palette.water` over anything but air.

- [ ] **Step 1: Write the failing tests** (helper `solid(cell, y)`: `Keep`, `Dam`, `Face(_)` are solid at `y <= 76`, the flat land of the tests, and air above; water, faced or put, and `Air` are not solid; "water" below is `Face(Water)` or `Put(Water)`)

```rust
#[test]
fn each_ramp_is_walked_down_and_up_between_the_land_and_the_lip() {
    // For k in 0..8: breadth-first over the standable cells (solid, two cells of air above) within
    // 14 blocks of the ray of ramp_angle(&TEST, k), 150 <= r <= 212. A step goes to one of the 4
    // neighbours, up 1 at most. From a cell standing on y 71 (the tread of the mouth) the search
    // reaches a cell standing on y -1; and from that one, a cell standing on y 71.
}

#[test]
fn a_flight_is_six_steps_two_wide_along_its_riser() {
    // within 8 blocks of the ray of ramp 0, 154 <= r < 156: the Face(Limestone) cells at y 0..=5
    // number 2 * (1 + 2 + 3 + 4 + 5 + 6) = 42, give or take 6 for the rounding of the arc
}

#[test]
fn four_waterfalls_fall_from_the_mouth_to_the_lake_each_cell_on_water_or_on_a_block() {
    // For k in 0..4, the water cells within 6 blocks of the ray of fall_angle(&TEST, k), y >= -251:
    //   - there is one at every height from 70 down to -251;
    //   - they are joined by their faces, from one at y >= 66 to one at y == -251;
    //   - the cell under each is water or solid, never Air;
    //   - none has r < VOID_RADIUS; those at y >= 0 are Face(Water), those under are Put(Water).
    // And no water cell above y -252 lies farther than 6 blocks from all four rays.
}

// added to Task 2's `a_face_never_fills_the_air`: the chunk of all air that holds the cell at r 190,
// y 60 on the ray of fall_angle(&TEST, 0), and the one that holds r 190, y 60 on the ray of ramp 0,
// are left unchanged (`fill_chunk` returns false): no water and no step over land lower than the tiers
```

- [ ] **Step 2:** Run `$NATIVE`. Expected: the 3 new tests FAIL.
- [ ] **Step 3: Implement.** Flight of tier `i` (from the tread at y `6i - 1` to the tread at `6i + 5`): the radial band `[R_i - 2, R_i)` with `R_i = rim_radius(6 * i)`; step `j` in `0..6` fills y `6i..=6i + j` at the arc offset `s = j + 1` blocks from the ray (`-s` for odd `i`), the arc measured at the cell's own radius. Waterfall: on each tread a groove of sources one block wide across the tread (in place of its turf), a column of sources against each riser, joined, all `Face(Water)`; under the lip a column at r 151, `Put(Water)` through air and rock alike, down to the lake.
- [ ] **Step 4:** Run `$NATIVE` (11 passed), then `$PREVIEW` and Read the two zoomed slices and `section_0.png` (ramp 0 lies in it).
- [ ] **Step 5:** `just build-mods abyss && cargo test -p server --test abyss_pack` (6 passed), then commit: `feat(abyss): eight ramps and four waterfalls down the Rim`.

### Task 5: `common`: the ledges, the root bridges and the galleries of the Hanging Woods

Build: native only.

**Files:**
- Create: `data/content/abyss/mod/common/src/ledges.rs`, `data/content/abyss/mod/common/src/galleries.rs`
- Modify: `data/content/abyss/mod/common/src/woods.rs`, `data/content/abyss/mod/common/src/lib.rs`, `data/content/abyss/mod/common/examples/preview.rs`, `data/content/abyss/mod/common/src/rim.rs` (Task 4's waterfall test)

**Interfaces:**
- Produces:

```rust
pub struct Ledge { pub level: usize, pub top: i32, pub angle: f32, pub reach: i32, pub half_width: i32 }
/// The 18 ledges, by level then around: `angle = turn + level * 40° + j * 120°`.
pub fn ledges(site: &Site) -> Vec<Ledge>;
pub struct Gallery { pub ledge: usize, pub end: [i32; 3] } // the centre of the floor of its chamber
/// The 12 galleries, one behind each ledge of the levels 2 to 5.
pub fn galleries(site: &Site) -> Vec<Gallery>;
```
Ledges, bridges and the skin of the galleries are `Put(Rootstone)` / `Put(Root)` (bridges) / `Face(Rootstone)` (2 blocks around a gallery's air); a waterfall that meets a ledge ends there in a basin of sources one deep, rimmed by rootstone, which Task 4's waterfall test is changed to allow (Step 1). From `turn`, the falls at 112.5 and 202.5 degrees are 7.5 and 2.5 degrees from the ledges at 120 and 200, for every seed: two falls always end on a ledge.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn eighteen_ledges_on_six_levels_reach_40_to_60_blocks_into_the_shaft() {
    let all = ledges(&TEST);
    assert_eq!(all.len(), 18);
    for (n, ledge) in all.iter().enumerate() {
        assert_eq!((ledge.level, ledge.top), (n / 3, LEDGE_TOPS[n / 3]));
        assert!((40..=60).contains(&ledge.reach) && (24..=32).contains(&ledge.half_width));
        // its tip leaves the middle empty and reaches the bridge: with `wall` the smallest wall_radius
        // at `top` across its width, wall - reach >= 90.0 and wall - reach <= 106.0
        // along its ray: Put(Rootstone) at `top` from the wall to wall - reach + 1, Air beyond and above
        // (two cells of air over every cell of its top), nothing of it under top - 7
    }
    assert!((all[3].angle - all[0].angle - 40f32.to_radians()).abs() < 1e-4);
    assert!((all[1].angle - all[0].angle - 120f32.to_radians()).abs() < 1e-4);
}

#[test]
fn the_middle_of_the_shaft_stays_empty() {
    // every cell with dx² + dz² < 90², y in -251..=-1 (dx, dz step 3, every y): Air
}

#[test]
fn a_root_bridge_joins_two_ledges_of_each_level() {
    // For each level: breadth-first over standable cells (as Task 4, up or down 1), at 100 <= r <= 116,
    // from the top of the ledge 3 * level to the top of the ledge 3 * level + 1; every cell stood on
    // on the way that is not rootstone is Put(Root), within 6 blocks under the level's top.
}

#[test]
fn twelve_galleries_run_from_the_back_of_the_lower_ledges_to_a_chamber() {
    let all = galleries(&TEST);
    assert_eq!(all.iter().map(|g| g.ledge).collect::<Vec<_>>(), (6..18).collect::<Vec<_>>());
    for gallery in &all {
        let r = f64::from(gallery.end[0].pow(2) + gallery.end[2].pow(2)).sqrt();
        // the chamber, of radius 9 under 2 blocks of skin, stays in the box of ± 320
        assert!(r >= 280.0 && gallery.end[0].abs().max(gallery.end[2].abs()) <= 309);
        assert_eq!(gallery.end[1], ledges(&TEST)[gallery.ledge].top);
        // breadth-first over standable cells from the ledge's top reaches the cell above `end`
        // every Air cell of it with r > 170 has y <= GALLERY_TOP
    }
}

#[test]
fn every_changed_cell_is_in_a_region() {
    // columns dx, dz in -335..=335 step 5, every y in -262..=262: a cell that is not Keep lies in
    // one of regions(&TEST)
}

// Task 4's `four_waterfalls_fall_...` changes with the spec (a fall ends in the lake or in a basin on
// the first ledge under it): the water of fall k is joined by its faces from a cell at y >= 66 down
// to a cell at y -251, or down to a basin, Put(Water) cells one deep at a ledge's `top`, each on
// Put(Rootstone) and ringed by Put(Rootstone); "one at every height" stops at the basin; the water
// of a basin counts as its fall's, however far from the ray. For TEST, falls 1 and 2 end in a basin.
```

- [ ] **Step 2:** Run `$NATIVE`. Expected: the 5 new tests and the changed waterfall test FAIL.
- [ ] **Step 3: Implement** within the spec's table: half-width and the gallery's winding from `mix` of the seed phases and the ledge's index; reach drawn the same way within `[max(40, wall - 106), min(60, wall - 90)]`, `wall` being the smallest `wall_radius` at the ledge's top across its width (never empty for a wall of 130 to 166, which the spec's numbers keep it in); a gallery's `end` with `max(|dx|, |dz|) <= 309`; a ledge 8 thick at the wall thinning to 3 at its tip; the bridge of a level along `BRIDGE_RADIUS`, 3 wide, its sag a function of the arc, never steeper than 1 in 1. `Column` keeps what makes `cell` cheap: the ledges and the galleries whose plan holds the column, found once.
- [ ] **Step 4:** Run `$NATIVE` (16 passed), then `$PREVIEW`; Read `slice_y-24.png`, `slice_y-105.png`, `section_60.png`. Expected: three ledges per slice, a gallery behind each at y -105, an empty middle.
- [ ] **Step 5:** `just build-mods abyss && cargo test -p server --test abyss_pack` (6 passed), then commit: `feat(abyss): ledges, root bridges and galleries of the Hanging Woods`.

### Task 6: `common`: the hanging forest and the amber

Build: native only.

**Files:**
- Create: `data/content/abyss/mod/common/src/flora.rs`
- Modify: `data/content/abyss/mod/common/src/woods.rs`, `data/content/abyss/mod/common/examples/preview.rs`

**Interfaces:**
- Produces: `Put(Leaves)`, `Put(Liana)`, `Put(HangingRoots)`, `Put(Amber)` cells; nothing else changes.

- [ ] **Step 1: Write the failing tests** (each scans `-170..=170` in x and z, `-251..=-1` in y, on `TEST`; the amber of the chambers is looked for around each gallery's `end`)

```rust
#[test]
fn a_forest_hangs_under_the_ledges_and_the_bridges() {
    // every Put(Leaves) cell has, straight above it within 6 cells, a Put(Rootstone) or Put(Root) cell,
    //   with only Put(Leaves) between; there are at least 20 000 of them
    // under at least half of the columns of each ledge, the cell under its underside is Put(Leaves)
}

#[test]
fn lianas_hang_20_to_40_blocks_and_roots_1_to_3() {
    // a run is the cells of one material one above the other; the cell above its top is
    // Put(Leaves), Put(Rootstone) or Put(Root); the cell under its bottom is not a block
    // every run of Put(Liana) is 20..=40 long, leaves two cells of air or more over the next block or water
    // under it (a ledge's top, a bridge, the lake), and there are at least 150; every run of
    // Put(HangingRoots) is 1..=3 long, and there are at least 300
}

#[test]
fn amber_glows_under_the_ledges_and_in_every_chamber() {
    // 2..=4 Put(Amber) cells within 10 blocks of each gallery's `end` (a scan of ± 10 around it);
    // 40..=400 in the scan of ± 170;
    // each has a face on an Air cell
}

#[test] #[ignore = "a timing, for a quiet machine: $NATIVE -- --ignored fill"]
fn filling_a_thousand_chunks_takes_under_two_seconds() {
    // the 1000 chunks of x 0..10, z 0..10 by y -16..-6 from the centre's: fill_chunk over cells of 42;
    // and Column::surface(76) for the 6400 columns of -320..320 step 8: under 100 ms
    // (5 times under the engine's limits: 100 ms a chunk, and 1000 ms for init and the well's 6561 surfaces)
}
```

- [ ] **Step 2:** Run `$NATIVE`. Expected: the 3 new tests FAIL.
- [ ] **Step 3: Implement** with a hash per column (`mix` of the seed phases, x and z): foliage 2 to 6 thick; a liana in about one column of leaves in twelve; roots in one in five of the others. A liana hangs only where a run of 20 to 40 fits with two cells of air left over the next block or the lake under it; a column where none fits has no liana: the tops of the ledges and the bridges stay standable, and Task 4's and Task 5's walks still pass.
- [ ] **Step 4:** Run `$NATIVE` (all 19 passed, 1 ignored), then, on a quiet machine, `$NATIVE -- --ignored fill`: this is the gate of the pack's time (if it fails, make `Column` cheaper before going on: Task 8 depends on it), then `$PREVIEW`; Read `section_60.png` and `slice_y-150.png`.
- [ ] **Step 5:** `just build-mods abyss && cargo test -p server --test abyss_pack` (6 passed), then commit: `feat(abyss): the hanging forest, its lianas, roots and amber`.

### Task 7: The engine lot: mod API 0.2.0, sky wells, the world floor

Build: **the one game rebuild** (shared, server, client, every wasm), and the first `just check`. Touches no file of Tasks 2 to 6; of Task 1's, it touches `server/tests/pack_harness/mod.rs`.

**Files:**
- Modify: `crates/modapi/wit/modapi.wit`, `crates/modapi/Cargo.toml`, `crates/modapi/src/{lib.rs,worldgen.rs}`, `server/src/mods/{host.rs,runtime.rs,worldgen.rs,mod.rs,reload.rs}`, `server/src/init.rs:268-270`, `server/tests/fixtures/packs/probe/mod/Cargo.toml` (a member `worldgen_slow_surface`), `server/tests/fixtures/packs/probe/mod/worldgen_slow_surface/{Cargo.toml,src/lib.rs}` (new), `server/tests/fixtures/packs/probe/mod/probe_core/src/lib.rs` (its `Diagonal` answers `surface`; its gameplay tells `terrain::seed()` and `terrain::reserved()` read in `init`, through a command), `server/tests/mods_worldgen.rs` (also its calls of `Mods::worldgen`, lines 47, 193, 221, 246), `server/tests/mods_hooks.rs`, `server/tests/pack_harness/mod.rs` (its call of `Mods::worldgen`)
- Create: `shared/src/world/sky_wells.rs`; modify `shared/src/world/mod.rs`, `shared/src/messages/auth.rs`, `crates/protocol/src/lib.rs` (66)
- Modify: `shared/src/world/chunk_map.rs`, `shared/src/players/movement.rs:33`, `shared/src/world/dropped_items.rs:26`, `shared/src/players/progress.rs:321-328,435`, `server/src/world/simulation.rs:303-317,506`, `server/src/world/dropped_items.rs:230`, `server/src/world/progress.rs:37`, `server/src/world/generation.rs` (`chunk_animals`, `wild_herds_at`), `server/src/network/handlers.rs:237`, `server/src/world/flow.rs` (a test)
- Modify: `client/src/world/rendering/lighting.rs` (and its tests' calls of `TerrainSurfaces::new`, lines 567, 780), `client/src/world/rendering/render.rs:525-529` (`same_world` also asks that the wells be the same `Arc`), `client/src/network/setup.rs` (beside `WorldBiomes`); create `client/src/e2e/places.rs` (+ `client/src/e2e/mod.rs`)
- Modify: `docs/MODS.md`, `docs/design/wasm-mods.md` (the version, the two additions), `docs/ARCHITECTURE.md` (sky wells, world floor), `CHANGELOG.txt`

**Interfaces:**
- Produces:

```wit
// interface terrain (with `use types.{region};`)
/// The boxes of what the engine builds once in a world (the lair of the Ember Mother): a
/// worldgen keeps away from them.
reserved: func() -> list<region>;
// world worldgen
/// The height of the surface block of the column `(x, z)` once the pack changed its chunks;
/// none where it is the engine's.
export surface: func(x: s32, z: s32) -> option<s32>;
```

```rust
// crates/modapi
pub fn terrain::reserved() -> Vec<Region>;
trait Worldgen { fn surface(&self, _x: i32, _z: i32) -> Option<i32> { None } } // a third method, defaulted

// shared/src/world/sky_wells.rs
pub const SKY_WELL_STEP: i32 = 8;
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SkyWell { pub min: IVec2, pub size: IVec2, pub surfaces: Vec<i16> } // by cx * size.y + cz
impl SkyWell { pub const KEEP: i16 = i16::MAX; pub fn surface(&self, x: i32, z: i32) -> Option<i32>; }
pub fn well_surface(wells: &[SkyWell], x: i32, z: i32) -> Option<i32>; // the lowest the wells give
// shared/src/messages/auth.rs
pub struct AuthRegisterResponse { /* .. */ pub sky_wells: Vec<SkyWell> }

// shared: the world floor
impl ChunkMap { pub fn floor(&self) -> i32; pub fn set_floor(&mut self, floor: i32); } // kept as Option<i32>: WORLD_BOTTOM when none (ChunkMap derives Default)
pub const FALL_MARGIN: f32 = 50.0; pub fn fall_limit(floor: i32) -> f32;   // movement.rs, replaces FALL_LIMIT
pub const VOID_MARGIN: f32 = 64.0; pub fn void_y(floor: i32) -> f32;       // dropped_items.rs, replaces VOID_Y
impl Player { pub fn count_tick(&mut self, floor: i32); }
pub fn fell_out(y: f32, floor: i32) -> bool;                               // server simulation.rs: y < fall_limit(floor), read at line 506

// server/src/mods
impl WorldgenMods {
    pub fn sky_wells(&self) -> Vec<SkyWell>;                    // one per pack that lowered a column
    pub fn surface_at(&self, x: i32, z: i32) -> Option<i32>;    // well_surface of them
    pub fn floor(&self) -> Option<i32>;                          // the lowest min.y of the regions
}
impl Mods {
    pub fn sky_wells(&self) -> Vec<SkyWell>; // kept in Mods when `worldgen` loads or reloads them; empty before
    /// `start`, for the world of `seed` and `settings`: the `init` of a gameplay reads its ground.
    pub fn start_with(packs_dir: Option<&Path>, limits: ModLimits, seed: u32, settings: &WorldGenSettings) -> Self;
}
// Terrain::of_seed(seed: u32, settings: &WorldGenSettings): its noises are the settings', and its
// reserved boxes the lair's, from shared::world::lair::centre(seed, noises, settings.underground()),
// when the settings have dungeons; `Mods::start` is `start_with` of seed 0 and the default settings
// one more parameter, `reserved: Vec<(IVec3, IVec3)>`, after `bottom`, on Terrain::new,
// WorldgenMods::new, WorldgenMods::load and Mods::worldgen

// client
pub struct WorldSkyWells(pub Arc<[SkyWell]>);                   // a resource, set with WorldBiomes
impl TerrainSurfaces { pub fn new(noises: Arc<TerrainNoises>, wells: Arc<[SkyWell]>) -> Arc<Self>; }
```

- [ ] **Step 1: Write the failing tests**

```rust
// shared/src/world/sky_wells.rs
#[test]
fn a_well_gives_the_surface_of_its_cells_and_none_outside_or_where_it_keeps() {
    let well = SkyWell { min: IVec2::new(-16, 8), size: IVec2::new(2, 3), surfaces: vec![-256, SkyWell::KEEP, 65, -40, -41, -42] };
    assert_eq!(well.surface(-16, 8), Some(-256));
    assert_eq!(well.surface(-9, 15), Some(-256));
    assert_eq!(well.surface(-16, 16), None);
    assert_eq!(well.surface(-16, 24), Some(65));
    assert_eq!(well.surface(-1, 31), Some(-42));
    assert_eq!([well.surface(-17, 8), well.surface(0, 8), well.surface(-16, 32)], [None; 3]);
    assert_eq!(well_surface(&[well.clone(), SkyWell { surfaces: vec![-300; 6], ..well }], -8, 8), Some(-300));
}
// shared: movement.rs, dropped_items.rs, progress.rs
assert_eq!((fall_limit(-64), fall_limit(-256)), (-114.0, -306.0));
assert_eq!((void_y(-64), void_y(-256)), (-128.0, -320.0));
// count_tick(-256) with feet at -200 records `lowest == Some(-200)`; count_tick(-64) with feet at -200 records none
assert_eq!(ChunkMap::default().floor(), -64);
{ let mut map = ChunkMap::default(); map.set_floor(-256); assert_eq!(map.floor(), -256); }

// client/src/world/rendering/lighting.rs
#[test]
fn a_sky_well_opens_the_prior_down_to_its_surface() {
    let well = SkyWell { min: IVec2::ZERO, size: IVec2::new(2, 2), surfaces: vec![-256; 4] };
    let mut prior = TerrainPrior::new(Some(TerrainSurfaces::new(noises, Arc::from(vec![well]))));
    assert_eq!(prior.ground_cells(IVec2::new(3, 3), -112, 16), 0);
    assert_eq!(prior.ground_cells(IVec2::new(3, 3), -260, 16), 5); // y -260..=-256
    assert_eq!(prior.ground_cells(IVec2::new(16, 3), -112, 16), 16);
    // and a chunk of air at (0, -7, 0), loaded alone: its cells have sky light 15; at (1, -7, 0): 0
}

// server/tests/mods_worldgen.rs (the probe's worldgen answers surface(x, z) = Some(-100) for
// 0 <= x < 16 && 0 <= z < 16 inside its region, none elsewhere)
#[test]
fn the_sky_well_of_a_worldgen_samples_its_surface_every_eight_blocks_over_its_regions() {
    let wells = mods.sky_wells();
    assert_eq!(wells.len(), 1);
    assert_eq!(wells[0].surface(4, 12), Some(-100));
    assert_eq!(wells[0].surface(20, 4), None);
    assert_eq!(mods.surface_at(4, 12), Some(-100));
    assert_eq!(mods.floor(), Some(/* the min.y of the probe's region */));
}
// and: a worldgen whose `surface` never returns (a new member `worldgen_slow_surface`) is not
// loaded: one notice "Mod probe not loaded: its worldgen surface ran over 1000 ms"

// server/tests/mods_hooks.rs (a real server with the probe pack, its worldgen.wasm copied too)
#[test]
fn the_first_join_answer_carries_the_sky_wells() {
    // a fresh server; the first client joins without having sent an input:
    // its AuthRegisterResponse has sky_wells.len() == 1 and sky_wells[0].surface(4, 12) == Some(-100)
}
#[test]
fn a_gameplay_mod_reads_the_ground_of_the_world_from_its_init() {
    // a world of seed 7 with dungeons: the probe's command answers the seed 7 and one reserved box
    // around shared::world::lair::centre(7, noises, Deep): x and z ± 36, y centre.y - 36 ..= centre.y + 18;
    // the same boxes as the worldgen's `terrain::reserved()` (the probe's worldgen writes their count
    // where a test of mods_worldgen.rs reads it, or logs it)
}

// server/src/mods/host.rs (beside the test of line 883)
// terrain::Host::reserved(&mut state) of a Terrain made with one box returns it

// server/src/world/simulation.rs (a new test)
assert_eq!([fell_out(-200.0, -256), fell_out(-307.0, -256), fell_out(-113.0, -64), fell_out(-115.0, -64)], [false, true, false, true]);

// server/src/world/generation.rs
// with the probe's worldgen: chunk_animals of a surface chunk gives no animal in a column where
// surface_at is Some, and wild_herds_at(4, 12) is empty

// server/src/world/flow.rs
#[test]
fn a_column_of_sources_in_the_air_wets_its_four_neighbours_and_no_more() {
    // a world of its own, loaded up to y 79 (`floor()` loads y 0..=31 only) on the same stone floor;
    // sources at ON_FLOOR + Y * 1..=70, set without being logged (take_changed_blocks), then one
    // block placed beside the column at y 40; run 400 flow steps
    // settled (`scheduled` empty); for y in 12..=60: water at the column and its 4 neighbours,
    // none at a distance of 2; water cells in all < 70 * 5 + 400
}
```

- [ ] **Step 2:** Run `CARGO_BUILD_JOBS=16 taskset -c 0-15 cargo test -p shared sky_well`. Expected: does not compile.
- [ ] **Step 3: Implement the mod API.** WIT package, the four `with` keys of `crates/modapi/src/lib.rs`, `crates/modapi/Cargo.toml` and `API_VERSION` to `0.2.0`; the import, the export, the SDK's default and glue (`worldgen::surface`, exported by `worldgen!`). The reserved box of a world that has a lair: x and z `centre ± lair::REACH` (36), y `centre.y - lair::REACH ..= centre.y + lair::ROOF` (18), from `shared::world::lair::centre` in `Terrain::of_seed` and from `generator.lair()` in `Terrain::new` (`runtime.rs:632`, `worldgen.rs:395`): the same box either way. `init.rs:268` calls `Mods::start_with(.., seed.0, &settings)`, and every gameplay instance, a reloaded one too, is made with the terrain of `Mods`' seed and settings, so that `init` reads the world's ground. Check that `gameplay_old_api` is still refused as built for another version.
- [ ] **Step 4: Implement the sky wells.** In `WorldgenMods::compile`, after `init`: over the x-z bounding box of the pack's regions, grown to multiples of 8, at most 128 by 128 cells (a larger one, or no region, makes no well), `surface` asked at the middle of each cell (`+4, +4`) under one deadline of `limits.load_ms`; all `KEEP` makes no well; a trap or an overrun fails the load like `init`'s. `Mods::worldgen` and `reload_worldgen` keep the wells in `Mods` (the `WorldgenMods` go to the generator). **The worldgen mods load before the first join is answered:** the block of `simulation.rs:303-317` that makes the generator, loads the worldgen mods and inserts `LoadedGenerator` becomes a function, called when the server starts (after `Mods` is inserted) or by the auth handler when `LoadedGenerator` is missing, and `handle_player_inputs_system` makes its `ChunkLoader` from that generator; then `handlers.rs`: `sky_wells: mods.sky_wells()`. Client: `TerrainSurfaces::of` takes `well_surface` before the noise; `ground_cells` skips the `LOWEST_SURFACE` shortcut and the lower clamp for a column in a well. The generator drops the animals born, and the herds returning, where `surface_at` is `Some`.
- [ ] **Step 5: Implement the floor.** `set_floor(worldgen.floor().map_or(bottom, |floor| floor.min(bottom)))` where the generator is made (the function of Step 4) and after `reload_worldgen` (`reload.rs:68`, with `world_map.chunks.underground().bottom()`); the three readers take `chunks.floor()` (`simulation.rs:506` through `fell_out`).
- [ ] **Step 6: The pictures of places.** `client/src/e2e/places.rs`: one test `snapshot_the_places_of_a_file`, `#[ignore = "pictures for a human: UI_SNAPSHOTS=1 RUSTCRAFT_PLACES=<file> cargo test -p client e2e::places -- --ignored"]`. The file: `seed N`, `centre X Z`, then `stand x y z` lines each followed by `shot name fx fy fz tx ty tz` lines, all positions from the centre. For each stand a new world of the seed at noon, the player there in creative and flying, render distance 16; frames until no chunk came for 3 s plus 20 s; each shot moves the camera, runs 10 frames and calls `h.snapshot(name)`. Port `enter_at`, `settle`, `settle_frames`, `shoot` from `/home/user/Code/rustcraft/feat-ombilic/client/src/e2e/ombilic.rs`, without `HeldStratum` and the `ombilic` setting.
- [ ] **Step 7:** Run the targeted tests: `cargo test -p shared -- sky_well fall_limit void_y count_tick floor`, `cargo test -p client --lib lighting`, `just build-mods`, `cargo test -p server --test mods_worldgen --test mods_hooks --test shaft_pack --test abyss_pack`, `cargo test -p server --lib -- flow host simulation generation` (each prefixed as the constraints say). Expected: all pass.
- [ ] **Step 8:** Docs: the two additions and the version in `docs/MODS.md` (the API table, the worldgen section) and `docs/design/wasm-mods.md`; a paragraph each for the sky wells and the world floor in `docs/ARCHITECTURE.md`; `CHANGELOG.txt`; the comment of `PROTOCOL_ID`: `66: the answer to a join carries the sky wells of the worldgen mods`.
- [ ] **Step 9:** `CARGO_BUILD_JOBS=16 taskset -c 0-15 just check` (once, in the background). Expected: passes. Commit: `feat(mods): mod API 0.2.0, sky wells for the light of the client, a world floor per world (protocol 66)`.

### Task 8: The pack on API 0.2.0: reserved places, the surface, the final blocks

Build: wasm and the `abyss_pack` test binary. No game rebuild.

**Files:**
- Modify: `data/content/abyss/mod/worldgen/src/lib.rs`, `data/content/abyss/mod/gameplay/src/lib.rs` (the same site, worked out in `init`), `data/content/abyss/abyss.ron`, `server/tests/abyss_pack.rs`, `docs/ressources.txt`
- Create: `data/graphics/base_textures/blocks/{AbyssRootstone,AbyssRoot,AbyssRootTop,AbyssHangingLeaves,AbyssLiana,AbyssHangingRoots,AbyssAmber}.png`

**Interfaces:**
- Consumes: Task 7's `terrain::reserved`, `Worldgen::surface`, `AuthRegisterResponse::sky_wells`, `ChunkMap::floor`; Task 2's `Column::surface`.

- [ ] **Step 1: Write the failing tests** (added to `server/tests/abyss_pack.rs`)

```rust
#[test]
fn the_first_player_to_join_is_sent_the_sky_well() {
    // a fresh server, a player put at at((0, 80, 0)), joined; the AuthRegisterResponse of its inbox:
    let wells = &response.sky_wells;
    assert_eq!(wells.len(), 1);
    // 641 columns across, on the grid of 8
    assert!((81..=82).contains(&wells[0].size.x) && (81..=82).contains(&wells[0].size.y));
    assert_eq!(well_surface(wells, centre.x, centre.z), Some(-256));
    assert_eq!(well_surface(wells, centre.x + 300, centre.z + 300), None);
}

#[test]
fn a_player_at_the_bottom_of_the_shaft_is_not_taken_back_to_the_spawn() {
    // put at at((0.5, -249.0, 0.5)), joined, 40 inputs sent: the server still gives its y under -240
    // (it swims in the lake), where the fall limit of -114 took it back to the spawn
}

#[test]
fn the_site_keeps_264_blocks_from_the_lair() {
    // generator.lair() is Some for seed 7; with (dx, dz) = centre.xz - lair.centre.xz:
    // hypot(max(0, |dx| - 36), max(0, |dz| - 36)) >= 264.0, the distance `common::site` keeps
}
```
and `the_pack_is_not_disabled_after_300_chunks` also asserts that no notice starts with `Mod abyss not loaded`; `locate_abyss_points_at_the_middle_of_the_carved_shaft` still passes, the gameplay and the worldgen now both reading the lair.

- [ ] **Step 2:** Run `just build-mods abyss && cargo test -p server --test abyss_pack`. Expected: the first two new tests FAIL (no well; the player is at the spawn).
- [ ] **Step 3: Implement.** Both crates work out the site with `terrain::reserved()` turned into `Box3`s, each in its `init` (`load_ms` 1000; never in `tick`, whose 20 ms the 200 by 81 readings of the ground could pass): since Task 7 a gameplay's `init` reads the world's seed and lair. `worldgen`: `fn surface(&self, x, z)` is `common::column(&self.site, x, z).surface(terrain::surface_height(x, z))`, and none at once for a column out of the shaft's region.
- [ ] **Step 4: The blocks.** Textures: `AbyssHangingRoots.png` and `AbyssAmber.png` are `HangingRoots.png` and `LivingAmber.png` of `/home/user/Code/rustcraft/feat-ombilic/data/graphics/base_textures/blocks/`. From Pixel Perfection, the first of each list that exists and is 16x16: rootstone `rooted_dirt.png`, `packed_mud.png`; root `mangrove_roots_side.png` (+ `mangrove_roots_top.png`), `mangrove_log.png` (+ `mangrove_log_top.png`); leaves `azalea_leaves.png`, `mangrove_leaves.png`; liana `cave_vines_plant.png`, `twisting_vines_plant.png`. Drawn only when none exists. `abyss.ron`: drop the provisional `faces` (a block's texture is the one of its name; `abyss_root`: `faces: (all: "AbyssRoot", top: "AbyssRootTop", bottom: "AbyssRootTop")`). Credits in `docs/ressources.txt`.
- [ ] **Step 5:** Run `just build-mods abyss && just check-content && cargo test -p server --test abyss_pack`. Expected: 9 passed. On a quiet machine, `$NATIVE -- --ignored fill` once more (the gate of the pack's time).
- [ ] **Step 6:** `just test-fast` (goldens that show the six blocks are rewritten with `UPDATE_GOLDEN=1` and looked at), then commit, naming the textures taken from Pixel Perfection: `feat(abyss): the pack keeps away from the lair, opens the sky for the client, and gets its blocks`.

### Task 9: The game, looked at; the docs; the last check

Build: none expected (pack-only fixes). The two runs of the game of the whole plan are here.

**Files:**
- Create: `data/content/abyss/mod/places.txt`
- Modify: `docs/MODS.md` (a short section on the game's Abyss pack: `common`, the native tests, the picture tool (`$PREVIEW`), `surface`), `docs/ARCHITECTURE.md`, `README.md`, `CHANGELOG.txt`, `docs/ASSETS.md`, `docs/CONTENT.md` (where they describe the old pack)

- [ ] **Step 1:** `places.txt`, seed 42, its `centre` the answer of `locate(&paths, 42, "abyss")` (print it once from a scratch test run, do not commit that): stands and shots, from the centre: stand `(190, 80, 0)`: `rim_across` from `(205, 78, 30)` to `(0, 20, 0)`, `rim_tiers` from `(170, 40, 60)` to `(150, 0, -80)`; stand `(100, -30, 0)`: `woods_down` from `(60, -5, 0)` to `(-100, -120, 40)`, `woods_wall` from `(0, -60, 0)` to `(140, -90, 60)`; stand `(0, -150, 0)`: `woods_up` from `(0, -170, 0)` to `(60, -20, 60)`, `woods_ledge` from `(40, -140, 40)` to `(130, -150, 20)`; stand `(0, -235, 0)`: `bottom_lake` from `(0, -240, 0)` to `(120, -252, 0)`; stand at the `end` of gallery 0 (from the same scratch run): `gallery` looking back along it.
- [ ] **Step 2: First run.** `UI_SNAPSHOTS=1 RUSTCRAFT_PLACES=$PWD/data/content/abyss/mod/places.txt LP_NUM_THREADS=8 CARGO_BUILD_JOBS=16 taskset -c 0-15 cargo test -p client e2e::places -- --ignored` in the background; Read every picture.
Expected: daylight on the walls in `woods_*` and on the lake in `bottom_lake` (the sky wells work); a dark gallery with amber glowing; tiers, a ramp and a waterfall in the Rim; no floating block, no slab of bedrock in the void, no water spilled on the tiers.
- [ ] **Step 3:** Fix what the pictures show, in `common` or `abyss.ron` only, each fix with its native test first; `$NATIVE`, `just build-mods abyss`, `cargo test -p server --test abyss_pack`. An engine fault is reported, not patched here.
- [ ] **Step 4: Second run**, only if Step 3 changed something: the same command; Read the pictures that were wrong.
- [ ] **Step 5:** Docs, then `CARGO_BUILD_JOBS=16 taskset -c 0-15 just check` (the second and last). Expected: passes. Commit: `docs(abyss): the Abyss pack, its native tools and its pictures`.
