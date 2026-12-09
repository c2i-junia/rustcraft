use super::*;
use crate::{
    messages::PlayerId,
    players::{
        accessories::ACTIVE_SLOT,
        constants::{GRAPPLE_PULL_TOP, GRAVITY},
        movement::{simulate_player_movement, MovementOutcome},
        MovementState,
    },
    world::{BlockData, BlockDirection, BlockId, ItemStack},
};

/// A stone ceiling from y = 90 to 91 over x and z in -40..=40, loaded from y = 48 to 111,
/// with a stone floor from y = 60 to 63.
fn ceiling_world() -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-48, 48, -48), IVec3::new(47, 111, 47));
    world.fill_box(
        IVec3::new(-40, 60, -40),
        IVec3::new(40, 63, 40),
        BlockId::Stone,
    );
    world.fill_box(
        IVec3::new(-40, 90, -40),
        IVec3::new(40, 91, 40),
        BlockId::Stone,
    );
    world
}

/// Flat stone ground whose top is y = 64, loaded from y = 48 to 111.
fn flat_world() -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-48, 48, -48), IVec3::new(47, 111, 47));
    world.fill_box(
        IVec3::new(-40, 60, -40),
        IVec3::new(40, 63, 40),
        BlockId::Stone,
    );
    world
}

/// A player wearing `item` in its active slot, at `position`, in the air.
fn wearing(item_id: ItemId, position: Vec3) -> Player {
    let id: PlayerId = 1;
    let mut player = Player::new(id, "grappler".into(), position, Transform::default());
    player.inventory.inner.insert(
        ACTIVE_SLOT,
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb: 1,
        },
    );
    player.on_ground = false;
    player
}

/// A player wearing a chain grapple in its active slot, at `position`, in the air.
fn grappler(position: Vec3) -> Player {
    wearing(ItemId::ChainGrapple, position)
}

/// An input of `delta_ms` with `actions` held, the player looking along `look`.
fn input(actions: &[NetworkAction], look: Vec3, delta_ms: u64) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms,
        inputs: actions.iter().cloned().collect(),
        camera: Transform::default().looking_to(look, Vec3::Y),
        ..default()
    }
}

fn run(
    player: &mut Player,
    world: &ChunkMap,
    actions: &[NetworkAction],
    look: Vec3,
    frames: u32,
) -> Vec<MovementOutcome> {
    let input = input(actions, look, 16);
    (0..frames)
        .map(|_| simulate_player_movement(player, world, &input))
        .collect()
}

/// A press of the key of the accessory looking along `look`, then the key let go.
fn tap(player: &mut Player, world: &ChunkMap, look: Vec3) {
    run(player, world, &[NetworkAction::UseAccessory], look, 1);
    run(player, world, &[], look, 1);
}

/// The look from the eyes of `player` to `at`.
fn toward(player: &Player, at: Vec3) -> Vec3 {
    (at - player.eye_position()).normalize()
}

/// A player 12 blocks under the ceiling and 6 to its side of the point it hooks with a tap.
fn hooked(world: &ChunkMap) -> Player {
    let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
    let look = toward(&player, Vec3::new(6.5, 90.0, 0.5));
    tap(&mut player, world, look);
    assert!(player.footwork.rope.is_some(), "{:?}", player.footwork);
    player
}

fn energy(player: &Player, anchor: Vec3) -> f32 {
    player.velocity.length_squared() / 2.0 - GRAVITY * (player.position.y - anchor.y)
}

#[test]
fn the_hook_catches_on_the_first_solid_block_within_reach_and_misses_beyond() {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-8, 48, -48), IVec3::new(7, 111, 7));
    // A vine and tall grass do not stop it; a stone wall 10 blocks ahead does
    world.set_block(
        IVec3::new(0, 70, -4),
        BlockData::new(BlockId::Vine, BlockDirection::Front),
    );
    world.fill_box(
        IVec3::new(-2, 69, -10),
        IVec3::new(2, 72, -10),
        BlockId::Stone,
    );
    let eye = Vec3::new(0.5, 70.5, 0.5);
    let hook = aim_hook(&world, eye, Vec3::NEG_Z, GRAPPLE_REACH).expect("a hit");
    assert_eq!(hook.block, IVec3::new(0, 70, -10));
    assert!(
        (hook.point - Vec3::new(0.5, 70.5, -9.0)).length() < 1e-4,
        "{hook:?}"
    );
    // On the face toward the thrower, along the ray itself
    assert_eq!(hook.face, IVec3::Z);
    assert!(!hook.assisted);
    // Moved back, the wall is 20 blocks away: out of reach, and so is all of the cone
    let far = eye + Vec3::Z * 10.0;
    assert_eq!(aim_hook(&world, far, Vec3::NEG_Z, GRAPPLE_REACH), None);
    // Just within it
    let near = Vec3::new(0.5, 70.5, -9.0 + GRAPPLE_REACH - 0.01);
    assert!(aim_hook(&world, near, Vec3::NEG_Z, GRAPPLE_REACH).is_some());
}

