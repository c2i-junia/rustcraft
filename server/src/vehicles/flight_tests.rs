//! Tests of the ships flown as in space (`shared::vehicles::flight`), through the physics.

use bevy::math::{EulerRot, IVec3, Quat, Vec3};
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::Player;
use shared::vehicles::blueprint::Blueprint;
use shared::vehicles::flight::{Axes, Flight, Way};
use shared::vehicles::parts::facing_block;
use shared::vehicles::{Controls, Vehicle, VehicleId, VehiclePose};
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap, Vault};

use super::physics::{step, VehiclePhysics};

const SHIP: VehicleId = VehicleId(1);
const SECOND: u64 = shared::REALTIME_TICKS_PER_SECOND;

/// A room of the Void, where nothing weighs.
fn void() -> ChunkMap {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-64, 64, -64), IVec3::new(63, 191, 63));
    chunks.set_vault(Vault::new(0, 50));
    chunks
}

/// A cube of iron with a cockpit facing `-Z`, a gyroscope, a tank, and a maneuvering thruster in
/// the middle of each side that pushes one of `ways`, in the middle of `chunks`, its tank full.
fn ship(chunks: &mut ChunkMap, ways: &[Way]) {
    let mut blocks = Vec::new();
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let cell = IVec3::new(x, y, z);
                let id = match (x, y, z) {
                    (0, 1, -1) => BlockId::VehicleCockpit,
                    (0, 0, 0) => BlockId::VehicleGyroscope,
                    (0, 1, 1) => BlockId::ErgolTank,
                    _ => BlockId::IronBlock,
                };
                blocks.push((cell, BlockData::new(id, BlockDirection::Front)));
            }
        }
    }
    for part in &mut blocks {
        if part.1.id == BlockId::VehicleCockpit {
            part.1 = facing_block(BlockId::VehicleCockpit, IVec3::NEG_Z);
        }
    }
    let axes = Axes::facing(IVec3::NEG_Z);
    for &way in ways {
        let mouth = -axes.toward(way).as_ivec3();
        blocks.push((mouth * 2, facing_block(BlockId::ManeuveringThruster, mouth)));
    }
    let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::new(0.0, 128.0, 0.0)));
    vehicle.set_ergol(shared::vehicles::ergol::capacity(&vehicle));
    chunks.vehicles_mut().insert(SHIP, vehicle);
}

fn flown(chunks: &mut ChunkMap, flight: Flight, controls: Controls) {
    chunks.vehicles_mut().get_mut(SHIP).unwrap().controls = Controls {
        flight: Some(flight),
        ..controls
    };
}

fn steady(attitude: Quat) -> Flight {
    Flight {
        attitude,
        dampeners: true,
        lock: None,
    }
}

fn run(chunks: &mut ChunkMap, physics: &mut VehiclePhysics, ticks: u64) {
    for tick in 0..ticks {
        step(physics, chunks, tick);
    }
}

fn asking(way: Way) -> Controls {
    let mut controls = Controls::IDLE;
    let (channel, sign) = match way {
        Way::Ahead => (&mut controls.forward, 1.0),
        Way::Back => (&mut controls.forward, -1.0),
        Way::Right => (&mut controls.strafe, 1.0),
        Way::Left => (&mut controls.strafe, -1.0),
        Way::Up => (&mut controls.rise, 1.0),
        Way::Down => (&mut controls.rise, -1.0),
    };
    *channel = sign;
    controls
}

