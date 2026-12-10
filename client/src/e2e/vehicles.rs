//! The vehicles in a game (`crate::vehicles`, `docs/rfcs/vehicles.md`): a vehicle launched
//! with `/vehicle spawn` is told to the client, meshed and drawn; a player dropped on its deck
//! boards it on both sides, and stays aboard without its prediction being corrected away.

use bevy::prelude::*;
use shared::players::{game_mode::GameMode, Player};
use shared::vehicles::Controls;

use super::game::enter_world;
use super::harness::SERVER;
use super::seed::GameFolder;
use crate::constants::VIDEO_SETTINGS_PATH;
use crate::player::CurrentPlayerMarker;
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
            }
            h.frames(1);
        }
        h.snapshot(&format!("{prefab}-at-work"));
    }
}