#[test]
fn a_ray_that_catches_nothing_is_helped_by_the_cone_to_the_nearest_point_around_it() {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-16, 48, -48), IVec3::new(15, 111, 15));
    // A thin post 12 blocks ahead, its edge 2.5° off the look
    world.fill_box(
        IVec3::new(0, 60, -12),
        IVec3::new(0, 80, -12),
        BlockId::Stone,
    );
    let eye = Vec3::new(-0.025, 70.5, 0.5);
    let off = |degrees: f32| Vec3::new(-degrees.to_radians().sin(), 0.0, -1.0).normalize();
    let hook = aim_hook(&world, eye, off(2.5), GRAPPLE_REACH).expect("helped");
    assert!(hook.assisted, "{hook:?}");
    assert_eq!(hook.block, IVec3::new(0, 70, -12));
    // Further off than the cone, nothing
    assert_eq!(aim_hook(&world, eye, off(8.0), GRAPPLE_REACH), None);
    // A ray that catches something is never helped, even when the cone finds nearer
    world.fill_box(
        IVec3::new(-6, 60, -30),
        IVec3::new(-6, 80, -30),
        BlockId::Stone,
    );
    let wide = Vec3::new(-6.0 + 0.5, 70.5, -30.0) - eye;
    let ahead = aim_hook(&world, eye, wide, 40.0).expect("a hit");
    assert!(!ahead.assisted && ahead.block.z == -30, "{ahead:?}");
}

#[test]
fn a_press_throws_once_and_a_miss_waits_for_the_next_press() {
    let world = ceiling_world();
    let mut player = grappler(Vec3::new(0.5, 70.0, 0.5));
    // Looking at the horizon, nothing within reach: a miss, which the client shows
    run(
        &mut player,
        &world,
        &[NetworkAction::UseAccessory],
        Vec3::X,
        1,
    );
    assert_eq!(player.footwork.rope, None);
    assert!(player.footwork.throw_ms > 0);
    // Still held and turned up toward the ceiling, the press is spent: no throw
    player.position.y = 80.0;
    player.velocity = Vec3::ZERO;
    run(
        &mut player,
        &world,
        &[NetworkAction::UseAccessory],
        Vec3::Y,
        2,
    );
    assert_eq!(player.footwork.rope, None);
    // Let go and pressed again
    run(&mut player, &world, &[], Vec3::Y, 1);
    tap(&mut player, &world, Vec3::Y);
    let rope = player.footwork.rope.expect("hooked");
    assert_eq!(rope.block.y, 90);
    assert_eq!(rope.face, IVec3::NEG_Y);
    assert!((rope.anchor.y - 90.0).abs() < 1e-4);
}

#[test]
fn no_hook_goes_through_a_block() {
    let mut world = ceiling_world();
    // A slab of glass between the player and the ceiling
    world.fill_box(IVec3::new(-4, 84, -4), IVec3::new(4, 84, 4), BlockId::Glass);
    let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
    tap(&mut player, &world, Vec3::Y);
    assert_eq!(
        player.footwork.rope.expect("hooked").block,
        IVec3::new(0, 84, 0)
    );
    // A player wearing no grapple throws nothing
    let mut empty = grappler(Vec3::new(0.5, 78.0, 0.5));
    empty.inventory.inner.clear();
    tap(&mut empty, &world, Vec3::Y);
    assert!(empty.footwork.rope.is_none());
}

