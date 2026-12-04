//! Pictures of Rail Rush, Trapline, The Descent and Bed Wars (`data/network/rail/`,
//! `data/network/trapline/`, `data/network/descent/`, `data/network/bedwars/`, built by
//! `just build-mods rail trapline descent bedwars`), each on a server of its pack off the network,
//! for a human to look at: the minecart at the start, a ride to the first fork and the circuit
//! from above; the corridor from the catwalk, traps fired at its plates, a runner's view and the
//! map from above;
//! the camp, the card, the first level, its guardian awake, its brazier and cairn, and the results
//! of a run lost; a base and its bed, the shop, the middle, an enemy bed broken and the map from
//! above.

use std::time::{Duration, Instant};

use bevy::input::mouse::MouseButtonInput;
use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};

use super::harness::{scaled, Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::{spawn_pack_server, spawn_pack_server_with_ops};
use crate::camera::CameraController;
use crate::mob::Mob;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::boss::ModBossBar;
use crate::ui::hud::round_hud::RoundHud;
use crate::ui::hud::round_intro::RoundIntro;
use crate::ui::menus::round_results::RoundResults;
use crate::world::ClientWorldMap;
use shared::world::MobKind;

/// Joins the server of `pack` and readies the round with a friend, who joins first when
/// `friend_first` (and so takes the first place of the round), and waits for the round's bar and
/// its `entries`.
fn play(pack: &str, friend_first: bool, entries: usize) -> (Harness, RawClient) {
    play_on(spawn_pack_server(pack), friend_first, entries)
}

/// `play` on the server at `addr`.
fn play_on(addr: std::net::SocketAddr, friend_first: bool, entries: usize) -> (Harness, RawClient) {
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
            .is_some_and(|hud| hud.entries.len() == entries)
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
        assert!(
            start.elapsed() < scaled(within),
            "got to x {x}: at {}",
            centre(h)
        );
        h.frames(1);
    }
    h.key_up(KeyCode::KeyW);
}

/// Turns the player's eyes toward `at`.
fn look_at(h: &mut Harness, at: Vec3) {
    let world = h.world_mut();
    let mut cameras = world.query::<(&GlobalTransform, &mut CameraController)>();
    let (transform, mut controller) = cameras.single_mut(world).unwrap();
    let way = at - transform.translation();
    let flat = Vec2::new(way.x, way.z).length();
    controller.angle_x = (-way.x).atan2(-way.z);
    controller.angle_y = (-way.y).atan2(flat);
    h.frames(10);
}

/// A click of the right button, which the world reads as a use of the block looked at.
fn right_click(h: &mut Harness) {
    click(h, MouseButton::Right, 3);
}

/// A press of `button`, held `held` frames, then its release.
fn click(h: &mut Harness, button: MouseButton, held: usize) {
    let window = h
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(h.world())
        .unwrap();
    for (state, held) in [(ButtonState::Pressed, held), (ButtonState::Released, 1)] {
        let input = MouseButtonInput {
            button,
            state,
            window,
        };
        h.world_mut().write_message(input);
        h.world_mut()
            .write_message(WindowEvent::MouseButtonInput(input));
        h.frames(held);
    }
}

/// The minecart held at the start of a duel, a ride to the first fork with its signal, past it,
/// and the first circuit from above. Saved with `UI_SNAPSHOTS=1`, as `rail_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_rail_rush() {
    // the player rides first, its friend watches from the stand
    let (mut h, _friend) = play("rail", false, 2);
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

/// The corridor from the catwalk as the player, the trapper, sees it with its deck; the flames
/// fired at a plate, flashing then burning; the pit opening; the corridor from the pen as a
/// runner sees it; the fork of the Frost; and the map from above.
/// Saved with `UI_SNAPSHOTS=1`, as `trapline_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_trapline() {
    // the friend runs first, the player traps from the catwalk
    let (mut h, _friend) = play("trapline", true, 3);
    h.wait_until("on the catwalk", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y > 70.)
    });
    settle(&mut h);
    h.snapshot("trapline_catwalk");
    // the go: the flames (the second trap of the hotbar) at the second plate
    h.frames(90);
    h.press(KeyCode::Digit2);
    look_at(&mut h, Vec3::new(16.0, 65.0, 0.5));
    right_click(&mut h);
    h.wait_until("the plate flashing", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(IVec3::new(14, 64, 0))
            .is_some_and(|b| b.id != shared::world::BlockId::from_name("chiseled_stone").unwrap())
    });
    h.snapshot("trapline_telegraph");
    h.wait_until("the flames", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(IVec3::new(15, 65, 0))
            .is_some()
    });
    h.frames(4);
    h.snapshot("trapline_flames");
    // the pit (the first) at the first plate, once the embers came back
    h.press(KeyCode::Digit1);
    look_at(&mut h, Vec3::new(8.0, 65.0, 0.5));
    h.frames(130);
    right_click(&mut h);
    h.wait_until("the pit open", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(IVec3::new(7, 64, 0))
            .is_none()
    });
    h.snapshot("trapline_pit");
    // a runner's eyes at the front of the pen (past the friend), the fork of the Frost, and the
    // whole from above
    overview(
        &mut h,
        Vec3::new(-0.7, 66.6, -0.6),
        Vec3::new(20., 65., 0.3),
    );
    h.snapshot("trapline_runner");
    overview(&mut h, Vec3::new(38., 72., -10.), Vec3::new(58., 64., 0.));
    h.snapshot("trapline_fork");
    overview(&mut h, Vec3::new(68., 120., -50.), Vec3::new(68., 64., 2.));
    h.snapshot("trapline_overview");
}

