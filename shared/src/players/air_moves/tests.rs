use super::*;
use crate::gravity::Gravity;
use crate::players::accessories::{BACK_SLOT, BUCKLES, PASSIVE_SLOT_START};
use crate::players::constants::{
    DASH_COOLDOWN_MS, DASH_EXIT, DASH_MS, GRAVITY, GUST_CHARGES, GUST_RECHARGE_MS, GUST_RECOIL,
    JUMP_VELOCITY, SPEED, SPRING_BOUNCE, SPRINT_SPEED_MULTIPLIER, VEIL_HOVER_MS,
};
use crate::players::game_mode::GameMode;
use crate::players::grapple::Rope;
use crate::players::movement::{move_in_frame, simulate_player_movement, MovementOutcome};
use crate::players::wings::WingKind;
use crate::players::{PLAYER_HEIGHT, PLAYER_WIDTH};
use crate::world::{BlockData, BlockDirection, BlockId, ItemId, ItemStack};

/// The top of the floor of the test worlds.
const FLOOR_TOP: f32 = 64.0;
/// The centre of a player standing on it.
const STANDING: f32 = FLOOR_TOP + PLAYER_HEIGHT / 2.0 + 1e-3;

const PRESS: [NetworkAction; 2] = [NetworkAction::Glide, NetworkAction::JumpOrFlyUp];
const HOLD: [NetworkAction; 1] = [NetworkAction::JumpOrFlyUp];
const RUN: [NetworkAction; 2] = [NetworkAction::MoveForward, NetworkAction::Sprint];

fn anklet() -> ItemId {
    ItemId::from_name("gust_anklet").expect("the content defines the Gust Anklet")
}

fn boots() -> ItemId {
    ItemId::from_name("rocket_boots").expect("the content defines the Rocket Boots")
}

/// A stone floor whose top is at y = 64, in chunks loaded up to y = 143.
fn flat_world() -> ChunkMap {
    let mut world =
        ChunkMap::with_loaded_region(IVec3::new(-48, 48, -160), IVec3::new(47, 143, 47));
    world.fill_box(
        IVec3::new(-48, 60, -160),
        IVec3::new(47, 63, 47),
        BlockId::Stone,
    );
    world
}

/// A player standing on the floor wearing `items` in its passive slots, all four open.
fn wearing(items: &[ItemId]) -> Player {
    let mut player = Player::new(
        1,
        "tester".into(),
        Vec3::new(0.5, STANDING, 0.5),
        Transform::default(),
    );
    player.on_ground = true;
    player.inventory.buckles = BUCKLES.to_vec();
    for (slot, &item) in (PASSIVE_SLOT_START..).zip(items) {
        player.inventory.inner.insert(slot, one(item));
    }
    player
}

fn one(item: ItemId) -> ItemStack {
    ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    }
}

fn frame(actions: &[NetworkAction]) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms: 16,
        inputs: actions.iter().cloned().collect(),
        ..default()
    }
}

fn simulate(player: &mut Player, world: &ChunkMap, actions: &[NetworkAction], inputs: u32) {
    let input = frame(actions);
    for _ in 0..inputs {
        simulate_player_movement(player, world, &input);
    }
}

fn feet(player: &Player) -> f32 {
    player.position.y - PLAYER_HEIGHT / 2.0
}

/// Jumps `player` off the floor, jump let go at once, and runs it until its jump peaks.
fn to_the_top_of_a_jump(player: &mut Player, world: &ChunkMap) {
    simulate(player, world, &PRESS, 1);
    assert!(!player.on_ground && player.velocity.y > 0.0);
    while player.velocity.y > 0.0 {
        simulate(player, world, &[], 1);
    }
}

#[test]
fn a_press_in_the_air_jumps_once_more_with_the_anklet_only() {
    let world = flat_world();
    let mut player = wearing(&[anklet()]);
    to_the_top_of_a_jump(&mut player, &world);
    let top = feet(&player);
    simulate(&mut player, &world, &PRESS, 1);
    let expected = JUMP_VELOCITY + GRAVITY * 0.016;
    assert!(
        (player.velocity.y - expected).abs() < 1e-4,
        "{}",
        player.velocity.y
    );
    assert_eq!(
        (player.footwork.air_jumps, player.footwork.air_jumped),
        (1, 1)
    );
    // A whole jump from there, and no other: a second press in the air does nothing
    let mut peak = top;
    for _ in 0..30 {
        simulate(&mut player, &world, &[], 1);
        peak = peak.max(feet(&player));
    }
    assert!((peak - top - 1.25).abs() < 0.05, "{}", peak - top);
    let falling = player.velocity.y;
    simulate(&mut player, &world, &PRESS, 1);
    assert!(player.velocity.y < falling, "{}", player.velocity.y);
    assert_eq!(player.footwork.air_jumped, 1);

    // Without the anklet, or where the rule forbids it, a press in the air does nothing
    for mut player in [wearing(&[]), {
        let mut forbidden = wearing(&[anklet()]);
        forbidden.forbidden_moves.air_jumping = true;
        forbidden
    }] {
        to_the_top_of_a_jump(&mut player, &world);
        simulate(&mut player, &world, &PRESS, 1);
        assert!(player.velocity.y < 0.0, "{}", player.velocity.y);
        assert_eq!(player.footwork.air_jumped, 0);
    }
}

#[test]
fn a_sprint_jump_with_an_air_jump_at_its_top_reaches_2_5_blocks_and_goes_6_4() {
    let world = flat_world();
    let mut player = wearing(&[anklet()]);
    simulate(&mut player, &world, &RUN, 20);
    assert!(player.is_sprinting);
    let start = player.position.z;
    let jump = [RUN.as_slice(), PRESS.as_slice()].concat();
    simulate(&mut player, &world, &jump, 1);
    let mut peak: f32 = 0.0;
    let mut pressed = false;
    for _ in 0..200 {
        let again = !pressed && player.velocity.y <= 0.0;
        pressed |= again;
        let actions = if again { jump.clone() } else { RUN.to_vec() };
        simulate(&mut player, &world, &actions, 1);
        peak = peak.max(feet(&player) - FLOOR_TOP);
        if player.on_ground {
            break;
        }
    }
    assert!(pressed && player.on_ground);
    let gone = start - player.position.z;
    assert!((2.3..2.7).contains(&peak), "{peak}");
    // A sprint's worth of the 0.99 s of air
    let sprint = SPEED * SPRINT_SPEED_MULTIPLIER;
    assert!((gone - sprint * 0.99).abs() < 0.5, "{gone}");
}

#[test]
fn an_air_jump_turns_toward_the_keys_keeping_its_speed() {
    let world = flat_world();
    let mut player = wearing(&[anklet()]);
    player.on_ground = false;
    player.position.y = 80.0;
    player.velocity = Vec3::new(0.0, -2.0, -6.0);
    // Right is +X for the camera looking north
    simulate(
        &mut player,
        &world,
        &[NetworkAction::Glide, NetworkAction::MoveRight],
        1,
    );
    let across = player.velocity.xz();
    assert!(across.x > 5.0 && across.y.abs() < 1.0, "{across}");
    assert!(across.length() <= 6.0 + 1e-3, "no speed gained: {across}");
    // With no key held, the heading stays
    let mut player = wearing(&[anklet()]);
    player.on_ground = false;
    player.position.y = 80.0;
    player.velocity = Vec3::new(0.0, -2.0, -6.0);
    simulate(&mut player, &world, &[NetworkAction::Glide], 1);
    assert!(
        (player.velocity.z + 6.0).abs() < 1e-3,
        "{}",
        player.velocity
    );
}