#[test]
fn only_the_key_of_the_accessory_throws_and_only_from_the_active_slot() {
    let world = ceiling_world();
    let throws = |player: &mut Player, actions: &[NetworkAction]| {
        run(player, &world, actions, Vec3::Y, 1);
        run(player, &world, &[], Vec3::Y, 1);
        player.footwork.rope.is_some()
    };
    let under = Vec3::new(0.5, 80.0, 0.5);
    // Worn, the use button throws nothing, the key does
    let mut worn = grappler(under);
    assert!(!throws(&mut worn, &[NetworkAction::RightClick]));
    assert!(throws(&mut worn, &[NetworkAction::UseAccessory]));
    // Held in the hand, neither does
    let mut held = grappler(under);
    let grapple = held.inventory.inner.remove(&ACTIVE_SLOT).unwrap();
    held.inventory.inner.insert(0, grapple);
    assert!(!throws(&mut held, &[NetworkAction::RightClick]));
    assert!(!throws(&mut held, &[NetworkAction::UseAccessory]));
    // Worn, where the rule forbids it
    let mut forbidden = grappler(under);
    forbidden.forbidden_moves.grappling = true;
    assert!(!throws(&mut forbidden, &[NetworkAction::UseAccessory]));
    // Taken out of the slot, the chain is let go
    let mut player = grappler(under);
    assert!(throws(&mut player, &[NetworkAction::UseAccessory]));
    player.inventory.inner.remove(&ACTIVE_SLOT);
    run(&mut player, &world, &[], Vec3::Y, 1);
    assert!(player.footwork.rope.is_none());
}

#[test]
fn the_chain_holds_on_its_own_through_a_swing_that_passes_under_the_hook() {
    let world = ceiling_world();
    let mut player = hooked(&world);
    let rope = player.footwork.rope.unwrap();
    let start = player.position;
    let (mut lowest, mut farthest_x, mut longest) = (f32::MAX, f32::MIN, 0.0_f32);
    // No key held: the hook holds
    for _ in 0..200 {
        run(&mut player, &world, &[], Vec3::X, 1);
        let length = player.position.distance(rope.anchor);
        longest = longest.max(length);
        lowest = lowest.min(player.position.y);
        farthest_x = farthest_x.max(player.position.x);
    }
    assert!(player.footwork.rope.is_some());
    assert!(
        longest < rope.length + 0.05,
        "{longest} for {}",
        rope.length
    );
    // It went under the hook, at the bottom of the circle, and up the other side
    assert!(lowest < rope.anchor.y - rope.length + 0.1, "{lowest}");
    assert!(farthest_x > rope.anchor.x + 3.0, "{farthest_x}");
    // No energy came from nowhere: never higher than it started
    assert!(player.position.y < start.y + 0.1);
}

#[test]
fn a_swing_keeps_most_of_its_energy_and_never_grows_on_its_own() {
    let world = ceiling_world();
    let mut player = hooked(&world);
    let anchor = player.footwork.rope.unwrap().anchor;
    let start = energy(&player, anchor);
    let mut high = f32::MIN;
    for frame in 0..400 {
        run(&mut player, &world, &[], Vec3::X, 1);
        let now = energy(&player, anchor);
        assert!(now < start + 0.5, "frame {frame}: {now}");
        if player.position.x > anchor.x {
            high = high.max(player.position.y);
        }
    }
    // The swing rose on the other side to most of its height, 78
    assert!(high > 76.5, "it rose to {high} only");
}

