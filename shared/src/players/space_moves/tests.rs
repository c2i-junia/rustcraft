use super::*;
use crate::players::accessories::{BACK_SLOT, BUCKLES, PASSIVE_SLOT_START};
use crate::players::constants::{DRIFT_WEIGHT, JETPACK_FUEL_MS, JETPACK_THRUST};
use crate::players::movement::{simulate_player_movement, MovementOutcome};
use crate::players::{MovementState, PLAYER_WIDTH};
use crate::world::{
    BlockData, BlockDirection, BlockId, ItemId, ItemStack, Zone, ZoneGravity, Zones,
};

/// The ms of each input of the tests.
const DELTA_MS: u64 = 16;

const FORWARD: [NetworkAction; 1] = [NetworkAction::MoveForward];
const PRESS_JUMP: [NetworkAction; 2] = [NetworkAction::Glide, NetworkAction::JumpOrFlyUp];

fn item(name: &str) -> ItemStack {
    let item = ItemId::from_name(name).unwrap_or_else(|| panic!("the content defines {name}"));
    ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    }
}

fn stone() -> Option<BlockData> {
    Some(BlockData::new(BlockId::Stone, BlockDirection::Front))
}

/// A world whose blocks `scene` gives by their cell in the frame of `gravity`, within 12 blocks
/// of the origin, weightless all over when `weightless`, else weighing the world's.
fn world(
    gravity: Gravity,
    weightless: bool,
    scene: impl Fn(IVec3) -> Option<BlockData>,
) -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
    for x in -12..=12 {
        for y in -12..=12 {
            for z in -12..=12 {
                let cell = IVec3::new(x, y, z);
                if let Some(block) = scene(cell) {
                    world.set_block(gravity.cell_to_world(cell), block);
                }
            }
        }
    }
    if weightless {
        world.set_zones(Zones::new(vec![Zone {
            centre: IVec2::ZERO,
            radius: 64,
            bottom: -64,
            top: 64,
            gravity: Some(ZoneGravity::Weightless),
            reach: false,
            look: None,
        }]));
    }
    world
}

/// A player in the air under `gravity`, its centre at `local` in its frame, going at `velocity`
/// along the frame, wearing the jetpack and the magnetic boots as asked.
fn player(gravity: Gravity, local: Vec3, velocity: Vec3, jetpack: bool, boots: bool) -> Player {
    let mut player = Player::new(1, "tester".into(), gravity.to_world(local), default());
    player.gravity = gravity;
    player.on_ground = false;
    player.velocity = gravity.to_world(velocity);
    player.inventory.buckles = BUCKLES.to_vec();
    if jetpack {
        player.inventory.inner.insert(BACK_SLOT, item("jetpack"));
    }
    if boots {
        player
            .inventory
            .inner
            .insert(PASSIVE_SLOT_START, item("magnetic_boots"));
    }
    player
}

/// An input of `actions` whose camera looks along `look`, a direction of the frame of `gravity`
/// not along its up, its top toward the frame's up.
fn looking(gravity: Gravity, look: Vec3, actions: &[NetworkAction]) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms: DELTA_MS,
        inputs: actions.iter().cloned().collect(),
        camera: Transform::default().looking_to(gravity.to_world(look), gravity.up()),
        ..default()
    }
}

/// An input of `actions` whose camera looks along -Z of the frame of `gravity`.
fn ahead(gravity: Gravity, actions: &[NetworkAction]) -> PlayerFrameInput {
    looking(gravity, Vec3::NEG_Z, actions)
}

fn step(player: &mut Player, world: &ChunkMap, input: &PlayerFrameInput) -> MovementOutcome {
    simulate_player_movement(player, world, input)
}

/// Its velocity in the frame of `gravity`.
fn local_velocity(player: &Player, gravity: Gravity) -> Vec3 {
    gravity.to_local(player.velocity)
}

