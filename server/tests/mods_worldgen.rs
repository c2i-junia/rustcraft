//! The worldgen mods: the probe pack's `worldgen.wasm` (`fixtures/packs/probe`) claims the
//! region of the chunk (4, 4, 4) and the columns `0..16` down to -100, which it says it lowered,
//! and puts `probe_block` in the cells of the chunk where `x == z`, and water with its levels by
//! `(1..=3, 15, 0)`; its `worldgen_v2` puts `probe_seal` there. Every test installs the same content (the game's and `probe.ron`), so
//! that they can share their process.

use std::path::PathBuf;
use std::sync::Arc;

use bevy::math::{IVec2, IVec3};
use server::mods::{reserved_of, testing::fixture, ModLimits, Mods, Runtime, WorldgenMods};
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::world::liquid::{FALLING_LEVEL, WATER};
use shared::world::{BlockData, BlockDirection, BlockId, Chunk};

const SEED: u32 = 42;
/// The chunk the probe's worldgen changes, and one beside it.
const CLAIMED: IVec3 = IVec3::new(4, 4, 4);
const BESIDE: IVec3 = IVec3::new(5, 4, 4);

/// A folder of packs holding the game's content and the probe's, installed in the process.
fn content() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("rustcraft");
    std::fs::create_dir_all(&base).unwrap();
    let game = shared::paths::source_assets().join("content/rustcraft");
    for entry in std::fs::read_dir(game).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
    }
    let probe = tmp.path().join("probe");
    std::fs::create_dir_all(&probe).unwrap();
    std::fs::copy(fixture("probe", "probe.ron"), probe.join("probe.ron")).unwrap();
    let (loaded, ..) = Content::load_packs(&base, None).unwrap();
    install(loaded);
    tmp
}

/// The worldgen mods of the probe pack made of its `file`, on the noises of `generator`.
fn probe_mods(
    runtime: &Runtime,
    generator: &WorldGenerator,
    file: &str,
    limits: &ModLimits,
) -> Arc<WorldgenMods> {
    let packs: [(String, PathBuf); 1] = [("probe".to_string(), fixture("probe", file))];
    let bottom = generator.underground().bottom();
    let (mods, notices) = WorldgenMods::load(
        runtime,
        &packs,
        generator.terrain().clone(),
        SEED,
        bottom,
        Vec::new(),
        limits,
    );
    assert!(notices.is_empty(), "{notices:?}");
    mods
}

/// The generator of the world of `SEED` with the probe's worldgen of `file`.
fn with_probe(runtime: &Runtime, file: &str, limits: &ModLimits) -> WorldGenerator {
    let generator = WorldGenerator::new(SEED);
    let mods = probe_mods(runtime, &generator, file, limits);
    generator.with_mods(mods)
}

fn block(chunk: &Chunk, x: i32, y: i32, z: i32) -> Option<BlockData> {
    chunk.get(IVec3::new(x, y, z)).copied()
}

fn named(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap()
}

#[test]
fn a_worldgen_mod_changes_the_chunks_of_its_regions_and_no_other() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let plain = WorldGenerator::new(SEED);
    let modded = with_probe(&runtime, "worldgen.wasm", &ModLimits::default());

    let (mine, engine) = (
        modded.generate_chunk(CLAIMED),
        plain.generate_chunk(CLAIMED),
    );
    let probe_block = BlockData::new(named("probe_block"), BlockDirection::Front);
    assert_eq!(block(&mine, 3, 0, 3), Some(probe_block));
    for x in 0..16 {
        for y in 0..16 {
            for z in 0..16 {
                let expected = if x == z {
                    Some(probe_block)
                } else if (1..=3).contains(&x) && (y, z) == (15, 0) {
                    let level = [0, FALLING_LEVEL, 3][x as usize - 1];
                    Some(WATER.at(level))
                } else {
                    block(&engine, x, y, z)
                };
                assert_eq!(block(&mine, x, y, z), expected, "at ({x}, {y}, {z})");
            }
        }
    }
    assert!(modded.generate_chunk(BESIDE) == plain.generate_chunk(BESIDE));
}

