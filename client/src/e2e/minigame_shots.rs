//! Pictures of Rail Rush (`data/network/rail/`, built by `just build-mods rail`), on a server of
//! its pack off the network with a friend, for a human to look at: the minecart at the start, a
//! ride to the first fork and the circuit from above.

use std::time::{Duration, Instant};

use bevy::prelude::*;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::round_hud::RoundHud;
use crate::world::ClientWorldMap;

/// Joins the server of `pack` and readies the round with a friend, who joins first when
/// `friend_first` (and so takes the first place of the round), and waits for the round's bar.
fn play(pack: &str, friend_first: bool) -> (Harness, RawClient) {
    let addr = spawn_pack_server(pack);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_servers(&[("Game", &format!("127.0.0.1:{}", addr.port()))]);
    let friend = friend_first.then(|| {
        let friend = RawClient::join(addr, 77, Some("Friend"));
        friend.wait_ready(SERVER);
        friend
    });
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Game");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    let friend = friend.unwrap_or_else(|| {
        let friend = RawClient::join(addr, 77, Some("Friend"));
        friend.wait_ready(SERVER);
        friend
    });
    friend.run_command("/start", SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    h.wait_until("the round", Duration::from_secs(30), |w| {
        w.resource::<RoundHud>()
            .0
            .as_ref()
            .is_some_and(|hud| hud.entries.len() == 2)
    });
    (h, friend)
}

/// The local player's position.
fn centre(h: &mut Harness) -> Vec3 {
    let world = h.world_mut();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world.get::<Transform>(player).unwrap().translation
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

/// The camera, once taken from the player.
#[derive(Component)]
struct Overview;

/// The camera, taken from the player, looking from `from` at `at`.
fn overview(h: &mut Harness, from: Vec3, at: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, Or<(With<CameraController>, With<Overview>)>>()
        .single(world)
        .unwrap();
    world
        .entity_mut(camera)
        .remove::<CameraController>()
        .insert(Overview);
    *world.get_mut::<Transform>(camera).unwrap() =
        Transform::from_translation(from).looking_at(at, Vec3::Y);
    settle(h);
}

/// Holds the forward key until the player's x passes `x`.
fn forward_until(h: &mut Harness, x: f32, within: Duration) {
    h.key_down(KeyCode::KeyW);
    let start = Instant::now();
    while centre(h).x < x {
        assert!(start.elapsed() < within, "got to x {x}: at {}", centre(h));
        h.frames(1);
    }
    h.key_up(KeyCode::KeyW);
}

/// The minecart held at the start of a duel, a ride to the first fork with its signal, past it,
/// and the first circuit from above. Saved with `UI_SNAPSHOTS=1`, as `rail_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_rail_rush() {
    // the player rides first, its friend watches from the stand
    let (mut h, _friend) = play("rail", false);
    h.wait_until("on the minecart", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y < 67. && at.translation.x > -1.)
    });
    settle(&mut h);
    h.snapshot("rail_start");
    // the go, then forward: the boosters speed it to the first fork
    h.frames(80);
    forward_until(&mut h, 5.5, Duration::from_secs(20));
    h.snapshot("rail_fork");
    forward_until(&mut h, 24.0, Duration::from_secs(30));
    h.snapshot("rail_ride");
    overview(&mut h, Vec3::new(34., 98., 38.), Vec3::new(34., 64., 0.));
    h.snapshot("rail_overview");
}