#[test]
fn the_air_jump_comes_back_on_the_ground_a_wall_kick_a_bounce_and_a_hooked_grapple() {
    let mut world = flat_world();
    // A wall along x whose face is at z = -1, a bounce cap at x = 20
    world.fill_box(
        IVec3::new(-10, 64, -10),
        IVec3::new(10, 80, -2),
        BlockId::Stone,
    );
    world.fill_box(
        IVec3::new(20, 63, 20),
        IVec3::new(22, 63, 22),
        BlockId::BounceMushroomCap,
    );
    let spent = |at: Vec3, items: &[ItemId]| {
        let mut player = wearing(items);
        player.on_ground = false;
        player.position = at;
        player.footwork.air_jumps = AIR_JUMPS;
        player
    };
    // On the ground
    let mut player = spent(Vec3::new(0.5, STANDING + 0.5, 0.5), &[anklet()]);
    simulate(&mut player, &world, &[], 20);
    assert!(player.on_ground);
    assert_eq!(player.footwork.air_jumps, 0);
    // A wall-kick, with the crampon soles: the kick takes the press, the air jump is back
    let crampons = ItemId::CramponSoles;
    let against = -1.0 + PLAYER_WIDTH / 2.0 + 0.1;
    let mut kicker = spent(Vec3::new(0.5, 70.0, against), &[anklet(), crampons]);
    simulate(&mut kicker, &world, &PRESS, 1);
    assert_eq!(kicker.footwork.kicks, 1);
    assert_eq!(
        (kicker.footwork.air_jumps, kicker.footwork.air_jumped),
        (0, 0)
    );
    // Then the next press in the air, away from the wall, is the air jump
    simulate(&mut kicker, &world, &[], 20);
    simulate(&mut kicker, &world, &PRESS, 1);
    assert_eq!(kicker.footwork.air_jumped, 1);
    // Off a bounce cap
    let mut bouncer = spent(Vec3::new(21.5, STANDING + 2.0, 21.5), &[anklet()]);
    let mut bounced = false;
    for _ in 0..40 {
        simulate(&mut bouncer, &world, &[], 1);
        bounced |= bouncer.footwork.bounce_ms > 0;
    }
    assert!(bounced && !bouncer.on_ground);
    assert_eq!(bouncer.footwork.air_jumps, 0);
    // Hanging from a hooked grapple
    let mut hanging = spent(Vec3::new(30.5, 75.0, 30.5), &[anklet()]);
    hanging.inventory.inner.insert(
        crate::players::accessories::ACTIVE_SLOT,
        one(ItemId::ChainGrapple),
    );
    let block = IVec3::new(30, 80, 30);
    world.set_block(block, BlockData::new(BlockId::Stone, BlockDirection::Front));
    hanging.footwork.rope = Some(Rope::new(
        Vec3::new(30.5, 80.0, 30.5),
        block,
        IVec3::NEG_Y,
        5.0,
        false,
    ));
    simulate(&mut hanging, &world, &[NetworkAction::UseAccessory], 1);
    assert!(hanging.footwork.rope.is_some());
    assert_eq!(hanging.footwork.air_jumps, 0);
}

#[test]
fn no_air_jump_on_the_wings_in_flight_in_a_liquid_or_just_off_an_edge() {
    let world = flat_world();
    // Gliding, the press flaps the wings
    let mut glider = wearing(&[anklet()]);
    glider
        .inventory
        .inner
        .insert(BACK_SLOT, one(ItemId::Elytra));
    glider.on_ground = false;
    glider.position.y = 100.0;
    glider.is_gliding = true;
    glider.velocity = Vec3::new(0.0, -3.0, -10.0);
    simulate(&mut glider, &world, &PRESS, 1);
    assert_eq!((glider.footwork.flaps, glider.footwork.air_jumped), (1, 0));
    // Flying in Creative
    let mut flyer = wearing(&[anklet()]);
    flyer.game_mode = GameMode::Creative;
    flyer.is_flying = true;
    flyer.on_ground = false;
    flyer.position.y = 100.0;
    simulate(&mut flyer, &world, &PRESS, 1);
    assert_eq!(flyer.footwork.air_jumped, 0);
    // The double tap that ends a flight is not an air jump
    let toggle = [
        NetworkAction::Glide,
        NetworkAction::JumpOrFlyUp,
        NetworkAction::ToggleFlyMode,
    ];
    simulate(&mut flyer, &world, &toggle, 1);
    assert!(!flyer.is_flying);
    assert_eq!(flyer.footwork.air_jumped, 0);
    // In water
    let mut pool = flat_world();
    pool.fill_box(IVec3::new(-5, 64, -5), IVec3::new(5, 70, 5), BlockId::Water);
    let mut swimmer = wearing(&[anklet()]);
    swimmer.on_ground = false;
    swimmer.position.y = 67.0;
    simulate(&mut swimmer, &pool, &PRESS, 1);
    assert_eq!(swimmer.footwork.air_jumped, 0);
    // Just off an edge, the press is a ground jump
    let mut walker = wearing(&[anklet()]);
    walker.on_ground = false;
    walker.position.y = STANDING + 0.3;
    walker.footwork.coyote_ms = 50;
    simulate(&mut walker, &world, &PRESS, 1);
    assert_eq!(walker.footwork.air_jumped, 0);
    assert!(walker.velocity.y > 0.0);
}

#[test]
fn with_wings_the_air_jump_takes_the_first_press_and_the_next_opens_them() {
    let world = flat_world();
    let mut player = wearing(&[anklet()]);
    player
        .inventory
        .inner
        .insert(BACK_SLOT, one(ItemId::Elytra));
    to_the_top_of_a_jump(&mut player, &world);
    simulate(&mut player, &world, &PRESS, 1);
    assert_eq!(player.footwork.air_jumped, 1);
    assert!(!player.is_gliding, "the air jump took the press");
    simulate(&mut player, &world, &HOLD, 5);
    assert!(!player.is_gliding, "a held press opens nothing");
    simulate(&mut player, &world, &[], 1);
    simulate(&mut player, &world, &PRESS, 1);
    assert!(player.is_gliding);
    assert_eq!(player.footwork.air_jumped, 1);
}

/// The highest the feet of `player` rise above the floor on a sprint jump with jump held all
/// along, until it lands.
fn held_sprint_jump(mut player: Player, world: &ChunkMap, air_jump: bool) -> (f32, Player) {
    simulate(&mut player, world, &RUN, 20);
    let held = [RUN.as_slice(), HOLD.as_slice()].concat();
    let pressed = [held.as_slice(), &[NetworkAction::Glide]].concat();
    simulate(&mut player, world, &pressed, 1);
    let mut peak: f32 = 0.0;
    let mut air_jumped = !air_jump;
    for _ in 0..400 {
        // The air jump at the top of the climb on the rockets
        let again = !air_jumped && player.velocity.y <= 0.0;
        air_jumped |= again;
        if again {
            // Let go for an input, then the press, held again
            simulate(&mut player, world, &RUN, 1);
            simulate(&mut player, world, &pressed, 1);
        } else {
            simulate(&mut player, world, &held, 1);
        }
        peak = peak.max(feet(&player) - FLOOR_TOP);
        if player.on_ground {
            break;
        }
    }
    assert!(player.on_ground);
    (peak, player)
}

#[test]
fn a_held_jump_with_the_rocket_boots_climbs_about_4_2_blocks_5_4_with_the_anklet() {
    let world = flat_world();
    let (bare, _) = held_sprint_jump(wearing(&[]), &world, false);
    assert!((bare - 1.25).abs() < 0.05, "{bare}");
    let (rockets, landed) = held_sprint_jump(wearing(&[boots()]), &world, false);
    assert!((3.8..4.6).contains(&rockets), "{rockets}");
    // All burnt, but what the input of the landing gave back
    assert!(landed.footwork.rocket_spent_ms > ROCKET_FUEL_MS - 50);
    let (both, _) = held_sprint_jump(wearing(&[boots(), anklet()]), &world, true);
    assert!((5.0..5.9).contains(&both), "{both}");
    // Where the rule forbids them, the boots push nothing
    let mut forbidden = wearing(&[boots()]);
    forbidden.forbidden_moves.rocketing = true;
    let (off, landed) = held_sprint_jump(forbidden, &world, false);
    assert!((off - 1.25).abs() < 0.05, "{off}");
    assert_eq!(landed.footwork.rocket_spent_ms, 0);
}

