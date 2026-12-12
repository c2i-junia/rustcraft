//! Ships through the frames of the solar system (`shared::world::solar`).

use bevy::prelude::*;
use shared::messages::PlayerFrameInput;
use shared::players::movement::simulate_player_movement;
use shared::players::Player;
use shared::vehicles::aboard::{carry, cross_input, frame_for, Deck};
use shared::vehicles::parts::facing_block;
use shared::vehicles::{Vehicle, VehicleId, VehiclePose, MAX_VEHICLE_SPEED};
use shared::world::solar::{test_system, Frame, PlanetClock, SPACE_SPEED};
use shared::world::{
    world_position_to_chunk_position, BlockData, BlockDirection, BlockId, Bodies, Chunk, ChunkMap,
    Solar, Vault,
};

use super::physics::{step, VehiclePhysics, STEP};

const SHIP: VehicleId = VehicleId(1);

/// A world under the solar system of the tests, its planets going, nothing of it loaded.
fn space() -> (Solar, ChunkMap) {
    let solar = test_system();
    let mut chunks = ChunkMap::default();
    chunks.set_bodies(Bodies::default().with_solar(Some(solar.clone())));
    chunks.set_vault(Vault::new(400, 1500));
    chunks.set_planet_clock(PlanetClock::running(9000, 0));
    (solar, chunks)
}

/// A deck of planks of 5 by 5 whose middle is at `at`, going at `velocity`.
fn ship(chunks: &mut ChunkMap, at: Vec3, velocity: Vec3) {
    let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
    let blocks = (0..25).map(|i| (IVec3::new(i % 5, 0, i / 5), planks));
    let pose = VehiclePose::at(at - Vec3::new(2.5, 0.5, 2.5));
    let mut vehicle = Vehicle::from_blocks(blocks, pose);
    vehicle.velocity = velocity;
    chunks.vehicles_mut().insert(SHIP, vehicle);
}

fn the_ship(chunks: &ChunkMap) -> &Vehicle {
    chunks.vehicles().get(SHIP).expect("the ship")
}

/// Loads the chunks around `at`, empty.
fn load_around(chunks: &mut ChunkMap, at: Vec3, radius: i32) {
    let middle = world_position_to_chunk_position(at);
    for x in -radius..=radius {
        for y in -radius..=radius {
            for z in -radius..=radius {
                chunks.insert_chunk(middle + IVec3::new(x, y, z), Chunk::new());
            }
        }
    }
}

/// The bug caught: a passenger left behind, thrown off or sunk in the deck as its ship goes
/// from a frame to another, its inputs telling of the ship as it was a moment ago.
#[test]
fn a_ship_leaves_the_world_with_who_stands_on_its_deck() {
    let (solar, mut chunks) = space();
    let start = Vec3::new(700.0, 1590.0, -300.0);
    let velocity = Vec3::new(8.0, 30.0, -5.0);
    load_around(&mut chunks, start, 3);
    ship(&mut chunks, start, velocity);
    let mut player = Player::default();
    let stands = Vec3::new(2.5, 1.0 + player.height / 2.0, 2.5);
    player.on_ground = true;
    player.deck = Some(Deck {
        vehicle: SHIP,
        position: stands,
        velocity: Vec3::ZERO,
    });
    carry(&mut player, &chunks);
    let mut physics = VehiclePhysics::default();
    // what the client sees is some ticks behind
    let mut seen = std::collections::VecDeque::new();
    let mut crossed = None;
    for tick in 0..240u64 {
        seen.push_back(frame_for(&player, &chunks));
        let deck_frame = if seen.len() > 6 {
            seen.pop_front().unwrap()
        } else {
            seen[0]
        };
        let mut input = PlayerFrameInput {
            delta_ms: 16 + u64::from(tick % 3 != 0),
            sim_tick: Some(tick),
            camera: player.camera_transform,
            deck_frame,
            ..Default::default()
        };
        cross_input(&mut input, &chunks);
        simulate_player_movement(&mut player, &chunks, &input);
        let before = the_ship(&chunks).clone();
        step(&mut physics, &mut chunks, tick);
        carry(&mut player, &chunks);
        let ship = the_ship(&chunks);
        let (from, to) = (before.centre_of_mass(), ship.centre_of_mass());
        if solar.frame_of(from) != solar.frame_of(to) {
            assert!(crossed.is_none(), "once");
            crossed = Some(tick);
            // nothing moved nor turned among the stars, but what it flew in the step
            let time = chunks.planet_clock().at(tick as f64);
            let was = solar.view(from, time, before.sky_anchor);
            let is = solar.view(to, time, ship.sky_anchor);
            assert!(was.at.distance(is.at) < 2.0 * velocity.length() * STEP);
            let (was, is) = (
                was.turn * before.pose.rotation,
                is.turn * ship.pose.rotation,
            );
            assert!(was.angle_between(is) < 0.01);
        }
        let deck = player.deck.expect("aboard");
        assert!(
            deck.position.distance(stands) < 0.05,
            "on its feet: {} at {tick}",
            deck.position
        );
        let world = ship.pose.to_world(deck.position);
        assert!(player.position.distance(world) < 0.01);
    }
    assert!(crossed.is_some(), "it left the world");
    let ship = the_ship(&chunks);
    let out = ship.centre_of_mass() - solar.centre;
    assert!(ship.velocity.dot(out.normalize()) > velocity.y * 0.95);
    assert!((ship.velocity.length() - velocity.length()).abs() < velocity.length() * 0.05);
}