/// The bug caught: a thruster firing for a way it does not push, or a ship pushed a way that no
/// thruster of it pushes.
#[test]
fn a_ship_goes_each_way_with_the_thrusters_of_that_way_alone() {
    let axes = Axes::facing(IVec3::NEG_Z);
    for way in Way::ALL {
        for has in [true, false] {
            let ways: Vec<Way> = Way::ALL.into_iter().filter(|&w| has || w != way).collect();
            let mut chunks = void();
            ship(&mut chunks, &ways);
            let mut physics = VehiclePhysics::default();
            flown(
                &mut chunks,
                Flight {
                    dampeners: false,
                    ..steady(Quat::IDENTITY)
                },
                asking(way),
            );
            run(&mut chunks, &mut physics, SECOND);
            let vehicle = chunks.vehicles().get(SHIP).unwrap();
            let along = vehicle.velocity.dot(axes.toward(way));
            for other in Way::ALL {
                let fires = vehicle.throttles[other.index()] > 0.0;
                assert_eq!(fires, has && other == way, "{other:?} for {way:?}");
            }
            if has {
                assert!(along > 1.0, "{way:?}: {along}");
                let aside = vehicle.velocity - axes.toward(way) * along;
                assert!(aside.length() < along * 0.05, "{way:?}: aside {aside}");
            } else {
                assert!(vehicle.velocity.length() < 1e-3, "{way:?} without a jet");
            }
        }
    }
}

/// The bugs caught: dampeners that leave a ship drifting, that shake it at rest, that burn its
/// ergol once it is still, or that brake a way no thruster pushes.
#[test]
fn the_dampeners_stop_a_ship_but_along_the_way_it_cannot_push() {
    let drift = Vec3::new(5.0, -3.0, 6.0);
    let attitude = Quat::from_euler(EulerRot::YXZ, 0.7, 0.4, -0.3);
    let after = |ways: &[Way], on: bool| {
        let mut chunks = void();
        ship(&mut chunks, ways);
        let vehicle = chunks.vehicles_mut().get_mut(SHIP).unwrap();
        vehicle.velocity = drift;
        vehicle.pose.rotation = attitude;
        let mut physics = VehiclePhysics::default();
        flown(
            &mut chunks,
            Flight {
                dampeners: on,
                ..steady(attitude)
            },
            Controls::IDLE,
        );
        run(&mut chunks, &mut physics, 6 * SECOND);
        let still = chunks.vehicles().get(SHIP).unwrap().clone();
        run(&mut chunks, &mut physics, SECOND);
        let later = chunks.vehicles().get(SHIP).unwrap();
        (still.velocity, still.ergol() - later.ergol())
    };
    let (velocity, burnt) = after(&Way::ALL, true);
    assert!(velocity.length() < 0.1, "stopped: {velocity}");
    assert_eq!(burnt, 0.0, "and burns nothing at rest");
    let (velocity, burnt) = after(&Way::ALL, false);
    assert!(velocity.distance(drift) < 1.0, "it coasts: {velocity}");
    assert_eq!(burnt, 0.0);
    // its way back pushes against a drift ahead: without it, that part of the drift stays
    let ahead = attitude * Vec3::NEG_Z;
    let (slow, fast) = (Way::Back, Way::Ahead);
    let lacking = if drift.dot(ahead) > 0.0 { slow } else { fast };
    let ways: Vec<Way> = Way::ALL.into_iter().filter(|&w| w != lacking).collect();
    let (velocity, _) = after(&ways, true);
    let left = ahead * drift.dot(ahead);
    assert!(
        velocity.distance(left) < 1.0,
        "{velocity} for the {left} it cannot brake"
    );
}

/// The bug caught: dampeners that stop a ship in the map beside a body that goes on.
#[test]
fn the_dampeners_match_the_velocity_of_the_reference() {
    let mut chunks = void();
    ship(&mut chunks, &Way::ALL);
    let moving = Vec3::new(5.0, 0.0, -3.0);
    chunks.vehicles_mut().get_mut(SHIP).unwrap().reference = moving;
    let mut physics = VehiclePhysics::default();
    flown(&mut chunks, steady(Quat::IDENTITY), Controls::IDLE);
    run(&mut chunks, &mut physics, 4 * SECOND);
    let velocity = chunks.vehicles().get(SHIP).unwrap().velocity;
    assert!(velocity.distance(moving) < 0.1, "{velocity}");
}