#[test]
fn the_fuel_lasts_a_second_and_comes_back_in_half_a_second_on_the_ground() {
    let world = flat_world();
    let mut player = wearing(&[boots()]);
    player.on_ground = false;
    player.position.y = 100.0;
    // Holding the climb at `ROCKET_ENGAGE` takes two thirds of the thrust: the second of fuel
    // lasts about one and a half
    let mut thrusts = 0;
    for _ in 0..150 {
        simulate(&mut player, &world, &HOLD, 1);
        if player.footwork.rocketing {
            thrusts += 1;
            assert!(player.velocity.y <= ROCKET_ENGAGE, "{}", player.velocity.y);
        }
    }
    assert!((85..100).contains(&thrusts), "{thrusts}");
    assert_eq!(player.footwork.rocket_spent_ms, ROCKET_FUEL_MS);
    assert_eq!(fuel_left(player.footwork.rocket_spent_ms), 0.0);
    // Out of fuel, held, it falls
    simulate(&mut player, &world, &HOLD, 10);
    assert!(!player.footwork.rocketing && player.velocity.y < -2.0);
    // Down on the ground, full in 500 ms
    player.position.y = STANDING + 0.01;
    player.velocity = Vec3::ZERO;
    // No jump kept from the press held before
    player.footwork.jump_buffer_ms = 0;
    simulate(&mut player, &world, &[], 2);
    assert!(player.on_ground);
    simulate(&mut player, &world, &[], 40);
    assert_eq!(player.footwork.rocket_spent_ms, 0);
    // In the air, nothing comes back
    let mut faller = wearing(&[boots()]);
    faller.on_ground = false;
    faller.position.y = 120.0;
    faller.footwork.rocket_spent_ms = 500;
    simulate(&mut faller, &world, &[], 20);
    assert_eq!(faller.footwork.rocket_spent_ms, 500);
}

#[test]
fn the_rockets_push_no_faster_than_they_engage_and_burn_what_they_push() {
    let mut player = wearing(&[boots()]);
    player.on_ground = false;
    player.velocity.y = ROCKET_ENGAGE - 0.45;
    assert!(thrust(&mut player, true, false, 0.1, 100));
    assert!((player.velocity.y - ROCKET_ENGAGE).abs() < 1e-5);
    // A tenth of the thrust of the input: a tenth of its fuel, rounded up
    let tenth = player.footwork.rocket_spent_ms;
    assert!((10..=11).contains(&tenth), "{tenth}");
    // Falling, they push whole
    player.velocity.y = -20.0;
    assert!(thrust(&mut player, true, false, 0.1, 100));
    assert!((player.velocity.y + 20.0 - ROCKET_THRUST * 0.1).abs() < 1e-4);
    assert_eq!(player.footwork.rocket_spent_ms, tenth + 100);
    player.velocity.y = ROCKET_ENGAGE;
    // Rising faster than `ROCKET_ENGAGE`, or not held, or blocked, they do not push
    assert!(!thrust(&mut player, true, false, 0.1, 100));
    player.velocity.y = 0.0;
    assert!(!thrust(&mut player, false, false, 0.1, 100));
    assert!(!thrust(&mut player, true, true, 0.1, 100));
    player.on_ground = true;
    assert!(!thrust(&mut player, true, false, 0.1, 100));
}

#[test]
fn the_rockets_brake_a_fall_and_soften_its_landing() {
    let world = flat_world();
    // 40 blocks of fall, jump held from 24 blocks over the floor: the second of fuel lasts
    // nearly to the ground
    let fall = |items: &[ItemId]| {
        let mut player = wearing(items);
        player.on_ground = false;
        player.position.y = STANDING + 40.0;
        let mut fallen = None;
        for _ in 0..1000 {
            let held = feet(&player) < FLOOR_TOP + 24.0;
            let actions: &[NetworkAction] = if held { &HOLD } else { &[] };
            let outcome: MovementOutcome =
                simulate_player_movement(&mut player, &world, &frame(actions));
            if outcome.fallen.is_some() {
                fallen = outcome.fallen;
                break;
            }
        }
        fallen.expect("it lands")
    };
    let free = fall(&[]);
    assert!((free - 40.0).abs() < 0.5, "{free}");
    let braked = fall(&[boots()]);
    assert!(braked < 8.0, "{braked}");
}

#[test]
fn the_fuel_comes_back_over_a_thermal_or_in_a_rising_column_but_not_over_stone() {
    // A lake of lava, its top at y = 64
    let lake = |block: BlockId| {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-32, 48, -32), IVec3::new(31, 127, 31));
        world.fill_box(
            IVec3::new(-32, 60, -32),
            IVec3::new(31, 62, 31),
            BlockId::Stone,
        );
        world.fill_box(IVec3::new(-20, 63, -20), IVec3::new(19, 63, 19), block);
        world
    };
    let fall_over = |world: &ChunkMap| {
        let mut player = wearing(&[boots()]);
        player.on_ground = false;
        player.position.y = 84.0;
        player.footwork.rocket_spent_ms = ROCKET_FUEL_MS;
        simulate(&mut player, world, &[], 30);
        assert!(!player.on_ground);
        player.footwork.rocket_spent_ms
    };
    // 30 inputs of 16 ms, 6 ms of fuel back each: about a fifth of the tank
    assert_eq!(fall_over(&lake(BlockId::Lava)), ROCKET_FUEL_MS - 30 * 6);
    assert_eq!(fall_over(&lake(BlockId::Stone)), ROCKET_FUEL_MS);
    // In a rising column, for a faller as for a glider
    let mut player = wearing(&[boots()]);
    player.on_ground = false;
    player.velocity.y = -3.0;
    player.footwork.rocket_spent_ms = 600;
    refuel(&mut player, &lake(BlockId::Stone), 0.5, 100);
    assert_eq!(
        player.footwork.rocket_spent_ms,
        600 - 100 * ROCKET_FUEL_MS / ROCKET_THERMAL_REFUEL_MS
    );
}

/// A glider on the wings `kind` with the boots worn, gliding level toward -Z at 12 blocks/s.
fn boot_glider(kind: WingKind) -> Player {
    let mut player = wearing(&[boots()]);
    player.inventory.inner.insert(BACK_SLOT, one(kind.item()));
    player.on_ground = false;
    player.position.y = 120.0;
    player.velocity = Vec3::new(0.0, -2.0, -12.0);
    player.is_gliding = true;
    player
}

#[test]
fn gliding_on_the_ember_wings_a_held_jump_pushes_forward_but_not_the_opening_press() {
    let world = flat_world();
    let speed_after = |mut player: Player, actions: &[NetworkAction]| {
        simulate(&mut player, &world, actions, 40);
        assert!(player.is_gliding);
        (player.velocity.length(), player.footwork.rocket_spent_ms)
    };
    let (glided, unspent) = speed_after(boot_glider(WingKind::Ember), &[]);
    assert_eq!(unspent, 0);
    for kind in [WingKind::Ember, WingKind::Storm] {
        let (pushed, spent) = speed_after(boot_glider(kind), &HOLD);
        // 40 inputs of 16 ms at 8 blocks/s²: about 5 blocks/s more
        assert!(pushed > glided + 3.5, "{kind:?}: {pushed} against {glided}");
        assert!(pushed < glided + 6.0, "{kind:?}: {pushed} against {glided}");
        assert_eq!(spent, 40 * 16, "{kind:?}");
    }
    // The press that opened the wings, held on, does not push
    let mut opener = boot_glider(WingKind::Ember);
    opener.is_gliding = false;
    simulate(&mut opener, &world, &PRESS, 1);
    assert!(opener.is_gliding && opener.footwork.opening_held);
    simulate(&mut opener, &world, &HOLD, 20);
    assert_eq!(opener.footwork.rocket_spent_ms, 0);
    // Let go and held again, it does
    simulate(&mut opener, &world, &[], 1);
    simulate(&mut opener, &world, &HOLD, 5);
    assert_eq!(opener.footwork.rocket_spent_ms, 5 * 16);
}

