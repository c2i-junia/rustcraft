use super::*;
use crate::{
    messages::PlayerId,
    players::{
        accessories::ACTIVE_SLOT,
        blocks::CallerType,
        constants::{BRIDGE_MS, COLUMN_HEIGHT, COLUMN_MS, TETHER_REACH},
        grapple::GrappleTier,
        movement::{simulate_player_movement, MovementOutcome},
        simulation::simulate_player_actions,
    },
    world::{BlockId, FaceDirection, ItemStack, ItemType, Portal, PortalColor},
};

/// The top of the stone floor of `world`.
const FLOOR_TOP: f32 = 64.0;

/// A stone floor from y = 60 to 63 over x and z in -40..=40, loaded from y = 48 to 111 over
/// -48..=47.
fn world() -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-48, 16, -48), IVec3::new(47, 111, 47));
    world.fill_box(
        IVec3::new(-40, 60, -40),
        IVec3::new(40, 63, 40),
        BlockId::Stone,
    );
    world
}

/// `world`, but its floor ends at x = 4: void beyond.
fn ledge() -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-48, 16, -48), IVec3::new(47, 111, 47));
    world.fill_box(
        IVec3::new(-40, 60, -40),
        IVec3::new(4, 63, 40),
        BlockId::Stone,
    );
    world
}

/// A player standing on the floor at x = z = 0.5, wearing `item` in its active slot.
fn wearing(item: ItemId) -> Player {
    let id: PlayerId = 1;
    let mut player = Player::new(
        id,
        "caster".into(),
        Vec3::new(0.5, FLOOR_TOP + 0.9, 0.5),
        Transform::default(),
    );
    player.on_ground = true;
    player.inventory.inner.insert(
        ACTIVE_SLOT,
        ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: 1,
        },
    );
    player
}

/// An input of 16 ms at `time_ms` with `actions` held, the player looking along `look`.
fn input(actions: &[NetworkAction], look: Vec3, time_ms: u64) -> PlayerFrameInput {
    PlayerFrameInput {
        time_ms,
        delta_ms: 16,
        inputs: actions.iter().cloned().collect(),
        camera: Transform::default().looking_to(look, Vec3::Y),
        ..default()
    }
}

/// Runs `frames` inputs from `time_ms` on, as the server does with its columns and slabs: a
/// column cast is raised, the slabs fade by the inputs. Returns the outcomes.
fn run(
    player: &mut Player,
    world: &mut ChunkMap,
    actions: &[NetworkAction],
    look: Vec3,
    time_ms: &mut u64,
    frames: u32,
) -> Vec<MovementOutcome> {
    (0..frames)
        .map(|_| {
            *time_ms += 16;
            let input = input(actions, look, *time_ms);
            lay_bridge(player, world, &input);
            let outcome = simulate_player_movement(player, world, &input);
            if let Some(column) = outcome.cast.and_then(|cast| cast.raised) {
                world.ether_columns_mut().raise(column);
            }
            world.ether_columns_mut().fade(16);
            world.fade_ether_slabs(16);
            outcome
        })
        .collect()
}

/// The key of the accessory, held.
const USE: [NetworkAction; 1] = [NetworkAction::UseAccessory];

#[test]
fn the_ether_step_blinks_five_blocks_along_the_look_and_keeps_the_velocity() {
    let world = world();
    let mut player = wearing(ItemId::EtherStepRune);
    player.position.y = 70.0;
    player.on_ground = false;
    player.velocity = Vec3::new(3.0, -2.0, 1.0);
    let look = Vec3::new(0.0, 0.6, -0.8);
    assert!(blink(
        &mut player,
        &Turned::new(&world, Gravity::Down),
        look
    ));
    let gone = player.position - Vec3::new(0.5, 70.0, 0.5);
    assert!((gone - look * BLINK_RANGE).length() < 1e-4, "{gone}");
    assert_eq!(player.velocity, Vec3::new(3.0, -2.0, 1.0));
    let shown = player.footwork.ether.blink.expect("shown");
    assert_eq!(
        (shown.from, shown.to),
        (Vec3::new(0.5, 70.0, 0.5), player.position)
    );
}