/// The bugs caught: a ship that swings past the attitude its pilot looks to, that turns the long
/// way, or that shakes once there.
#[test]
fn a_ship_turns_to_any_attitude_without_going_past_it() {
    let turns = [
        (0.2, 0.0, 0.0),
        (2.5, 0.0, 0.0),
        (-1.0, 1.2, 0.5),
        (0.0, 0.0, 3.0),
        (3.0, -1.4, -2.0),
    ];
    for (yaw, pitch, roll) in turns {
        let to = Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll);
        let mut chunks = void();
        ship(&mut chunks, &Way::ALL);
        let mut physics = VehiclePhysics::default();
        flown(&mut chunks, steady(to), Controls::IDLE);
        let gap = |chunks: &ChunkMap| {
            let rotation = chunks.vehicles().get(SHIP).unwrap().pose.rotation;
            rotation.angle_between(to)
        };
        let mut least = gap(&chunks);
        for tick in 0..6 * SECOND {
            step(&mut physics, &mut chunks, tick);
            let now = gap(&chunks);
            assert!(
                now < least + 0.02,
                "it swings past {to}: {least} then {now}"
            );
            least = least.min(now);
        }
        assert!(gap(&chunks) < 0.01, "{to} not reached: {}", gap(&chunks));
        let spin = chunks.vehicles().get(SHIP).unwrap().spin;
        assert!(spin.length() < 0.01, "still turning: {spin}");
    }
}

/// The bug caught: a ship whose thrusters are all on one side of its middle spinning as it
/// accelerates.
#[test]
fn a_ship_pushed_off_its_middle_keeps_its_attitude() {
    let mut chunks = void();
    ship(&mut chunks, &Way::ALL);
    let vehicle = chunks.vehicles_mut().get_mut(SHIP).unwrap();
    // a weight on its right
    for x in 2..5 {
        let iron = BlockData::new(BlockId::IronBlock, BlockDirection::Front);
        vehicle.set_block(IVec3::new(x, 1, 0), Some(iron)).unwrap();
    }
    let mut physics = VehiclePhysics::default();
    flown(&mut chunks, steady(Quat::IDENTITY), asking(Way::Ahead));
    run(&mut chunks, &mut physics, 2 * SECOND);
    let vehicle = chunks.vehicles().get(SHIP).unwrap();
    let leaned = vehicle.pose.rotation.angle_between(Quat::IDENTITY);
    assert!(vehicle.velocity.z < -1.0, "it goes ahead");
    assert!(leaned < 0.1, "turned by {leaned}");
}

/// The Sparrow in `chunks` at `at`, its tanks full.
fn sparrow(chunks: &mut ChunkMap, at: Vec3) {
    let text = include_str!("../../../assets/vehicles/sparrow.ron");
    let blocks = Blueprint::parse(text).unwrap().blocks().unwrap();
    let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(at));
    vehicle.set_ergol(shared::vehicles::ergol::capacity(&vehicle));
    chunks.vehicles_mut().insert(SHIP, vehicle);
}

/// The bug caught: a Sparrow that lacks a way to go, that one way of going turns or sends aside,
/// or that cannot stop.
#[test]
fn the_sparrow_flies_every_way_straight_and_stops() {
    let axes = Axes::facing(IVec3::NEG_Z);
    for way in Way::ALL {
        let mut chunks = void();
        sparrow(&mut chunks, Vec3::new(0.0, 128.0, 0.0));
        let mut physics = VehiclePhysics::default();
        flown(&mut chunks, steady(Quat::IDENTITY), asking(way));
        run(&mut chunks, &mut physics, SECOND);
        let vehicle = chunks.vehicles().get(SHIP).unwrap();
        let along = vehicle.velocity.dot(axes.toward(way));
        assert!(along > 2.0, "{way:?}: {along}");
        let aside = vehicle.velocity - axes.toward(way) * along;
        assert!(aside.length() < along * 0.1, "{way:?}: aside {aside}");
        let leaned = vehicle.pose.rotation.angle_between(Quat::IDENTITY);
        assert!(leaned < 0.05, "{way:?}: turned by {leaned}");
        flown(&mut chunks, steady(Quat::IDENTITY), Controls::IDLE);
        run(&mut chunks, &mut physics, 5 * SECOND);
        let velocity = chunks.vehicles().get(SHIP).unwrap().velocity;
        assert!(velocity.length() < 0.1, "{way:?}: still at {velocity}");
    }
}