/// The bug caught: a ship that comes to the moon with the speed of the space about it, dragged
/// along by it at once, or that a moon going by never meets.
#[test]
fn a_ship_still_in_space_is_met_by_the_moon_and_a_ship_leaving_it_keeps_its_speed() {
    let (solar, mut chunks) = space();
    let moon = &solar.planets[0];
    let time = chunks.planet_clock().at(0.0);
    let goes = moon.orbit.velocity(time);
    let ahead = solar.place(moon, time) + goes.normalize() * (moon.domain() + 4.0);
    ship(&mut chunks, ahead, Vec3::ZERO);
    let mut physics = VehiclePhysics::default();
    let mut tick = 0;
    while solar.frame_of(the_ship(&chunks).centre_of_mass()) == Frame::Space {
        step(&mut physics, &mut chunks, tick);
        tick += 1;
        assert!(tick < 120, "the moon came upon it");
    }
    let velocity = the_ship(&chunks).velocity;
    assert!(
        (velocity + goes).length() < goes.length() * 0.1,
        "still in space, it goes the other way seen from the moon: {velocity}, the moon {goes}"
    );

    // slowly out of the moon's frame behind it, it goes on with the moon, and one still there
    // is left
    let behind = -goes.normalize() * (moon.domain() + 15.0);
    let slow = -goes.normalize() * 2.0;
    ship(&mut chunks, moon.body.middle() + behind, slow);
    let mut physics = VehiclePhysics::default();
    let from = tick;
    while solar.frame_of(the_ship(&chunks).centre_of_mass()) != Frame::Space {
        step(&mut physics, &mut chunks, tick);
        tick += 1;
        assert!(tick < from + 240, "it left the moon");
    }
    let velocity = the_ship(&chunks).velocity;
    assert!(
        (velocity - goes - slow).length() < goes.length() * 0.1,
        "{velocity}"
    );
    the_ship_stops(&mut chunks);
    let mut physics = VehiclePhysics::default();
    let gap = |chunks: &ChunkMap, tick: u64| {
        let time = chunks.planet_clock().at(tick as f64);
        the_ship(chunks)
            .centre_of_mass()
            .distance(solar.place(moon, time))
    };
    let before = gap(&chunks, tick);
    for tick in tick..tick + 300 {
        step(&mut physics, &mut chunks, tick);
    }
    let after = gap(&chunks, tick + 300);
    assert!(
        after - before > goes.length() * 300.0 * STEP * 0.8,
        "left behind: {before} -> {after}"
    );
}

fn the_ship_stops(chunks: &mut ChunkMap) {
    chunks.vehicles_mut().get_mut(SHIP).unwrap().velocity = Vec3::ZERO;
}

