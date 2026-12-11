//! The vehicles in a game (`crate::vehicles`, `docs/rfcs/vehicles.md`): a vehicle launched
//! with `/vehicle spawn` is told to the client, meshed and drawn; a player dropped on its deck
//! boards it on both sides, and stays aboard without its prediction being corrected away; the
//! driver of one with a battery reads its charge.

use accesskit::Role;
use bevy::prelude::*;
use shared::players::{game_mode::GameMode, Player};
use shared::vehicles::flight::Way;
use shared::vehicles::{Controls, VehicleId};
use shared::world::BlockId;

use super::game::enter_world;
use super::harness::{Harness, SERVER};
use super::locator::Locator as L;
use super::mobs::{look_at, right_click};
use super::seed::GameFolder;
use crate::constants::VIDEO_SETTINGS_PATH;
use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::mount::MountLine;
use crate::vehicles::VehicleMeshes;
use crate::world::ClientWorldMap;

fn local_player(w: &World) -> Player {
    w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap()
        .single(w)
        .unwrap()
        .clone()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_vehicle_launched_is_drawn_and_a_player_dropped_on_its_deck_boards_it() {
    let world = "Vehicles";
    let folder = GameFolder::new()
        .with_peaceful_world(world)
        .with_player(world, "Tester", |player| {
            player.game_mode = GameMode::Creative
        })
        .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 4, clouds: Off)");
    let mut h = enter_world(folder, world);
    h.command("/vehicle spawn raft");
    let drawn = |w: &World| {
        let meshes = w.resource::<VehicleMeshes>();
        let world = w.resource::<ClientWorldMap>();
        world.blocks.vehicles().iter().map(|(id, _)| id).find(|id| {
            meshes
                .root(*id)
                .and_then(|root| w.get::<Children>(root))
                .is_some_and(|children| !children.is_empty())
        })
    };
    h.wait_until("the raft drawn", SERVER, |w| drawn(w).is_some());
    let id = drawn(h.world()).expect("drawn");
    // Over the middle of its deck, two blocks up
    let above = {
        let world = h.world().resource::<ClientWorldMap>();
        let raft = world
            .blocks
            .vehicles()
            .get(id)
            .expect("the raft drawn is known");
        let (lo, hi) = raft.world_box().expect("its blocks");
        ((lo + hi) / 2.0).with_y(hi.y + 2.0)
    };
    h.command(&format!("/tp {} {} {}", above.x, above.y, above.z));
    h.wait_until("aboard", SERVER, |w| local_player(w).deck.is_some());
    h.frames(60);
    let player = local_player(h.world());
    assert!(
        player.deck.is_some_and(|deck| deck.vehicle == id) && player.on_ground,
        "{player:?}"
    );
}

/// The bug caught: a vehicle saved with the world is told to a client that opens it again while
/// its terrain still loads, before the game shows; the news, read only in the game, was lost,
/// and the vehicle never drawn although the server held it.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_vehicle_saved_with_the_world_is_drawn_in_its_place_when_the_world_is_opened_again() {
    let world = "Vehicles";
    let folder = GameFolder::new()
        .with_peaceful_world(world)
        .with_player(world, "Tester", |player| {
            player.game_mode = GameMode::Creative
        })
        .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 4, clouds: Off)");
    let mut h = enter_world(folder, world);
    // anchored where it appears, so that it is saved where it is drawn
    h.command("/vehicle spawn raft");
    h.command("/vehicle anchor");
    h.wait_until("the raft drawn", SERVER, |w| drawn_vehicle(w).is_some());
    let id = drawn_vehicle(h.world()).expect("drawn");
    let anchored = |w: &World| {
        let world = w.resource::<ClientWorldMap>();
        world.blocks.vehicles().get(id).is_some_and(|v| v.anchored)
    };
    h.wait_until("the raft anchored", SERVER, anchored);
    h.frames(30);
    let (before, _) = motion(h.world(), id);
    h.snapshot("before-saving");

    h.press(KeyCode::Escape);
    h.click(&L::role_lang(Role::Button, "pause.save_quit"));
    h.wait_for(&L::lang("home.singleplayer"), SERVER);
    h.click(&L::lang("home.singleplayer"));
    h.play_world(world);
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_until("the raft drawn again", SERVER, |w| {
        drawn_vehicle(w) == Some(id)
    });
    let (after, _) = motion(h.world(), id);
    assert!(
        after.distance(before) < 0.5,
        "drawn at {after}, saved at {before}"
    );
    h.frames(30);
    h.snapshot("drawn-again");
}