#[test]
fn the_ether_step_stops_before_a_wall_and_does_nothing_against_one() {
    let mut world = world();
    world.fill_box(
        IVec3::new(-3, 64, -3),
        IVec3::new(3, 70, -3),
        BlockId::Stone,
    );
    let mut player = wearing(ItemId::EtherStepRune);
    let mut time = 0;
    let outcomes = run(&mut player, &mut world, &USE, Vec3::NEG_Z, &mut time, 1);
    assert_eq!(
        outcomes[0].cast.map(|cast| cast.rune),
        Some(Rune::EtherStep)
    );
    // The box, 0.4 across its centre, is swept by quarters up to the wall at z = -2
    assert!(
        (player.position.z - -1.5).abs() < 1e-4,
        "{}",
        player.position
    );
    // Against the wall, too short a way: no blink, and the rune does not rest
    run(&mut player, &mut world, &[], Vec3::NEG_Z, &mut time, 90);
    let before = player.position;
    let outcomes = run(&mut player, &mut world, &USE, Vec3::NEG_Z, &mut time, 1);
    assert_eq!(outcomes[0].cast, None);
    assert!(player.position.distance(before) < 0.1);
    assert_eq!(player.footwork.ether.cooldown(Rune::EtherStep), 0);
}

#[test]
fn the_ether_step_rests_for_its_cooldown_and_a_held_press_casts_once() {
    let mut world = world();
    let mut player = wearing(ItemId::EtherStepRune);
    let mut time = 0;
    let look = Vec3::new(1.0, 0.2, 0.0);
    let cast = |outcomes: &[MovementOutcome]| outcomes.iter().filter(|o| o.cast.is_some()).count();
    // Held for half a second: one blink
    assert_eq!(
        cast(&run(&mut player, &mut world, &USE, look, &mut time, 30)),
        1
    );
    // Pressed again within the rest: nothing
    run(&mut player, &mut world, &[], look, &mut time, 1);
    let rest = player.footwork.ether.cooldown(Rune::EtherStep);
    assert!(rest > 0 && rest < BLINK_COOLDOWN_MS, "{rest}");
    assert_eq!(
        cast(&run(&mut player, &mut world, &USE, look, &mut time, 1)),
        0
    );
    // Let go, and pressed once the rune rests no more
    let frames = rest.div_ceil(16);
    run(&mut player, &mut world, &[], look, &mut time, frames);
    assert_eq!(
        cast(&run(&mut player, &mut world, &USE, look, &mut time, 1)),
        1
    );
}

#[test]
fn no_rune_is_cast_where_the_kit_forbids_blinking() {
    for item in [
        ItemId::EtherStepRune,
        ItemId::RisingColumnRune,
        ItemId::EtherBridgeRune,
    ] {
        let mut world = world();
        let mut player = wearing(item);
        player.forbidden_moves.blinking = true;
        let mut time = 0;
        let outcomes = run(&mut player, &mut world, &USE, Vec3::NEG_Z, &mut time, 3);
        assert!(outcomes.iter().all(|o| o.cast.is_none()), "{item:?}");
        assert!(world.ether_columns().is_empty());
        assert_eq!(player.footwork.ether.bridge, None);
        assert_eq!(player.position, Vec3::new(0.5, FLOOR_TOP + 0.9, 0.5));
    }
}