#[test]
fn the_same_seed_gives_the_same_chunk_on_every_thread() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let generator = Arc::new(with_probe(&runtime, "worldgen.wasm", &ModLimits::default()));
    let first = generator.generate_chunk(CLAIMED);

    let threads: Vec<_> = (0..16)
        .map(|thread| {
            let generator = generator.clone();
            std::thread::spawn(move || {
                // in another order on each thread, and twice on its instance
                if thread % 2 == 1 {
                    generator.generate_chunk(BESIDE);
                }
                let chunk = generator.generate_chunk(CLAIMED);
                assert!(generator.generate_chunk(CLAIMED) == chunk);
                chunk
            })
        })
        .collect();
    for thread in threads {
        assert!(thread.join().unwrap() == first);
    }
    // and from another component of the same file
    let again = with_probe(&runtime, "worldgen.wasm", &ModLimits::default());
    assert!(again.generate_chunk(CLAIMED) == first);
}

#[test]
fn a_cell_the_mod_leaves_keeps_its_direction() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let mods = probe_mods(
        &runtime,
        &WorldGenerator::new(SEED),
        "worldgen.wasm",
        &ModLimits::default(),
    );
    let stone_left = BlockData::new(BlockId::Stone, BlockDirection::Left);
    let mut chunk = Chunk::new();
    chunk.set(IVec3::new(1, 0, 2), stone_left);
    chunk.set(IVec3::new(3, 0, 3), stone_left);

    mods.apply(CLAIMED, &mut chunk);

    assert_eq!(block(&chunk, 1, 0, 2), Some(stone_left));
    assert_eq!(
        block(&chunk, 3, 0, 3),
        Some(BlockData::new(named("probe_block"), BlockDirection::Front)),
        "a cell it changed faces front"
    );
}

#[test]
fn a_worldgen_mod_over_its_budget_goes_on_and_is_told_once() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    // no time at all: every chunk is over
    let limits = ModLimits {
        generate_ms: 0,
        ..Default::default()
    };
    let generator = WorldGenerator::new(SEED);
    let mods = probe_mods(&runtime, &generator, "worldgen.wasm", &limits);
    let modded = WorldGenerator::new(SEED).with_mods(mods.clone());
    let changed = with_probe(&runtime, "worldgen.wasm", &ModLimits::default());

    assert!(modded.generate_chunk(CLAIMED) == changed.generate_chunk(CLAIMED));
    assert!(modded.generate_chunk(CLAIMED) != generator.generate_chunk(CLAIMED));
    assert!(!mods.is_disabled("probe"));
    let texts: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(
        texts[0].starts_with("Mod probe: its generate took ")
            && texts[0].ends_with(" ms in chunk [4, 4, 4], over its 0 ms"),
        "{texts:?}"
    );

    // told once, and it goes on
    assert!(modded.generate_chunk(CLAIMED) == changed.generate_chunk(CLAIMED));
    assert!(mods.take_notices().is_empty());
}

#[test]
fn a_replaced_worldgen_is_used_by_the_next_chunk() {
    let content = content();
    let probe = content.path().join("probe");
    std::fs::copy(
        fixture("probe", "worldgen.wasm"),
        probe.join("worldgen.wasm"),
    )
    .unwrap();
    let mut mods = Mods::start(Some(content.path()), ModLimits::default());
    let plain = WorldGenerator::new(SEED);
    let worldgen = mods
        .worldgen(
            plain.terrain().clone(),
            SEED,
            plain.underground().bottom(),
            Vec::new(),
        )
        .expect("the probe has a worldgen.wasm");
    let generator = WorldGenerator::new(SEED).with_mods(worldgen);
    let at = |chunk: &Chunk| block(chunk, 3, 0, 3).map(|block| block.id);
    let before = generator.generate_chunk(CLAIMED);
    assert_eq!(at(&before), Some(named("probe_block")));

    // saved again, as `tools/dev/build-mods.sh` does
    let new = probe.join("worldgen.wasm.tmp");
    std::fs::copy(fixture("probe", "worldgen_v2.wasm"), &new).unwrap();
    std::fs::rename(&new, probe.join("worldgen.wasm")).unwrap();
    mods.reload_all(&mut ServerWorldMap::default());

    assert_eq!(
        at(&generator.generate_chunk(CLAIMED)),
        Some(named("probe_seal"))
    );
    assert_eq!(at(&before), Some(named("probe_block")), "made before, kept");
    let texts: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(texts, ["Mod probe reloaded"]);
}