/// Not a check: puts each prefab in front of the player, for a look at how its parts are drawn.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib every_prefab_in_front -- --ignored"]
fn every_prefab_in_front_of_the_player() {
    for prefab in ["raft", "motorboat", "buggy", "biplane", "airship"] {
        let world = "Prefabs";
        let folder = GameFolder::new()
            .with_peaceful_world(world)
            .with_player(world, "Tester", |player| {
                player.game_mode = GameMode::Creative
            })
            .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 4, clouds: Off)");
        let mut h = enter_world(folder, world);
        h.command(&format!("/vehicle spawn {prefab}"));
        h.wait_until("drawn", SERVER, |w| {
            let meshes = w.resource::<VehicleMeshes>();
            let world = w.resource::<ClientWorldMap>();
            world
                .blocks
                .vehicles()
                .iter()
                .any(|(id, _)| meshes.root(id).is_some())
        });
        h.frames(30);
        h.snapshot(prefab);
    }
}

/// Not a check: each prefab at work, its controls held on the client's copy, the player holding
/// an engine, for a look at the smoke of its engines, its spinning parts and the builder's
/// overlay.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib prefabs_at_work -- --ignored"]
fn prefabs_at_work_under_the_builders_overlay() {
    for prefab in ["motorboat", "buggy", "biplane"] {
        let world = "Prefabs";
        let folder = GameFolder::new()
            .with_peaceful_world(world)
            .with_player(world, "Tester", |player| {
                player.game_mode = GameMode::Creative
            })
            .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 4, clouds: Off)");
        let mut h = enter_world(folder, world);
        h.command("/give vehicle_engine 1");
        h.command(&format!("/vehicle spawn {prefab}"));
        h.wait_until("drawn", SERVER, |w| {
            let meshes = w.resource::<VehicleMeshes>();
            let world = w.resource::<ClientWorldMap>();
            world
                .blocks
                .vehicles()
                .iter()
                .any(|(id, _)| meshes.root(id).is_some())
        });
        h.frames(30);
        for _ in 0..40 {
            let mut world = h.world_mut().resource_mut::<ClientWorldMap>();
            for (_, vehicle) in world.blocks.vehicles_mut().iter_mut() {
                vehicle.controls = Controls {
                    forward: 1.0,
                    ..Controls::IDLE
                };
                vehicle.throttles[Way::Ahead.index()] = 1.0;
            }
            h.frames(1);
        }
        h.snapshot(&format!("{prefab}-at-work"));
    }
}

/// A world of the seed of the tests, its player in `mode`, in daylight.
fn world_for_a_drive(mode: GameMode) -> Harness {
    let world = "Drive";
    let folder = GameFolder::new()
        .with_peaceful_world(world)
        .with_player(world, "Tester", |player| player.game_mode = mode)
        .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 6, clouds: Off)");
    let mut h = enter_world(folder, world);
    h.set_time("day");
    h
}

/// The vehicle the client draws, once one is.
fn drawn_vehicle(w: &World) -> Option<VehicleId> {
    let meshes = w.resource::<VehicleMeshes>();
    let world = w.resource::<ClientWorldMap>();
    world
        .blocks
        .vehicles()
        .iter()
        .map(|(id, _)| id)
        .find(|id| meshes.root(*id).is_some())
}