/// The bug caught: a ship with nozzles under it alone, made before the others, that does not
/// leave the ground upright any more, or does not come down on its gear.
#[test]
fn a_ship_with_nozzles_down_alone_takes_off_and_lands_on_the_ground() {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 127, 31));
    chunks.fill_box(
        IVec3::new(-16, -4, -16),
        IVec3::new(15, -1, 15),
        BlockId::Stone,
    );
    chunks.set_vault(Vault::new(400, 1500));
    chunks.take_changed_blocks();
    let mut blocks = vec![
        (
            IVec3::new(0, 1, 0),
            facing_block(BlockId::VehicleCockpit, IVec3::NEG_Z),
        ),
        (
            IVec3::ZERO,
            BlockData::new(BlockId::VehicleGyroscope, BlockDirection::Front),
        ),
    ];
    for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        let corner = side + side.cross(IVec3::Y);
        blocks.push((
            side,
            BlockData::new(BlockId::ErgolTank, BlockDirection::Front),
        ));
        blocks.push((
            corner,
            BlockData::new(BlockId::IronBlock, BlockDirection::Front),
        ));
        for (cell, id) in [
            (side, BlockId::RocketNozzle),
            (corner, BlockId::LandingGear),
        ] {
            blocks.push((cell - IVec3::Y, facing_block(id, IVec3::NEG_Y)));
        }
    }
    let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::new(0.0, 1.5, 0.0)));
    vehicle.set_ergol(shared::vehicles::ergol::capacity(&vehicle));
    chunks.vehicles_mut().insert(SHIP, vehicle);
    let mut physics = VehiclePhysics::default();
    run(&mut chunks, &mut physics, 2 * SECOND);
    let held = |chunks: &ChunkMap| chunks.vehicles().get(SHIP).unwrap().gear_held;
    assert!(held(&chunks), "on its gear");
    let ground = chunks.vehicles().get(SHIP).unwrap().pose.translation.y;
    chunks.vehicles_mut().get_mut(SHIP).unwrap().controls = asking(Way::Up);
    run(&mut chunks, &mut physics, SECOND / 2);
    let vehicle = chunks.vehicles().get(SHIP).unwrap();
    assert!(vehicle.pose.translation.y > ground + 1.0, "it took off");
    assert!(
        vehicle.pose.tilt() < 0.2,
        "upright: {}",
        vehicle.pose.tilt()
    );
    chunks.vehicles_mut().get_mut(SHIP).unwrap().controls = Controls::IDLE;
    run(&mut chunks, &mut physics, 8 * SECOND);
    assert!(held(&chunks), "and landed");
}

/// The bug caught: a rocket whose shape leans it on its climb, which comes out of the air far from
/// over where it left.
#[test]
fn the_sparrow_climbs_straight_up() {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-32, 0, -32), IVec3::new(31, 1615, 31));
    chunks.set_vault(Vault::new(400, 1500));
    sparrow(&mut chunks, Vec3::new(0.0, 20.0, 0.0));
    let mut physics = VehiclePhysics::default();
    chunks.vehicles_mut().get_mut(SHIP).unwrap().controls = asking(Way::Up);
    run(&mut chunks, &mut physics, 20 * SECOND);
    let at = chunks.vehicles().get(SHIP).unwrap().pose.translation;
    let aside = Vec3::new(at.x, 0.0, at.z).length();
    assert!(aside < 0.02 * at.y, "{aside} aside at {}", at.y);
}