#[test]
fn on_the_veil_wings_a_held_jump_hovers_and_the_boots_do_nothing() {
    let world = flat_world();
    let mut player = boot_glider(WingKind::Veil);
    simulate(&mut player, &world, &HOLD, 40);
    assert!(player.is_gliding && player.footwork.hovering);
    assert!(player.footwork.hover_ms > 0 && player.footwork.hover_ms < VEIL_HOVER_MS);
    assert_eq!(player.footwork.rocket_spent_ms, 0);
}

#[test]
fn under_every_gravity_the_rockets_push_along_the_up_of_the_player() {
    let mut climbs = Vec::new();
    for gravity in Gravity::ALL {
        let world = {
            let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
            for x in -6..=6 {
                for z in -6..=6 {
                    let cell = gravity.cell_to_world(IVec3::new(x, -1, z));
                    world.set_block(cell, BlockData::new(BlockId::Stone, BlockDirection::Front));
                }
            }
            world
        };
        let mut player = wearing(&[boots()]);
        player.gravity = gravity;
        player.position = gravity.to_world(Vec3::new(0.5, PLAYER_HEIGHT / 2.0 + 1e-3, 0.5));
        let mut input = frame(&PRESS);
        input.camera = Transform::from_rotation(gravity.rotation());
        move_in_frame(&mut player, &world, &input);
        let mut held = frame(&HOLD);
        held.camera = input.camera;
        let mut peak: f32 = 0.0;
        for _ in 0..150 {
            move_in_frame(&mut player, &world, &held);
            peak = peak.max(gravity.to_local(player.position).y);
        }
        assert!(peak > 3.5, "{gravity:?}: {peak}");
        climbs.push(peak);
    }
    assert!(
        climbs
            .windows(2)
            .all(|pair| (pair[0] - pair[1]).abs() < 1e-3),
        "{climbs:?}"
    );
}

// The body: the Down Cape, the Spring Soles and the Anvil Heels

const SNEAK: [NetworkAction; 1] = [NetworkAction::SneakOrFlyDown];

fn down_cape() -> ItemId {
    ItemId::from_name("down_cape").expect("the content defines the Down Cape")
}

fn soles() -> ItemId {
    ItemId::from_name("spring_soles").expect("the content defines the Spring Soles")
}

fn heels() -> ItemId {
    ItemId::from_name("anvil_heels").expect("the content defines the Anvil Heels")
}

/// A player wearing `passives` and the Down Cape on its back, `height` blocks over the floor,
/// falling.
fn caped(passives: &[ItemId], height: f32) -> Player {
    let mut player = wearing(passives);
    player.inventory.inner.insert(BACK_SLOT, one(down_cape()));
    player.on_ground = false;
    player.position.y = STANDING + height;
    player
}

/// Runs `player` with `actions` held until it lands, and returns the blocks its landing fell
/// (`MovementOutcome::fallen`) and the outcome of that input.
fn land(player: &mut Player, world: &ChunkMap, actions: &[NetworkAction]) -> MovementOutcome {
    for _ in 0..2000 {
        let outcome = simulate_player_movement(player, world, &frame(actions));
        if outcome.fallen.is_some() {
            return outcome;
        }
    }
    panic!("it never landed");
}

#[test]
fn the_cape_holds_a_held_fall_to_4_blocks_a_second_and_its_landing_does_not_hurt() {
    let world = flat_world();
    let mut player = caped(&[], 30.0);
    // Already fast, it is held at once
    player.velocity.y = -20.0;
    simulate(&mut player, &world, &HOLD, 1);
    assert!(player.footwork.caped);
    assert!(
        player.velocity.y >= -CAPE_FALL - 0.5,
        "{}",
        player.velocity.y
    );
    let outcome = land(&mut player, &world, &HOLD);
    let fallen = outcome.fallen.unwrap();
    assert!(fallen < 1.0, "{fallen}");
    assert_eq!(crate::players::game_mode::landing_damage(fallen, 0), 0);
    // Let go, without the cape or where the rule forbids it, the fall goes on whole
    let let_go = land(&mut caped(&[], 30.0), &world, &[]).fallen.unwrap();
    let mut bare = caped(&[], 30.0);
    bare.inventory.inner.remove(&BACK_SLOT);
    let bare = land(&mut bare, &world, &HOLD).fallen.unwrap();
    let mut forbidden = caped(&[], 30.0);
    forbidden.forbidden_moves.slow_falling = true;
    let forbidden = land(&mut forbidden, &world, &HOLD).fallen.unwrap();
    for fallen in [let_go, bare, forbidden] {
        assert!((fallen - 30.0).abs() < 0.5, "{fallen}");
    }
}

#[test]
fn the_cape_steers_at_a_walk_and_gains_no_speed() {
    let world = flat_world();
    let mut player = caped(&[], 30.0);
    player.velocity = Vec3::new(0.0, -6.0, -12.0);
    // Right is +X for the camera looking north
    let right = [NetworkAction::JumpOrFlyUp, NetworkAction::MoveRight];
    simulate(&mut player, &world, &right, 1);
    let across = player.velocity.xz();
    assert!((across - Vec2::new(SPEED, 0.0)).length() < 1e-3, "{across}");
    // With no key held, what it carried is braked to a walk
    let mut player = caped(&[], 30.0);
    player.velocity = Vec3::new(0.0, -6.0, -12.0);
    let z = player.position.z;
    simulate(&mut player, &world, &HOLD, 1);
    assert!(
        (player.velocity.z + SPEED).abs() < 1e-3,
        "{}",
        player.velocity
    );
    assert!((z - player.position.z - SPEED * 0.016).abs() < 1e-3);
}

#[test]
fn the_rockets_thrust_first_and_the_cape_holds_once_their_fuel_is_out() {
    let world = flat_world();
    let mut player = caped(&[boots()], 60.0);
    player.velocity.y = -10.0;
    simulate(&mut player, &world, &HOLD, 1);
    assert!(player.footwork.rocketing && !player.footwork.caped);
    // The fall braked, they hold a climb until the fuel is out; the cape holds the fall after
    let mut caped_after = false;
    for _ in 0..300 {
        simulate(&mut player, &world, &HOLD, 1);
        assert!(!(player.footwork.rocketing && player.footwork.caped));
        if player.footwork.caped {
            assert_eq!(player.footwork.rocket_spent_ms, ROCKET_FUEL_MS);
            caped_after = true;
            break;
        }
    }
    assert!(caped_after);
}