/// The bug caught: a ship at its full speed in the open space waiting for chunks no one loads,
/// or held to the speed of the world.
#[test]
fn a_ship_in_the_open_space_never_waits_for_chunks() {
    let (solar, mut chunks) = space();
    let at = solar.centre + Vec3::new(0.0, 6500.0, 0.0);
    let velocity = Vec3::X * SPACE_SPEED;
    ship(&mut chunks, at, velocity);
    let start = the_ship(&chunks).centre_of_mass();
    let mut physics = VehiclePhysics::default();
    for tick in 0..300 {
        step(&mut physics, &mut chunks, tick);
        let speed = the_ship(&chunks).velocity.length();
        assert!(speed > SPACE_SPEED * 0.99, "{speed} at {tick}");
    }
    let gone = the_ship(&chunks).centre_of_mass() - start;
    assert!(gone.x > SPACE_SPEED * 300.0 * STEP * 0.98, "{gone}");
}

/// The bug caught: a wall in the sky: a ship coming home at the speed of space stopped, or
/// slowed, at once at the ceiling, or that stays still once the land under it is loaded.
#[test]
fn a_ship_coming_home_fast_slows_down_before_the_world_and_goes_on_once_it_is_loaded() {
    let (solar, mut chunks) = space();
    let way = Vec3::new(0.3, 1.0, 0.2).normalize();
    let shell = solar.earth + (solar.ceiling - shared::world::SEA_LEVEL) as f32;
    ship(
        &mut chunks,
        solar.centre + way * (shell + 600.0),
        -way * SPACE_SPEED,
    );
    let mut physics = VehiclePhysics::default();
    let (mut last, mut came, mut waited) = (SPACE_SPEED, None, 0);
    for tick in 0..1200 {
        step(&mut physics, &mut chunks, tick);
        let vehicle = the_ship(&chunks);
        let at = vehicle.centre_of_mass();
        if solar.frame_of(at) == Frame::Earth && came.is_none() {
            came = Some(at);
            let down = vehicle.velocity.y;
            assert!(down < -MAX_VEHICLE_SPEED * 0.8, "straight down: {down}");
        }
        // the world comes a second late
        waited += u64::from(came.is_some());
        if waited == 60 {
            load_around(&mut chunks, came.unwrap(), 8);
        }
        let speed = the_ship(&chunks).velocity.length();
        if came.is_none() || waited > 62 {
            assert!(speed > last - 2.0, "{last} -> {speed} at {tick}");
            last = speed;
        }
        if waited == 120 {
            break;
        }
    }
    let came = came.expect("home");
    assert!(last <= MAX_VEHICLE_SPEED + 0.1, "{last}");
    let fell = came.y - the_ship(&chunks).centre_of_mass().y;
    assert!(fell > MAX_VEHICLE_SPEED * 0.5, "it went on: {fell}");
}

/// The bug caught: a ship flown past the edge of the open space gone for good, or stopped by a
/// wall there; or through its floor, into the heights of the planets' homes.
#[test]
fn a_ship_past_the_edge_of_space_is_brought_back() {
    let (solar, mut chunks) = space();
    let start = solar.centre.with_y(solar.floor as f32 + 500.0);
    ship(
        &mut chunks,
        start + Vec3::X * 2500.0,
        Vec3::NEG_Y * SPACE_SPEED,
    );
    let mut physics = VehiclePhysics::default();
    for tick in 0..1200 {
        step(&mut physics, &mut chunks, tick);
        let at = the_ship(&chunks).centre_of_mass();
        assert_eq!(solar.frame_of(at), Frame::Space, "{at} at {tick}");
    }
    assert!(the_ship(&chunks).velocity.y > 0.0, "back up");

    let way = Vec3::new(1.0, 2.0, -1.0).normalize();
    ship(
        &mut chunks,
        solar.centre + way * (solar.edge - 100.0),
        way * SPACE_SPEED,
    );
    let mut physics = VehiclePhysics::default();
    let mut last = SPACE_SPEED;
    let mut farthest = 0.0f32;
    for tick in 0..3600 {
        step(&mut physics, &mut chunks, tick);
        let vehicle = the_ship(&chunks);
        let speed = vehicle.velocity.length();
        assert!((speed - last).abs() < 2.0, "{last} -> {speed} at {tick}");
        last = speed;
        farthest = farthest.max(vehicle.centre_of_mass().distance(solar.centre));
    }
    let after = the_ship(&chunks).centre_of_mass().distance(solar.centre);
    assert!(farthest < solar.edge + 600.0, "{farthest}");
    assert!(after < solar.edge, "back in: {after}");
}

