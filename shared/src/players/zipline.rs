//! Riding a zipline: a press of use, that no block took, with a cable within `ZIP_GRAB` of the
//! hands catches it, and the player hangs under it (`Footwork::zip`). It slides along the cable
//! by its gravity, downhill faster, uphill slower until it stops and slides back, braked by the
//! pulley (`ZIP_ROLL`) and the air (`ZIP_DRAG`); forward and back pull it along by hand. It stops
//! short of the posts. Jump or sneak lets go, with the velocity of the slide: it chains into a
//! glide, a grapple or a roll. The cable taken away (a post broken) lets go too.
//!
//! The ride is part of the movement, which the client predicts and replays: arithmetic and square
//! roots over ms of input, the cables of the world (`ChunkMap::ziplines`) being the same on both
//! sides. It runs in the world, not in the frame of the gravity: the player hangs along its own
//! up (`Gravity::to_world`) and its gravity pulls it along the cable, so that under the crystals
//! a cable is ridden as the gravity of the rider has it.

use bevy::prelude::*;

use super::{
    collision::check_box_collision,
    constants::{
        GRAVITY, ZIP_DRAG, ZIP_GRAB, ZIP_HANDS_ABOVE_HEAD, ZIP_HAND_SPEED, ZIP_NUDGE, ZIP_ROLL,
        ZIP_TOP_SPEED,
    },
    game_mode::impact_height,
    movement::{MovementOutcome, MAX_FRAME_DELTA_MS},
    Player,
};
use crate::{
    messages::{NetworkAction, PlayerFrameInput},
    world::{ChunkMap, Zipline},
};

/// A player hanging from a zipline: where along the cable, from the post `line.a`, and how fast
/// it goes toward `line.b` (negative toward `a`), in blocks and blocks/s.
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct Zip {
    pub line: Zipline,
    pub along: f32,
    pub speed: f32,
}

/// How far under the cable the centre of `player` hangs: its hands are `ZIP_HANDS_ABOVE_HEAD`
/// over its head.
pub fn hang_depth(player: &Player) -> f32 {
    player.height / 2.0 + ZIP_HANDS_ABOVE_HEAD
}

/// The up of `player`, in the world.
fn up(player: &Player) -> Vec3 {
    player.gravity.to_world(Vec3::Y)
}

/// Whether the box of `player` centred on `candidate` would overlap a block, its box lying
/// along its gravity.
fn blocked(player: &Player, world_map: &ChunkMap, candidate: Vec3) -> bool {
    check_box_collision(
        &candidate,
        player.position,
        player.half_size(),
        &[],
        world_map,
    )
}

/// Lets go of the cable, the player flying on with the velocity of its slide; a fall then counts
/// from the speed it had down, as off a grapple's chain.
pub fn let_go(player: &mut Player) {
    if player.footwork.zip.take().is_some() {
        player.on_ground = false;
        let falling = player.gravity.to_local(player.velocity).y.min(0.0);
        player.fall_distance = impact_height(falling);
    }
}

