//! A right click on a `Scripted` block (`docs/design/wasm-mods.md`, 6), as the client predicts
//! it and as the server simulates it. These tests install content with a block of their own,
//! `probe_seal`, so they are alone in their file and its process: beside the tests of the crate,
//! which compare the content of the process with the game's, the install would race them.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use shared::content::{content, install_changed, Behaviour};
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::blocks::{simulate_player_block_interactions, CallerType, UsedBlock};
use shared::players::Player;
use shared::world::{BlockData, BlockDirection, BlockId, Chunk, ChunkMap, ItemId, ItemStack};

/// The block the player aims at.
const SEAL: IVec3 = IVec3::new(0, 0, -3);

/// `probe_seal`, a stone that a mod uses, added to the content of the process once.
fn probe_seal() -> BlockId {
    install_changed(|content| {
        if content.block_named("probe_seal").is_none() {
            let mut seal = content.block(BlockId::Stone).clone();
            seal.behaviour = Behaviour::Scripted;
            content.blocks.push(seal);
            content.block_names.push("probe_seal".to_string());
            content.block_idents.push("ProbeSeal".to_string());
        }
    });
    content().block_named("probe_seal").unwrap()
}

/// A player at the centre of block (0, 0, 0) holding two stones in slot 0, looking down -Z at
/// a seal at `SEAL`, in a world of empty chunks, and its input of a right click, sneaking or
/// not.
fn right_click_on_a_seal(sneaking: bool) -> (Player, ChunkMap, PlayerFrameInput) {
    let seal = probe_seal();
    let position = Vec3::splat(0.5);
    let camera = Transform::from_translation(position);
    let mut player = Player::new(1, "tester".to_string(), position, camera);
    player.inventory.add_item_to_inventory(ItemStack {
        item_id: ItemId::Stone,
        item_type: ItemId::Stone.get_default_type(),
        nb: 2,
    });
    let mut world = ChunkMap::default();
    for x in -1..=0 {
        for y in -1..=0 {
            for z in -1..=0 {
                world.insert_chunk(IVec3::new(x, y, z), Chunk::new());
            }
        }
    }
    world.set_block(SEAL, BlockData::new(seal, BlockDirection::Front));
    world.take_changed_blocks();
    let mut inputs = vec![NetworkAction::RightClick];
    if sneaking {
        inputs.push(NetworkAction::SneakOrFlyDown);
    }
    let input = PlayerFrameInput {
        delta_ms: 16,
        inputs: inputs.into_iter().collect(),
        camera,
        hotbar_slot: 0,
        ..Default::default()
    };
    (player, world, input)
}

#[test]
fn a_scripted_block_takes_the_click_and_changes_nothing_for_both_callers() {
    for caller in [CallerType::Client, CallerType::Server] {
        let (mut player, mut world, input) = right_click_on_a_seal(false);
        let inventory = player.inventory.clone();

        let outcome = simulate_player_block_interactions(&mut player, &mut world, &input, caller);

        assert_eq!(
            outcome.used,
            [UsedBlock { pos: SEAL, slot: 0 }],
            "{caller:?}"
        );
        assert!(outcome.placed.is_empty(), "{caller:?}: nothing is placed");
        assert_eq!(world.take_changed_blocks(), [], "{caller:?}: the world");
        assert_eq!(player.inventory, inventory, "{caller:?}: the inventory");
    }
}

#[test]
fn sneaking_places_a_block_against_a_scripted_block() {
    let (mut player, mut world, input) = right_click_on_a_seal(true);

    let outcome =
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

    assert!(outcome.used.is_empty());
    assert_eq!(outcome.placed, [ItemId::Stone]);
    assert_eq!(
        world.get_block(SEAL + IVec3::Z).map(|block| block.id),
        Some(BlockId::Stone)
    );
}