#[test]
fn the_cape_goes_on_the_back_and_opens_no_wings() {
    let world = flat_world();
    let mut player = wearing(&[]);
    let cape = down_cape();
    assert!(player.inventory.accessory_slot_takes(BACK_SLOT, cape));
    assert_eq!(player.inventory.free_accessory_slot(cape), Some(BACK_SLOT));
    assert!(!player
        .inventory
        .accessory_slot_takes(PASSIVE_SLOT_START, cape));
    player.inventory.inner.insert(BACK_SLOT, one(cape));
    assert!(player.inventory.cape() && player.inventory.wings().is_none());
    assert!(!player.may(AccessoryMove::Glide));
    to_the_top_of_a_jump(&mut player, &world);
    simulate(&mut player, &world, &[], 5);
    simulate(&mut player, &world, &PRESS, 1);
    simulate(&mut player, &world, &HOLD, 5);
    assert!(!player.is_gliding && player.footwork.caped);
    // The wings are no cape
    player
        .inventory
        .inner
        .insert(BACK_SLOT, one(ItemId::Elytra));
    assert!(!player.inventory.cape());
}

/// The highest the feet of `player` rise above the floor on a jump pressed with `actions`,
/// until it lands.
fn jump_peak(player: &mut Player, world: &ChunkMap, actions: &[NetworkAction]) -> f32 {
    simulate(player, world, actions, 1);
    let mut peak: f32 = 0.0;
    for _ in 0..400 {
        simulate(player, world, &SNEAK, 1);
        peak = peak.max(feet(player) - FLOOR_TOP);
        if player.on_ground {
            break;
        }
    }
    peak
}

#[test]
fn sneak_held_600_ms_on_the_ground_charges_a_jump_of_3_5_blocks() {
    let world = flat_world();
    let jump = [
        NetworkAction::SneakOrFlyDown,
        NetworkAction::Glide,
        NetworkAction::JumpOrFlyUp,
    ];
    let mut player = wearing(&[soles()]);
    simulate(&mut player, &world, &SNEAK, 37);
    assert_eq!(player.footwork.spring_ms, 37 * 16);
    simulate(&mut player, &world, &SNEAK, 1);
    assert_eq!(player.footwork.spring_ms, SPRING_CHARGE_MS);
    let peak = jump_peak(&mut player, &world, &jump);
    assert!((peak - SPRING_HEIGHT).abs() < 0.1, "{peak}");
    assert_eq!(player.footwork.sprung, 1);
    // Before the charge is full, a plain jump
    let mut early = wearing(&[soles()]);
    simulate(&mut early, &world, &SNEAK, 30);
    let peak = jump_peak(&mut early, &world, &jump);
    assert!((peak - 1.25).abs() < 0.05, "{peak}");
    assert_eq!(early.footwork.sprung, 0);
    // Without the soles, or where the rule forbids them, nothing charges
    let mut forbidden = wearing(&[soles()]);
    forbidden.forbidden_moves.charged_jumping = true;
    for mut player in [wearing(&[]), forbidden] {
        simulate(&mut player, &world, &SNEAK, 60);
        assert_eq!(player.footwork.spring_ms, 0);
        let peak = jump_peak(&mut player, &world, &jump);
        assert!((peak - 1.25).abs() < 0.05, "{peak}");
    }
}

#[test]
fn the_charge_is_lost_letting_go_of_sneak_or_leaving_the_ground() {
    let world = flat_world();
    let mut player = wearing(&[soles()]);
    simulate(&mut player, &world, &SNEAK, 40);
    assert_eq!(player.footwork.spring_ms, SPRING_CHARGE_MS);
    simulate(&mut player, &world, &[], 1);
    assert_eq!(player.footwork.spring_ms, 0);
    let peak = jump_peak(&mut player, &world, &PRESS);
    assert!((peak - 1.25).abs() < 0.05, "{peak}");
    // Off the ground, sneak held, it does not charge
    let mut faller = wearing(&[soles()]);
    faller.on_ground = false;
    faller.position.y = STANDING + 20.0;
    faller.footwork.spring_ms = SPRING_CHARGE_MS;
    simulate(&mut faller, &world, &SNEAK, 1);
    assert_eq!(faller.footwork.spring_ms, 0);
}

#[test]
fn the_spring_soles_throw_30_percent_higher_off_a_bounce_cap() {
    let mut world = flat_world();
    world.fill_box(
        IVec3::new(-2, 63, -2),
        IVec3::new(2, 63, 2),
        BlockId::BounceMushroomCap,
    );
    let bounce = |player: &mut Player| {
        player.on_ground = false;
        player.position.y = STANDING + 2.0;
        land(player, &world, &[]);
        let mut peak: f32 = 0.0;
        for _ in 0..400 {
            simulate(player, &world, &[], 1);
            peak = peak.max(feet(player) - FLOOR_TOP);
            if player.velocity.y < 0.0 {
                break;
            }
        }
        peak
    };
    let plain = bounce(&mut wearing(&[]));
    let sprung = bounce(&mut wearing(&[soles()]));
    assert!(plain > 10.0, "{plain}");
    assert!(
        (sprung / plain - SPRING_BOUNCE).abs() < 0.02,
        "{plain} {sprung}"
    );
    let mut forbidden = wearing(&[soles()]);
    forbidden.forbidden_moves.charged_jumping = true;
    let off = bounce(&mut forbidden);
    assert!((off - plain).abs() < 0.05, "{off}");
}

/// A player wearing the Anvil Heels `height` blocks over the floor, in the air, moving across.
fn slammer(height: f32) -> Player {
    let mut player = wearing(&[heels()]);
    player.on_ground = false;
    player.position.y = STANDING + height;
    player.velocity = Vec3::new(3.0, 2.0, -4.0);
    player
}

#[test]
fn a_press_of_sneak_high_in_the_air_slams_straight_down_and_lands_unhurt() {
    let world = flat_world();
    let mut player = slammer(20.0);
    let (x, z) = (player.position.x, player.position.z);
    simulate(&mut player, &world, &SNEAK, 1);
    assert!(player.footwork.slamming);
    assert_eq!(player.velocity.xz(), Vec2::ZERO);
    assert!(
        (player.velocity.y + SLAM_SPEED).abs() < 0.5,
        "{}",
        player.velocity
    );
    let outcome = land(&mut player, &world, &[]);
    assert_eq!(outcome.fallen, Some(0.0));
    assert!(outcome.slammed);
    assert_eq!((player.position.x, player.position.z), (x, z));
    assert!(player.on_ground && !player.footwork.slamming);
    assert_eq!(player.footwork.slams, 1);
    // Sneak held on, the slam goes on
    let mut held = slammer(20.0);
    simulate(&mut held, &world, &SNEAK, 3);
    assert!(held.footwork.slamming);

    // Without the heels, or where the rule forbids them, a press of sneak drops nothing
    let mut bare = slammer(20.0);
    bare.inventory = Default::default();
    let mut forbidden = slammer(20.0);
    forbidden.forbidden_moves.slamming = true;
    for mut player in [bare, forbidden] {
        simulate(&mut player, &world, &SNEAK, 1);
        assert!(!player.footwork.slamming);
        let outcome = land(&mut player, &world, &[]);
        assert!(!outcome.slammed && outcome.fallen.unwrap() > 15.0);
    }
}

#[test]
fn no_slam_without_3_blocks_of_air_below_nor_gliding() {
    let world = flat_world();
    let mut low = slammer(2.5);
    low.velocity = Vec3::ZERO;
    simulate(&mut low, &world, &SNEAK, 1);
    assert!(!low.footwork.slamming);
    let mut high = slammer(3.5);
    high.velocity = Vec3::ZERO;
    simulate(&mut high, &world, &SNEAK, 1);
    assert!(high.footwork.slamming);
    // Gliding, the press is the Storm Wings' dash
    let mut glider = slammer(40.0);
    glider
        .inventory
        .inner
        .insert(BACK_SLOT, one(ItemId::StormWings));
    glider.is_gliding = true;
    glider.velocity = Vec3::new(0.0, -3.0, -10.0);
    simulate(&mut glider, &world, &SNEAK, 1);
    assert!(!glider.footwork.slamming && glider.is_gliding);
    // On the ground, a sneak
    let mut walker = wearing(&[heels()]);
    simulate(&mut walker, &world, &SNEAK, 1);
    assert!(!walker.footwork.slamming && walker.is_sneaking);
}