#[test]
fn a_held_key_pulls_the_chain_in_gathering_speed_and_stops_the_player_when_let_go() {
    let world = ceiling_world();
    let mut player = grappler(Vec3::new(0.5, 74.0, 0.5));
    let look = toward(&player, Vec3::new(0.5, 90.0, 0.5));
    // A tap holds without pulling
    tap(&mut player, &world, look);
    let caught = player.footwork.rope.unwrap().length;
    run(&mut player, &world, &[], look, 10);
    assert!(player.footwork.rope.unwrap().length >= caught - 1e-3);
    // Held, it pulls once the hold is long enough, faster and faster
    let held = [NetworkAction::UseAccessory];
    run(&mut player, &world, &held, look, 9);
    let early = player.footwork.rope.unwrap().length;
    assert!(early > caught - 0.5, "{early} from {caught}");
    run(&mut player, &world, &held, look, 6);
    let a = player.footwork.rope.unwrap().length;
    run(&mut player, &world, &held, look, 6);
    let b = player.footwork.rope.unwrap().length;
    run(&mut player, &world, &held, look, 6);
    let c = player.footwork.rope.unwrap().length;
    assert!(a - b > 0.0 && b - c > a - b, "{a} {b} {c}");
    // Never faster than the top pull
    assert!(
        player.velocity.length() < GRAPPLE_PULL_TOP + 1.0,
        "{}",
        player.velocity
    );
    // Let go of the key: the chain stays, and the player stops rising toward the hook
    run(&mut player, &world, &[], look, 2);
    assert!(player.footwork.rope.is_some());
    assert!(player.velocity.y < 1.0, "{}", player.velocity);
    // Held long enough, it is in to its least length
    run(&mut player, &world, &held, look, 120);
    let rope = player.footwork.rope.unwrap();
    assert_eq!(rope.length, ROPE_MIN_LENGTH);
    assert!(player.position.distance(rope.anchor) < ROPE_MIN_LENGTH + 0.1);
}

#[test]
fn a_press_of_jump_lets_go_with_a_hop_and_the_speed_of_the_swing() {
    let world = ceiling_world();
    let mut player = hooked(&world);
    // Swung down to the bottom of the circle, fast
    let mut frames = 0;
    while player.position.x < player.footwork.rope.unwrap().anchor.x {
        run(&mut player, &world, &[], Vec3::X, 1);
        frames += 1;
        assert!(frames < 200);
    }
    let swing = player.velocity;
    assert!(swing.x > 8.0, "{swing}");
    let press = [NetworkAction::JumpOrFlyUp, NetworkAction::Glide];
    run(&mut player, &world, &press, Vec3::X, 1);
    assert_eq!(player.footwork.rope, None);
    assert!(
        (player.velocity.x - swing.x).abs() < 0.5,
        "{} from {swing}",
        player.velocity
    );
    assert!(player.velocity.y > GRAPPLE_HOP - 1.0, "{}", player.velocity);
    // The press is spent on it: held on, it jumps nothing more
    run(
        &mut player,
        &world,
        &[NetworkAction::JumpOrFlyUp],
        Vec3::X,
        1,
    );
    assert!(!player.footwork.jump_spent || player.footwork.jump_buffer_ms == 0);
    // It flies on with it, the air keeps it
    let x = player.position.x;
    run(&mut player, &world, &[], Vec3::X, 30);
    assert!(
        player.position.x - x > swing.x * 0.45,
        "{}",
        player.position.x - x
    );
}

#[test]
fn a_hook_thrown_from_flat_ground_lifts_the_player_into_a_swing_over_the_ground() {
    let mut world = flat_world();
    // An arch whose underside is 10 blocks over the ground, from x = -10 to 10
    world.fill_box(
        IVec3::new(-10, 74, -10),
        IVec3::new(10, 75, -2),
        BlockId::Stone,
    );
    let mut player = grappler(Vec3::new(0.5, 64.9, 8.5));
    player.on_ground = true;
    run(&mut player, &world, &[], Vec3::NEG_Z, 5);
    assert!(player.on_ground);
    let look = toward(&player, Vec3::new(0.5, 74.0, -2.5));
    tap(&mut player, &world, look);
    let rope = player.footwork.rope.expect("hooked");
    let anchor = rope.anchor;
    let (mut lowest_feet, mut farthest) = (f32::MAX, f32::MAX);
    for frame in 0..150 {
        run(&mut player, &world, &[], Vec3::NEG_Z, 1);
        assert!(player.footwork.rope.is_some(), "frame {frame}");
        if frame > 3 {
            assert!(!player.on_ground, "frame {frame}: {}", player.position);
            lowest_feet = lowest_feet.min(player.position.y - player.height / 2.0);
        }
        farthest = farthest.min(player.position.z);
    }
    // Over the ground the whole swing, and on past under the hook
    assert!(lowest_feet > 64.5, "{lowest_feet}");
    assert!(farthest < anchor.z - 3.0, "{farthest}");
}