/// The bug caught: a ship that slides off the side of a round planet, or that lies on the steps
/// of its ground, leaning, its gear feeling nothing under it, or that its nozzles cannot lift
/// from there.
#[test]
fn a_ship_lands_on_its_gear_anywhere_around_the_moon_and_leaves_again() {
    let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
    let mut blocks = vec![(
        IVec3::Y * 2,
        BlockData::new(BlockId::VehicleGyroscope, BlockDirection::Front),
    )];
    for i in 0..9 {
        let (x, z) = (i % 3 - 1, i / 3 - 1);
        let tank = BlockData::new(BlockId::ErgolTank, BlockDirection::Front);
        blocks.push((IVec3::new(x, 1, z), if x == 0 { tank } else { planks }));
        if (x == 0) != (z == 0) {
            let nozzle = facing_block(BlockId::RocketNozzle, IVec3::NEG_Y);
            blocks.push((IVec3::new(x, 0, z), nozzle));
        }
        if x != 0 && z != 0 {
            let gear = facing_block(BlockId::LandingGear, IVec3::NEG_Y);
            blocks.push((IVec3::new(x, 0, z), gear));
        }
    }
    let ways = [
        Vec3::X,
        Vec3::NEG_Y,
        Vec3::new(0.39, -0.9, -0.19),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(-0.9, 0.3, 0.1),
        Vec3::new(0.1, 0.6, -0.8),
    ];
    for way in ways.map(Vec3::normalize) {
        let (solar, mut chunks) = space();
        let moon = solar.planets[0].body;
        let ground = moon.middle() + way * moon.half;
        load_around(&mut chunks, ground, 2);
        let middle = ground.floor().as_ivec3();
        for i in 0..24 * 24 * 24 {
            let cell = middle + IVec3::new(i % 24, i / 24 % 24, i / 576) - 12;
            if moon.holds_cell(cell) {
                chunks.set_block(cell, BlockData::new(BlockId::Stone, BlockDirection::Front));
            }
        }
        chunks.take_changed_blocks();
        let mut vehicle = Vehicle::from_blocks(
            blocks.clone(),
            VehiclePose {
                translation: ground + way * 8.0,
                rotation: Quat::from_rotation_arc(Vec3::Y, way),
            },
        );
        vehicle.velocity = way * -3.0;
        vehicle.set_ergol(shared::vehicles::ergol::capacity(&vehicle));
        chunks.vehicles_mut().insert(SHIP, vehicle);
        let mut physics = VehiclePhysics::default();
        let landed = (0..1200).any(|tick| {
            step(&mut physics, &mut chunks, tick);
            the_ship(&chunks).gear_held
        });
        let vehicle = the_ship(&chunks);
        let up = vehicle.pose.rotation * Vec3::Y;
        assert!(
            landed,
            "held toward {way}: {} blocks from its ground, its up {up}",
            (vehicle.centre_of_mass() - ground).length()
        );
        assert!(up.dot(way) > 0.7, "upright toward {way}: {up}");

        let rested = vehicle.centre_of_mass();
        let vehicle = chunks.vehicles_mut().get_mut(SHIP).unwrap();
        vehicle.controls.rise = 1.0;
        for tick in 1200..1320 {
            step(&mut physics, &mut chunks, tick);
        }
        let risen = (the_ship(&chunks).centre_of_mass() - rested).dot(way);
        assert!(risen > 4.0, "lifted from {way}: {risen} blocks");
    }
}