/// Catches a cable, or rides the one the player hangs from, for one input. Returns the outcome
/// of the input when the zipline moved the player; `None` when it did not, and the rest of the
/// movement runs (it let go in this input, or it holds no cable).
pub fn ride_zipline(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> Option<MovementOutcome> {
    let pressed =
        action.is_pressed(NetworkAction::RightClick) && !action.is_pressed(NetworkAction::LowerBow);
    let jump_held = action.is_pressed(NetworkAction::JumpOrFlyUp);
    let footwork = &mut player.footwork;
    footwork.grapple_spent &= pressed;
    let Some(zip) = footwork.zip else {
        return catch_cable(player, world_map, action, pressed);
    };
    // The press of jump (`Glide`) lets go, and may open the wings in the same input
    let lets_go = action.is_pressed(NetworkAction::Glide)
        || action.is_pressed(NetworkAction::SneakOrFlyDown)
        || action.is_pressed(NetworkAction::ToggleFlyMode)
        || player.is_flying
        || player.forbidden_moves.ziplining
        || !world_map.ziplines().contains(&zip.line);
    if lets_go {
        player.footwork.jump_spent |= jump_held;
        let_go(player);
        return None;
    }
    player.camera_transform = action.camera;
    let delta = action.delta_ms.min(MAX_FRAME_DELTA_MS) as f32 / 1000.0;
    slide(player, world_map, action, zip, delta);
    Some(MovementOutcome::default())
}

/// Catches the cable nearest the hands, on a press of use that no block took and no grapple
/// threw. Returns the outcome of the input if it caught one.
fn catch_cable(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
    pressed: bool,
) -> Option<MovementOutcome> {
    let may = pressed
        && !player.footwork.grapple_spent
        && player.place_wait_ms == 0
        && !player.is_flying
        && !player.forbidden_moves.ziplining
        && player.footwork.mantle.is_none();
    if !may || world_map.ziplines().is_empty() {
        return None;
    }
    let depth = hang_depth(player);
    let hands = player.position + up(player) * depth;
    let (line, along) = world_map.ziplines().nearest(hands, ZIP_GRAB)?;
    let hanging = line.point(along) - up(player) * depth;
    if blocked(player, world_map, hanging) {
        return None;
    }
    let direction = line.direction();
    let speed = player
        .velocity
        .dot(direction)
        .clamp(-ZIP_TOP_SPEED, ZIP_TOP_SPEED);
    player.position = hanging;
    player.velocity = direction * speed;
    hang(player, action);
    let footwork = &mut player.footwork;
    // The press of use is spent: it throws no hook while held
    footwork.grapple_spent = true;
    footwork.rope = None;
    footwork.zip = Some(Zip { line, along, speed });
    Some(MovementOutcome::default())
}

/// What hanging from a cable takes of the other moves: the wings fold, the feet leave the
/// ground, nothing is fallen.
fn hang(player: &mut Player, action: &PlayerFrameInput) {
    player.camera_transform = action.camera;
    player.on_ground = false;
    player.is_gliding = false;
    player.is_sneaking = false;
    player.is_sprinting = false;
    player.fall_distance = 0.0;
    let footwork = &mut player.footwork;
    footwork.sliding = false;
    footwork.coyote_ms = 0;
    footwork.dive_ms = 0;
    footwork.thermal_ms = 0;
    footwork.landing = None;
}

/// Slides the player along its cable for `delta` seconds: its gravity along the cable and the
/// pull of its hands speed it up, the pulley and the air brake it. The pulley holds it still as
/// long as the rest pulls less than it brakes. A post, or a block in the way, stops it.
fn slide(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
    zip: Zip,
    delta: f32,
) {
    let line = zip.line;
    let direction = line.direction();
    let down = -up(player);
    let mut pull = -GRAVITY * down.dot(direction);
    // Forward and back pull along the cable the way the look goes along it
    let keys = f32::from(action.is_pressed(NetworkAction::MoveForward))
        - f32::from(action.is_pressed(NetworkAction::MoveBackward));
    let hands = ZIP_NUDGE * keys * action.camera.forward().as_vec3().dot(direction);
    let hauls_on = hands * zip.speed > 0.0 && zip.speed.abs() >= ZIP_HAND_SPEED;
    if !hauls_on {
        pull += hands;
    }
    let mut speed = zip.speed + pull * delta;
    let braked = (ZIP_ROLL + ZIP_DRAG * speed.abs()) * delta;
    speed = if speed.abs() <= braked {
        0.0
    } else {
        speed - braked * speed.signum()
    };
    speed = speed.clamp(-ZIP_TOP_SPEED, ZIP_TOP_SPEED);
    let (first, last) = line.hangs();
    let mut along = zip.along + speed * delta;
    if along <= first {
        along = first;
        speed = speed.max(0.0);
    } else if along >= last {
        along = last;
        speed = speed.min(0.0);
    }
    let hanging = line.point(along) - up(player) * hang_depth(player);
    if blocked(player, world_map, hanging) {
        along = zip.along;
        speed = 0.0;
    } else {
        player.position = hanging;
    }
    player.velocity = direction * speed;
    hang(player, action);
    player.footwork.zip = Some(Zip { line, along, speed });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gravity::Gravity,
        messages::PlayerId,
        players::{game_mode::landing_damage, movement::simulate_player_movement},
        world::{BlockData, BlockDirection, BlockId},
    };

    const FRAME_MS: u64 = 16;

    /// Stone ground at y = 60, loaded from y = 32 to 111 over x in -16..=79, with a post at
    /// each end of `line`, standing in the air, and the cable strung.
    fn world_with(line: Zipline) -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, 32, -16), IVec3::new(79, 111, 15));
        world.fill_box(
            IVec3::new(-8, 60, -8),
            IVec3::new(70, 60, 8),
            BlockId::Stone,
        );
        for post in [line.a, line.b] {
            world.set_block(
                post,
                BlockData::new(BlockId::ZiplinePost, BlockDirection::Front),
            );
        }
        world.ziplines_mut().insert(line);
        world
    }

    /// A cable from a post at y = 75 down to one at y = 67, 40 blocks east: about 11°.
    fn downhill() -> Zipline {
        Zipline::new(IVec3::new(0, 75, 0), IVec3::new(40, 67, 0))
    }

    fn input(actions: &[NetworkAction], look: Vec3) -> PlayerFrameInput {
        PlayerFrameInput {
            delta_ms: FRAME_MS,
            inputs: actions.iter().cloned().collect(),
            camera: Transform::default().looking_to(look, Vec3::Y),
            ..default()
        }
    }

    fn run(player: &mut Player, world: &ChunkMap, actions: &[NetworkAction], frames: u32) {
        let input = input(actions, Vec3::X);
        for _ in 0..frames {
            simulate_player_movement(player, world, &input);
        }
    }

    /// A player standing on a block under the cable `line`, `along` blocks from its post `a`,
    /// which catches it.
    fn rider(world: &ChunkMap, line: Zipline, along: f32) -> Player {
        let id: PlayerId = 1;
        let under = line.point(along) - Vec3::Y * 1.4;
        let mut player = Player::new(id, "rider".into(), under, Transform::default());
        player.on_ground = false;
        run(&mut player, world, &[NetworkAction::RightClick], 1);
        let zip = player.footwork.zip.expect("caught the cable");
        assert_eq!(zip.line, line);
        player
    }

    #[test]
    fn a_press_of_use_under_a_cable_hangs_the_player_from_it() {
        let line = downhill();
        let world = world_with(line);
        let player = rider(&world, line, 10.0);
        let zip = player.footwork.zip.unwrap();
        assert!((zip.along - 10.0).abs() < 0.1, "{}", zip.along);
        let hands = player.position + Vec3::Y * hang_depth(&player);
        assert!(hands.distance(line.point(zip.along)) < 1e-4);
        // Out of reach of the hands, nothing is caught
        let mut far = Player::new(2, "far".into(), line.point(10.0) - Vec3::Y * 3.5, default());
        run(&mut far, &world, &[NetworkAction::RightClick], 1);
        assert_eq!(far.footwork.zip, None);
    }

    #[test]
    fn an_adventurer_with_an_empty_hand_catches_a_cable_as_the_server_runs_the_press() {
        use crate::players::{blocks::CallerType, game_mode::GameMode, simulation};
        let line = downhill();
        let mut world = world_with(line);
        let mut player = Player::new(
            1,
            "adventurer".into(),
            line.point(10.0) - Vec3::Y * 1.4,
            default(),
        );
        player.game_mode = GameMode::Adventure;
        player.on_ground = false;
        let press = input(&[NetworkAction::RightClick], Vec3::X);
        simulation::simulate_player_actions(&mut player, &mut world, &press, CallerType::Server);
        let zip = player.footwork.zip.expect("caught the cable");
        assert_eq!(zip.line, line);
    }

    #[test]
    fn a_rider_speeds_up_downhill_and_stops_at_the_end_post() {
        let line = downhill();
        let world = world_with(line);
        let mut player = rider(&world, line, 2.0);
        let mut last = 0.0;
        let mut peak: f32 = 0.0;
        for frame in 0..600 {
            run(&mut player, &world, &[], 1);
            let zip = player.footwork.zip.expect("still hanging");
            if frame < 60 {
                assert!(zip.speed > last, "{frame}: {} after {last}", zip.speed);
            }
            last = zip.speed;
            peak = peak.max(zip.speed);
        }
        let zip = player.footwork.zip.unwrap();
        // About 19 blocks/s by the bottom, then held still against the post
        assert!((15.0..22.0).contains(&peak), "{peak}");
        assert_eq!(zip.speed, 0.0);
        assert!((zip.along - line.hangs().1).abs() < 1e-4);
    }

    #[test]
    fn a_rider_slows_uphill_stops_and_slides_back() {
        let line = downhill();
        let world = world_with(line);
        let mut player = rider(&world, line, 30.0);
        // Thrown uphill at 12 blocks/s
        let mut zip = player.footwork.zip.unwrap();
        zip.speed = -12.0;
        player.footwork.zip = Some(zip);
        let mut slowest = f32::MIN;
        let mut turned = false;
        for _ in 0..240 {
            run(&mut player, &world, &[], 1);
            let speed = player.footwork.zip.unwrap().speed;
            if speed < 0.0 {
                assert!(speed > slowest, "{speed}");
                slowest = speed;
            } else {
                turned = true;
            }
        }
        assert!(turned);
        assert!(player.footwork.zip.unwrap().along > 20.0);
        // A level cable holds a rider still
        let level = Zipline::new(IVec3::new(0, 70, 0), IVec3::new(30, 70, 0));
        let world = world_with(level);
        let mut player = rider(&world, level, 15.0);
        run(&mut player, &world, &[], 30);
        assert_eq!(player.footwork.zip.unwrap().speed, 0.0);
        // and forward pulls it along by hand, at a walk
        run(&mut player, &world, &[NetworkAction::MoveForward], 240);
        let speed = player.footwork.zip.unwrap().speed;
        assert!(
            (ZIP_HAND_SPEED - 0.2..ZIP_HAND_SPEED + 0.2).contains(&speed),
            "{speed}"
        );
    }

    #[test]
    fn letting_go_keeps_the_velocity_of_the_slide() {
        let jump = [NetworkAction::Glide, NetworkAction::JumpOrFlyUp];
        for keys in [&jump[..], &[NetworkAction::SneakOrFlyDown]] {
            let key = keys[0].clone();
            let line = downhill();
            let world = world_with(line);
            let mut player = rider(&world, line, 2.0);
            run(&mut player, &world, &[], 150);
            let speed = player.footwork.zip.unwrap().speed;
            assert!(speed > 8.0, "{speed}");
            run(&mut player, &world, keys, 1);
            assert_eq!(player.footwork.zip, None, "{key:?}");
            let along = player.velocity.dot(line.direction());
            assert!(
                (along - speed).abs() < 1.0,
                "{key:?}: {along} after {speed}"
            );
            assert!(player.velocity.x > 8.0, "{key:?}: {}", player.velocity);
            // The jump that let go is spent: it opens no wings and is not kept for the landing
            if key == NetworkAction::Glide {
                assert!(player.footwork.jump_spent);
            }
        }
    }

    #[test]
    fn a_rider_lets_go_when_a_post_of_its_cable_goes() {
        let line = downhill();
        let mut world = world_with(line);
        let mut player = rider(&world, line, 10.0);
        run(&mut player, &world, &[], 10);
        world.ziplines_mut().remove_post(line.b);
        run(&mut player, &world, &[], 1);
        assert_eq!(player.footwork.zip, None);
        assert!(player.velocity.x > 0.0);
    }

    #[test]
    fn a_long_slide_let_go_low_does_not_hurt_as_a_fall_from_the_cable_top() {
        let line = downhill();
        let world = world_with(line);
        let mut player = rider(&world, line, 2.0);
        run(&mut player, &world, &[], 120);
        // The fall counted from the let go is the one of the speed down, not from y = 75
        run(&mut player, &world, &[NetworkAction::SneakOrFlyDown], 1);
        assert!(player.fall_distance < 1.0, "{}", player.fall_distance);
        assert_eq!(landing_damage(player.fall_distance, 0), 0);
    }

    #[test]
    fn a_rider_rebuilt_from_its_movement_state_mid_ride_slides_the_same() {
        let line = downhill();
        let world = world_with(line);
        let mut player = rider(&world, line, 4.0);
        run(&mut player, &world, &[], 25);
        let mut twin = Player::new(9, "twin".into(), Vec3::ZERO, Transform::default());
        twin.set_movement_state(player.movement_state());
        for actions in [
            &[][..],
            &[NetworkAction::MoveBackward],
            &[NetworkAction::MoveForward],
        ] {
            run(&mut player, &world, actions, 20);
            run(&mut twin, &world, actions, 20);
            assert_eq!(player.movement_state(), twin.movement_state());
        }
    }

    #[test]
    fn under_a_turned_gravity_the_rider_hangs_along_its_up_and_slides_along_its_down() {
        // A cable rising 8 blocks over 40 toward -X: under `Gravity::Up` the far post is the low
        // one, and the rider hangs above the cable
        let line = Zipline::new(IVec3::new(0, 67, 0), IVec3::new(40, 75, 0));
        let world = world_with(line);
        let mut player = Player::new(1, "turned".into(), Vec3::ZERO, default());
        player.gravity = Gravity::Up;
        player.position = line.point(10.0) + Vec3::Y * 1.3;
        player.on_ground = false;
        let world_map = &world;
        let input = input(&[NetworkAction::RightClick], Vec3::X);
        assert!(ride_zipline(&mut player, world_map, &input).is_some());
        let zip = player.footwork.zip.unwrap();
        assert!(player.position.y > line.point(zip.along).y);
        for _ in 0..30 {
            ride_zipline(&mut player, world_map, &super::tests::input(&[], Vec3::X));
        }
        assert!(
            player.footwork.zip.unwrap().speed > 0.0,
            "{:?}",
            player.footwork.zip
        );
    }

    /// Uses the cable in the first slot of `player` on the post at `post`, then lets the button
    /// go, as the server runs it.
    fn use_cable_on(player: &mut Player, world: &mut ChunkMap, post: IVec3) {
        use crate::players::{blocks::CallerType, simulation::simulate_player_actions};
        let eye = player.eye_position();
        let input = PlayerFrameInput {
            delta_ms: FRAME_MS,
            inputs: [NetworkAction::RightClick].into_iter().collect(),
            camera: Transform::from_translation(eye)
                .looking_at(post.as_vec3() + Vec3::splat(0.5), Vec3::Y),
            ..default()
        };
        simulate_player_actions(player, world, &input, CallerType::Server);
        let release = PlayerFrameInput {
            delta_ms: FRAME_MS,
            camera: input.camera,
            ..default()
        };
        simulate_player_actions(player, world, &release, CallerType::Server);
    }

    #[test]
    fn a_cable_used_on_two_posts_in_reach_strings_a_zipline_and_is_spent() {
        let (a, b, far) = (
            IVec3::new(0, 61, 0),
            IVec3::new(20, 61, 0),
            IVec3::new(70, 61, 0),
        );
        let mut world = world_with(Zipline::new(a, b));
        world.ziplines_mut().remove_post(a);
        world.set_block(
            far,
            BlockData::new(BlockId::ZiplinePost, BlockDirection::Front),
        );
        let mut player = Player::new(1, "stringer".into(), Vec3::new(2.5, 61.9, 0.5), default());
        player.on_ground = true;
        let cable = crate::world::ItemStack {
            item_id: crate::world::ItemId::ZiplineCable,
            item_type: crate::world::ItemId::ZiplineCable.get_default_type(),
            nb: 3,
        };
        player.inventory.inner.insert(0, cable);
        let cables = |player: &Player| player.inventory.inner.get(&0).map_or(0, |s| s.nb);
        use_cable_on(&mut player, &mut world, a);
        assert_eq!(player.cable_from, Some(a));
        assert!(world.ziplines().is_empty());
        player.position = Vec3::new(18.5, 61.9, 0.5);
        use_cable_on(&mut player, &mut world, b);
        assert!(world.ziplines().contains(&Zipline::new(a, b)));
        assert_eq!((cables(&player), player.cable_from), (2, None));
        // 50 blocks: too far, nothing strung, nothing spent, and the far post is the next first
        use_cable_on(&mut player, &mut world, b);
        player.position = Vec3::new(68.5, 61.9, 0.5);
        use_cable_on(&mut player, &mut world, far);
        assert_eq!(world.ziplines().iter().count(), 1);
        assert_eq!((cables(&player), player.cable_from), (2, Some(far)));
    }
}