#[test]
fn a_jump_pressed_just_before_a_slam_lands_bounces_2_blocks() {
    let world = flat_world();
    let slam = |press_at: Option<f32>| {
        let mut player = slammer(20.0);
        player
            .inventory
            .inner
            .insert(BACK_SLOT, one(ItemId::Elytra));
        player
            .inventory
            .inner
            .insert(PASSIVE_SLOT_START + 1, one(anklet()));
        simulate(&mut player, &world, &SNEAK, 1);
        let mut pressed = false;
        for _ in 0..200 {
            let press = !pressed && press_at.is_some_and(|at| feet(&player) - FLOOR_TOP < at);
            pressed |= press;
            let actions: &[NetworkAction] = if press { &PRESS } else { &[] };
            let outcome = simulate_player_movement(&mut player, &world, &frame(actions));
            // The press neither opens the wings nor jumps in the air
            assert!(!player.is_gliding && player.footwork.air_jumped == 0);
            if outcome.slammed {
                break;
            }
        }
        let mut peak: f32 = 0.0;
        for _ in 0..100 {
            simulate(&mut player, &world, &[], 1);
            peak = peak.max(feet(&player) - FLOOR_TOP);
        }
        peak
    };
    // 3 blocks up, about 85 ms before it lands
    let bounced = slam(Some(3.0));
    assert!((bounced - SLAM_BOUNCE_HEIGHT).abs() < 0.1, "{bounced}");
    // Pressed too early, or not at all, it stays down
    assert!(slam(Some(10.0)) < 0.01);
    assert!(slam(None) < 0.01);
}

#[test]
fn a_slam_onto_a_bounce_cap_lands_as_a_sneak() {
    let mut world = flat_world();
    world.fill_box(
        IVec3::new(-2, 63, -2),
        IVec3::new(2, 63, 2),
        BlockId::BounceMushroomCap,
    );
    let mut player = slammer(20.0);
    player.velocity = Vec3::ZERO;
    simulate(&mut player, &world, &SNEAK, 1);
    let outcome = land(&mut player, &world, &[]);
    assert!(outcome.slammed);
    simulate(&mut player, &world, &[], 10);
    assert!(player.on_ground && player.footwork.bounce_ms == 0);
}

// The active slot: the Gust Bellows and the Dash Bracer

const USE: [NetworkAction; 1] = [NetworkAction::UseAccessory];

fn bellows() -> ItemId {
    ItemId::from_name("gust_bellows").expect("the content defines the Gust Bellows")
}

fn bracer() -> ItemId {
    ItemId::from_name("dash_bracer").expect("the content defines the Dash Bracer")
}

/// A player standing on the floor with `item` in its active slot.
fn holding(item: ItemId) -> Player {
    let mut player = wearing(&[]);
    player
        .inventory
        .inner
        .insert(crate::players::accessories::ACTIVE_SLOT, one(item));
    player
}

/// An input of `actions` looking along `look`.
fn looking(actions: &[NetworkAction], look: Vec3) -> PlayerFrameInput {
    let up = if look.xz() == Vec2::ZERO {
        Vec3::NEG_Z
    } else {
        Vec3::Y
    };
    PlayerFrameInput {
        camera: Transform::default().looking_to(look, up),
        ..frame(actions)
    }
}

#[test]
fn a_gust_throws_the_player_opposite_to_its_look_with_the_bellows_only() {
    let world = flat_world();
    // Aimed down, it rises off the ground
    let mut player = holding(bellows());
    let outcome = simulate_player_movement(&mut player, &world, &looking(&USE, Vec3::NEG_Y));
    assert!(!player.on_ground);
    let expected = GUST_RECOIL + GRAVITY * 0.016;
    assert!(
        (player.velocity.y - expected).abs() < 1e-3,
        "{}",
        player.velocity
    );
    assert!(outcome.gusted.unwrap().distance(Vec3::NEG_Y) < 1e-5);
    assert_eq!(player.footwork.gusts, 1);
    // Aimed ahead in the air, it throws back, keeping what it carried
    let mut flier = holding(bellows());
    flier.on_ground = false;
    flier.position.y = STANDING + 10.0;
    flier.velocity = Vec3::new(2.0, 0.0, 0.0);
    simulate_player_movement(&mut flier, &world, &looking(&USE, Vec3::NEG_Z));
    assert!(
        (flier.velocity.z - GUST_RECOIL).abs() < 1e-3 && (flier.velocity.x - 2.0).abs() < 1e-3,
        "{}",
        flier.velocity
    );
    // Aimed down in a fall, it brakes it, and the landing counts what is left of its speed
    let mut faller = holding(bellows());
    faller.on_ground = false;
    faller.position.y = STANDING + 30.0;
    faller.velocity.y = -12.0;
    faller.fall_distance = 20.0;
    simulate_player_movement(&mut faller, &world, &looking(&USE, Vec3::NEG_Y));
    assert!(faller.fall_distance < 1.0, "{}", faller.fall_distance);
    // Held, the key blows once
    simulate(&mut player, &world, &USE, 5);
    assert_eq!(player.footwork.gusts, 1);

    // Without the bellows, or where the rule forbids them, a press blows nothing
    let mut forbidden = holding(bellows());
    forbidden.forbidden_moves.gusting = true;
    for mut player in [holding(bracer()), wearing(&[bellows()]), forbidden] {
        let outcome = simulate_player_movement(&mut player, &world, &looking(&USE, Vec3::NEG_Y));
        assert!(player.on_ground && outcome.gusted.is_none());
        assert_eq!(player.footwork.gusts, 0);
    }
}

#[test]
fn the_bellows_hold_three_charges_given_back_one_a_second_on_the_ground() {
    let world = flat_world();
    let mut player = holding(bellows());
    // Aimed up, the gusts push the player into the floor, where it stays
    let blow = |player: &mut Player| {
        let outcome = simulate_player_movement(player, &world, &looking(&USE, Vec3::Y));
        simulate_player_movement(player, &world, &looking(&[], Vec3::Y));
        outcome.gusted.is_some()
    };
    assert!(blow(&mut player) && blow(&mut player) && blow(&mut player));
    assert!(player.on_ground);
    assert_eq!(gusts_left(player.footwork.gust_spent_ms), 0);
    assert!(!blow(&mut player));
    assert_eq!(player.footwork.gusts, 3);
    // A second on the ground gives one back, and no more
    let spent = player.footwork.gust_spent_ms;
    simulate(&mut player, &world, &[], GUST_RECHARGE_MS / 16 + 1);
    assert_eq!(gusts_left(player.footwork.gust_spent_ms), 1);
    assert_eq!(
        spent - player.footwork.gust_spent_ms,
        (GUST_RECHARGE_MS / 16 + 1) * 16
    );
    assert!(blow(&mut player));
    assert!(!blow(&mut player));
    // None comes back in the air
    let mut flier = holding(bellows());
    flier.on_ground = false;
    flier.position.y = STANDING + 40.0;
    flier.footwork.gust_spent_ms = GUST_CHARGES * GUST_RECHARGE_MS;
    simulate(&mut flier, &world, &[], 60);
    assert!(!flier.on_ground);
    assert_eq!(
        flier.footwork.gust_spent_ms,
        GUST_CHARGES * GUST_RECHARGE_MS
    );
}

