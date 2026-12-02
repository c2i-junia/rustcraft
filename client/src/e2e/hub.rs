//! Pictures of Le Brasier, the hub of the official network (the `lobby` pack), for a human to
//! look at.

use std::time::Instant;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::seed::GameFolder;
use super::shaders::looking;
use super::waiting_room::spawn_pack_server;
use crate::camera::{underwater_fog_system, CameraController};
use crate::player::PlayerBody;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// The hub from the spawn, from above, along a pier, at the frame of an islet, under the cliffs
/// of La Voie du Vertige, on the side of Givre, from under the islands and at the forge, at the
/// blue hour the lobby holds. Saved with `UI_SNAPSHOTS=1`, as `hub_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client --release e2e::hub -- --ignored"]
fn snapshot_the_hub() {
    let addr = spawn_pack_server("lobby");
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 12)")
        .with_servers(&[("Lobby", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Lobby");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    h.wait_for(&L::text("Games (/play <game>):"), SERVER);
    h.snapshot("hub_arrival");

    // Drawn once the chunks held did not change for three seconds
    let mut last = (usize::MAX, Instant::now());
    while last.1.elapsed().as_secs_f64() < 3. {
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
    h.frames(60);
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
    for mut node in nodes.iter_mut(world) {
        node.display = Display::None;
    }
    let mut bodies = world.query_filtered::<&mut Visibility, With<PlayerBody>>();
    for mut body in bodies.iter_mut(world) {
        *body = Visibility::Hidden;
    }
    h.hide_the_view_model();

    for (name, from, to) in [
        (
            "hub_spawn",
            Vec3::new(0.5, 66.6, 10.5),
            Vec3::new(0.5, 70., -10.),
        ),
        (
            "hub_above",
            Vec3::new(48., 104., 70.),
            Vec3::new(0., 58., 0.),
        ),
        (
            "hub_pier",
            Vec3::new(-14., 66.8, -23.),
            Vec3::new(-31., 68., -54.),
        ),
        (
            "hub_islet",
            Vec3::new(-48., 67., -30.5),
            Vec3::new(-60., 67.5, -30.5),
        ),
        (
            "hub_voie",
            Vec3::new(-25., 69., 16.),
            Vec3::new(-33., 57., -2.),
        ),
        (
            "hub_givre",
            Vec3::new(14., 72., 30.),
            Vec3::new(31., 66., 57.),
        ),
        (
            "hub_below",
            Vec3::new(10., 44., 78.),
            Vec3::new(0., 58., 0.),
        ),
        ("hub_forge", Vec3::new(9., 68., 9.), Vec3::new(0., 70., 0.)),
    ] {
        let world = h.world_mut();
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(from).with_rotation(looking(from, to));
        world.entity_mut(camera).insert(CameraController::default());
        world.run_system_once(underwater_fog_system).unwrap();
        world.entity_mut(camera).remove::<CameraController>();
        // the chunks newly in view are meshed
        h.frames(90);
        h.snapshot(name);
    }
}