#[test]
fn a_hook_thrown_jumping_off_a_ledge_toward_a_landing_swings_at_once_without_lifting() {
    // A ledge whose top is y = 70, its edge at z = 0, over the void; a beam 7 blocks over it
    // and 6 out; past it, a landing as high, where the swing rises to just over it
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-16, 40, -32), IVec3::new(15, 95, 15));
    world.fill_box(IVec3::new(-4, 69, 0), IVec3::new(4, 69, 8), BlockId::Stone);
    world.fill_box(
        IVec3::new(-4, 77, -7),
        IVec3::new(4, 77, -6),
        BlockId::Stone,
    );
    world.fill_box(
        IVec3::new(-4, 69, -18),
        IVec3::new(4, 69, -13),
        BlockId::Stone,
    );
    // At the edge, rising from a sprint jump, a block over the ledge: its box still over it
    let mut player = grappler(Vec3::new(0.5, 71.85, 0.3));
    player.velocity = Vec3::new(0.0, 6.0, -6.5);
    let look = toward(&player, Vec3::new(0.5, 77.0, -6.0));
    tap(&mut player, &world, look);
    let rope = player.footwork.rope.expect("hooked");
    assert_eq!(rope.lift_to, None, "{rope:?}");
    // It falls into the swing and through the bottom fast, under the beam, with no stop
    let (mut fastest, mut slowest, mut farthest): (f32, f32, f32) = (0.0, f32::MAX, 0.0);
    for frame in 0..70 {
        run(&mut player, &world, &[], Vec3::NEG_Z, 1);
        assert!(player.footwork.rope.is_some());
        fastest = fastest.max(player.velocity.length());
        if frame < 10 {
            slowest = slowest.min(player.velocity.length());
        }
        farthest = farthest.min(player.position.z);
    }
    assert!(slowest > 4.0, "stopped: {slowest}");
    assert!(fastest > 12.0, "{fastest}");
    assert!(farthest < rope.anchor.z - 1.0, "{farthest}");
}

#[test]
fn a_hook_thrown_running_in_the_air_swings_at_the_speed_of_the_run() {
    let world = ceiling_world();
    // Off a ledge, running: the run is the walk of the keys, none of it in the velocity
    let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
    assert!(!player.on_ground);
    let look = toward(&player, Vec3::new(6.5, 90.0, 0.5));
    let keys = [
        NetworkAction::MoveForward,
        NetworkAction::Sprint,
        NetworkAction::UseAccessory,
    ];
    run(&mut player, &world, &keys, look, 1);
    assert!(player.footwork.rope.is_some(), "{:?}", player.footwork);
    // The chain keeps the run: the keys walk no more on it
    let along = player
        .velocity
        .with_y(0.0)
        .dot(look.with_y(0.0).normalize());
    assert!(along > 5.0, "{along}");
}

#[test]
fn a_hook_caught_in_a_fall_swings_on_at_its_speed() {
    let world = ceiling_world();
    let mut player = grappler(Vec3::new(0.5, 82.0, 0.5));
    player.velocity = Vec3::new(0.0, -15.0, 0.0);
    // The ceiling 45° up ahead
    let look = toward(&player, Vec3::new(0.5, 90.0, -7.5));
    run(&mut player, &world, &[NetworkAction::UseAccessory], look, 1);
    assert!(player.footwork.rope.is_some());
    assert!(player.velocity.length() > 14.5, "{}", player.velocity);
    // Along the chain's circle: nothing away from the hook
    let out = (player.position - player.footwork.rope.unwrap().anchor).normalize();
    assert!(player.velocity.dot(out).abs() < 0.5, "{}", player.velocity);
}

#[test]
fn forward_held_grows_a_swing_toward_the_look_and_back_calms_it() {
    let world = ceiling_world();
    // Hanging still 6 blocks under the ceiling
    let mut player = grappler(Vec3::new(0.5, 84.0, 0.5));
    tap(&mut player, &world, Vec3::Y);
    run(&mut player, &world, &[], Vec3::NEG_Z, 30);
    let anchor = player.footwork.rope.unwrap().anchor;
    let angle = |player: &Player| {
        let offset = player.position - anchor;
        offset.xz().length().atan2(-offset.y).to_degrees()
    };
    let mut widest = 0.0_f32;
    for _ in 0..180 {
        run(
            &mut player,
            &world,
            &[NetworkAction::MoveForward],
            Vec3::NEG_Z,
            1,
        );
        widest = widest.max(angle(&player));
    }
    assert!(widest > 35.0, "{widest}°");
    // It swung along the look, not across it
    assert!(player.position.x.abs() < 0.6, "{}", player.position);
    // Back held calms it down
    run(
        &mut player,
        &world,
        &[NetworkAction::MoveBackward],
        Vec3::NEG_Z,
        180,
    );
    let mut calm = 0.0_f32;
    for _ in 0..60 {
        run(
            &mut player,
            &world,
            &[NetworkAction::MoveBackward],
            Vec3::NEG_Z,
            1,
        );
        calm = calm.max(angle(&player));
    }
    assert!(calm < 6.0, "{calm}°");
}