#[test]
fn the_jetpack_pushes_nothing_where_the_world_weighs_whole() {
    for gravity in Gravity::ALL {
        let world = world(gravity, false, |_| None);
        let going = Vec3::new(1.0, 2.0, 0.0);
        let mut worn = player(gravity, Vec3::ZERO, going, true, false);
        let mut bare = player(gravity, Vec3::ZERO, going, false, false);
        let keys = [
            NetworkAction::MoveForward,
            NetworkAction::MoveRight,
            NetworkAction::JumpOrFlyUp,
        ];
        for _ in 0..20 {
            step(&mut worn, &world, &ahead(gravity, &keys));
            step(&mut bare, &world, &ahead(gravity, &keys));
            assert_eq!(worn.footwork.jet_thrust, Vec3::ZERO, "{gravity:?}");
        }
        assert!(
            worn.movement_state().approx_eq(&MovementState {
                footwork: worn.footwork,
                ..bare.movement_state()
            }),
            "{gravity:?}"
        );
        assert_eq!(worn.footwork.jet_spent_ms, 0, "{gravity:?}");
    }
}

#[test]
fn under_every_gravity_the_jetpack_thrusts_a_drifter_along_its_look_and_up_its_frame() {
    let look = Vec3::new(1.0, 0.6, -2.0).normalize();
    for gravity in Gravity::ALL {
        let world = world(gravity, true, |_| None);
        // forward: along the look, in full 3D, faster at each input
        let mut drifter = player(gravity, Vec3::ZERO, Vec3::ZERO, true, false);
        let mut speed = 0.0;
        for _ in 0..10 {
            step(&mut drifter, &world, &looking(gravity, look, &FORWARD));
            let velocity = local_velocity(&drifter, gravity);
            assert!(velocity.length() > speed, "{gravity:?}");
            speed = velocity.length();
            assert!(
                velocity.normalize().dot(look) > 1.0 - 1e-4,
                "{gravity:?}: {velocity} along {look}"
            );
            assert!(drifter.drifts(), "{gravity:?}");
        }
        // jump and sneak: up and down the frame, wherever it looks
        for (key, way) in [
            (NetworkAction::JumpOrFlyUp, Vec3::Y),
            (NetworkAction::SneakOrFlyDown, Vec3::NEG_Y),
        ] {
            let mut drifter = player(gravity, Vec3::ZERO, Vec3::ZERO, true, false);
            for _ in 0..5 {
                step(
                    &mut drifter,
                    &world,
                    &looking(gravity, look, std::slice::from_ref(&key)),
                );
            }
            let velocity = local_velocity(&drifter, gravity);
            assert!(
                velocity.normalize().dot(way) > 1.0 - 1e-4,
                "{gravity:?} {key:?}: {velocity}"
            );
        }
        // the strafe key: along the right of the camera
        let mut drifter = player(gravity, Vec3::ZERO, Vec3::ZERO, true, false);
        let input = looking(gravity, look, &[NetworkAction::MoveRight]);
        step(&mut drifter, &world, &input);
        let right = gravity.to_local(input.camera.right().as_vec3());
        let velocity = local_velocity(&drifter, gravity);
        assert!(
            velocity.normalize().dot(right) > 1.0 - 1e-4,
            "{gravity:?}: {velocity} along {right}"
        );
        // the flames are told the way it pushes
        assert!(
            drifter.footwork.jet_thrust.dot(drifter.velocity) > 0.0,
            "{gravity:?}"
        );
    }
}

