use super::*;
use crate::gravity::Gravity;
use crate::players::accessories::{PASSIVE_SLOTS, PASSIVE_SLOT_START};
use crate::players::constants::{CLIMB_REFILL, WALL_KICK_UP};
use crate::players::inventory::OFFHAND_SLOT;
use crate::players::movement::{move_in_frame, simulate_player_movement, MovementOutcome};
use crate::players::PLAYER_HEIGHT;
use crate::world::{BlockData, BlockDirection, BlockId, ChunkMap, ItemId, ItemStack};

/// Inputs of 50 ms.
const DELTA_MS: u64 = 50;
/// The height of the centre of a player standing on the floor, whose top is at y = 64.
const STANDING: f32 = 64.0 + PLAYER_HEIGHT / 2.0 + 1e-3;
/// The centre of a player with its front against the wall, whose face is at z = -1.
const AGAINST: f32 = -1.0 + 0.4 + 1e-3;

/// A stone floor whose top is at y = 64, and a wall of stone whose face is at z = -1, `height`
/// blocks over the floor, along x, its top 18 blocks deep.
fn wall(height: i32) -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-32, 48, -32), IVec3::new(31, 111, 31));
    world.fill_box(
        IVec3::new(-20, 60, -20),
        IVec3::new(20, 63, 20),
        BlockId::Stone,
    );
    world.fill_box(
        IVec3::new(-20, 64, -20),
        IVec3::new(20, 63 + height, -2),
        BlockId::Stone,
    );
    world
}

fn axe() -> ItemStack {
    ItemStack {
        item_id: ItemId::IceAxe,
        item_type: ItemId::IceAxe.get_default_type(),
        nb: 1,
    }
}

/// A player standing on the floor before the wall, the ice axes worn in its first passive slot.
fn climber() -> Player {
    let mut player = Player::new(
        1,
        "climber".into(),
        Vec3::new(0.5, STANDING, AGAINST),
        Transform::default(),
    );
    player.inventory.inner.insert(PASSIVE_SLOT_START, axe());
    player.on_ground = true;
    player
}

/// An input with `actions` held, looking at the wall (north, -Z).
fn input(actions: &[NetworkAction]) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms: DELTA_MS,
        inputs: actions.iter().cloned().collect(),
        camera: Transform::default(),
        ..default()
    }
}

fn run(
    player: &mut Player,
    world: &ChunkMap,
    actions: &[NetworkAction],
    inputs: u32,
) -> Vec<MovementOutcome> {
    let input = input(actions);
    (0..inputs)
        .map(|_| simulate_player_movement(player, world, &input))
        .collect()
}

const FORWARD: [NetworkAction; 1] = [NetworkAction::MoveForward];
/// Into the wall, jump held.
const JUMP_FORWARD: [NetworkAction; 2] = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];

/// Jumps from the floor into the wall, jump held, until the axes catch it: the inputs it took,
/// the press of jump first.
fn catch(player: &mut Player, world: &ChunkMap) -> u32 {
    let press = [
        NetworkAction::MoveForward,
        NetworkAction::JumpOrFlyUp,
        NetworkAction::Glide,
    ];
    run(player, world, &press, 1);
    assert!(player.footwork.cling.is_none(), "not on the ground");
    for inputs in 2..20 {
        run(player, world, &JUMP_FORWARD, 1);
        if player.footwork.cling.is_some() {
            return inputs;
        }
    }
    panic!("no catch: {:?}", player.footwork);
}

/// A climber clinging to the wall `up` blocks over where it caught it, its stamina full.
fn clinging(world: &ChunkMap, up: f32) -> Player {
    let mut player = climber();
    catch(&mut player, world);
    let inputs = (up / CLIMB_UP_SPEED * 1000.0 / DELTA_MS as f32).round() as u32;
    run(&mut player, world, &FORWARD, inputs);
    assert!(player.footwork.cling.is_some(), "{:?}", player.footwork);
    player.footwork.climb_spent_ms = 0;
    player
}