#[test]
fn a_worldgen_wasm_built_after_the_generator_was_made_is_used_by_the_next_chunk() {
    let content = content();
    let mut mods = Mods::start(Some(content.path()), ModLimits::default());
    let plain = WorldGenerator::new(SEED);
    let worldgen = mods
        .worldgen(
            plain.terrain().clone(),
            SEED,
            plain.underground().bottom(),
            Vec::new(),
        )
        .expect("a folder of packs, whose worldgens may come later");
    let generator = WorldGenerator::new(SEED).with_mods(worldgen);
    assert!(generator.generate_chunk(CLAIMED) == plain.generate_chunk(CLAIMED));

    std::fs::copy(
        fixture("probe", "worldgen.wasm"),
        content.path().join("probe").join("worldgen.wasm"),
    )
    .unwrap();
    mods.reload_saved(&mut ServerWorldMap::default());

    let chunk = generator.generate_chunk(CLAIMED);
    assert_eq!(
        block(&chunk, 3, 0, 3).map(|block| block.id),
        Some(named("probe_block"))
    );
    let texts: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(texts, ["Mod probe reloaded"]);
}

#[test]
fn no_folder_of_packs_makes_no_worldgen() {
    let mut mods = Mods::start(None, ModLimits::default());
    let plain = WorldGenerator::new(SEED);
    let worldgen = mods.worldgen(
        plain.terrain().clone(),
        SEED,
        plain.underground().bottom(),
        Vec::new(),
    );
    assert!(worldgen.is_none());
}

/// `std`'s `HashMap` seeds its hasher from WASI: the server fixes that seed for a worldgen, so
/// that the order it iterates in, which `worldgen_hash` writes in the chunk, is the same in
/// every instance.
#[test]
fn a_worldgen_that_iterates_a_hash_map_gives_the_same_chunk_in_every_instance() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let limits = ModLimits::default();
    let first = with_probe(&runtime, "worldgen_hash.wasm", &limits).generate_chunk(CLAIMED);
    let row = |chunk: &Chunk| -> Vec<bool> {
        (0..16)
            .flat_map(|i| (0..4).map(move |bit| (i, bit)))
            .map(|(i, bit)| block(chunk, i, bit, 0).map(|b| b.id) == Some(named("probe_block")))
            .collect()
    };
    assert!(row(&first).contains(&true), "it wrote the order");

    for _ in 0..4 {
        let generator = Arc::new(with_probe(&runtime, "worldgen_hash.wasm", &limits));
        let other = std::thread::spawn(move || generator.generate_chunk(CLAIMED));
        assert_eq!(row(&other.join().unwrap()), row(&first));
    }
}

/// The probe's worldgen says the columns of `x` and `z` in `0..16` lie at -100, in its second
/// region, which reaches down to -100; its first is the chunk (4, 4, 4).
#[test]
fn the_sky_well_of_a_worldgen_samples_its_surface_every_eight_blocks_over_its_regions() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let mods = probe_mods(
        &runtime,
        &WorldGenerator::new(SEED),
        "worldgen.wasm",
        &ModLimits::default(),
    );

    let wells = mods.sky_wells();
    assert_eq!(wells.len(), 1);
    // over x and z 0..=79: 10 by 10 cells of 8 blocks
    assert_eq!(
        (wells[0].min, wells[0].size),
        (IVec2::ZERO, IVec2::splat(10))
    );
    assert_eq!(wells[0].surface(4, 12), Some(-100));
    assert_eq!(wells[0].surface(20, 4), None);
    assert_eq!(mods.surface_at(4, 12), Some(-100));
    assert_eq!(mods.surface_at(-4, 12), None);
    assert_eq!(mods.floor(), Some(-100));
}