/// The top of the helm of the vehicle `id` (the centre of its half-high block's top) and the
/// vehicle's forward, in the world.
fn helm_and_forward(w: &World, id: VehicleId) -> (Vec3, Vec3) {
    let world = w.resource::<ClientWorldMap>();
    let vehicle = world.blocks.vehicles().get(id).expect("the vehicle drawn");
    let (cell, _) = vehicle
        .blocks()
        .find(|(_, block)| block.id == BlockId::VehicleHelm)
        .expect("a helm");
    let top = vehicle
        .pose
        .to_world(cell.as_vec3() + Vec3::new(0.5, 0.5, 0.5));
    (top, vehicle.pose.dir_to_world(Vec3::NEG_Z))
}

/// Launches the prefab `name` in front of the player and waits for it to be drawn and settled.
fn launch(h: &mut Harness, name: &str) -> VehicleId {
    h.command(&format!("/vehicle spawn {name}"));
    h.wait_until("the vehicle drawn", SERVER, |w| drawn_vehicle(w).is_some());
    h.frames(120);
    drawn_vehicle(h.world()).expect("drawn")
}

/// Seats the player at the helm of the vehicle `id` as a player does: standing on the helm,
/// looking down at it, a right click. Then looks ahead with the vehicle.
fn take_the_helm(h: &mut Harness, id: VehicleId) {
    let (helm, _) = helm_and_forward(h.world(), id);
    // a little off the centre of a block, which `/tp` reads as a whole number
    h.command(&format!(
        "/tp {:.3} {:.3} {:.3}",
        helm.x + 0.013,
        helm.y + 0.1,
        helm.z + 0.013
    ));
    until(h, 120, |w| local_player(w).position.distance(helm) < 2.5);
    // a player flying up there lands on it
    if local_player(h.world()).is_flying {
        h.double_jump();
    }
    until(h, 600, |w| {
        let player = local_player(w);
        player.on_ground && player.deck.is_some_and(|deck| deck.vehicle == id)
    });
    let player = local_player(h.world());
    if player.deck.is_none() {
        h.snapshot("not-on-the-helm");
        let (helm, _) = helm_and_forward(h.world(), id);
        panic!(
            "not on the helm at {helm}: player at {}, on ground {}",
            player.position, player.on_ground
        );
    }
    h.frames(10);
    sit_at_the_helm(h, id);
}

/// Seats the player, standing aboard the vehicle `id` within reach of its helm, at the helm as
/// a player does: a right click on it. Then looks ahead with the vehicle.
fn sit_at_the_helm(h: &mut Harness, id: VehicleId) {
    // a vehicle settling on a slope may move the helm under the aim: clicked again
    for attempt in 0.. {
        let (helm, forward) = helm_and_forward(h.world(), id);
        look_at(h, helm + forward * 0.2 - Vec3::Y * 0.1);
        h.frames(2);
        right_click(h);
        for _ in 0..60 {
            if local_player(h.world()).sitting.is_some() {
                look_ahead(h, id);
                return;
            }
            h.frames(1);
        }
        let player = local_player(h.world());
        eprintln!(
            "not seated after click {attempt}: helm {helm}, player at {}, deck {:?}, on ground {}",
            player.position, player.deck, player.on_ground
        );
        assert!(attempt < 3, "seated at the helm");
    }
}

/// Turns the camera to look ahead of the vehicle `id`, a little down.
fn look_ahead(h: &mut Harness, id: VehicleId) {
    let (helm, forward) = helm_and_forward(h.world(), id);
    look_at(h, helm + forward * 20.0 - Vec3::Y);
    h.frames(10);
}

/// Not a check: the buggy driven in Survival, the fuel gauge in the driver's HUD.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib the_buggy_rolling -- --ignored"]
fn the_buggy_rolling() {
    let mut h = world_for_a_drive(GameMode::Survival);
    let id = launch(&mut h, "buggy");
    take_the_helm(&mut h, id);
    h.snapshot("seated");
    h.key_down(KeyCode::KeyW);
    h.frames(90);
    look_ahead(&mut h, id);
    h.snapshot("rolling");
    h.press(KeyCode::F5);
    h.frames(30);
    h.snapshot("rolling-third-person");
    h.key_up(KeyCode::KeyW);
    h.frames(60);
    h.snapshot("stopped-third-person");
}