#[test]
fn the_dampeners_bring_a_drifter_to_rest_without_overshoot_and_off_it_coasts() {
    for gravity in Gravity::ALL {
        let world = world(gravity, true, |_| None);
        let going = Vec3::new(4.0, -3.0, 2.5);
        let mut drifter = player(gravity, Vec3::ZERO, going, true, false);
        // the inputs a brake of the full thrust needs, and one more
        let brake = JETPACK_THRUST * DELTA_MS as f32 / 1000.0;
        let inputs = (going.length() / brake).ceil() as u32 + 1;
        let mut speed = going.length();
        for _ in 0..inputs {
            step(&mut drifter, &world, &ahead(gravity, &[]));
            let velocity = local_velocity(&drifter, gravity);
            assert!(
                velocity.length() < speed || velocity == Vec3::ZERO,
                "{gravity:?}"
            );
            assert!(
                velocity.dot(going) >= 0.0,
                "{gravity:?}: past rest, {velocity}"
            );
            speed = velocity.length();
        }
        assert_eq!(drifter.velocity, Vec3::ZERO, "{gravity:?}");
        let spent = drifter.footwork.jet_spent_ms;
        assert!(spent > 0, "{gravity:?}");
        // at rest, they burn nothing more
        let at = drifter.position;
        step(&mut drifter, &world, &ahead(gravity, &[]));
        assert_eq!(
            (drifter.position, drifter.footwork.jet_spent_ms),
            (at, spent)
        );

        // turned off by a press of their key, held as long as it likes, it coasts
        let mut coaster = player(gravity, Vec3::ZERO, going, true, false);
        let toggle = ahead(gravity, &[NetworkAction::ToggleDampeners]);
        for _ in 0..3 {
            step(&mut coaster, &world, &toggle);
        }
        assert!(coaster.footwork.dampeners_off, "{gravity:?}");
        for _ in 0..inputs {
            step(&mut coaster, &world, &ahead(gravity, &[]));
        }
        let velocity = local_velocity(&coaster, gravity);
        assert!(
            (velocity - going).length() < 1e-4,
            "{gravity:?}: {velocity}"
        );
        assert_eq!(coaster.footwork.jet_spent_ms, 0, "{gravity:?}");
        // a second press turns them on again
        step(&mut coaster, &world, &ahead(gravity, &[]));
        step(&mut coaster, &world, &toggle);
        assert!(!coaster.footwork.dampeners_off, "{gravity:?}");
    }
}

#[test]
fn the_fuel_runs_out_and_comes_back_only_standing_where_the_world_weighs() {
    let gravity = Gravity::Down;
    let space = world(gravity, true, |_| None);
    let mut drifter = player(gravity, Vec3::ZERO, Vec3::ZERO, true, false);
    // to and fro, so that it stays where it is
    let back = ahead(gravity, &[NetworkAction::MoveBackward]);
    let forward = ahead(gravity, &FORWARD);
    let mut inputs = 0;
    while drifter.footwork.jet_spent_ms < JETPACK_FUEL_MS {
        let input = if inputs % 2 == 0 { &forward } else { &back };
        step(&mut drifter, &space, input);
        assert_ne!(drifter.footwork.jet_thrust, Vec3::ZERO);
        inputs += 1;
        assert!(
            inputs * DELTA_MS as u32 <= 2 * JETPACK_FUEL_MS,
            "it never runs out"
        );
    }
    assert!(inputs * DELTA_MS as u32 >= JETPACK_FUEL_MS);
    assert_eq!(jet_fuel_left(drifter.footwork.jet_spent_ms), 0.0);
    // out of fuel, the keys push nothing, nor do the dampeners brake
    drifter.velocity = Vec3::X;
    for input in [&forward, &ahead(gravity, &[])] {
        step(&mut drifter, &space, input);
        assert_eq!(drifter.footwork.jet_thrust, Vec3::ZERO);
        assert_eq!(drifter.velocity, Vec3::X);
    }
    // drifting does not fill it
    for _ in 0..100 {
        step(&mut drifter, &space, &ahead(gravity, &[]));
    }
    assert_eq!(drifter.footwork.jet_spent_ms, JETPACK_FUEL_MS);
    // standing where the world weighs fills it, in a few seconds
    let ground = world(gravity, false, |cell| (cell.y < 0).then(stone).flatten());
    let mut stander = player(gravity, Vec3::new(0.5, 2.0, 0.5), Vec3::ZERO, true, false);
    stander.footwork.jet_spent_ms = JETPACK_FUEL_MS;
    let mut inputs = 0;
    while stander.footwork.jet_spent_ms > 0 {
        step(&mut stander, &ground, &ahead(gravity, &[]));
        inputs += 1;
        assert!(
            inputs * DELTA_MS as u32 <= JETPACK_FUEL_MS,
            "it never fills"
        );
    }
    assert!(stander.on_ground);
}