#[test]
fn a_rune_casts_from_the_active_slot_by_its_key_only() {
    let cast = |player: &mut Player, actions: &[NetworkAction]| {
        let mut time = 0;
        let outcomes = run(player, &mut world(), actions, Vec3::NEG_Z, &mut time, 1);
        outcomes[0].cast.is_some()
    };
    // Worn, the use button casts nothing, the key does
    let mut worn = wearing(ItemId::EtherStepRune);
    assert!(!cast(&mut worn, &[NetworkAction::RightClick]));
    assert!(cast(&mut worn, &USE));
    // Held in the hand, neither does
    let mut held = wearing(ItemId::EtherStepRune);
    let rune = held.inventory.inner.remove(&ACTIVE_SLOT).unwrap();
    held.inventory.inner.insert(0, rune);
    assert!(!cast(&mut held, &[NetworkAction::RightClick]));
    assert!(!cast(&mut held, &USE));
    assert_eq!(held.position, Vec3::new(0.5, FLOOR_TOP + 0.9, 0.5));
}

#[test]
fn the_ether_step_goes_along_the_look_under_every_gravity() {
    let world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
    let look = Vec3::new(0.48, -0.6, 0.64);
    for gravity in Gravity::ALL {
        let mut player = wearing(ItemId::EtherStepRune);
        player.gravity = gravity;
        player.position = Vec3::new(0.5, 0.5, 0.5);
        player.velocity = Vec3::new(1.0, 2.0, 3.0);
        let turned = Turned::new(&world, gravity);
        turned.enter(&mut player);
        assert!(
            blink(&mut player, &turned, turned.to_local(look)),
            "{gravity:?}"
        );
        turned.leave(&mut player);
        let gone = player.position - Vec3::splat(0.5);
        assert!(
            (gone - look * BLINK_RANGE).length() < 1e-4,
            "{gravity:?}: {gone}"
        );
        assert!((player.velocity - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6);
    }
}

#[test]
fn the_ether_step_never_crosses_a_portal() {
    let mut world = world();
    // A wall at z = -4 with a portal facing the player, its twin far away
    world.fill_box(
        IVec3::new(-4, 64, -4),
        IVec3::new(4, 70, -4),
        BlockId::Stone,
    );
    world.fill_box(
        IVec3::new(20, 64, 20),
        IVec3::new(24, 70, 20),
        BlockId::Stone,
    );
    for (color, anchor) in [
        (PortalColor::Blue, IVec3::new(0, 65, -4)),
        (PortalColor::Orange, IVec3::new(22, 65, 20)),
    ] {
        world.portals_mut().insert(Portal {
            owner: 1,
            color,
            anchor,
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        });
    }
    let mut player = wearing(ItemId::EtherStepRune);
    player.position.z = -1.0;
    let mut time = 0;
    run(&mut player, &mut world, &USE, Vec3::NEG_Z, &mut time, 1);
    // The plane of the portal is the face of the wall, at z = -3
    assert!(player.position.z > -3.0, "{}", player.position);
    assert!(player.position.x.abs() < 1.0 && player.position.z < 0.5);
}

#[test]
fn a_rising_column_carries_a_walker_up_and_ends_on_time() {
    let mut world = world();
    let mut player = wearing(ItemId::RisingColumnRune);
    let mut time = 0;
    let outcomes = run(&mut player, &mut world, &USE, Vec3::NEG_Z, &mut time, 1);
    let column = outcomes[0]
        .cast
        .and_then(|cast| cast.raised)
        .expect("raised");
    assert_eq!(column.base, Vec3::new(0.5, FLOOR_TOP, 0.5));
    assert_eq!(
        player.footwork.ether.cooldown(Rune::RisingColumn),
        COLUMN_COOLDOWN_MS
    );
    // A second walker beside the caster rises with it
    let mut other = wearing(ItemId::Dirt);
    other.id = 2;
    other.position.x = 1.8;
    let lift = |player: &Player| player.position.y - (FLOOR_TOP + 0.9);
    let mut other_time = 0;
    for _ in 0..125 {
        run(&mut player, &mut world, &[], Vec3::NEG_Z, &mut time, 1);
        other_time += 16;
        simulate_player_movement(&mut other, &world, &input(&[], Vec3::NEG_Z, other_time));
    }
    // About 3.5 s to the top: two seconds in, well on the way, and nothing hurts
    assert!(
        lift(&player) > 8.0 && lift(&player) < COLUMN_HEIGHT,
        "{}",
        lift(&player)
    );
    assert!(
        (lift(&other) - lift(&player)).abs() < 1.0,
        "{}",
        lift(&other)
    );
    assert_eq!(player.fall_distance, 0.0);
    // It holds the walker near its top until it runs out
    run(&mut player, &mut world, &[], Vec3::NEG_Z, &mut time, 160);
    let top = lift(&player);
    assert!(
        top > COLUMN_HEIGHT - 4.5 && top < COLUMN_HEIGHT + 1.0,
        "{top}"
    );
    let left = world
        .ether_columns()
        .iter()
        .next()
        .expect("standing")
        .left_ms;
    run(
        &mut player,
        &mut world,
        &[],
        Vec3::NEG_Z,
        &mut time,
        left.div_ceil(16),
    );
    assert!(world.ether_columns().is_empty());
    run(&mut player, &mut world, &[], Vec3::NEG_Z, &mut time, 10);
    assert!(player.velocity.y < -2.0, "{}", player.velocity);
    assert_eq!(time, 16 * (1 + 125 + 160 + left.div_ceil(16) as u64 + 10));
    assert!(16 * (125 + 160) + left as u64 <= COLUMN_MS as u64 + 16);
}

#[test]
fn a_walker_sneaking_in_a_rising_column_sinks_slowly() {
    let mut world = world();
    world.ether_columns_mut().raise(EtherColumn {
        base: Vec3::new(0.5, FLOOR_TOP, 0.5),
        height: crate::players::constants::COLUMN_HEIGHT,
        left_ms: COLUMN_MS,
        caster: 9,
        cast_ms: 0,
    });
    let mut player = wearing(ItemId::Dirt);
    player.position.y = 75.0;
    player.on_ground = false;
    let mut time = 0;
    run(
        &mut player,
        &mut world,
        &[NetworkAction::SneakOrFlyDown],
        Vec3::NEG_Z,
        &mut time,
        60,
    );
    assert!(
        (player.velocity.y + COLUMN_SINK).abs() < 0.2,
        "{}",
        player.velocity
    );
}

#[test]
fn a_rising_column_lifts_a_glider_as_a_thermal() {
    let glider = || {
        let mut player = wearing(ItemId::RisingColumnRune);
        player.position = Vec3::new(0.5, 74.0, 0.5);
        player.velocity = Vec3::new(0.0, -3.0, -6.0);
        player.on_ground = false;
        player.is_gliding = true;
        let elytra = ItemStack {
            item_id: ItemId::Elytra,
            item_type: ItemType::Tool { wear: 0 },
            nb: 1,
        };
        player
            .inventory
            .inner
            .insert(crate::players::accessories::BACK_SLOT, elytra);
        player.footwork.flaps = 2;
        player
    };
    let mut world = world();
    let (mut lifted, mut plain) = (glider(), glider());
    let mut time = 0;
    run(&mut plain, &mut world, &[], Vec3::NEG_Z, &mut time, 10);
    world.ether_columns_mut().raise(EtherColumn {
        base: Vec3::new(0.5, FLOOR_TOP, 0.5),
        height: crate::players::constants::COLUMN_HEIGHT,
        left_ms: COLUMN_MS,
        caster: 9,
        cast_ms: 0,
    });
    let mut time = 0;
    // Nearly a flap's worth of riding already
    lifted.footwork.thermal_ms = 700;
    run(&mut lifted, &mut world, &[], Vec3::NEG_Z, &mut time, 10);
    assert!(
        lifted.velocity.y > plain.velocity.y + 1.5,
        "{} against {}",
        lifted.velocity.y,
        plain.velocity.y
    );
    assert!(lifted.is_gliding);
    // It gives the flaps back as a thermal does
    assert_eq!(lifted.footwork.flaps, 1);
}

#[test]
fn an_ether_bridge_lays_slabs_over_the_void_only_and_they_fade() {
    // The floor ends at x = 4: void beyond
    let mut world = ledge();
    let mut player = wearing(ItemId::EtherBridgeRune);
    player.position.x = 3.5;
    let mut time = 0;
    let outcomes = run(&mut player, &mut world, &USE, Vec3::X, &mut time, 1);
    assert_eq!(
        outcomes[0].cast.map(|cast| cast.rune),
        Some(Rune::EtherBridge)
    );
    assert_eq!(
        player.footwork.ether.bridge.map(|bridge| bridge.level),
        Some(63)
    );
    // Walking out over the void for two seconds: never a fall
    let walk = [NetworkAction::MoveForward];
    for _ in 0..125 {
        run(&mut player, &mut world, &walk, Vec3::X, &mut time, 1);
        assert!(
            (player.position.y - (FLOOR_TOP + 0.9)).abs() < 1e-3,
            "{}",
            player.position
        );
    }
    assert!(player.position.x > 12.0, "{}", player.position);
    // Slabs under the way over the void, none in the floor, nor above or below
    let slab =
        |world: &ChunkMap, x: i32, y: i32| world.get_block(IVec3::new(x, y, 0)).map(|b| b.id);
    for x in 5..(player.position.x as i32) {
        assert_eq!(slab(&world, x, 63), Some(BlockId::EtherSlab), "{x}");
        assert_eq!(slab(&world, x, 62), None);
        assert_eq!(slab(&world, x, 64), None);
    }
    assert_eq!(slab(&world, 4, 63), Some(BlockId::Stone));
    assert!(world
        .ether_slabs()
        .iter()
        .all(|slab| slab.cell.x >= 5 && slab.cell.y == 63));
    // Those behind fade; standing still, the caster keeps its own while the bridge is open
    let open = player.footwork.ether.bridge.expect("open").left_ms;
    run(
        &mut player,
        &mut world,
        &[],
        Vec3::X,
        &mut time,
        open.div_ceil(16) - 1,
    );
    assert_eq!(slab(&world, 5, 63), None);
    assert!((player.position.y - (FLOOR_TOP + 0.9)).abs() < 1e-3);
    // Closed, the last ones fade too, and the caster falls
    run(&mut player, &mut world, &[], Vec3::X, &mut time, 2);
    assert_eq!(player.footwork.ether.bridge, None);
    run(&mut player, &mut world, &[], Vec3::X, &mut time, 260);
    assert!(world.ether_slabs().is_empty());
    assert!(player.position.y < FLOOR_TOP - 2.0, "{}", player.position);
    const { assert!(BRIDGE_MS > 2000) };
}

#[test]
fn a_jump_on_an_ether_bridge_lands_back_on_it() {
    let mut world = ledge();
    let mut player = wearing(ItemId::EtherBridgeRune);
    player.position.x = 4.5;
    let mut time = 0;
    run(&mut player, &mut world, &USE, Vec3::X, &mut time, 1);
    let ahead = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];
    run(&mut player, &mut world, &ahead, Vec3::X, &mut time, 60);
    run(&mut player, &mut world, &[], Vec3::X, &mut time, 30);
    assert!(player.position.x > 7.0);
    assert!(
        (player.position.y - (FLOOR_TOP + 0.9)).abs() < 1e-3,
        "{}",
        player.position
    );
}