/// Not a check: the airship rising from the ground, then going ahead on its propellers.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib the_airship_rising -- --ignored"]
fn the_airship_rising_and_going_ahead() {
    let mut h = world_for_a_drive(GameMode::Creative);
    let id = launch(&mut h, "airship");
    take_the_helm(&mut h, id);
    h.snapshot("seated");
    h.key_down(KeyCode::Space);
    h.frames(150);
    h.key_up(KeyCode::Space);
    h.key_down(KeyCode::KeyW);
    h.frames(150);
    look_ahead(&mut h, id);
    h.snapshot("ahead");
    h.press(KeyCode::F5);
    h.frames(30);
    h.snapshot("ahead-third-person");
    h.key_up(KeyCode::KeyW);
}

/// Launches the biplane `height` blocks over the ground and anchors it there, the player flying
/// beside it in Creative (`/vehicle anchor` reaches 24 blocks: a falling player would lose it);
/// then seats the player at its helm, flown onto it.
fn biplane_held_in_the_air(h: &mut Harness, height: f32) -> VehicleId {
    h.double_jump();
    h.wait_until("flying", SERVER, |w| local_player(w).is_flying);
    h.command(&format!("/tp ~ ~{height} ~"));
    h.frames(10);
    // anchored at once, before it falls far: the client draws it later
    h.command("/vehicle spawn biplane");
    h.command("/vehicle anchor");
    h.wait_until("the biplane drawn", SERVER, |w| drawn_vehicle(w).is_some());
    let id = drawn_vehicle(h.world()).expect("drawn");
    let anchored = |w: &World| {
        let world = w.resource::<ClientWorldMap>();
        world.blocks.vehicles().get(id).is_some_and(|v| v.anchored)
    };
    until(h, 120, anchored);
    assert!(anchored(h.world()), "the biplane anchored");
    take_the_helm(h, id);
    id
}

/// Lifts the anchor of the vehicle the seated player drives, and shows the line it reads.
fn lift_the_anchor(h: &mut Harness) {
    h.command("/vehicle anchor");
    // the chat closed before the throttle opens
    h.frames(10);
    h.snapshot("anchor-lifted");
}

/// Not a check: the biplane let go at height (no runway near the spawn of the tests' seed), its
/// throttle open and its stick pulled from the start, as a player flies it: it drops for speed,
/// then climbs. The server runs on the clock, not on the frames: each step waits for the
/// vehicle's state.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib the_biplane_taking_off -- --ignored"]
fn the_biplane_taking_off() {
    let mut h = world_for_a_drive(GameMode::Creative);
    let id = biplane_held_in_the_air(&mut h, 100.0);
    h.snapshot("seated");
    lift_the_anchor(&mut h);
    h.key_down(KeyCode::KeyW);
    h.key_down(KeyCode::Space);
    let height = |w: &World| motion(w, id).0.y;
    let top = height(h.world());
    // pulled up once fast, let go once climbing: held, the stick stalls it, loop after loop
    until(&mut h, 1500, |w| motion(w, id).1.length() > 15.0);
    look_ahead(&mut h, id);
    h.snapshot("diving");
    until(&mut h, 1500, |w| {
        let (_, velocity) = motion(w, id);
        velocity.y > 1.0 && velocity.length() > 12.0
    });
    h.key_up(KeyCode::Space);
    look_ahead(&mut h, id);
    h.snapshot("pulled-up");
    h.press(KeyCode::F5);
    h.frames(30);
    h.snapshot("flying-third-person");
    let (at, velocity) = motion(h.world(), id);
    eprintln!(
        "biplane: {:.0} blocks from its dive's start, at {:.1} b/s",
        at.y - top,
        velocity.length()
    );
    h.frames(120);
    h.snapshot("flying-third-person-later");
    let (at, velocity) = motion(h.world(), id);
    eprintln!(
        "biplane later: {:.0} blocks from its dive's start, at {:.1} b/s",
        at.y - top,
        velocity.length()
    );
    h.key_up(KeyCode::KeyW);
}