#[test]
fn the_rules_forbid_the_jetpack_and_the_magnetic_boots() {
    let gravity = Gravity::Down;
    let space = world(gravity, true, |cell| (cell.x >= 3).then(stone).flatten());
    let mut drifter = player(gravity, Vec3::ZERO, Vec3::ZERO, true, true);
    drifter.forbidden_moves.jetpacking = true;
    step(&mut drifter, &space, &ahead(gravity, &FORWARD));
    assert_eq!(drifter.velocity, Vec3::ZERO);
    drifter.velocity = Vec3::X;
    step(&mut drifter, &space, &ahead(gravity, &[]));
    assert_eq!(drifter.velocity, Vec3::X, "the dampeners brake neither");
    // into the wall: the boots, forbidden, do not catch it
    drifter.forbidden_moves.magnetising = true;
    drifter.velocity = Vec3::X * 5.0;
    for _ in 0..60 {
        let outcome = step(&mut drifter, &space, &ahead(gravity, &[]));
        assert_eq!(outcome.regravitated, None);
    }
    assert!(!drifter.footwork.magnetised && drifter.drifts());
    assert_eq!(drifter.gravity, gravity);
    // allowed, they catch it at once, and forbidden again they let go
    drifter.forbidden_moves.magnetising = false;
    step(&mut drifter, &space, &ahead(gravity, &[]));
    assert!(drifter.footwork.magnetised);
    drifter.forbidden_moves.magnetising = true;
    step(&mut drifter, &space, &ahead(gravity, &[]));
    assert!(!drifter.footwork.magnetised && drifter.drifts());
}

/// The gravity toward local `way` of the frame of `gravity`.
fn toward(gravity: Gravity, way: Vec3) -> Gravity {
    Gravity::from_pull(gravity.to_world(way).round().as_ivec3()).unwrap()
}

/// A drifter wearing the boots sent into the wall across local +x from x = 3 under `gravity`,
/// run until they catch it: the world, the drifter and the outcome of the input they caught it.
fn stuck_to_the_wall(gravity: Gravity) -> (ChunkMap, Player, MovementOutcome) {
    let space = world(gravity, true, |cell| (cell.x >= 3).then(stone).flatten());
    let mut drifter = player(
        gravity,
        Vec3::new(0.5, 0.0, 0.5),
        Vec3::X * 5.0,
        false,
        true,
    );
    for _ in 0..60 {
        let outcome = step(&mut drifter, &space, &ahead(gravity, &[]));
        if drifter.footwork.magnetised {
            return (space, drifter, outcome);
        }
    }
    panic!("{gravity:?}: the boots never caught the wall");
}

#[test]
fn under_every_gravity_a_drifter_with_the_boots_sticks_to_the_wall_it_meets_and_walks_on_it() {
    for gravity in Gravity::ALL {
        let (space, mut held, outcome) = stuck_to_the_wall(gravity);
        let wall = toward(gravity, Vec3::X);
        assert_eq!(held.gravity, wall, "{gravity:?}");
        assert_eq!(
            outcome.regravitated,
            Some(gravity),
            "{gravity:?}: the view turns"
        );
        assert_eq!(held.footwork.magnet_catches, 1);
        // it stands on the wall as at the world's weight
        for _ in 0..30 {
            step(&mut held, &space, &ahead(wall, &[]));
        }
        assert!(held.on_ground && !held.drifts(), "{gravity:?}");
        assert!(held.weight >= JETPACK_MAX_WEIGHT, "{gravity:?}");
        // and walks along it, its feet on it
        let from = wall.to_local(held.position);
        for _ in 0..30 {
            step(&mut held, &space, &ahead(wall, &FORWARD));
        }
        let to = wall.to_local(held.position);
        assert!(from.z - to.z > 1.0, "{gravity:?}: {from} to {to}");
        assert!((from.y - to.y).abs() < 1e-3, "{gravity:?}: {from} to {to}");
        assert!(held.on_ground && held.footwork.magnetised, "{gravity:?}");
        assert_eq!(held.gravity, wall, "{gravity:?}");
        assert_eq!(held.footwork.magnet_catches, 1, "it caught once");
    }
}