#[test]
fn the_server_lays_the_slabs_of_a_bridge_before_each_input() {
    let mut world = ledge();
    let mut player = wearing(ItemId::EtherBridgeRune);
    player.position.x = 4.5;
    let walk = |time: u64, actions: &[NetworkAction]| input(actions, Vec3::X, time);
    let outcome =
        simulate_player_actions(&mut player, &mut world, &walk(16, &USE), CallerType::Server);
    assert_eq!(outcome.cast.map(|cast| cast.rune), Some(Rune::EtherBridge));
    for i in 2..60 {
        simulate_player_actions(
            &mut player,
            &mut world,
            &walk(16 * i, &[NetworkAction::MoveForward]),
            CallerType::Server,
        );
    }
    assert!(player.position.x > 7.0);
    assert!((player.position.y - (FLOOR_TOP + 0.9)).abs() < 1e-3);
    assert_eq!(
        world.get_block(IVec3::new(6, 63, 0)).map(|b| b.id),
        Some(BlockId::EtherSlab)
    );
}

#[test]
fn the_runes_and_their_effects_replay_alike_from_the_movement_state() {
    let mut world = ledge();
    let mut player = wearing(ItemId::EtherBridgeRune);
    player.position.x = 3.5;
    let inputs: Vec<PlayerFrameInput> = (1..=200u64)
        .map(|i| {
            input(
                if i % 50 < 3 {
                    &[NetworkAction::UseAccessory, NetworkAction::MoveForward][..]
                } else {
                    &[NetworkAction::MoveForward][..]
                },
                Vec3::new(1.0, 0.1, 0.2),
                16 * i,
            )
        })
        .collect();
    let step = |player: &mut Player, world: &mut ChunkMap, input: &PlayerFrameInput| {
        lay_bridge(player, world, input);
        simulate_player_movement(player, world, input)
    };
    let mut replayed = None;
    let mut casts = 0;
    for (i, input) in inputs.iter().enumerate() {
        // The ether step rune put in the active slot in place of the bridge's
        if i == 60 {
            player.inventory.inner.insert(
                ACTIVE_SLOT,
                ItemStack {
                    item_id: ItemId::EtherStepRune,
                    item_type: ItemType::Tool { wear: 0 },
                    nb: 1,
                },
            );
        }
        if i == 70 {
            // Rebuilt from its state as a client does on the server's word, with the same items
            let mut copy = wearing(ItemId::EtherBridgeRune);
            copy.inventory = player.inventory.clone();
            copy.set_movement_state(player.movement_state());
            replayed = Some((copy, world.clone()));
        }
        casts += usize::from(step(&mut player, &mut world, input).cast.is_some());
        if let Some((copy, copy_world)) = &mut replayed {
            step(copy, copy_world, input);
            assert_eq!(copy.movement_state(), player.movement_state(), "input {i}");
        }
    }
    assert!(casts >= 3, "{casts}");
}