/// The bug caught: nozzles that burn whole at the speed limit, where they push nothing: a Sparrow
/// spent its tanks to get out of the world, and did not come back.
#[test]
fn a_ship_at_the_speed_limit_burns_no_more_than_what_holds_its_weight() {
    // in the void, where it weighs nothing
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-32, 64, -1600), IVec3::new(31, 191, 63));
    chunks.set_vault(Vault::new(0, 50));
    sparrow(&mut chunks, Vec3::new(0.0, 128.0, 0.0));
    let limit = shared::vehicles::MAX_VEHICLE_SPEED;
    let velocity = Vec3::NEG_Z * limit;
    chunks.vehicles_mut().get_mut(SHIP).unwrap().velocity = velocity;
    let mut physics = VehiclePhysics::default();
    flown(&mut chunks, steady(Quat::IDENTITY), asking(Way::Ahead));
    let ergol = |chunks: &ChunkMap| chunks.vehicles().get(SHIP).unwrap().ergol();
    let full = ergol(&chunks);
    run(&mut chunks, &mut physics, 5 * SECOND);
    let cruising = full - ergol(&chunks);
    let kept = chunks.vehicles().get(SHIP).unwrap().velocity;
    assert!(kept.distance(velocity) < 0.5, "{kept}");
    // and another way than the one it goes is pushed whole
    flown(&mut chunks, steady(Quat::IDENTITY), asking(Way::Right));
    run(&mut chunks, &mut physics, SECOND / 2);
    let turned = chunks.vehicles().get(SHIP).unwrap().velocity;
    assert!(turned.x > 1.0, "{turned}");
    assert!(cruising < 0.01 * full, "it burnt {cruising} of {full}");

    // up through the air of the world, on a third of its tanks: there and back with a margin
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-32, 0, -32), IVec3::new(31, 1615, 31));
    chunks.set_vault(Vault::new(400, 1500));
    sparrow(&mut chunks, Vec3::new(0.0, 20.0, 0.0));
    let mut physics = VehiclePhysics::default();
    chunks.vehicles_mut().get_mut(SHIP).unwrap().controls = asking(Way::Up);
    let mut tick = 0;
    while chunks.vehicles().get(SHIP).unwrap().pose.translation.y < 1580.0 {
        step(&mut physics, &mut chunks, tick);
        tick += 1;
        assert!(tick < 120 * SECOND, "it never came out");
    }
    let burnt = full - ergol(&chunks);
    eprintln!(
        "out of the world in {} s on {burnt} of {full}",
        tick / SECOND
    );
    assert!(burnt < full / 3.0, "it burnt {burnt} of {full}");
}

/// The bugs caught: a helm on the ground that takes the orders of one in space, or a pilot in
/// space whose left and right keys turn the ship.
#[test]
fn a_helm_goes_aside_in_space_and_turns_in_the_air() {
    for (y, space) in [(128.0, true), (-128.0, false)] {
        let mut chunks = void();
        ship(&mut chunks, &Way::ALL);
        chunks
            .vehicles_mut()
            .get_mut(SHIP)
            .unwrap()
            .pose
            .translation
            .y = y;
        let helm = IVec3::new(0, 1, -1);
        let mut pilot = Player::default();
        assert!(shared::players::sitting::sit(
            &mut pilot,
            helm,
            BlockDirection::Back
        ));
        pilot.deck = Some(shared::vehicles::aboard::Deck {
            vehicle: SHIP,
            position: helm.as_vec3(),
            velocity: Vec3::ZERO,
        });
        let input = PlayerFrameInput {
            inputs: [NetworkAction::MoveRight].into_iter().collect(),
            flight: Some(steady(Quat::IDENTITY)),
            ..Default::default()
        };
        super::helm::steer(&pilot, &input, &mut chunks, (0.0, true));
        let controls = chunks.vehicles().get(SHIP).unwrap().controls;
        assert_eq!(controls.flight.is_some(), space);
        assert_eq!(controls.strafe > 0.0, space);
        assert_eq!(controls.turn > 0.0, !space);
    }
}