#[test]
fn sneak_lets_the_chain_out_up_to_the_reach() {
    let world = ceiling_world();
    let mut player = grappler(Vec3::new(0.5, 84.0, 0.5));
    tap(&mut player, &world, Vec3::Y);
    let before = player.footwork.rope.unwrap().length;
    run(
        &mut player,
        &world,
        &[NetworkAction::SneakOrFlyDown],
        Vec3::Y,
        30,
    );
    let after = player.footwork.rope.unwrap().length;
    assert!(after > before + 2.0, "{after} from {before}");
    run(
        &mut player,
        &world,
        &[NetworkAction::SneakOrFlyDown],
        Vec3::Y,
        300,
    );
    // Out to the reach, no further
    let rope = player.footwork.rope.unwrap();
    assert_eq!(rope.length, GRAPPLE_REACH);
    assert!(player.position.distance(rope.anchor) < GRAPPLE_REACH + 0.05);
}

/// A cliff whose top is y = 78, 14 over the ground, its face at z = -4 toward +z.
fn cliff_world() -> ChunkMap {
    let mut world = flat_world();
    world.fill_box(
        IVec3::new(-20, 64, -20),
        IVec3::new(20, 77, -5),
        BlockId::Stone,
    );
    world
}

#[test]
fn a_pull_to_a_hook_under_a_lip_sets_the_player_down_on_top_and_a_tap_does_not() {
    let world = cliff_world();
    let start = Vec3::new(0.5, 64.9, -0.5);
    let lip = Vec3::new(0.5, 77.0, -4.0);
    // Held: pulled up, then onto the top
    let mut puller = grappler(start);
    run(&mut puller, &world, &[], Vec3::NEG_Z, 5);
    let look = toward(&puller, lip);
    let mut topped = false;
    for _ in 0..120 {
        run(&mut puller, &world, &[NetworkAction::UseAccessory], look, 1);
        if puller.on_ground && puller.position.y > 78.0 {
            topped = true;
            break;
        }
    }
    assert!(topped, "{} {:?}", puller.position, puller.footwork.rope);
    assert!(puller.position.z < -4.0, "{}", puller.position);
    assert!(puller.footwork.rope.is_none());
    // Tapped: it hangs on the face, never set on top
    let mut tapper = grappler(start);
    run(&mut tapper, &world, &[], Vec3::NEG_Z, 5);
    let look = toward(&tapper, lip);
    tap(&mut tapper, &world, look);
    run(&mut tapper, &world, &[], Vec3::NEG_Z, 120);
    assert!(tapper.footwork.rope.is_some());
    assert!(tapper.position.y < 78.0, "{}", tapper.position);
}

