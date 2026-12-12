//! Flying a ship in space from its cockpit (`docs/rfcs/solar-system.md`): its instruments laid out
//! at every size of the window, and review pictures of a flight beside the Earth and a planet.

use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use shared::players::game_mode::GameMode;
use shared::players::ViewMode;
use shared::vehicles::flight::{Lock, Way};
use shared::vehicles::VehicleId;
use shared::world::BiomeSet;

use super::harness::{Harness, SERVER};
use super::locator::Locator as L;
use super::mobs::{look_at, right_click};
use super::places::{enter_as_with, settle_frames};
use super::space_living::{
    cockpit, launch_sparrow, local_player, packs, quiet_chat, until_within, IN_FRENCH, SEED,
};
use crate::camera::CameraController;
use crate::ui::hud::flight::FlightPanel;
use crate::vehicles::pilot::{targets, Pilot};
use crate::world::solar::SolarSight;
use crate::world::ClientWorldMap;

/// The Earth seen whole, from aside: a place of space, over its ball.
const BESIDE_THE_EARTH: Vec3 = Vec3::new(2600.0, 11400.0, 1800.0);

/// A survival player at the helm of a Sparrow in space, in a game of these `files`.
fn pilot_in_space(name: &str, files: &[(&str, &str)]) -> (Harness, VehicleId) {
    let mut h = enter_as_with(
        name,
        SEED,
        &packs(),
        BiomeSet::Classic,
        6,
        None,
        files,
        |player| {
            player.position = BESIDE_THE_EARTH;
            player.game_mode = GameMode::Creative;
            player.is_flying = true;
        },
    );
    h.frames(60);
    let id = launch_sparrow(&mut h);
    for _ in 0..5 {
        let (top, forward) = cockpit(h.world(), id);
        let at = top + Vec3::Y * 1.6 - forward * 0.5;
        h.command(&format!("/tp {:.3} {:.3} {:.3}", at.x, at.y, at.z));
        h.frames(30);
        look_at(&mut h, top - Vec3::Y * 0.2);
        h.frames(3);
        right_click(&mut h);
        if until_within(&mut h, 10, |w| w.resource::<Pilot>().steering().is_some()) {
            h.command("/gamemode survival");
            settle_frames(&mut h, 2.0);
            quiet_chat(&mut h);
            h.hide_the_view_model();
            return (h, id);
        }
        let player = local_player(h.world());
        eprintln!(
            "not at the helm: at {}, the cockpit at {top}, sitting {:?}",
            player.position, player.sitting
        );
    }
    panic!("never at the helm");
}

/// Turns the ship with the mouse until `lock` is in the middle of the view, or a minute went by.
fn aim_at(h: &mut Harness, ship: VehicleId, lock: Lock) -> bool {
    for _ in 0..600 {
        let w = h.world_mut();
        let eye = *w
            .query_filtered::<&Transform, With<CameraController>>()
            .single(w)
            .unwrap();
        let world = w.resource::<ClientWorldMap>();
        let sight = w.resource::<SolarSight>();
        let body = targets(&world.blocks, sight, eye.translation, ship)
            .into_iter()
            .find(|target| target.lock == lock)
            .expect("the body to aim at");
        let way = eye.rotation.inverse() * (body.at - eye.translation).normalize();
        if way.z < -0.9995 {
            return true;
        }
        let step = Vec2::new(way.x, -way.y).normalize_or(Vec2::X) * (1.0 + way.z).clamp(0.02, 0.4);
        w.write_message(MouseMotion {
            delta: step * 100.0,
        });
        h.frames(1);
    }
    false
}

fn velocity(w: &World, id: VehicleId) -> Vec3 {
    let world = w.resource::<ClientWorldMap>();
    world.blocks.vehicles().get(id).expect("the ship").velocity
}

fn throttle(w: &World, id: VehicleId, way: Way) -> f32 {
    let world = w.resource::<ClientWorldMap>();
    let vehicle = world.blocks.vehicles().get(id).expect("the ship");
    vehicle.throttles[way.index()]
}

/// The bugs caught: a helm in space whose instruments do not show, or cover the hotbar or leave
/// the window at one of its sizes; keys that push nothing, and dampeners that stop nothing.
#[test]
fn a_pilot_in_space_flies_by_its_instruments() {
    let (mut h, id) = pilot_in_space("SpaceFlight", &[]);
    h.key_down(KeyCode::KeyW);
    h.wait_until("the ship pushed ahead", SERVER, |w| {
        velocity(w, id).length() > 5.0 && throttle(w, id, Way::Ahead) > 0.0
    });
    h.press(KeyCode::KeyG);
    for (width, height) in [(800, 600), (1280, 720), (1920, 1080)] {
        h.resize(width, height);
        h.frames(10);
        assert!(h.is_visible(&L::marker::<FlightPanel>()));
        h.assert_layout_sane();
    }
    h.key_up(KeyCode::KeyW);
    h.wait_until("the dampeners braking", SERVER, |w| {
        throttle(w, id, Way::Back) > 0.0
    });
}

/// Not a check: the instruments and the marks of a flight in space, in French.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_flight -- --ignored"]
fn the_instruments_of_a_flight_in_space() {
    let (mut h, id) = pilot_in_space("SpaceFlightShots", &IN_FRENCH);
    let shot = |h: &mut Harness, name: &str| {
        quiet_chat(h);
        h.snapshot(name);
    };
    shot(&mut h, "flight_at_rest");
    eprintln!("the Earth ahead: {}", aim_at(&mut h, id, Lock::Earth));
    h.key_down(KeyCode::KeyW);
    settle_frames(&mut h, 1.0);
    shot(&mut h, "flight_ahead_to_the_earth");
    h.key_up(KeyCode::KeyW);
    eprintln!("the Pale ahead: {}", aim_at(&mut h, id, Lock::Planet(0)));
    h.press(KeyCode::KeyG);
    h.frames(5);
    eprintln!("locked {:?}", h.world().resource::<Pilot>().lock);
    h.key_down(KeyCode::KeyW);
    until_within(&mut h, 60, |w| velocity(w, id).length() > 25.0);
    shot(&mut h, "flight_to_the_pale");
    h.key_up(KeyCode::KeyW);
    h.frames(6);
    shot(&mut h, "flight_retro");
    h.press(KeyCode::Backquote);
    h.key_down(KeyCode::KeyD);
    h.key_down(KeyCode::Space);
    h.frames(20);
    shot(&mut h, "flight_aside_and_up_without_dampeners");
    h.key_up(KeyCode::KeyD);
    h.key_up(KeyCode::Space);
    eprintln!("away: {}", aim_at(&mut h, id, Lock::Earth));
    shot(&mut h, "flight_locked_out_of_view");
    h.press(KeyCode::Backquote);
    h.key_down(KeyCode::KeyW);
    *h.world_mut().resource_mut::<ViewMode>() = ViewMode::ThirdPerson;
    h.frames(20);
    shot(&mut h, "flight_third_person");
    h.resize(800, 600);
    h.frames(10);
    shot(&mut h, "flight_small_window");
}
