//! Pictures of The Pass and The Cage (`data/network/pass/`, `data/network/arena/`, built by
//! `just build-mods pass arena`), each on a server of its pack off the network with a friend, for
//! a human to look at: the start of a point and a goal of The Pass, the choice of the kits and the
//! fight of The Cage, and each map from above.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use shared::players::Player;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server_with_ops;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::round_hud::RoundHud;
use crate::world::ClientWorldMap;

/// Joins the server of the pack `pack` with a friend, both ready, and waits for the round's bar
/// with `entries` scores, the friend still there.
fn play(pack: &str, entries: usize) -> (Harness, RawClient) {
    // the player an operator, to put itself where a picture needs it (`/tp`)
    let addr = spawn_pack_server_with_ops(pack, &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Duel", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Duel");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    h.wait_until("the round", Duration::from_secs(30), |w| {
        w.resource::<RoundHud>()
            .0
            .as_ref()
            .is_some_and(|hud| hud.entries.len() == entries)
    });
    (h, friend)
}

/// The local player.
fn player(h: &mut Harness) -> Entity {
    let world = h.world_mut();
    world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap()
}

fn centre(h: &mut Harness) -> Vec3 {
    let player = player(h);
    h.world().get::<Transform>(player).unwrap().translation
}

/// Puts the local player's feet at `at` (`/tp`).
fn put(h: &mut Harness, at: Vec3) {
    h.command(&format!("/tp {} {} {}", at.x, at.y, at.z));
    h.wait_until("the player there", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|player| player.position.distance(at) < 2.5)
    });
}

/// Lets the frames run until the chunks held did not change for two seconds.
fn settle(h: &mut Harness) {
    let mut last = (usize::MAX, Instant::now());
    while last.1.elapsed().as_secs_f64() < 2. {
        h.frames(1);
        let held = h
            .world()
            .resource::<ClientWorldMap>()
            .blocks
            .chunk_positions()
            .count();
        if held != last.0 {
            last = (held, Instant::now());
        }
    }
}

/// The camera, taken from the player, looking from `from` at `at`.
fn overview(h: &mut Harness, from: Vec3, at: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    *world.get_mut::<Transform>(camera).unwrap() =
        Transform::from_translation(from).looking_at(at, Vec3::Y);
    settle(h);
}

/// A point of The Pass from the player's base, a goal and its title over the replay, and the
/// map from above. Saved with `UI_SNAPSHOTS=1`, as `pass_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::duels -- --ignored"]
fn snapshot_the_pass() {
    let (mut h, _friend) = play("pass", 2);
    // the point starts once the pens let the players go
    h.wait_until("the start", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y < 67.)
    });
    settle(&mut h);
    h.snapshot("pass_start");

    // a drop into the other side's goal
    let west = centre(&mut h).x < 0.;
    let goal = if west { 19.5 } else { -18.5 };
    // the goal sends the player to its pen at once: no waiting for it there
    h.command(&format!("/tp {goal} 63 0.5"));
    h.wait_for(&L::text("GOAL!"), SERVER);
    h.frames(10);
    h.snapshot("pass_goal");
    h.frames(40);
    h.snapshot("pass_replay");

    overview(&mut h, Vec3::new(0.5, 96., 34.), Vec3::new(0.5, 64., 0.5));
    h.snapshot("pass_overview");
}

/// The choice of the kits of The Cage on the pedestals, the fight with its bar of knock back,
/// the centre held, and the map from above. Saved with `UI_SNAPSHOTS=1`, as `cage_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::duels -- --ignored"]
fn snapshot_the_cage() {
    // Braise and Givre, and both players
    let (mut h, _friend) = play("arena", 4);
    // the choice, 6 s: on the ember's pedestal at once, turned toward the centre
    let west = centre(&mut h).x < 0.;
    let toward = if west { -1. } else { 1. };
    put(&mut h, Vec3::new(8. * toward + 0.5, 65., 2.5));
    {
        let world = h.world_mut();
        let mut cameras = world.query::<&mut CameraController>();
        for mut camera in cameras.iter_mut(world) {
            camera.angle_y = 0.35;
        }
    }
    h.frames(20);
    h.snapshot("cage_choose");

    // the fight, then the centre held
    h.wait_for(&L::text("Go!"), Duration::from_secs(15));
    h.frames(10);
    h.snapshot("cage_fight");
    put(&mut h, Vec3::new(0.5, 65., 0.5));
    h.frames(90);
    h.snapshot("cage_capture");

    overview(&mut h, Vec3::new(0.5, 84., 22.), Vec3::new(0.5, 64., 0.5));
    h.snapshot("cage_overview");
}