#[test]
fn a_ledge_is_the_top_of_a_block_or_its_side_near_the_top() {
    let mut world = cliff_world();
    // A block hanging under the air, 6 over the ground
    world.set_block(
        IVec3::new(0, 70, 8),
        BlockData::new(BlockId::Stone, BlockDirection::Front),
    );
    let player = grappler(Vec3::new(0.5, 66.0, -0.5));
    let turned = Turned::new(&world, crate::gravity::Gravity::Down);
    let ledge =
        |anchor: Vec3, cell: IVec3, face: Vec3| ledge_stand(&player, &turned, anchor, cell, face);
    // On the side, 1 under the top: a ledge, set down on top of the column
    let side = IVec3::new(0, 76, -5);
    let stand = ledge(Vec3::new(0.5, 76.5, -4.0), side, Vec3::Z).expect("ledge");
    assert!(
        (stand.y - (78.0 + player.height / 2.0)).abs() < 0.05,
        "{stand}"
    );
    assert!(stand.z < -4.0);
    // On the very edge of the lip, said to be under the block on top: the same
    let edge = ledge(
        Vec3::new(0.5, 77.0, -4.0),
        IVec3::new(0, 77, -5),
        Vec3::NEG_Y,
    );
    assert_eq!(edge, Some(stand));
    // On the side, 6 under the top: no ledge
    let low = IVec3::new(0, 71, -5);
    assert_eq!(ledge(Vec3::new(0.5, 71.5, -4.0), low, Vec3::Z), None);
    // On the top: a ledge where it caught
    let on_top = ledge(Vec3::new(0.5, 78.0, -8.0), IVec3::new(0, 77, -9), Vec3::Y).expect("top");
    assert!((on_top.xz() - Vec2::new(0.5, -8.0)).length() < 1e-4);
    // Under a block over the air: none
    let under = ledge(Vec3::new(0.5, 70.0, 8.5), IVec3::new(0, 70, 8), Vec3::NEG_Y);
    assert_eq!(under, None);
}

#[test]
fn on_the_chain_a_press_hooks_again_elsewhere_and_a_miss_keeps_the_chain() {
    let world = ceiling_world();
    let mut player = hooked(&world);
    let first = player.footwork.rope.unwrap();
    run(&mut player, &world, &[], Vec3::X, 10);
    // At the horizon, nothing: the chain stays
    tap(&mut player, &world, Vec3::X);
    assert_eq!(player.footwork.rope.unwrap().anchor, first.anchor);
    // Up and behind: a new hook there
    let other = Vec3::new(-4.5, 90.0, 0.5);
    let look = toward(&player, other);
    tap(&mut player, &world, look);
    let second = player.footwork.rope.unwrap();
    assert!(second.anchor.distance(other) < 1.0, "{second:?}");
}

#[test]
fn a_hook_folds_the_wings_a_jump_lets_go_and_the_next_opens_them() {
    let world = ceiling_world();
    let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
    let elytra = ItemId::Elytra;
    player.inventory.inner.insert(
        crate::players::accessories::BACK_SLOT,
        ItemStack {
            item_id: elytra,
            item_type: elytra.get_default_type(),
            nb: 1,
        },
    );
    let press = [NetworkAction::JumpOrFlyUp, NetworkAction::Glide];
    run(&mut player, &world, &[], Vec3::X, 5);
    run(&mut player, &world, &press, Vec3::X, 1);
    run(&mut player, &world, &[], Vec3::X, 1);
    assert!(player.is_gliding);
    // A hook caught folds them
    let up = toward(&player, Vec3::new(6.5, 90.0, 0.5));
    tap(&mut player, &world, up);
    assert!(player.footwork.rope.is_some() && !player.is_gliding);
    run(&mut player, &world, &[], Vec3::X, 30);
    // A press of jump lets go, and opens nothing
    run(&mut player, &world, &press, Vec3::X, 1);
    assert!(player.footwork.rope.is_none() && !player.is_gliding);
    run(&mut player, &world, &[], Vec3::X, 1);
    // The next opens them, on the speed of the swing
    let swing = player.velocity;
    run(&mut player, &world, &press, Vec3::X, 1);
    assert!(player.is_gliding);
    assert!(
        player.velocity.xz().length() > swing.xz().length() * 0.8,
        "{}",
        player.velocity
    );
}

#[test]
fn the_chain_breaks_when_its_block_goes() {
    let mut world = ceiling_world();
    let mut player = hooked(&world);
    let rope = player.footwork.rope.unwrap();
    run(&mut player, &world, &[], Vec3::X, 5);
    assert!(player.footwork.rope.is_some());
    world.set_block(
        rope.block,
        BlockData::new(BlockId::Vine, BlockDirection::Front),
    );
    run(&mut player, &world, &[], Vec3::X, 1);
    assert_eq!(player.footwork.rope, None);
}