#[test]
fn the_light_tether_reaches_further_than_the_chain_and_reels_faster() {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-48, 16, -48), IVec3::new(47, 111, 47));
    // A ceiling 25 blocks over the eyes: beyond the chain, within the tether
    world.fill_box(IVec3::new(-8, 96, -8), IVec3::new(8, 96, 8), BlockId::Stone);
    let hang = |item: ItemId| {
        let mut player = wearing(item);
        player.position = Vec3::new(0.5, 70.2, 0.5);
        player.on_ground = false;
        let mut time = 0;
        run(&mut player, &mut world.clone(), &USE, Vec3::Y, &mut time, 1);
        player
    };
    let chain = hang(ItemId::ChainGrapple);
    assert_eq!(chain.footwork.rope, None);
    let tether = hang(ItemId::LightTether);
    let rope = tether.footwork.rope.expect("caught");
    assert!(rope.light && rope.anchor.distance(tether.position) < TETHER_REACH);
    assert_eq!(GrappleTier::of_rope(&rope), GrappleTier::TETHER);
    // Reeled for a second: the tether at its own speed, faster than the chain's
    let mut player = tether;
    let mut time = 16;
    let before = player.footwork.rope.unwrap().length;
    let mut world = world;
    run(
        &mut player,
        &mut world,
        &[NetworkAction::UseAccessory, NetworkAction::MoveForward],
        Vec3::Y,
        &mut time,
        62,
    );
    let reeled = before - player.footwork.rope.expect("held").length;
    assert!(
        (reeled - GrappleTier::TETHER.reel * 62.0 * 0.016).abs() < 0.5,
        "{reeled}"
    );
    const { assert!(GrappleTier::TETHER.reel > GrappleTier::CHAIN.reel) };
}
