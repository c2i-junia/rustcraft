//! The camera of a round of a mini-game away from the player's eyes, on a server of The Cage
//! (`data/network/arena/`, built by `just build-mods arena`) off the network: out of a melee of
//! three, the player follows the two still in play, then flies free, then looks through its own
//! eyes again, its body still in the gallery all along.

use std::time::Duration;

use bevy::prelude::*;
use shared::players::Player;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server_with_ops;
use crate::camera::staging::{Spectating, SpectatorCamera, WatchMode, FOLLOW_DISTANCE};
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;

/// The local player's centre.
fn centre(h: &mut Harness) -> Vec3 {
    let world = h.world_mut();
    let mut players = world.query_filtered::<&Transform, With<CurrentPlayerMarker>>();
    players.single(world).unwrap().translation
}

/// Where the camera is drawn from.
fn camera(h: &mut Harness) -> Vec3 {
    let world = h.world_mut();
    let mut cameras = world.query_filtered::<&GlobalTransform, With<CameraController>>();
    cameras.single(world).unwrap().translation()
}

/// The centre of the other player `id`.
fn other(h: &mut Harness, id: u64) -> Vec3 {
    let world = h.world_mut();
    let mut players = world.query_filtered::<(&Player, &Transform), Without<CurrentPlayerMarker>>();
    players
        .iter(world)
        .find(|(player, _)| player.id == id)
        .map(|(_, at)| at.translation)
        .unwrap_or_else(|| panic!("no player {id} in the world"))
}

fn mode(h: &Harness) -> WatchMode {
    h.world().resource::<SpectatorCamera>().mode
}

/// A click of `button` in the game, the cursor held.
fn click(h: &mut Harness, button: MouseButton) {
    h.button_down(button);
    h.frames(2);
    h.button_up(button);
    h.frames(2);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn out_of_the_round_the_player_follows_those_in_play_or_flies_free() {
    // the player an operator, to fall out of the cage (`/tp`)
    let addr = spawn_pack_server_with_ops("arena", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Cage", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Cage");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    let friends: Vec<RawClient> = [(77, "Friend"), (78, "Mate")]
        .into_iter()
        .map(|(id, name)| {
            let friend = RawClient::join(addr, id, Some(name));
            friend.wait_ready(SERVER);
            friend.run_command("/start", SERVER);
            friend
        })
        .collect();
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    // the kits chosen, the fight
    h.wait_for(&L::text("Go!"), Duration::from_secs(40));
    assert_eq!(h.world().resource::<Spectating>().0, None, "in play");

    // under the cage: out, in the gallery, the camera follows the first of the two in play
    h.command("/tp 3.5 50 0.5");
    h.wait_until("the players to follow", SERVER, |w| {
        w.resource::<Spectating>()
            .0
            .as_ref()
            .is_some_and(|players| players.len() == 2)
    });
    let players = h.world().resource::<Spectating>().0.clone().unwrap();
    let names: Vec<&str> = players.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Friend", "Mate"]);
    h.wait_until("the camera on the friend", SERVER, |w| {
        w.resource::<SpectatorCamera>().mode == WatchMode::Follow(77)
    });
    h.frames(40);
    let body = centre(&mut h);
    let near = camera(&mut h).distance(other(&mut h, 77));
    assert!(near < FOLLOW_DISTANCE + 1.5, "{near} from the friend");
    assert!(h.is_visible(&L::text("Watching Friend")));
    h.snapshot("spectate_follow");

    // a left click: the next player
    click(&mut h, MouseButton::Left);
    assert_eq!(mode(&h), WatchMode::Follow(78));
    h.frames(40);
    let near = camera(&mut h).distance(other(&mut h, 78));
    assert!(near < FOLLOW_DISTANCE + 1.5, "{near} from the mate");
    h.wait_for(&L::text("Watching Mate"), SERVER);

    // then the free camera, which the movement keys fly while the body stands still
    click(&mut h, MouseButton::Left);
    assert!(matches!(mode(&h), WatchMode::Free(_)), "{:?}", mode(&h));
    h.wait_for(&L::text("Free camera"), SERVER);
    // turned toward the cage, north of the gallery
    {
        let world = h.world_mut();
        let mut cameras = world.query::<&mut CameraController>();
        for mut camera in cameras.iter_mut(world) {
            (camera.angle_x, camera.angle_y) = (0.0, 0.45);
        }
    }
    h.frames(2);
    let from = camera(&mut h);
    h.key_down(KeyCode::KeyW);
    h.frames(30);
    h.key_up(KeyCode::KeyW);
    h.frames(2);
    let flown = camera(&mut h).distance(from);
    assert!(flown > 1.0, "the camera flew {flown}");
    let moved = centre(&mut h).distance(body);
    assert!(moved < 0.2, "the body moved {moved}");
    h.snapshot("spectate_free");

    // a right click goes back, two more forward give the eyes back
    click(&mut h, MouseButton::Right);
    assert_eq!(mode(&h), WatchMode::Follow(78));
    click(&mut h, MouseButton::Left);
    click(&mut h, MouseButton::Left);
    assert_eq!(mode(&h), WatchMode::Own);
    h.wait_for(&L::text("Your own eyes"), SERVER);
    h.frames(2);
    let eyes = camera(&mut h).distance(centre(&mut h));
    assert!(eyes < 1.0, "the camera is {eyes} from the body");
    drop(friends);
}