#[test]
fn jumping_into_a_wall_jump_held_the_axes_catch_it_and_climb_at_two_blocks_a_second() {
    let world = wall(30);
    let mut player = climber();
    // Caught on the way up, as soon as the feet leave the floor
    assert_eq!(catch(&mut player, &world), 2);
    let start = player.position.y;
    assert!(start - STANDING < 0.5, "{start}");
    run(&mut player, &world, &FORWARD, 40);
    let cling = player.footwork.cling.expect("it clings, jump let go");
    assert_eq!(cling.wall, Vec3::NEG_Z);
    let risen = player.position.y - start;
    assert!((risen - 2.0 * CLIMB_UP_SPEED).abs() < 0.15, "{risen}");
    assert!(!player.on_ground && player.fall_distance == 0.0);
    // The catch bites, then each half second of climbing, the input of the catch among them
    assert_eq!(player.footwork.bites, 1 + 4);
    assert_eq!(player.footwork.climb_spent_ms, 41 * DELTA_MS as u32);
    // Still against the wall, neither in it nor away from it
    assert!(
        (player.position.z - AGAINST).abs() < 0.01,
        "{}",
        player.position
    );
}

#[test]
fn walking_into_a_wall_or_falling_along_it_without_jump_held_catches_nothing() {
    let world = wall(30);
    let caught = |player: &mut Player, actions: &[NetworkAction], inputs: u32| {
        (0..inputs).any(|_| {
            run(player, &world, actions, 1);
            player.footwork.cling.is_some()
        })
    };
    // On the floor
    let mut walker = climber();
    assert!(!caught(&mut walker, &FORWARD, 20));
    assert!(walker.on_ground);
    // Falling along the wall, pressing into it
    let mut faller = climber();
    faller.position.y += 6.0;
    faller.on_ground = false;
    assert!(!caught(&mut faller, &FORWARD, 10));
    // Jump held, it catches it
    assert!(caught(&mut faller, &JUMP_FORWARD, 1));
    assert!(faller.position.y > STANDING + 1.0, "{}", faller.position);
}

#[test]
fn a_press_of_jump_in_the_air_into_a_wall_catches_it_and_kicks_off_at_once() {
    let world = wall(30);
    let mut faller = climber();
    faller.position.y += 6.0;
    faller.on_ground = false;
    run(&mut faller, &world, &FORWARD, 3);
    let press = [
        NetworkAction::MoveForward,
        NetworkAction::JumpOrFlyUp,
        NetworkAction::Glide,
    ];
    run(&mut faller, &world, &press, 1);
    assert!(faller.footwork.cling.is_none());
    assert!(faller.footwork.kick_ms > 0, "{:?}", faller.footwork);
    assert!(
        faller.velocity.z > 0.0,
        "away from the wall: {}",
        faller.velocity
    );
}

#[test]
fn back_goes_down_faster_and_the_strafe_keys_go_along_the_wall() {
    let world = wall(30);
    let mut player = clinging(&world, 10.0);
    let start = player.position;
    run(&mut player, &world, &[NetworkAction::MoveBackward], 20);
    let down = start.y - player.position.y;
    assert!((down - CLIMB_DOWN_SPEED).abs() < 0.1, "{down}");
    let start = player.position;
    run(&mut player, &world, &[NetworkAction::MoveRight], 20);
    // Facing north, the right is east
    let along = player.position - start;
    assert!((along.x - CLIMB_SIDE_SPEED).abs() < 0.05, "{along}");
    assert!(along.y.abs() < 1e-4 && along.z.abs() < 1e-3, "{along}");
    assert!(player.footwork.cling.is_some());
}

#[test]
fn holding_still_spends_the_stamina_four_times_slower_sneak_or_no_key() {
    let world = wall(30);
    for held in [&[][..], &[NetworkAction::SneakOrFlyDown]] {
        let mut player = clinging(&world, 4.0);
        let start = player.position;
        let bites = player.footwork.bites;
        run(&mut player, &world, held, 80);
        assert!(player.footwork.cling.is_some(), "{held:?}");
        assert!(player.position.distance(start) < 1e-4, "{held:?}");
        assert_eq!(
            player.footwork.climb_spent_ms,
            80 * (DELTA_MS as u32 / CLIMB_HOLD_SHARE)
        );
        assert_eq!(player.footwork.bites, bites);
    }
}

