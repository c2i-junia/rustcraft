//! Preloading in the background (Video → "Preload in the background"): the server of the world
//! selected on the Singleplayer screen is prepared before Play, and discarded without writing
//! anything once another world is selected.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use accesskit::Role;

use super::harness::{Harness, Options, SCREEN, SERVER, STARTUP};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::constants::SAVE_PATH;
use crate::network::prepare::{DiscardedServers, PreparedWorld};
use crate::network::LocalServerAddress;
use crate::state::GameState;
use crate::ui::menus::solo::WORLDS_TITLE;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn two_worlds() -> GameFolder {
    GameFolder::new()
        .with_seeded_world("First", 3, 0, DAY)
        .with_seeded_world("Second", 5, 0, 2 * DAY)
}

fn world_list() -> Harness {
    let mut h = Harness::start(two_worlds(), Options::default());
    h.wait_for(&L::text("Singleplayer"), STARTUP);
    h.click(&L::text("Singleplayer"));
    h.wait_for(&L::text(WORLDS_TITLE), SCREEN);
    h
}

/// Waits until the server of `world` is prepared and waits for Play.
#[track_caller]
fn wait_until_prepared(h: &mut Harness, world: &str) {
    h.wait_until(&format!("the world {world} prepared"), SERVER, |w| {
        w.get_resource::<PreparedWorld>()
            .is_some_and(|prepared| prepared.name == world && prepared.park.is_ready())
    });
}

/// Every file of the folder `dir`, with its size and the time it was last written.
fn files(dir: &Path) -> Vec<(String, u64, SystemTime)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.metadata().unwrap();
        if meta.is_dir() {
            found.extend(files(&entry.path()));
        } else {
            let name = entry.path().display().to_string();
            found.push((name, meta.len(), meta.modified().unwrap()));
        }
    }
    found.sort();
    found
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_selected_world_is_prepared_before_play_and_play_runs_it() {
    let mut h = world_list();
    let folder = h.folder().join(SAVE_PATH).join("First");
    let before = files(&folder);
    wait_until_prepared(&mut h, "First");
    // ready, it waits for Play without having written anything
    assert_eq!(files(&folder), before);
    let addr = h.world().resource::<PreparedWorld>().addr;

    h.click(&L::role(Role::Button, "Play"));
    h.wait_for_game_state(GameState::Game, SERVER);
    assert_eq!(h.world().resource::<LocalServerAddress>().0, addr);
    assert!(h.world().get_resource::<PreparedWorld>().is_none());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_world_no_longer_selected_stops_without_writing() {
    let mut h = world_list();
    let folder = h.folder().join(SAVE_PATH).join("First");
    let before = files(&folder);
    wait_until_prepared(&mut h, "First");

    h.click(&L::role(Role::ListItem, "Second"));
    wait_until_prepared(&mut h, "Second");
    h.wait_until("the discarded server stopped", SERVER, |w| {
        w.resource::<DiscardedServers>().0.is_empty()
    });
    assert_eq!(files(&folder), before);

    // the other world is played through its own prepared server
    let addr = h.world().resource::<PreparedWorld>().addr;
    h.click(&L::role(Role::Button, "Play"));
    h.wait_for_game_state(GameState::Game, SERVER);
    assert_eq!(h.world().resource::<LocalServerAddress>().0, addr);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn leaving_the_world_list_discards_the_prepared_world() {
    let mut h = world_list();
    wait_until_prepared(&mut h, "First");
    h.click(&L::role(Role::Button, "Back"));
    h.wait_until("the prepared world discarded", SERVER, |w| {
        w.get_resource::<PreparedWorld>().is_none() && w.resource::<DiscardedServers>().0.is_empty()
    });
}