/// The centre of mass and the velocity of the vehicle `id`, as the client holds it.
fn motion(w: &World, id: VehicleId) -> (Vec3, Vec3) {
    let world = w.resource::<ClientWorldMap>();
    let vehicle = world.blocks.vehicles().get(id).expect("the vehicle");
    (vehicle.centre_of_mass(), vehicle.velocity)
}

/// Runs frames until `condition` holds, or `most` frames and 20 seconds went by: the server runs
/// on the clock, and frames come faster or slower with the load.
fn until(h: &mut Harness, most: usize, condition: impl Fn(&World) -> bool) {
    let start = web_time::Instant::now();
    for frame in 0.. {
        if condition(h.world())
            || (frame >= most && start.elapsed() > web_time::Duration::from_secs(20))
        {
            return;
        }
        h.frames(1);
    }
}

/// Not a check: a biplane flown into the ground in Survival, its driver aboard, full throttle and
/// its nose pushed down; the blocks it tears off fall as items. It is launched, anchored and
/// boarded in Creative; the driver is put in Survival before the anchor is lifted.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib a_survival_crash -- --ignored"]
fn a_survival_crash() {
    let mut h = world_for_a_drive(GameMode::Creative);
    let id = biplane_held_in_the_air(&mut h, 40.0);
    h.command("/gamemode survival");
    h.frames(10);
    let blocks = |w: &World| -> usize {
        let world = w.resource::<ClientWorldMap>();
        world.blocks.vehicles().iter().map(|(_, v)| v.len()).sum()
    };
    let whole = blocks(h.world());
    lift_the_anchor(&mut h);
    h.key_down(KeyCode::KeyW);
    h.key_down(KeyCode::ControlLeft);
    let mut fastest: f32 = 0.0;
    let mut unseated = None;
    for frame in 0..1500 {
        if unseated.is_none() && local_player(h.world()).sitting.is_none() {
            unseated = Some(frame);
        }
        if blocks(h.world()) < whole {
            eprintln!("crash: torn at frame {frame}, unseated at frame {unseated:?}");
            break;
        }
        let Some(speed) = h
            .world()
            .resource::<ClientWorldMap>()
            .blocks
            .vehicles()
            .get(id)
            .map(|v| v.velocity.length())
        else {
            break;
        };
        fastest = fastest.max(speed);
        h.frames(1);
    }
    h.key_up(KeyCode::KeyW);
    h.key_up(KeyCode::ControlLeft);
    h.snapshot("torn");
    h.frames(30);
    let helm_left = h
        .world()
        .resource::<ClientWorldMap>()
        .blocks
        .vehicles()
        .iter()
        .any(|(_, v)| v.blocks().any(|(_, b)| b.id == BlockId::VehicleHelm));
    let player = local_player(h.world());
    eprintln!(
        "crash: {whole} blocks launched, {} left on the vehicles, fastest {fastest:.1} b/s, \
         helm left: {helm_left}, driver dead: {}, health {}",
        blocks(h.world()),
        player.is_dead(),
        player.health
    );
    // back at the spawn, near the wreck, to see it and what it dropped
    if player.is_dead() {
        h.snapshot("driver-killed");
        h.press(KeyCode::KeyG);
        h.wait_until("respawned", SERVER, |w| !local_player(w).is_dead());
        h.frames(60);
    }
    // from behind the driver, seated in the wreck or back at the spawn
    h.press(KeyCode::F5);
    let wreck = h
        .world()
        .resource::<ClientWorldMap>()
        .blocks
        .vehicles()
        .get(id)
        .and_then(|v| v.world_box());
    if let Some((lo, hi)) = wreck {
        look_at(&mut h, (lo + hi) / 2.0);
    }
    h.frames(30);
    h.snapshot("wreck");
}

/// A car of planks with its two wheels on its left side: its hull rests on the ground.
const LOPSIDED: &str = r#"(
    palette: {
        'P': "oak_planks",
        'C': "vehicle_core",
        'H': "vehicle_helm@north",
        'E': "vehicle_engine@south",
        'L': "vehicle_wheel@west",
    },
    layers: [
        ["LPPP", ".PPP", ".PPP", ".PCP", "LPEP"],
        ["....", "..H."],
    ],
    origin: (2, 0, 2),
)"#;