#[test]
fn no_gust_gliding_in_flight_in_a_liquid_nor_on_the_chain() {
    let world = flat_world();
    let down = |player: &mut Player, world: &ChunkMap| {
        simulate_player_movement(player, world, &looking(&USE, Vec3::NEG_Y))
            .gusted
            .is_some()
    };
    let mut glider = holding(bellows());
    glider
        .inventory
        .inner
        .insert(BACK_SLOT, one(ItemId::Elytra));
    glider.on_ground = false;
    glider.position.y = 100.0;
    glider.is_gliding = true;
    glider.velocity = Vec3::new(0.0, -3.0, -10.0);
    assert!(!down(&mut glider, &world));
    let mut flyer = holding(bellows());
    flyer.game_mode = GameMode::Creative;
    flyer.is_flying = true;
    flyer.on_ground = false;
    flyer.position.y = 100.0;
    assert!(!down(&mut flyer, &world));
    let mut pool = flat_world();
    pool.fill_box(IVec3::new(-5, 64, -5), IVec3::new(5, 70, 5), BlockId::Water);
    let mut swimmer = holding(bellows());
    swimmer.on_ground = false;
    swimmer.position.y = 67.0;
    assert!(!down(&mut swimmer, &pool));
    let mut climber = holding(bellows());
    climber.footwork.mantle = Some(crate::players::movement::Mantle {
        from: climber.position,
        to: climber.position + Vec3::Y,
        elapsed_ms: 0,
        exit: Vec2::ZERO,
    });
    assert!(!down(&mut climber, &world));
    for player in [glider, flyer, swimmer, climber] {
        assert_eq!(player.footwork.gusts, 0);
    }
}

/// Dashes `player`, keys `actions` held with the key of the accessory pressed in the first
/// input, until the dash is over: returns how far it went across.
fn dash_through(player: &mut Player, world: &ChunkMap, actions: &[NetworkAction]) -> f32 {
    let start = player.position;
    let pressed = [actions, USE.as_slice()].concat();
    simulate(player, world, &pressed, 1);
    assert!(player.footwork.bracer_ms > 0, "it dashes");
    for _ in 0..100 {
        if player.footwork.bracer_ms == 0 {
            break;
        }
        simulate(player, world, actions, 1);
    }
    assert_eq!(player.footwork.bracer_ms, 0);
    (player.position - start).xz().length()
}

#[test]
fn a_dash_goes_5_blocks_across_and_leaves_at_9_blocks_a_second() {
    let world = flat_world();
    // No key held: along the look, here north
    let mut player = holding(bracer());
    let (x, y) = (player.position.x, player.position.y);
    let gone = dash_through(&mut player, &world, &[]);
    // 5 blocks, and the 8 ms of the last input left at the exit speed
    assert!((gone - 5.0).abs() < 0.1, "{gone}");
    assert!(player.position.z < 0.0 && (player.position.x - x).abs() < 1e-4);
    assert!((player.position.y - y).abs() < 0.01 && player.on_ground);
    assert!(
        (player.velocity.xz() - Vec2::new(0.0, -DASH_EXIT)).length() < 1e-3,
        "{}",
        player.velocity
    );
    assert_eq!(player.footwork.bracer_dashes, 1);
    // A key held: where it leads
    let mut strafer = holding(bracer());
    dash_through(&mut strafer, &world, &[NetworkAction::MoveRight]);
    assert!(strafer.position.x > 5.0, "{}", strafer.position);
    // Then the ground brakes it as any momentum
    simulate(&mut player, &world, &[], 120);
    assert!(player.velocity.xz().length() < 0.1, "{}", player.velocity);

    // Without the bracer, or where the rule forbids it, a press dashes nothing
    let mut forbidden = holding(bracer());
    forbidden.forbidden_moves.dashing = true;
    for mut player in [holding(bellows()), wearing(&[bracer()]), forbidden] {
        simulate(&mut player, &world, &USE, 1);
        assert_eq!(player.footwork.bracer_ms, 0);
        assert_eq!(player.footwork.bracer_dashes, 0);
    }
}

#[test]
fn a_dash_in_the_air_is_level_and_its_fall_does_not_grow() {
    let world = flat_world();
    let mut player = holding(bracer());
    player.on_ground = false;
    player.position.y = STANDING + 40.0;
    player.velocity.y = -10.0;
    player.fall_distance = 3.0;
    let height = player.position.y;
    let gone = dash_through(&mut player, &world, &[]);
    assert!((gone - 5.0).abs() < 0.1, "{gone}");
    assert!((player.position.y - height).abs() < 1e-4);
    assert_eq!(player.fall_distance, 3.0);
    assert_eq!(player.velocity.y, 0.0);
    assert!(player.footwork.air_dashed);
}

#[test]
fn one_dash_in_the_air_given_back_on_landing_and_a_cooldown_between_two() {
    let world = flat_world();
    let mut player = holding(bracer());
    player.on_ground = false;
    player.position.y = STANDING + 60.0;
    dash_through(&mut player, &world, &[]);
    // The cooldown over, still in the air, the dash is spent
    simulate(&mut player, &world, &[], DASH_COOLDOWN_MS / 16 + 1);
    assert!(!player.on_ground && player.footwork.bracer_cooldown_ms == 0);
    simulate(&mut player, &world, &USE, 1);
    assert_eq!(player.footwork.bracer_dashes, 1);
    // On the ground it is back
    land(&mut player, &world, &[]);
    assert!(!player.footwork.air_dashed);
    dash_through(&mut player, &world, &[]);
    assert_eq!(player.footwork.bracer_dashes, 2);
    // On the ground, not before the cooldown is over
    let mut runner = holding(bracer());
    dash_through(&mut runner, &world, &[]);
    simulate(&mut runner, &world, &[], 20);
    simulate(&mut runner, &world, &USE, 1);
    assert_eq!(runner.footwork.bracer_dashes, 1);
    simulate(&mut runner, &world, &[], DASH_COOLDOWN_MS / 16);
    simulate(&mut runner, &world, &USE, 1);
    assert_eq!(runner.footwork.bracer_dashes, 2);
}

#[test]
fn a_wall_ends_a_dash() {
    let mut world = flat_world();
    // A wall whose face is at z = -2
    world.fill_box(
        IVec3::new(-10, 64, -10),
        IVec3::new(10, 80, -3),
        BlockId::Stone,
    );
    let mut player = holding(bracer());
    simulate(&mut player, &world, &USE, 1);
    // 2.2 blocks to go, at 0.4 an input: it hits the wall in the 6th input, under half through
    // the dash, which ends there
    simulate(&mut player, &world, &[], 5);
    const { assert!(6 * 16 < DASH_MS) };
    assert_eq!(player.footwork.bracer_ms, 0);
    assert!(player.position.z > -2.0 && player.velocity.z == 0.0);
    assert!(player.position.z < -1.4, "{}", player.position);
}

#[test]
fn a_dash_out_of_a_slide_but_not_gliding_in_flight_in_a_liquid_nor_mantling() {
    let world = flat_world();
    // Out of a slide, the slide ends
    let mut slider = holding(bracer());
    slider
        .inventory
        .inner
        .insert(PASSIVE_SLOT_START, one(ItemId::SlideGreaves));
    simulate(&mut slider, &world, &RUN, 20);
    let slide = [RUN.as_slice(), &[NetworkAction::SlideOrRoll]].concat();
    simulate(&mut slider, &world, &slide, 1);
    assert!(slider.footwork.sliding);
    simulate(&mut slider, &world, &[NetworkAction::UseAccessory], 1);
    assert!(slider.footwork.bracer_ms > 0 && !slider.footwork.sliding);

    let dashes = |player: &mut Player, world: &ChunkMap| {
        simulate(player, world, &USE, 1);
        player.footwork.bracer_dashes > 0
    };
    let mut glider = holding(bracer());
    glider
        .inventory
        .inner
        .insert(BACK_SLOT, one(ItemId::Elytra));
    glider.on_ground = false;
    glider.position.y = 100.0;
    glider.is_gliding = true;
    glider.velocity = Vec3::new(0.0, -3.0, -10.0);
    assert!(!dashes(&mut glider, &world));
    let mut flyer = holding(bracer());
    flyer.game_mode = GameMode::Creative;
    flyer.is_flying = true;
    flyer.on_ground = false;
    flyer.position.y = 100.0;
    assert!(!dashes(&mut flyer, &world));
    let mut pool = flat_world();
    pool.fill_box(IVec3::new(-5, 64, -5), IVec3::new(5, 70, 5), BlockId::Water);
    let mut swimmer = holding(bracer());
    swimmer.on_ground = false;
    swimmer.position.y = 67.0;
    assert!(!dashes(&mut swimmer, &pool));
    let mut climber = holding(bracer());
    climber.footwork.mantle = Some(crate::players::movement::Mantle {
        from: climber.position,
        to: climber.position + Vec3::Y,
        elapsed_ms: 0,
        exit: Vec2::ZERO,
    });
    assert!(!dashes(&mut climber, &world));
}