#[test]
fn out_of_stamina_the_axes_slip_then_let_go_and_only_the_ground_gives_it_back() {
    let world = wall(40);
    let mut player = climber();
    // 10 s of climbing: 20 blocks, then no more
    let caught = catch(&mut player, &world);
    let start = player.position.y;
    run(&mut player, &world, &FORWARD, 199);
    assert_eq!(player.footwork.climb_spent_ms, CLIMB_STAMINA_MS);
    let top = player.position.y;
    assert!((top - start - 19.9).abs() < 0.2, "{top} from {start}");
    assert_eq!(caught, 2);
    // It slips at a block a second, still on the wall, whatever the keys say
    run(&mut player, &world, &FORWARD, 20);
    assert!(player.footwork.cling.is_some());
    assert!((top - player.position.y - CLIMB_SLIP_SPEED).abs() < 0.05);
    run(&mut player, &world, &FORWARD, 10);
    assert!(player.footwork.cling.is_none(), "it let go");
    // Falling, it catches nothing, jump held: the stamina is spent
    run(&mut player, &world, &JUMP_FORWARD, 5);
    assert!(player.footwork.cling.is_none() && !player.on_ground);
    let mut landed = None;
    for _ in 0..60 {
        landed = landed.or(run(&mut player, &world, &[], 1)[0].fallen);
        if player.on_ground {
            break;
        }
    }
    assert!(player.on_ground);
    // Two seconds on the ground give it all back, the input of the landing among them
    let mut inputs = 1;
    while player.footwork.climb_spent_ms > 0 {
        landed = landed.or(run(&mut player, &world, &[], 1)[0].fallen);
        inputs += 1;
    }
    assert_eq!(inputs, CLIMB_STAMINA_MS / CLIMB_REFILL / DELTA_MS as u32);
    // The fall, held back for a roll, hurts as any
    assert!(landed.is_some_and(|fallen| fallen > 15.0), "{landed:?}");
}

#[test]
fn a_press_of_jump_kicks_off_the_wall_and_the_axes_catch_the_wall_behind() {
    // A chimney: another wall whose face is at z = 2
    let mut world = wall(30);
    world.fill_box(
        IVec3::new(-20, 64, 2),
        IVec3::new(20, 93, 4),
        BlockId::Stone,
    );
    let mut player = clinging(&world, 6.0);
    run(&mut player, &world, &[NetworkAction::Glide], 1);
    assert!(player.footwork.cling.is_none());
    // Up (less the gravity of the input) and away
    assert!(
        player.velocity.y > WALL_KICK_UP - 2.0,
        "{}",
        player.velocity
    );
    assert!(
        player.velocity.z > 0.0,
        "away from the wall: {}",
        player.velocity
    );
    // Pressing back, into the wall behind, jump held, it bites it once the kick is over
    let mut caught = None;
    let back = [NetworkAction::MoveBackward, NetworkAction::JumpOrFlyUp];
    for _ in 0..20 {
        run(&mut player, &world, &back, 1);
        caught = caught.or(player.footwork.cling);
    }
    assert_eq!(caught.map(|cling| cling.wall), Some(Vec3::Z));
}

#[test]
fn near_the_top_the_climber_mantles_onto_the_wall() {
    let world = wall(6);
    let mut player = climber();
    catch(&mut player, &world);
    run(&mut player, &world, &FORWARD, 80);
    assert!(player.on_ground, "{}", player.position);
    assert!(player.footwork.cling.is_none());
    assert!(
        (player.position.y - STANDING - 6.0).abs() < 0.01,
        "{}",
        player.position
    );
    assert!(player.position.z < -1.0, "on the top: {}", player.position);
}

#[test]
fn no_climb_with_the_axes_in_the_hands_in_a_closed_slot_or_where_the_rules_forbid_it() {
    let world = wall(30);
    // An axe in each hand, as they were held before the accessories
    let mut in_hands = climber();
    in_hands.inventory.inner.remove(&PASSIVE_SLOT_START);
    in_hands.inventory.inner.insert(0, axe());
    in_hands.inventory.inner.insert(OFFHAND_SLOT, axe());
    // In the last passive slot, closed without the buckles
    let mut closed = climber();
    closed.inventory.inner.remove(&PASSIVE_SLOT_START);
    closed
        .inventory
        .inner
        .insert(PASSIVE_SLOT_START + PASSIVE_SLOTS - 1, axe());
    let mut forbidden = climber();
    forbidden.forbidden_moves.climbing = true;
    for mut player in [in_hands, closed, forbidden] {
        for _ in 0..30 {
            run(&mut player, &world, &JUMP_FORWARD, 1);
            assert!(player.footwork.cling.is_none());
        }
        run(&mut player, &world, &[], 20);
        assert!(player.on_ground && (player.position.y - STANDING).abs() < 1e-4);
    }
    // A rule turned off mid-climb lets go, and so do the axes taken out of their slot
    let mut player = clinging(&world, 4.0);
    player.forbidden_moves.climbing = true;
    run(&mut player, &world, &FORWARD, 1);
    assert!(player.footwork.cling.is_none());
    let mut player = clinging(&world, 4.0);
    player.inventory.inner.remove(&PASSIVE_SLOT_START);
    run(&mut player, &world, &FORWARD, 1);
    assert!(player.footwork.cling.is_none());
}