/// Not a check: a car built with its wheels on one side, driven: it drags its hull, and its
/// driver's line says so.
#[test]
#[ignore = "review: UI_SNAPSHOTS=1 cargo test -p client --lib a_car_dragging_its_hull -- --ignored"]
fn a_car_dragging_its_hull() {
    let mut h = world_for_a_drive(GameMode::Creative);
    let blueprints = h.folder().join("blueprints");
    std::fs::create_dir_all(&blueprints).unwrap();
    std::fs::write(blueprints.join("lopsided.ron"), LOPSIDED).unwrap();
    let id = launch(&mut h, "lopsided");
    take_the_helm(&mut h, id);
    h.key_down(KeyCode::KeyW);
    h.frames(120);
    look_ahead(&mut h, id);
    h.snapshot("dragging");
    h.press(KeyCode::F5);
    h.frames(30);
    h.snapshot("dragging-third-person");
    h.key_up(KeyCode::KeyW);
}

/// A raft of planks with a battery on its deck, behind the helm.
const WITH_A_BATTERY: &str = r#"(
    palette: {
        'P': "oak_planks",
        'C': "vehicle_core",
        'H': "vehicle_helm@north",
        'B': "battery",
    },
    layers: [
        ["PPPPP", "PPPPP", "PPPPP", "PPCPP", "PPPPP", "PPPPP", "PPPPP"],
        [".....", "..H..", ".....", ".....", ".....", "..B..", "....."],
    ],
    origin: (2, 0, 3),
)"#;

/// What the driver's line says of the charge of the vehicle `id`, as the client knows it: none
/// before the server told it.
fn charge_said(w: &World, id: VehicleId) -> Option<String> {
    let world = w.resource::<ClientWorldMap>();
    let charge = world.blocks.vehicles().get(id)?.charge?;
    Some(if charge > 0 {
        trf("hud.vehicle.charge", &[("percent", &charge)])
    } else {
        tr("hud.vehicle.no_charge").to_string()
    })
}

/// The driver's line over the hotbar.
fn mount_line(w: &World) -> String {
    w.try_query_filtered::<&Text, With<MountLine>>()
        .and_then(|mut lines| lines.single(w).ok().map(|line| line.0.clone()))
        .unwrap_or_default()
}

/// The bugs caught: the driver of a vehicle with a battery never told its charge
/// (`docs/rfcs/electricity-aboard.md`, A8), the charge not reaching the client, or a line that
/// leaves the screen or covers the HUD.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_driver_of_a_vehicle_with_a_battery_reads_its_charge() {
    let mut h = world_for_a_drive(GameMode::Creative);
    let blueprints = h.folder().join("blueprints");
    std::fs::create_dir_all(&blueprints).unwrap();
    std::fs::write(blueprints.join("battery_deck.ron"), WITH_A_BATTERY).unwrap();
    let id = launch(&mut h, "battery_deck");
    h.wait_until("its charge told", SERVER, |w| charge_said(w, id).is_some());
    // dropped over the middle of its deck, as in the boarding test, then a click on the helm
    let above = {
        let world = h.world().resource::<ClientWorldMap>();
        let deck = world.blocks.vehicles().get(id).expect("the deck drawn");
        let (lo, hi) = deck.world_box().expect("its blocks");
        ((lo + hi) / 2.0).with_y(hi.y + 2.0)
    };
    h.command(&format!("/tp {} {} {}", above.x, above.y, above.z));
    h.wait_until("aboard", SERVER, |w| {
        let player = local_player(w);
        player.on_ground && player.deck.is_some_and(|deck| deck.vehicle == id)
    });
    h.frames(10);
    sit_at_the_helm(&mut h, id);
    h.wait_until("the charge on the driver's line", SERVER, |w| {
        charge_said(w, id).is_some_and(|said| mount_line(w).contains(&said))
    });
    assert!(h.is_visible(&L::marker::<MountLine>()));
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("battery-charge");
}
