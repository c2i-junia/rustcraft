//! The camera of a round of a mini-game away from the player's eyes, on servers of the official
//! network's packs off the network (built by `just build-mods`). On The Cage, out of a melee of
//! three, the player follows the two still in play, then flies free, then looks through its own
//! eyes again, its body still in the gallery all along. On Collapse, the camera turns about the
//! arena while the intro card shows, then about the winner before the results, which wait for
//! it, until the jump key skips it. In a world of its own, a replay turns about the ghosts it
//! plays, the players' bodies hidden meanwhile.

use std::time::Duration;

use bevy::prelude::*;
use shared::players::Player;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::{spawn_floor_server, spawn_pack_server_with_ops};
use crate::camera::shot::{Shot, ShotSent};
use crate::camera::staging::{CameraAway, Spectating, SpectatorCamera, WatchMode, FOLLOW_DISTANCE};
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::round_hud::RoundHud;
use crate::ui::hud::UIMode;
use crate::ui::menus::round_results::RoundResults;
use shared::messages::{CameraShotView, CameraSubjectView, GhostFrame, GhostView, LangText};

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

/// Whether a shot of the camera plays.
fn shot_plays(world: &World) -> bool {
    world.resource::<Shot>().plays()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_camera_turns_about_the_arena_in_the_intro_and_about_the_winner_before_the_results() {
    let addr = spawn_floor_server();
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Floor", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Floor");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    friend.run_command("/start", SERVER);

    // the intro: half a turn about the arena, in bands, the body in the waiting box
    h.wait_until("the flyover", SERVER, shot_plays);
    let view = h.world().resource::<Shot>().view.clone().unwrap();
    assert!(
        matches!(view.subject, CameraSubjectView::Orbit { .. }),
        "{view:?}"
    );
    assert_eq!(view.seconds, 5.0);
    h.frames(30);
    let away = camera(&mut h).distance(centre(&mut h));
    assert!(away > 10.0, "the camera is {away} from the body");
    assert!(h.world().resource::<CameraAway>().0);
    assert!(h.is_visible(&L::text("Space: skip")));
    h.snapshot("shot_intro");

    // the round: the eyes back
    h.wait_until("the round", SERVER, |w| {
        w.resource::<RoundHud>().0.is_some()
    });
    h.wait_until("the flyover over", SERVER, |w| !shot_plays(w));
    h.frames(30);
    let eyes = camera(&mut h).distance(centre(&mut h));
    assert!(eyes < 1.0, "the camera is {eyes} from the body");
    assert!(!h.is_visible(&L::text("Space: skip")));

    // the friend leaves: the camera turns about the winner, the results wait for it
    friend.leave();
    h.wait_until("the turn about the winner", SERVER, shot_plays);
    let view = h.world().resource::<Shot>().view.clone().unwrap();
    assert!(
        matches!(&view.subject, CameraSubjectView::Players(ids) if ids.len() == 1),
        "{view:?}"
    );
    h.wait_until("the results", SERVER, |w| {
        w.resource::<RoundResults>().0.is_some()
    });
    h.wait_for(&L::text("Winner: Tester"), SERVER);
    h.frames(20);
    assert!(shot_plays(h.world()), "the shot lasts 3 seconds");
    assert!(
        !h.is_visible(&L::text("[L] Back to lobby")),
        "the results wait"
    );
    assert!(*h.world().resource::<UIMode>() != UIMode::Opened);
    let near = camera(&mut h).distance(centre(&mut h));
    assert!(
        near > 2.0 && near < 8.0,
        "the camera is {near} from the winner"
    );
    h.snapshot("shot_winner");

    // the jump key skips it: the results at once
    h.press(KeyCode::Space);
    h.wait_until("the cursor free", SERVER, |w| {
        *w.resource::<UIMode>() == UIMode::Opened
    });
    assert!(h.is_visible(&L::text("[L] Back to lobby")));
    assert!(!shot_plays(h.world()));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_replay_turns_about_its_ghosts_the_bodies_of_the_players_hidden() {
    use super::game::enter_world;
    use super::harness::SCREEN;
    use crate::player::ghost::GhostUpdate;
    use crate::player::PlayerBody;

    let mut h = enter_world(GameFolder::new().with_world("Replay"), "Replay");
    h.wait_until("the player on the ground", SERVER, |w| {
        let mut players = w
            .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
            .unwrap();
        players.single(w).is_ok_and(|player| player.on_ground)
    });
    let bodies = |h: &mut Harness| -> Vec<Visibility> {
        let w = h.world_mut();
        let mut bodies = w.query_filtered::<&Visibility, With<PlayerBody>>();
        bodies.iter(w).copied().collect()
    };
    assert!(!bodies(&mut h).is_empty(), "the player's body");

    // A ghost five blocks away, played back, and the replay of it
    let at = centre(&mut h) + Vec3::new(5.0, 0.0, 0.0);
    let w = h.world_mut();
    w.write_message(GhostUpdate::Start(GhostView {
        id: 7,
        name: "Alice".into(),
        color: 0xFF6A1A,
        ..default()
    }));
    h.frames(2);
    h.world_mut()
        .write_message(GhostUpdate::Frames(vec![GhostFrame {
            id: 7,
            position: at - Vec3::Y * 0.9,
            yaw: 0.0,
            pitch: 0.0,
            pose: GhostFrame::ON_GROUND,
        }]));
    h.frames(5);
    h.world_mut().insert_resource(ShotSent(Some(CameraShotView {
        subject: CameraSubjectView::Ghosts(vec![7]),
        seconds: 6.0,
        caption: LangText {
            key: "minigame.shot.replay".into(),
            args: Vec::new(),
        },
    })));
    h.wait_until("the replay", SCREEN, shot_plays);
    h.wait_for(&L::text("The decisive moment, slowed down"), SCREEN);
    h.frames(30);
    assert!(h.world().resource::<CameraAway>().0);
    let far = camera(&mut h).distance(at);
    assert!(
        (2.0..8.0).contains(&far),
        "the camera is {far} from the ghost"
    );
    assert!(
        bodies(&mut h).iter().all(|v| *v == Visibility::Hidden),
        "the bodies hidden"
    );
    h.snapshot("replay");

    // Over: the bodies and the eyes come back
    h.world_mut().insert_resource(ShotSent(None));
    h.wait_until("the replay over", SCREEN, |w| !shot_plays(w));
    h.frames(30);
    assert!(
        bodies(&mut h).iter().all(|v| *v == Visibility::Inherited),
        "the bodies shown again"
    );
    let eyes = camera(&mut h).distance(centre(&mut h));
    assert!(eyes < 1.0, "the camera is {eyes} from the body");
}