/// The probe's worldgen declares a vault and one body of stone (`probe_core::VAULT`,
/// `BODY_CENTRE`); its `worldgen_v2` another vault and the same body. Of two packs, the first's
/// vault is kept and the bodies of both, in the order of the packs' names.
#[test]
fn the_first_vault_of_the_worldgens_is_kept_and_the_bodies_of_all() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let generator = WorldGenerator::new(SEED);
    let alone = probe_mods(&runtime, &generator, "worldgen.wasm", &ModLimits::default());
    let vault = alone.vault().expect("the probe's vault");
    assert!(vault.void_bottom > vault.fade_bottom);
    let bodies = alone.bodies();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0].look, named("stone"));
    assert!(bodies[0].body.half > 0.0 && bodies[0].body.strength > 0.0);

    let second = probe_mods(
        &runtime,
        &generator,
        "worldgen_v2.wasm",
        &ModLimits::default(),
    );
    assert_ne!(second.vault(), Some(vault));

    let packs: [(String, PathBuf); 2] = [
        ("probe_b".to_string(), fixture("probe", "worldgen_v2.wasm")),
        ("probe_a".to_string(), fixture("probe", "worldgen.wasm")),
    ];
    let (both, notices) = WorldgenMods::load(
        &runtime,
        &packs,
        generator.terrain().clone(),
        SEED,
        generator.underground().bottom(),
        Vec::new(),
        &ModLimits::default(),
    );
    assert!(notices.is_empty(), "{notices:?}");
    assert!(both.take_notices().is_empty());
    assert_eq!(both.vault(), Some(vault));
    assert_eq!(both.bodies(), [bodies.clone(), bodies].concat());
}

/// The probe's worldgen declares a solar system of a planet.
#[test]
fn the_solar_system_of_a_worldgen_is_given_to_the_world() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let generator = WorldGenerator::new(SEED);
    let sound = probe_mods(&runtime, &generator, "worldgen.wasm", &ModLimits::default());
    let solar = sound.solar().expect("the probe's solar system");
    let [planet] = &solar.planets[..] else {
        panic!("one planet: {:?}", solar.planets);
    };
    assert!(planet.body.round, "a ball");
    assert!((planet.orbit.axis.length() - 1.0).abs() < 1e-5, "a unit");
    let chunks = {
        let mut chunks = shared::world::ChunkMap::default();
        chunks.set_vault(sound.vault());
        chunks.set_bodies(shared::world::Bodies::default().with_solar(sound.solar()));
        chunks
    };
    let ground = planet.body.middle() + bevy::math::Vec3::Y * planet.body.half;
    assert!(chunks.air_at(ground) > 0.0, "it has its own air");
    assert!(chunks.bodies().reaching(ground).is_some(), "it pulls");
}

#[test]
fn a_worldgen_whose_load_is_over_its_budget_is_loaded_and_told() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let generator = WorldGenerator::new(SEED);
    let packs = [("probe".to_string(), fixture("probe", "worldgen.wasm"))];
    let limits = ModLimits {
        load_ms: 0,
        ..Default::default()
    };
    let (mods, notices) = WorldgenMods::load(
        &runtime,
        &packs,
        generator.terrain().clone(),
        SEED,
        generator.underground().bottom(),
        Vec::new(),
        &limits,
    );
    assert!(notices.is_empty(), "loaded: {notices:?}");
    let texts: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(
        texts[0].starts_with("Mod probe: its worldgen load took ")
            && texts[0].ends_with(" ms, over its 0 ms"),
        "{texts:?}"
    );
    assert_eq!(mods.sky_wells().len(), 1, "its well, from its surface");
}

/// The probe's worldgen writes how many boxes `terrain::reserved` gave its `init` in the cells
/// `(1..=n, 0, 0)` of its chunk: those of the lair of the world, as the server gives them
/// (`reserved_of`), the same its gameplay reads (`mods_hooks`).
#[test]
fn a_worldgen_reads_the_reserved_boxes_of_its_world() {
    let _content = content();
    let runtime = Runtime::new().unwrap();
    let generator = WorldGenerator::new(SEED);
    let reserved = reserved_of(&generator);
    let lair = generator.lair().expect("a default world has a lair").centre;
    assert_eq!(
        reserved,
        [(lair - IVec3::splat(36), lair + IVec3::new(36, 18, 36))]
    );
    let packs = [("probe".to_string(), fixture("probe", "worldgen.wasm"))];
    let (mods, notices) = WorldgenMods::load(
        &runtime,
        &packs,
        generator.terrain().clone(),
        SEED,
        generator.underground().bottom(),
        reserved,
        &ModLimits::default(),
    );
    assert!(notices.is_empty(), "{notices:?}");
    let chunk = WorldGenerator::new(SEED)
        .with_mods(mods)
        .generate_chunk(CLAIMED);
    let probe_block = Some(named("probe_block"));
    assert_eq!(block(&chunk, 1, 0, 0).map(|b| b.id), probe_block);
    assert_ne!(block(&chunk, 2, 0, 0).map(|b| b.id), probe_block);
}
