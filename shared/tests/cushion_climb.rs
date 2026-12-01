//! Landing on a cushioning block and climbing a climbable one (`docs/design/abyss-life.md`).
//! These tests install content with two blocks of their own, so they are alone in their file
//! and its process: beside the tests of the crate, which compare the content of the process
//! with the game's, the install would race them.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use shared::content::{content, install_changed, BlockFlags};
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::game_mode::{fall_damage, GameMode};
use shared::players::movement::simulate_player_movement;
use shared::players::Player;
use shared::world::{BlockData, BlockDirection, BlockId, Chunk, ChunkMap};

/// `probe_cushion`, a stone that cushions a fall, `probe_rope`, a block that is climbed, and
/// `probe_plain`, one that is not (all three the ladder's shape: no collision), added to the
/// content of the process once.
fn probes() -> (BlockId, BlockId, BlockId) {
    install_changed(|content| {
        for (name, ident, base, flag, on) in [
            (
                "probe_cushion",
                "ProbeCushion",
                BlockId::Stone,
                BlockFlags::CUSHION,
                true,
            ),
            (
                "probe_rope",
                "ProbeRope",
                BlockId::Ladder,
                BlockFlags::CLIMB,
                true,
            ),
            (
                "probe_plain",
                "ProbePlain",
                BlockId::Ladder,
                BlockFlags::CLIMB,
                false,
            ),
        ] {
            if content.block_named(name).is_none() {
                let mut block = content.block(base).clone();
                block.flags.set(flag, on);
                content.blocks.push(block);
                content.block_names.push(name.to_string());
                content.block_idents.push(ident.to_string());
            }
        }
    });
    let content = content();
    let id = |name| content.block_named(name).unwrap();
    (id("probe_cushion"), id("probe_rope"), id("probe_plain"))
}

/// Empty chunks around the origin, from y = -16 to y = 63.
fn world() -> ChunkMap {
    let mut world = ChunkMap::default();
    for x in -1..=0 {
        for y in -1..=3 {
            for z in -1..=0 {
                world.insert_chunk(IVec3::new(x, y, z), Chunk::new());
            }
        }
    }
    world
}

fn put(world: &mut ChunkMap, pos: IVec3, id: BlockId) {
    world.set_block(pos, BlockData::new(id, BlockDirection::Front));
}

fn frame(actions: &[NetworkAction]) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms: 16,
        inputs: actions.iter().cloned().collect(),
        ..Default::default()
    }
}

fn survivor(position: Vec3) -> Player {
    let mut player = Player::new(1, "tester".into(), position, Transform::default());
    player.game_mode = GameMode::Survival;
    player.on_ground = false;
    player
}

/// The damage of the landing of a player dropped from 40 blocks above a floor of `floor` at y = 10.
fn landing_damage(floor: BlockId) -> (u32, f32) {
    let mut world = world();
    put(&mut world, IVec3::new(0, 10, 0), floor);
    let mut player = survivor(Vec3::new(0.5, 51.9, 0.5));
    let input = frame(&[]);
    for _ in 0..1500 {
        if let Some(fallen) = simulate_player_movement(&mut player, &world, &input).fallen {
            return (fall_damage(fallen), player.fall_distance);
        }
    }
    panic!("never landed, at {}", player.position);
}

#[test]
fn a_fall_onto_a_cushion_deals_no_damage() {
    let (cushion, ..) = probes();
    assert_eq!(landing_damage(cushion), (0, 0.0));
    let (damage, _) = landing_damage(BlockId::Stone);
    assert!((36..=38).contains(&damage), "{damage}");
}

/// Falls 60 frames through a column of `block` at x = z = 0, from y = 50 to 30.
fn fall_past(block: BlockId, actions: &[NetworkAction]) -> Player {
    let mut world = world();
    for y in 20..=45 {
        put(&mut world, IVec3::new(0, y, 0), block);
    }
    // the player falls down the column
    let mut player = survivor(Vec3::new(0.5, 50.0, 0.5));
    player.fall_distance = 12.0;
    let input = frame(actions);
    for _ in 0..60 {
        simulate_player_movement(&mut player, &world, &input);
    }
    player
}

#[test]
fn a_climbable_block_is_climbed_as_a_ladder() {
    let (_, rope, plain) = probes();
    let bare = fall_past(plain, &[]);
    assert!(bare.velocity.y < -10.0, "{}", bare.velocity);
    let player = fall_past(rope, &[]);
    assert_ladder_speed(&player);
    assert_reset(&player);
    let held = fall_past(rope, &[NetworkAction::SneakOrFlyDown]);
    assert!(held.velocity.y.abs() < 0.5, "{}", held.velocity);
    let climbing = fall_past(rope, &[NetworkAction::JumpOrFlyUp]);
    assert!(climbing.velocity.y > 0.0, "{}", climbing.velocity);
}

#[test]
fn the_ladder_is_still_climbed() {
    let player = fall_past(BlockId::Ladder, &[]);
    assert_ladder_speed(&player);
    assert_reset(&player);
}

/// The fall is held to the ladder's 3 blocks/s, plus a tick of gravity.
fn assert_ladder_speed(player: &Player) {
    assert!(
        (-3.5..=-3.0).contains(&player.velocity.y),
        "{}",
        player.velocity
    );
}

/// The fall counted since the last frame's climb reset is at most one frame's.
fn assert_reset(player: &Player) {
    assert!(player.fall_distance < 0.1, "{}", player.fall_distance);
}
