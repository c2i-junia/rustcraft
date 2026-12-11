//! The Space pack (`assets/content/space`) on a new world: its worldgen gives the map the vault
//! and the solar system, and lays the planets' ground at their homes and the asteroids in their
//! ring, through the generator the server makes. The `.wasm` is built by `just build-mods space`, which `just test` and
//! `just check` run first.

use std::collections::HashMap;

use bevy::math::{IVec3, Vec3};
use shared::content::{install, Content};
use shared::gravity::Gravity;
use shared::world::{solar, BlockId, Chunk, ChunkMap};

use crate::pack_harness::*;

const SEED: u32 = 7;

/// A game folder with Space, whose world was never started, its content installed in this
/// process (the pack's mod names its blocks).
fn space() -> (tempfile::TempDir, shared::GameFolderPaths) {
    let (tmp, paths) = game_folder(&source_content().join("space"), "space");
    let content = paths.assets_folder_path.join("content");
    let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
    install(loaded);
    (tmp, paths)
}

/// The block at `at` of the chunks of `generator`, `None` for air, each chunk made once.
fn block(
    generator: &server::WorldGenerator,
    chunks: &mut HashMap<IVec3, Chunk>,
    at: IVec3,
) -> Option<BlockId> {
    let chunk = chunks
        .entry(at.div_euclid(IVec3::splat(16)))
        .or_insert_with_key(|pos| generator.generate_chunk(*pos));
    chunk.get(at.rem_euclid(IVec3::splat(16))).map(|b| b.id)
}

#[test]
fn a_world_with_space_has_its_vault_and_planets_whose_ground_is_generated() {
    let (_tmp, paths) = space();
    let (generator, mods) = generator_and_mods(&paths, SEED);
    let mut map = ChunkMap::default();
    mods.set_worldgen_on(&mut map);

    let vault = map.vault().expect("the vault of the pack");
    let weight = |y: i32| map.world_pull(y as f32).weight;
    assert!(weight(vault.void_bottom + 1) < weight(0));
    let solar = map.solar().expect("the solar system of the pack").clone();
    assert_eq!(solar.check(), Ok(()));
    assert!(solar.planets.len() > 1, "{:?}", solar.planets);
    let mut chunks = HashMap::new();
    for planet in &solar.planets {
        let body = planet.body;
        // its field pulls who stands over any side of it toward its middle, and its ground is
        // within the relief the ships count on
        for way in [IVec3::Y, IVec3::X, IVec3::NEG_Z, IVec3::NEG_Y] {
            let over = body.middle() + way.as_vec3() * (body.half + 1.0);
            let pull = map.bodies().pull(over, Gravity::Down);
            let pull = pull.unwrap_or_else(|| panic!("{}: no pull", planet.id));
            assert!(pull.weight > 0.0);
            assert_eq!(pull.gravity.pull(), -way, "{}", planet.id);
            let relief = solar::RELIEF as i32;
            let ground = (-relief..=relief)
                .rev()
                .map(|high| body.centre + way * (body.half as i32 + high))
                .find(|&cell| block(&generator, &mut chunks, cell).is_some());
            let ground = ground.unwrap_or_else(|| panic!("{}: no ground", planet.id));
            assert!(!solar.is_open(ground.div_euclid(IVec3::splat(16))));
        }
    }
}

#[test]
fn the_open_space_is_empty_but_for_the_ring_of_asteroids() {
    let (_tmp, paths) = space();
    let (generator, mods) = generator_and_mods(&paths, SEED);
    let solar = mods.solar().expect("the solar system of the pack");
    let belt = solar.belt.expect("the ring");
    let chunk_at = |at: Vec3| at.floor().as_ivec3().div_euclid(IVec3::splat(16));
    let empty = |chunk: IVec3| {
        let chunk = generator.generate_chunk(chunk);
        (0..4096).all(|i| {
            chunk
                .get(IVec3::new(i / 256, i / 16 % 16, i % 16))
                .is_none()
        })
    };
    // what the ships fly through without waiting for it holds nothing
    for k in 0..40 {
        let turn = bevy::math::Quat::from_rotation_z(k as f32 * 0.9);
        let out = [belt.inner - 200.0, belt.outer + 200.0][k % 2];
        let chunk = chunk_at(solar.centre + turn * (Vec3::X * out));
        assert!(solar.is_open(chunk), "{chunk}");
        assert!(empty(chunk), "{chunk}");
    }
    // and the ring holds some
    let middle = (belt.inner + belt.outer) / 2.0;
    let rocks = (0..400)
        .map(|k| {
            chunk_at(
                solar.centre
                    + Vec3::new(
                        k as f32 * 16.0 % 320.0,
                        middle,
                        (k / 20) as f32 * 16.0 - 160.0,
                    ),
            )
        })
        .filter(|&chunk| !empty(chunk))
        .count();
    assert!(rocks > 0);
}