#[test]
fn the_chain_is_let_go_in_flight_and_when_forbidden_or_dead() {
    let world = ceiling_world();
    let mut flyer = hooked(&world);
    flyer.game_mode = crate::players::game_mode::GameMode::Creative;
    flyer.is_flying = true;
    run(&mut flyer, &world, &[], Vec3::X, 1);
    assert_eq!(flyer.footwork.rope, None);
    let mut forbidden = hooked(&world);
    forbidden.forbidden_moves.grappling = true;
    run(&mut forbidden, &world, &[], Vec3::X, 1);
    assert_eq!(forbidden.footwork.rope, None);
    let mut dead = hooked(&world);
    dead.health = 0;
    run(&mut dead, &world, &[], Vec3::X, 1);
    assert_eq!(dead.footwork.rope, None);
}

#[test]
fn a_swing_over_a_floor_under_its_bottom_takes_the_chain_in_to_pass_over_it() {
    let mut world = ceiling_world();
    // A floor whose top is 80, 10 under the hook: the chain caught is 9.5 long
    world.fill_box(
        IVec3::new(-40, 64, -40),
        IVec3::new(40, 79, 40),
        BlockId::Stone,
    );
    let mut player = grappler(Vec3::new(-8.5, 87.0, 0.5));
    let look = toward(&player, Vec3::new(0.5, 90.0, 0.5));
    tap(&mut player, &world, look);
    let caught = player.footwork.rope.expect("hooked");
    let mut lowest_feet = f32::MAX;
    for _ in 0..200 {
        let outcome = run(&mut player, &world, &[], Vec3::X, 1)[0];
        assert_eq!(outcome.fallen, None);
        lowest_feet = lowest_feet.min(player.position.y - player.height / 2.0);
    }
    assert!(player.footwork.rope.unwrap().length < caught.length - 0.5);
    assert!(lowest_feet > 80.5, "{lowest_feet}");
}

#[test]
fn a_fall_after_letting_go_hurts_by_its_speed() {
    let world = ceiling_world();
    let mut player = hooked(&world);
    // Let go at once, high over the floor at 64: it falls 14 blocks
    run(
        &mut player,
        &world,
        &[NetworkAction::JumpOrFlyUp, NetworkAction::Glide],
        Vec3::X,
        1,
    );
    let mut fallen = None;
    for _ in 0..200 {
        fallen = fallen.or(run(&mut player, &world, &[], Vec3::X, 1)[0].fallen);
    }
    let fallen = fallen.expect("landed");
    assert!(fallen > 10.0 && fallen < 18.0, "{fallen}");
}

/// The swing of `the_chain_holds_...`, in inputs of `delta_ms`, the player rebuilt from its
/// `MovementState` (as a client takes its server's) at input `handover`: pushed forward, pulled,
/// pushed to the right.
fn the_swing(delta_ms: u64, handover: Option<usize>) -> Vec<MovementState> {
    let world = ceiling_world();
    let mut player = hooked(&world);
    let actions = |i: usize| -> Vec<NetworkAction> {
        let at = i * delta_ms as usize;
        let mut held = vec![];
        if (600..1000).contains(&at) {
            held.push(NetworkAction::MoveForward);
        }
        if (1000..1400).contains(&at) {
            held.push(NetworkAction::UseAccessory);
        }
        if (1600..2000).contains(&at) {
            held.push(NetworkAction::MoveRight);
        }
        held
    };
    let frames = 3000 / delta_ms as usize;
    (0..frames)
        .map(|i| {
            if handover == Some(i) {
                let state = player.movement_state();
                let mut rebuilt = grappler(Vec3::ZERO);
                rebuilt.set_movement_state(state);
                player = rebuilt;
            }
            let held = actions(i);
            let input = input(&held, Vec3::X, delta_ms);
            simulate_player_movement(&mut player, &world, &input);
            player.movement_state()
        })
        .collect()
}

#[test]
fn a_player_rebuilt_from_its_state_mid_swing_swings_the_same() {
    let whole = the_swing(16, None);
    let rebuilt = the_swing(16, Some(70));
    assert_eq!(whole, rebuilt);
    assert!(whole[70].footwork.rope.is_some());
}

#[test]
fn other_frame_splits_swing_close() {
    let fine = the_swing(10, None);
    let coarse = the_swing(50, None);
    // At 1.5 s, the same moment
    let (fine, coarse) = (&fine[150], &coarse[30]);
    assert!(fine.footwork.rope.is_some() && coarse.footwork.rope.is_some());
    let apart = fine.position.distance(coarse.position);
    assert!(apart < 1.5, "{} and {}", fine.position, coarse.position);
}
