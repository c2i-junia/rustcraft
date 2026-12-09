//! Pictures of The Descent, Bed Wars and Skyblock (`data/network/descent/`,
//! `data/network/bedwars/`, `data/network/skyblock/`, built by `just build-mods descent bedwars
//! skyblock`), each on a server of its pack off the network, for a human to look at: the camp, the
//! card, the first level, its guardian awake, its brazier and cairn, and the results of a run lost;
//! a base and its bed, the shop, the middle, an enemy bed broken and the map from above; a home
//! island, its generator, its merchant's shop, Le Comptoir and the ring of islands.

use std::time::{Duration, Instant};

use bevy::input::mouse::MouseButtonInput;
use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::{no_bots, spawn_pack_server_with_ops};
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

/// Joins the server at `addr` and readies the round with a friend, who joins first when
/// `friend_first` (and so takes the first place of the round), and waits for the round's bar and
/// its `entries`.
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
    h.wait_for_game_state(GameState::Game, SERVER);
    no_bots(&mut h);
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
    h.wait_for_game_state(GameState::Game, SERVER);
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
    let smith = |w: &World| mobs_of(w, MobKind::Smith).into_iter().find(|at| at.x < 0.);
    h.wait_until("the shopkeeper", SERVER, |w| smith(w).is_some());
    let shown = |w: &World| w.resource::<crate::ui::menus::shop::ModShop>().0.is_some();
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
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(bed)
            .is_none()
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

/// The cell `(a, b)` of the frame of the Skyblock island centred on `(52 * side, 0)` (`common`'s
/// `Island::at`: `a` out from the middle, `b` to its side), at the height `y`.
fn skyblock_cell(side: f32, a: f32, b: f32, y: f32) -> Vec3 {
    Vec3::new(52.0 * side + side * a + 0.5, y, side * b + 0.5)
}

/// Skyblock, with bots on the islands nobody holds: Le Comptoir where the players wait, then a
/// home island from its spawn as the round goes (the top bar and the side panel), its generator,
/// the merchant's shop and each of its tabs, the island from above its tree and from its
/// generator's side, Le Comptoir from its deck and the ring from above. Saved with
/// `UI_SNAPSHOTS=1`, as `skyblock_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_skyblock() {
    let addr = spawn_pack_server_with_ops("skyblock", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 10)")
        .with_servers(&[("Skyblock", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Skyblock");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    settle(&mut h);
    h.snapshot("skyblock_waiting");

    // a friend, then the round: the bots take the other islands
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    h.press(KeyCode::KeyG);
    // the card over the turn of the camera about the ring
    h.wait_until("the card", Duration::from_secs(30), |w| {
        w.resource::<RoundIntro>().0.is_some()
    });
    h.frames(60);
    h.snapshot("skyblock_intro");
    h.wait_until("the round", Duration::from_secs(60), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    // on a home island, on the axis x: its side of the middle
    h.wait_until("at home", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.x.abs() > 40.)
    });
    let side = centre(&mut h).x.signum();
    settle(&mut h);
    h.frames(60);
    h.snapshot("skyblock_home");

    // the generator, then the merchant in his stall
    look_at(&mut h, skyblock_cell(side, -3., 3., 65.5));
    h.snapshot("skyblock_generator");
    let merchant = move |w: &World| {
        mobs_of(w, MobKind::Farmer)
            .into_iter()
            .find(|at| at.x.signum() == side && at.x.abs() > 40. && at.z.abs() < 8.)
    };
    h.wait_until("the merchant", SERVER, |w| merchant(w).is_some());
    // his head, just over his counter
    let at = merchant(h.world()).unwrap();
    look_at(&mut h, at + Vec3::Y);
    h.snapshot("skyblock_stall");
    let shown = |w: &World| w.resource::<crate::ui::menus::shop::ModShop>().0.is_some();
    // a few heights of his head, from his chin up
    for i in 0..12 {
        if shown(h.world()) {
            break;
        }
        let head = Vec3::Y * [1.0, 0.8, 1.2][i % 3];
        let at = merchant(h.world()).unwrap();
        look_at(&mut h, at + head);
        let start = Instant::now();
        h.key_down(KeyCode::KeyW);
        while centre(&mut h).distance(at) > 2.8 && start.elapsed() < Duration::from_secs(3) {
            h.frames(1);
        }
        h.key_up(KeyCode::KeyW);
        let at = merchant(h.world()).unwrap();
        look_at(&mut h, at + head);
        right_click(&mut h);
        h.frames(10);
    }
    h.wait_until("the shop", SERVER, shown);
    h.frames(20);
    h.snapshot("skyblock_shop_challenges");
    // the next tabs, by the key of the tabs (the hint of the footer reads "Buy" too)
    for name in [
        "skyblock_shop_sell",
        "skyblock_shop_buy",
        "skyblock_shop_upgrades",
        "skyblock_shop_showcase",
    ] {
        h.press(KeyCode::ArrowRight);
        h.frames(20);
        h.snapshot(name);
    }
    h.press(KeyCode::Escape);
    h.frames(10);

    // the island from beyond its tree, from its generator's side, Le Comptoir, the ring, with no
    // pickaxe in the view
    h.hide_the_view_model();
    overview(
        &mut h,
        skyblock_cell(side, 13., -11., 75.),
        skyblock_cell(side, 0., 0., 64.),
    );
    h.snapshot("skyblock_island");
    overview(
        &mut h,
        skyblock_cell(side, -9., 12., 70.),
        skyblock_cell(side, -1., 0., 64.),
    );
    h.snapshot("skyblock_island_generator_side");
    overview(&mut h, Vec3::new(9., 70., 11.), Vec3::new(0.5, 64., 0.5));
    h.snapshot("skyblock_comptoir");
    overview(&mut h, Vec3::new(0.5, 130., 45.), Vec3::new(0.5, 58., 0.5));
    h.snapshot("skyblock_ring");
    overview(&mut h, Vec3::new(30., 50., 40.), Vec3::new(0., 62., 0.));
    h.snapshot("skyblock_below");
}