#[test]
fn down_to_the_floor_the_climber_lets_go_and_stands() {
    let world = wall(30);
    let mut player = clinging(&world, 1.0);
    run(&mut player, &world, &[NetworkAction::MoveBackward], 20);
    assert!(player.footwork.cling.is_none());
    assert!(player.on_ground && (player.position.y - STANDING).abs() < 1e-3);
}

#[test]
fn a_climber_rebuilt_from_its_movement_state_climbs_the_same() {
    let world = wall(40);
    let actions = |i: usize| -> Vec<NetworkAction> {
        match i {
            0 => vec![
                NetworkAction::MoveForward,
                NetworkAction::JumpOrFlyUp,
                NetworkAction::Glide,
            ],
            1..=60 => vec![NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp],
            61..=80 => vec![NetworkAction::MoveRight],
            81..=100 => vec![],
            101..=120 => vec![NetworkAction::MoveBackward, NetworkAction::MoveLeft],
            121 => vec![NetworkAction::Glide],
            _ => vec![NetworkAction::MoveForward],
        }
    };
    let mut player = climber();
    let mut copy: Option<Player> = None;
    for i in 0..200 {
        if i == 70 {
            let mut rebuilt = climber();
            rebuilt.set_movement_state(player.movement_state());
            copy = Some(rebuilt);
        }
        let input = input(&actions(i));
        let outcome = simulate_player_movement(&mut player, &world, &input);
        if let Some(copy) = &mut copy {
            assert_eq!(simulate_player_movement(copy, &world, &input), outcome);
            assert_eq!(copy.movement_state(), player.movement_state(), "input {i}");
        }
    }
    assert!(copy.is_some_and(|copy| copy.footwork.bites > 5));
}

#[test]
fn under_every_gravity_the_axes_climb_a_wall_of_the_frame() {
    for gravity in Gravity::ALL {
        // A floor under local y = 0 and a wall from local z = -2 on, in the frame
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        for x in -8..=8 {
            for y in -2..=16 {
                for z in -8..=8 {
                    if y < 0 || z <= -2 {
                        let at = gravity.cell_to_world(IVec3::new(x, y, z));
                        world.set_block(at, BlockData::new(BlockId::Stone, BlockDirection::Front));
                    }
                }
            }
        }
        let mut player = climber();
        player.gravity = gravity;
        let local = Vec3::new(0.5, PLAYER_HEIGHT / 2.0 + 1e-3, AGAINST);
        player.position = gravity.to_world(local);
        let turned = |actions: &[NetworkAction]| {
            let mut input = input(actions);
            input.camera = Transform::from_rotation(gravity.rotation());
            input
        };
        // In the frame, as the crystals around would hold it there: a jump, then the climb
        move_in_frame(
            &mut player,
            &world,
            &turned(&[
                NetworkAction::MoveForward,
                NetworkAction::JumpOrFlyUp,
                NetworkAction::Glide,
            ]),
        );
        for _ in 0..5 {
            move_in_frame(&mut player, &world, &turned(&JUMP_FORWARD));
        }
        assert!(player.footwork.cling.is_some(), "{gravity:?}");
        let start = gravity.to_local(player.position);
        for _ in 0..40 {
            move_in_frame(&mut player, &world, &turned(&FORWARD));
        }
        let at = gravity.to_local(player.position);
        assert!(player.footwork.cling.is_some(), "{gravity:?}");
        assert!((at.y - start.y - 4.0).abs() < 0.15, "{gravity:?}: {at}");
        assert!((at.z - AGAINST).abs() < 0.01, "{gravity:?}: {at}");
    }
}