#[test]
fn a_jump_lets_the_boots_go_and_the_body_drifts_off_the_wall() {
    for gravity in Gravity::ALL {
        let (space, mut held, _) = stuck_to_the_wall(gravity);
        let wall = held.gravity;
        for _ in 0..30 {
            step(&mut held, &space, &ahead(wall, &[]));
        }
        assert!(held.on_ground);
        let off = wall.to_local(held.position).y;
        step(&mut held, &space, &ahead(wall, &PRESS_JUMP));
        assert!(!held.footwork.magnetised, "{gravity:?}");
        // a jump, then drifting away from the wall, never caught again
        let mut height = wall.to_local(held.position).y;
        assert!(height > off, "{gravity:?}");
        for _ in 0..40 {
            let outcome = step(&mut held, &space, &ahead(wall, &[]));
            assert_eq!(outcome.regravitated, None, "{gravity:?}");
            let now = wall.to_local(held.position).y;
            assert!(now > height, "{gravity:?}");
            height = now;
        }
        assert!(held.drifts() && !held.footwork.magnetised, "{gravity:?}");
        assert!(held.weight < DRIFT_WEIGHT);
        assert_eq!(held.footwork.magnet_catches, 1, "{gravity:?}");
    }
}

#[test]
fn walking_off_the_edge_lets_the_boots_go() {
    for gravity in Gravity::ALL {
        // a raft of stone, 5 by 5
        let space = world(gravity, true, |cell| {
            (cell.y == -1 && cell.x.abs() <= 2 && cell.z.abs() <= 2)
                .then(stone)
                .flatten()
        });
        let mut walker = player(gravity, Vec3::new(0.5, 1.0, 0.5), Vec3::NEG_Y, false, true);
        for _ in 0..30 {
            step(&mut walker, &space, &ahead(gravity, &[]));
        }
        assert!(
            walker.footwork.magnetised && walker.on_ground,
            "{gravity:?}"
        );
        assert_eq!(walker.gravity, gravity, "caught under its feet, not turned");
        // forward, off its edge at z = -2
        let mut let_go = false;
        for _ in 0..120 {
            step(&mut walker, &space, &ahead(gravity, &FORWARD));
            let_go |= !walker.footwork.magnetised;
            if let_go {
                assert!(!walker.footwork.magnetised, "{gravity:?}: caught again");
            }
        }
        assert!(let_go, "{gravity:?}");
        let at = gravity.to_local(walker.position);
        assert!(at.z < -2.0 - PLAYER_WIDTH, "{gravity:?}: {at}");
        assert!(walker.drifts(), "{gravity:?}");
    }
}

#[test]
fn a_held_player_resumed_from_its_state_moves_as_the_server_moves_it() {
    // the client resumes from the server's state, which carries the hold and not the weight
    for gravity in [Gravity::Down, Gravity::North] {
        let (space, mut held, _) = stuck_to_the_wall(gravity);
        let wall = held.gravity;
        let mut resumed = held.clone();
        resumed.weight = 0.0;
        resumed.set_movement_state(held.movement_state());
        for actions in [&[][..], &FORWARD, &FORWARD, &PRESS_JUMP, &[]] {
            let input = ahead(wall, actions);
            let a = step(&mut held, &space, &input);
            let b = step(&mut resumed, &space, &input);
            assert_eq!(a, b, "{gravity:?}");
            assert!(
                held.movement_state().approx_eq(&resumed.movement_state()),
                "{gravity:?}"
            );
        }
    }
}

#[test]
fn on_a_sky_islet_the_jetpack_pushes_and_the_boots_hold_but_never_in_the_world() {
    // The islets pull with less than the jetpack's ceiling, the world with more
    const { assert!(crate::world::bodies::STRENGTH < JETPACK_MAX_WEIGHT) };
    const { assert!(JETPACK_MAX_WEIGHT < 1.0) };
}