/// A player standing on the floor with a sword in hand, under crossing blades.
fn fencer() -> Player {
    let mut player = wearing(&[]);
    player.combat = crate::world::CombatStyle::Crossed;
    player.inventory.inner.insert(0, one(ItemId::IronSword));
    player
}

/// Holds the left button of `player` until its lunge is charged (700 ms), then lets it go: the
/// lunge starts, if it may.
fn charge_and_let_go(player: &mut Player, world: &ChunkMap) {
    simulate(player, world, &[NetworkAction::LeftClick], 44);
    assert!(player.fencing.charged());
    simulate(player, world, &[], 1);
}

#[test]
fn a_lunge_steps_a_block_and_a_half_along_the_ground_and_stops_there() {
    let world = flat_world();
    let mut player = fencer();
    simulate(&mut player, &world, &[NetworkAction::LeftClick], 44);
    assert!(player.fencing.charged());
    let start = player.position;
    // Let go: the step starts, at 18 blocks a second along the look, here north
    simulate(&mut player, &world, &[], 1);
    assert!(player.fencing.lunging() && player.footwork.bracer_ms > 0);
    assert!(
        (player.velocity.xz() - Vec2::new(0.0, -crate::players::fencing::LUNGE_SPEED)).length()
            < 1e-3,
        "{}",
        player.velocity
    );
    let mut struck = None;
    for _ in 0..10 {
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        struck = struck.or(outcome.swing.map(|swing| swing.blow));
    }
    assert_eq!(struck, Some(crate::players::fencing::Blow::Lunge));
    let gone = player.position - start;
    assert!(
        (gone.z + 1.53).abs() < 0.02 && gone.x.abs() < 1e-4,
        "{gone}"
    );
    // Stopped where it ended: no exit speed of a dash, still on the ground
    assert_eq!(player.velocity.xz(), Vec2::ZERO);
    assert!(player.on_ground && (player.position.y - start.y).abs() < 0.01);
    assert_eq!(player.footwork.bracer_ms, 0);
    assert!(!player.fencing.dodging && !player.fencing.lunging());
    assert_eq!(player.footwork.bracer_dashes, 0, "no dash of the bracer");
}

#[test]
fn a_lunge_let_go_in_the_air_does_not_step() {
    let world = flat_world();
    let mut player = fencer();
    player.on_ground = false;
    player.position.y = STANDING + 40.0;
    let start = player.position;
    charge_and_let_go(&mut player, &world);
    assert!(!player.on_ground);
    assert!(!player.fencing.lunging());
    assert_eq!(player.footwork.bracer_ms, 0);
    simulate(&mut player, &world, &[], 10);
    assert!((player.position - start).xz().length() < 1e-4);
}

#[test]
fn a_blow_taken_in_the_step_of_a_lunge_ends_it_there() {
    let world = flat_world();
    let mut player = fencer();
    charge_and_let_go(&mut player, &world);
    simulate(&mut player, &world, &[], 1);
    assert!(player.footwork.bracer_ms > 0);
    // The server stuns it between two inputs, and its throw sets the velocity
    player.fencing.stun(300);
    player.velocity = Vec3::new(8.0, 0.0, 0.0);
    player.fencing.thrown = true;
    simulate(&mut player, &world, &[], 1);
    assert_eq!(player.footwork.bracer_ms, 0);
    assert!(!player.fencing.dodging);
    // The throw goes on, braked by the ground; nothing of the lunge is left
    assert!(
        player.velocity.x > 0.0 && player.velocity.z == 0.0,
        "{}",
        player.velocity
    );
}

#[test]
fn no_dash_of_the_bracer_nor_dodge_starts_while_a_lunge_is_under_way() {
    let world = flat_world();
    let mut player = fencer();
    player
        .inventory
        .inner
        .insert(crate::players::accessories::ACTIVE_SLOT, one(bracer()));
    simulate(&mut player, &world, &[NetworkAction::LeftClick], 44);
    // Let go in a long input: the step, counted from it, is over before the blow, counted
    // from the next ones
    let long = PlayerFrameInput {
        delta_ms: 50,
        ..frame(&[])
    };
    simulate_player_movement(&mut player, &world, &long);
    simulate(&mut player, &world, &[], 3);
    assert!(player.fencing.lunging() && player.footwork.bracer_ms == 0);
    simulate(&mut player, &world, &USE, 1);
    assert_eq!(player.footwork.bracer_dashes, 0);
    assert!(!player.fencing.may_dodge());
    // Struck, the bracer dashes again, as far as ever
    for _ in 0..10 {
        if !player.fencing.lunging() {
            break;
        }
        simulate(&mut player, &world, &[], 1);
    }
    assert!(!player.fencing.lunging());
    simulate(&mut player, &world, &[], 1);
    let gone = dash_through(&mut player, &world, &[]);
    assert!((gone - 5.0).abs() < 0.1, "{gone}");
}

#[test]
fn a_recharge_gives_back_the_fuel_the_gusts_and_the_air_jump_in_the_air() {
    let world = flat_world();
    let mut player = wearing(&[boots(), anklet()]);
    player
        .inventory
        .inner
        .insert(crate::players::accessories::ACTIVE_SLOT, one(bellows()));
    player.on_ground = false;
    player.position.y = 110.0;
    // Everything spent high in the air: the air jump, the gusts, the fuel
    simulate(&mut player, &world, &PRESS, 1);
    assert_eq!(player.footwork.air_jumps, AIR_JUMPS);
    player.footwork.gust_spent_ms = GUST_CHARGES * GUST_RECHARGE_MS;
    player.footwork.rocket_spent_ms = ROCKET_FUEL_MS;
    // Falls until the boots would thrust, if they had fuel
    let fall = |player: &mut Player| {
        for _ in 0..200 {
            if player.velocity.y < 0.0 {
                break;
            }
            simulate(player, &world, &[], 1);
        }
        assert!(!player.on_ground, "still in the air");
    };
    fall(&mut player);
    simulate(&mut player, &world, &HOLD, 1);
    assert!(!player.footwork.rocketing, "no fuel, no thrust");

    recharge(&mut player);

    // Each move works again at once, without touching the ground
    let jumped = player.footwork.air_jumped;
    simulate(&mut player, &world, &[], 1);
    simulate(&mut player, &world, &PRESS, 1);
    assert_eq!(
        player.footwork.air_jumped,
        jumped.wrapping_add(1),
        "an air jump"
    );
    let blew = player.footwork.gusts;
    simulate_player_movement(&mut player, &world, &looking(&USE, Vec3::NEG_Y));
    assert_eq!(player.footwork.gusts, blew.wrapping_add(1), "a gust");
    // Once the recoil of the gust is spent, a held jump thrusts
    fall(&mut player);
    simulate(&mut player, &world, &HOLD, 1);
    assert!(player.footwork.rocketing, "the boots thrust");
}