/// Alone in The Descent: the camp where the cordée waits, the card of the run, the first level
/// from its entry with the ember's bar, its guardian awake past the threshold, the brazier and
/// the cairn from above the hall, and the results of the run lost (a fall out of the world, the
/// last one standing). Saved with `UI_SNAPSHOTS=1`, as `descent_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_the_descent() {
    // the player an operator, to put itself where a picture needs it (`/tp`)
    let addr = spawn_pack_server_with_ops("descent", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_servers(&[("Descent", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Descent");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    h.wait_for(&L::text("[G] Ready"), SERVER);
    settle(&mut h);
    h.snapshot("descent_camp");

    // ready alone: the card, then the first level from its entry, the ember's bar at the top
    h.press(KeyCode::KeyG);
    h.wait_until("the card", SERVER, |w| {
        w.resource::<RoundIntro>().0.is_some()
    });
    h.frames(30);
    h.snapshot("descent_intro");
    h.wait_until("the run", Duration::from_secs(30), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    h.wait_until("the ember", SERVER, |w| {
        w.resource::<ModBossBar>()
            .0
            .as_ref()
            .is_some_and(|bar| bar.title.key == "descent.ember")
    });
    settle(&mut h);
    h.snapshot("descent_entry");

    // past the threshold: the Hollow King wakes, its bar in place of the ember's
    h.command("/tp 0.5 81 -5.5");
    h.wait_until("the guardian", SERVER, |w| {
        w.resource::<ModBossBar>()
            .0
            .as_ref()
            .is_some_and(|bar| bar.title.key == "descent.guardian.1")
    });
    h.frames(20);
    look_at(&mut h, Vec3::new(0.5, 82.0, -10.5));
    h.snapshot("descent_guardian");

    // the hall from above its entry: the brazier, the cairn, the relics, the threshold
    overview(
        &mut h,
        Vec3::new(-8.5, 86.5, 16.0),
        Vec3::new(3.0, 80.0, 0.0),
    );
    h.snapshot("descent_hall");

    // out of the world, the last one standing: the run is lost, its loot with it
    h.command("/tp 0.5 -400 0.5");
    h.wait_until("the results", Duration::from_secs(30), |w| {
        w.resource::<RoundResults>().0.is_some()
    });
    h.frames(60);
    h.snapshot("descent_results");
}

/// Where the mobs of `kind` are, as the client draws them.
fn mobs_of(w: &World, kind: MobKind) -> Vec<Vec3> {
    let Some(mut mobs) = w.try_query::<(&Mob, &Transform)>() else {
        return Vec::new();
    };
    mobs.iter(w)
        .filter(|(mob, _)| mob.kind == kind)
        .map(|(_, transform)| transform.translation)
        .collect()
}

/// A duel: the base of Braise as the round starts, its bed, the shop opened with a right click
/// on the shopkeeper, the middle, the bed of Givre broken, and the map from above. The player an
/// operator, to cross to the other base (`/tp`). Saved with `UI_SNAPSHOTS=1`, as `bedwars_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_bed_wars() {
    let addr = spawn_pack_server_with_ops("bedwars", &["Tester"]);
    let (mut h, _friend) = play_on(addr, false, 2);
    h.wait_until("at the base", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y < 70. && at.translation.x < -20.)
    });
    settle(&mut h);
    h.snapshot("bedwars_base");
    // the bed, behind the spawn
    look_at(&mut h, Vec3::new(-29.5, 65.3, 0.5));
    h.snapshot("bedwars_bed");
    // to the shopkeeper in his stall, then a right click on him
    let smith = |w: &World| {
        mobs_of(w, MobKind::Smith)
            .into_iter()
            .find(|at| at.x < 0.)
    };
    h.wait_until("the shopkeeper", SERVER, |w| smith(w).is_some());
    let shown = |w: &World| {
        w.resource::<crate::ui::menus::shop::ModShop>()
            .0
            .is_some()
    };
    for _ in 0..10 {
        if shown(h.world()) {
            break;
        }
        let at = smith(h.world()).unwrap();
        look_at(&mut h, at);
        let start = Instant::now();
        h.key_down(KeyCode::KeyW);
        while centre(&mut h).distance(at) > 2.8 && start.elapsed() < Duration::from_secs(3) {
            h.frames(1);
        }
        h.key_up(KeyCode::KeyW);
        let at = smith(h.world()).unwrap();
        look_at(&mut h, at);
        right_click(&mut h);
        h.frames(10);
    }
    h.wait_until("the shop", SERVER, shown);
    h.frames(10);
    h.snapshot("bedwars_shop");
    h.press(KeyCode::Escape);
    h.frames(10);
    // across to the base of Givre, its bed mined
    h.command("/tp 27.5 65 0.5");
    h.wait_until("at the base of Givre", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.x > 20.)
    });
    settle(&mut h);
    look_at(&mut h, Vec3::new(29.5, 65.3, 0.5));
    let bed = IVec3::new(29, 65, 0);
    // a sword breaks no block: the bare hand, from an empty slot
    h.press(KeyCode::Digit9);
    h.frames(5);
    h.button_down(MouseButton::Left);
    h.wait_until("the bed broken", SERVER, |w| {
        w.resource::<ClientWorldMap>().blocks.get_block(bed).is_none()
    });
    h.button_up(MouseButton::Left);
    h.frames(20);
    h.snapshot("bedwars_bed_broken");
    // the middle and its crystals, then the map from above
    overview(&mut h, Vec3::new(-8., 72., -12.), Vec3::new(0.5, 64.5, 0.5));
    h.snapshot("bedwars_mid");
    overview(&mut h, Vec3::new(40., 110., 50.), Vec3::new(0., 62., 0.));
    h.snapshot("bedwars_overview");
}
