//! The Space pack (`assets/content/space`) on a new world: its worldgen gives the map the vault
//! and the Pâle, and lays the Pâle's blocks in the chunks of its body, through the generator the
//! server makes. The `.wasm` is built by `just build-mods space`, which `just test` and
//! `just check` run first.

use std::collections::HashMap;

use bevy::math::{IVec3, Vec3};
use shared::content::{install, Content};
use shared::gravity::Gravity;
use shared::world::{BlockId, Chunk, ChunkMap};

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
fn a_world_with_space_has_its_vault_and_the_pale_and_the_pales_top_is_generated() {
    let (_tmp, paths) = space();
    let (generator, mods) = generator_and_mods(&paths, SEED);
    let mut map = ChunkMap::default();
    mods.set_worldgen_on(&mut map);

    let vault = map.vault().expect("the vault of the pack");
    let weight = |y: i32| map.world_pull(y as f32).weight;
    assert!(weight(vault.void_bottom + 1) < weight(0));
    let declared = map.bodies().declared();
    let [pale] = declared else {
        panic!("one body declared: {declared:?}");
    };
    let body = pale.body;
    assert!(
        body.centre.y > vault.void_bottom,
        "the Pâle hangs in the Void"
    );
    assert_eq!(Some(pale.look), BlockId::from_name("space_regolith"));
    // its field pulls a body standing over its top face down onto it
    let over_top = body.middle() + Vec3::Y * (body.half + 1.0);
    let pull = map.bodies().pull(over_top, Gravity::Down);
    assert!(pull.is_some_and(|p| p.weight > 0.0), "{pull:?}");

    // the chunks at its top hold blocks, regolith among them (a crater may sink the top one)
    let top = body.centre + IVec3::Y * (body.half as i32 - 1);
    let regolith = named("space_regolith");
    let (mut blocks, mut skin) = (0, 0);
    for below in 0..2 {
        let chunk = generator.generate_chunk(top.div_euclid(IVec3::splat(16)) - IVec3::Y * below);
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    if let Some(data) = chunk.get(IVec3::new(x, y, z)) {
                        blocks += 1;
                        skin += usize::from(data.id == regolith);
                    }
                }
            }
        }
    }
    assert!(
        blocks > 0 && skin > 0,
        "{blocks} blocks, {skin} of regolith"
    );
}

#[test]
fn the_pales_cells_are_its_bodys_along_an_edge() {
    let (_tmp, paths) = space();
    let (generator, mods) = generator_and_mods(&paths, SEED);
    let [pale] = mods.declared_bodies()[..] else {
        panic!("one body declared");
    };
    let body = pale.body;
    // the middle of the edge between the top and the east faces, where no crater reaches: the
    // blocks the pack lays are the very cells the engine's body holds, which its field pulls to
    let edge = (body.half / 2f32.powf(0.25)).round() as i32;
    let at = body.centre + IVec3::new(edge, edge, 0);
    let mut chunks = HashMap::new();
    let mut checked = 0;
    for dx in -8..8 {
        for dy in -8..8 {
            for dz in -4..4 {
                let cell = at + IVec3::new(dx, dy, dz);
                let held = body.holds_cell(cell);
                assert_eq!(
                    block(&generator, &mut chunks, cell).is_some(),
                    held,
                    "{cell}"
                );
                checked += usize::from(held);
            }
        }
    }
    assert!(checked > 0, "cells of the body near its edge");
}
