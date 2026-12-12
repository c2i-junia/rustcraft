//! The camera of a round of a mini-game away from the player's eyes, on servers of the official
//! network's packs off the network (built by `just build-mods`). On The Cage, out of a melee of
//! three, the player follows the two still in play, then flies free, then looks through its own
//! eyes again, its body still in the gallery all along. On Collapse, the camera turns about the
//! arena while the intro card shows, then plays the replay of the end, the player drawn as
//! itself, then turns about the winner before the results, which wait for it, until the jump
//! key skips it. In a world of its own, a replay turns about the players it plays, drawn whole
//! with their sword and armour, striking and flashing red when hurt, the players' bodies hidden
//! meanwhile.

use web_time::Duration;

use bevy::prelude::*;
use shared::players::Player;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::{
    no_bots, spawn_floor_server_with_clock, spawn_pack_server_with_ops, step_until,
};
use crate::camera::shot::{Shot, ShotSent};
use crate::camera::staging::{CameraAway, Spectating, SpectatorCamera, WatchMode, FOLLOW_DISTANCE};
use crate::camera::CameraController;
use crate::input::data::GameAction;
use crate::player::CurrentPlayerMarker;
use crate::replay::tape::DOUBLE;
use crate::replay::Replays;
use crate::state::{GameState, KeyMap};
use crate::ui::hud::round_hud::RoundHud;
use crate::ui::hud::UIMode;
use crate::ui::menus::round_results::{RoundResults, RoundResultsRoot};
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
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Cage");
    h.wait_for_game_state(GameState::Game, SERVER);
    no_bots(&mut h);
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
    // The shots of the camera and the round run on the clock of the server, which a client
    // drawing slowly on a loaded machine falls behind: from the start of the round, the clock is
    // held, and let through a tick at a time until the client shows what is looked at
    let (addr, clock) = spawn_floor_server_with_clock();
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Floor", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Floor");
    h.wait_for_game_state(GameState::Game, SERVER);
    no_bots(&mut h);
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    friend.run_command("/start", SERVER);
    clock.hold();
    // the frames looked at between the steps on a clock of 16 ms a frame, however slowly they are
    // drawn: on the clock of the machine, a loaded client could play a shot to its end meanwhile
    h.world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(16),
        ));

    // the intro: half a turn about the arena, in bands, the body in the waiting box
    step_until(&mut h, &clock, "the flyover", shot_plays);
    let view = h.world().resource::<Shot>().view.clone().unwrap();
    assert!(
        matches!(view.subject, CameraSubjectView::Orbit { .. }),
        "{view:?}"
    );
    assert_eq!(view.seconds, 5.0);
    // the camera flies out and the hint shows, looked at while the shot plays
    loop {
        let away = camera(&mut h).distance(centre(&mut h));
        if away > 10.0 && h.is_visible(&L::text("Space: skip")) {
            break;
        }
        assert!(
            shot_plays(h.world()),
            "the flyover is over, the camera {away} from the body"
        );
        h.frames(1);
    }
    assert!(h.world().resource::<CameraAway>().0);
    h.snapshot("shot_intro");

    // the round: the eyes back. Still held: free, the floor would crumble under the player, who
    // could fall out and lose before the friend leaves
    step_until(&mut h, &clock, "the round", |w| {
        w.resource::<RoundHud>().0.is_some()
    });
    h.wait_until("the flyover over", SERVER, |w| !shot_plays(w));
    h.frames(30);
    let eyes = camera(&mut h).distance(centre(&mut h));
    assert!(eyes < 1.0, "the camera is {eyes} from the body");
    assert!(!h.is_visible(&L::text("Space: skip")));

    // a second of the round, a moment for the replay to play again (a round over at its first
    // tick has none)
    let left = std::cell::Cell::new(shared::REALTIME_TICKS_PER_SECOND);
    step_until(&mut h, &clock, "a second of the round", |_| {
        left.set(left.get().saturating_sub(1));
        left.get() == 0
    });
    // the friend leaves: the end plays again on this client, from what it received, the player
    // drawn as itself
    friend.leave();
    step_until(&mut h, &clock, "the replay", |w| {
        w.resource::<Replays>().plays()
    });
    h.wait_until("the player's double", SERVER, |w| {
        let mut players = w.try_query::<&Player>().unwrap();
        players.iter(w).any(|player| player.id == DOUBLE)
    });
    h.frames(30);
    h.snapshot("shot_replay");
    // the player saw enough: the rest of the replay is skipped
    let seen = h.world().resource::<KeyMap>().map[&GameAction::ToggleReady][0];
    h.press(seen);
    // then the camera turns about the winner, the results wait for it
    step_until(&mut h, &clock, "the turn about the winner", |w| {
        w.resource::<Shot>()
            .view
            .as_ref()
            .is_some_and(|view| matches!(view.subject, CameraSubjectView::Players(_)))
    });
    let view = h.world().resource::<Shot>().view.clone().unwrap();
    assert!(
        matches!(&view.subject, CameraSubjectView::Players(ids) if ids.len() == 1),
        "{view:?}"
    );
    assert_eq!(view.seconds, 3.0);
    // The clock of the client all but stopped too, 1 ms a frame, so that its 3 s of the shot
    // last: the shot now plays on until the jump key skips it
    h.world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(1),
        ));
    h.wait_until("the results", SERVER, |w| {
        w.resource::<RoundResults>().0.is_some()
    });
    h.wait_for(&L::text("Winner: Tester"), SERVER);
    h.frames(20);
    assert!(shot_plays(h.world()), "the shot plays on");
    // the button of the results, not the one of the waiting room, which the server may have sent
    // again meanwhile
    let back = || L::text("[L] Back to lobby").within(L::marker::<RoundResultsRoot>());
    assert!(!h.is_visible(&back()), "the results wait");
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
    assert!(h.is_visible(&back()));
    assert!(!shot_plays(h.world()));
    clock.release();
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_replay_turns_about_the_players_it_plays_drawn_whole_their_bodies_hidden() {
    use super::game::enter_world;
    use super::harness::SCREEN;
    use crate::player::ghost::{Ghost, GhostUpdate, ReplayFlash};
    use crate::player::hand::{HeldItemMesh, ItemHolder};
    use crate::player::model::PlayerAnimation;
    use crate::player::PlayerBody;
    use shared::messages::{GhostGear, GhostStyle};
    use shared::players::Held;
    use shared::world::ItemId;

    use crate::world::ClientWorldMap;
    use shared::constants::NOON_IN_DAY;
    use shared::world::{BlockData, BlockDirection, BlockId};

    // by day, to be seen
    let folder = GameFolder::new().with_played_world("Replay", NOON_IN_DAY, Duration::ZERO);
    let mut h = enter_world(folder, "Replay");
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

    // A player five blocks away, played back as a replay: a sword in hand, a shield in the other,
    // in iron armour, striking
    let at = centre(&mut h) + Vec3::new(5.0, 0.0, 0.0);
    // on a floor of stone, the grass about it cleared, for the pictures
    let feet = (at - Vec3::Y * 0.85).floor().as_ivec3();
    {
        let mut world = h.world_mut().resource_mut::<ClientWorldMap>();
        for x in -4..=4 {
            for z in -4..=4 {
                let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
                world.blocks.set_block(feet + IVec3::new(x, -1, z), stone);
                for y in 0..3 {
                    world.blocks.remove_block(feet + IVec3::new(x, y, z));
                }
            }
        }
    }
    let w = h.world_mut();
    w.write_message(GhostUpdate::Start(GhostView {
        id: 7,
        name: "Alice".into(),
        color: 0xFF6A1A,
        style: GhostStyle::Replay,
        ..default()
    }));
    h.frames(2);
    let held = |item| {
        Some(Held {
            item,
            enchanted: false,
        })
    };
    let mut gear = GhostGear {
        held: held(ItemId::IronSword),
        off_hand: held(ItemId::Shield),
        ..default()
    };
    gear.worn.0 = [
        Some(ItemId::IronHelmet),
        Some(ItemId::IronChestplate),
        Some(ItemId::IronLeggings),
        Some(ItemId::IronBoots),
    ];
    let frame = GhostFrame {
        id: 7,
        // the centre of the body, as a player's position
        position: at,
        // facing the camera's side, a little turned
        yaw: 1.2,
        pitch: 0.0,
        pose: GhostFrame::ON_GROUND,
        acts: GhostFrame::SWINGING,
        gear: Some(gear),
    };
    h.world_mut()
        .write_message(GhostUpdate::Frames(vec![frame]));
    h.frames(5);
    // the 6 s of the shot on a clock of 100 ms a frame, so that the frames it is looked at in
    // stay within it however slowly they are drawn
    h.world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(100),
        ));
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
    // whole: the sword and the shield drawn in its hands, its arm striking
    let w = h.world_mut();
    let holders = w
        .query::<(&ItemHolder, &Children)>()
        .iter(w)
        .filter(|(holder, _)| holder.wanted.is_some())
        .count();
    assert_eq!(holders, 2, "a sword and a shield");
    let drawn = w.query::<&HeldItemMesh>().iter(w).count();
    assert!(drawn >= 2, "drawn in its hands: {drawn}");
    let mut replays = w.query_filtered::<&PlayerAnimation, With<Ghost>>();
    assert!(replays.single(w).unwrap().swing.is_some(), "striking");
    h.snapshot("replay");
    // hurt: it flashes red, for 0.3 s of a clock that lavapipe's slow frames do not run past
    let step = Duration::from_millis(16);
    h.world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(step));
    h.world_mut()
        .write_message(GhostUpdate::Frames(vec![GhostFrame {
            acts: GhostFrame::HURT,
            gear: None,
            ..frame
        }]));
    h.frames(3);
    let w = h.world_mut();
    let mut flashes = w.query::<&ReplayFlash>();
    assert!(flashes.single(w).unwrap().seconds.is_some(), "hurt");
    h.snapshot("replay_hurt");
    h.world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::Automatic);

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