/// A sky islet of stone of half size 8 round the cell (0, 100, 0), as `bodies::SkyIslets` makes
/// them, and a slab of stone over the middle of its top face, `gap` blocks over it, inside its
/// fading field: the leaves of a tree. Returns the world and the height of the top face.
fn islet_under_a_slab(gap: i32) -> (ChunkMap, f32) {
    let body = crate::world::Body {
        centre: IVec3::new(0, 100, 0),
        half: 8.0,
        strength: crate::world::bodies::STRENGTH,
        round: false,
    };
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-32, 64, -32), IVec3::new(31, 143, 31));
    let (low, high) = body.cell_bounds();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let cell = IVec3::new(x, y, z);
                if body.holds_cell(cell) {
                    world.set_block(cell, stone().unwrap());
                }
            }
        }
    }
    let top = (body.centre.y..)
        .find(|&y| world.get_block(IVec3::new(0, y, 0)).is_none())
        .unwrap();
    for x in -3..=3 {
        for z in -3..=3 {
            world.set_block(IVec3::new(x, top + gap, z), stone().unwrap());
        }
    }
    world.set_bodies(crate::world::Bodies::new(vec![body]));
    (world, top as f32)
}

/// A player of the islet of `islet_under_a_slab` standing on its top face, under the slab,
/// wearing the jetpack and the magnetic boots as asked.
fn on_the_islet(top: f32, jetpack: bool, boots: bool) -> Player {
    let mut player = player(
        Gravity::Down,
        Vec3::new(0.5, top + 0.9 + 1e-3, 0.5),
        Vec3::ZERO,
        jetpack,
        boots,
    );
    player.on_ground = true;
    player
}

#[test]
fn on_a_sky_islet_the_jetpack_burns_its_fuel_while_it_lifts_and_while_it_holds_the_body_up() {
    let (islet, top) = islet_under_a_slab(30);
    let mut flyer = on_the_islet(top, true, false);
    let up = ahead(Gravity::Down, &[NetworkAction::JumpOrFlyUp]);
    let mut spent = flyer.footwork.jet_spent_ms;
    // a jump, then the jetpack lifts it off the face
    for _ in 0..10 {
        step(&mut flyer, &islet, &up);
    }
    assert!(!flyer.on_ground && flyer.weight < JETPACK_MAX_WEIGHT);
    assert!(flyer.position.y > top + 1.0, "{}", flyer.position);
    assert!(flyer.footwork.jet_spent_ms > spent, "pushing burns fuel");
    // no key: its dampeners hold it up against the pull of the islet, and burn on
    spent = flyer.footwork.jet_spent_ms;
    for _ in 0..60 {
        step(&mut flyer, &islet, &ahead(Gravity::Down, &[]));
        assert!(!flyer.on_ground);
    }
    assert!(flyer.footwork.jet_spent_ms > spent, "braking burns fuel");
    assert!(jet_fuel_left(flyer.footwork.jet_spent_ms) < 1.0);
}

#[test]
fn jump_held_with_the_jetpack_and_the_boots_on_an_islet_lifts_to_the_slab_over_it_and_stays() {
    let (islet, top) = islet_under_a_slab(4);
    let mut flyer = on_the_islet(top, true, true);
    // standing, the boots hold it to the face
    for _ in 0..10 {
        step(&mut flyer, &islet, &ahead(Gravity::Down, &[]));
    }
    assert!(flyer.footwork.magnetised && flyer.on_ground);
    let caught = flyer.footwork.magnet_catches;
    // jump held: off the face, up to the slab, which the boots catch, and there it stays while
    // the key is held, never jumping back down at once
    let up = ahead(Gravity::Down, &[NetworkAction::JumpOrFlyUp]);
    let mut heights = Vec::new();
    for _ in 0..300 {
        step(&mut flyer, &islet, &up);
        heights.push(flyer.position.y);
    }
    assert!(
        flyer.footwork.magnetised && flyer.gravity == Gravity::Up,
        "held under the slab: {:?} at {}",
        flyer.gravity,
        flyer.position
    );
    assert_eq!(
        flyer.footwork.magnet_catches,
        caught.wrapping_add(1),
        "caught once, the slab, between {} and {}",
        heights.iter().copied().fold(f32::MAX, f32::min),
        heights.iter().copied().fold(f32::MIN, f32::max),
    );
    // let go and pressed again, the key jumps off the slab
    step(&mut flyer, &islet, &ahead(Gravity::Up, &[]));
    step(&mut flyer, &islet, &ahead(Gravity::Up, &PRESS_JUMP));
    assert!(!flyer.footwork.magnetised);
}
