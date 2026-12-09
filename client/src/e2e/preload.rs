//! Preloading in the background (Video → "Preload in the background"): the session of the world
//! selected on the Singleplayer screen is loaded behind the screen before Play, and left without
//! writing anything once another world is selected.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use accesskit::Role;
use server::{WorldMeta, WORLD_FILE};

use super::harness::{Harness, Options, SCREEN, SERVER, STARTUP};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::constants::SAVE_PATH;
use bevy::input::keyboard::KeyCode;
use bevy::prelude::State;

use super::solo::selected_world;
use crate::network::prepare::{Backstage, DiscardedServers, PreparedWorld};
use crate::network::session::{ConnectStep, ConnectWatch};
use crate::network::{LocalServerAddress, LocalServerHandle};
use crate::state::GameState;
use crate::ui::menus::connecting::ConnectingCard;
use crate::ui::menus::solo::{SelectedWorld, WORLDS_TITLE};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn two_worlds() -> GameFolder {
    GameFolder::new()
        .with_seeded_world("First", 3, 0, DAY)
        .with_seeded_world("Second", 5, 0, 2 * DAY)
}

fn world_list() -> Harness {
    let options = Options {
        preload: Some(true),
        ..Options::default()
    };
    let mut h = Harness::start(two_worlds(), options);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.wait_for(&L::lang(WORLDS_TITLE), SCREEN);
    h
}

/// Waits until the session of `world` is loaded behind the screen: its server ready, the player
/// spawned in it and the terrain around them received.
#[track_caller]
fn wait_until_staged(h: &mut Harness, world: &str) {
    h.wait_until(
        &format!("the world {world} loaded behind the menus"),
        SERVER,
        |w| {
            w.get_resource::<Backstage>()
                .is_some_and(|backstage| backstage.name == world)
                && w.get_resource::<ConnectWatch>()
                    .is_some_and(|watch| watch.step == ConnectStep::Spawning)
        },
    );
}

/// Waits until the session behind the screen is left and its server stopped.
#[track_caller]
fn wait_until_left(h: &mut Harness) {
    h.wait_until("the session behind the menus left", SERVER, |w| {
        w.get_resource::<Backstage>().is_none()
            && *w.resource::<State<GameState>>().get() == GameState::Menu
            && w.get_resource::<LocalServerHandle>()
                .is_none_or(|server| server.0.as_ref().is_none_or(|handle| handle.is_finished()))
            && w.resource::<DiscardedServers>().0.is_empty()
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
fn the_selected_world_loads_behind_the_screen_and_play_shows_it() {
    let mut h = world_list();
    let folder = h.folder().join(SAVE_PATH).join("First");
    let before = files(&folder);
    wait_until_staged(&mut h, "First");
    // the screen covers the session, which waits for Play, its world frozen and unwritten
    h.frames(20);
    assert_eq!(h.game_state(), GameState::PreGameLoading);
    assert!(h.is_visible(&L::lang(WORLDS_TITLE)));
    assert!(!h.is_visible(&L::marker::<ConnectingCard>()));
    assert_eq!(files(&folder), before);
    let addr = h.world().resource::<LocalServerAddress>().0;

    h.click(&L::role(Role::Button, "Play"));
    h.wait_for_game_state(GameState::Game, SERVER);
    assert_eq!(h.world().resource::<LocalServerAddress>().0, addr);
    assert!(!h.is_visible(&L::lang(WORLDS_TITLE)));
    assert_eq!(
        h.world().resource::<SelectedWorld>().name.as_deref(),
        Some("First")
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn another_world_selected_leaves_the_first_unwritten_and_loads_the_other() {
    let mut h = world_list();
    let folder = h.folder().join(SAVE_PATH).join("First");
    let before = files(&folder);
    wait_until_staged(&mut h, "First");

    h.click(&L::role(Role::ListItem, "Second"));
    wait_until_left(&mut h);
    assert_eq!(files(&folder), before);
    // the screen stayed as it was, the other world selected
    assert_eq!(selected_world(&mut h).as_deref(), Some("Second"));

    wait_until_staged(&mut h, "Second");
    h.click(&L::role(Role::Button, "Play"));
    h.wait_for_game_state(GameState::Game, SERVER);
    assert_eq!(
        h.world().resource::<SelectedWorld>().name.as_deref(),
        Some("Second")
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn escape_leaves_the_session_behind_the_screen_for_the_main_menu() {
    let mut h = world_list();
    let folder = h.folder().join(SAVE_PATH).join("First");
    let before = files(&folder);
    wait_until_staged(&mut h, "First");
    h.press(KeyCode::Escape);
    wait_until_left(&mut h);
    h.wait_for(&L::lang("home.singleplayer"), SCREEN);
    assert_eq!(files(&folder), before);
    assert!(h.world().get_resource::<PreparedWorld>().is_none());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn without_preloading_nothing_starts_before_play() {
    let mut h = Harness::start(two_worlds(), Options::default());
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.wait_for(&L::lang(WORLDS_TITLE), SCREEN);
    h.frames(60);
    assert!(h.world().get_resource::<PreparedWorld>().is_none());
    assert_eq!(h.game_state(), GameState::Menu);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_world_behind_the_screen_stays_frozen_until_play() {
    let mut h = world_list();
    wait_until_staged(&mut h, "First");
    // 60 ticks of the server's, had it run
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        h.frames(1);
    }
    h.click(&L::role(Role::Button, "Play"));
    h.wait_for_game_state(GameState::Game, SERVER);
    h.press(KeyCode::Escape);
    h.click(&L::role(Role::Button, "Save and quit to title"));
    h.wait_until("the world saved and closed", SERVER, |w| {
        *w.resource::<State<GameState>>().get() == GameState::Menu
            && w.get_resource::<LocalServerHandle>()
                .is_none_or(|server| server.0.is_none())
    });
    let path = h.folder().join(SAVE_PATH).join("First").join(WORLD_FILE);
    let meta: WorldMeta = ron::de::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert!(
        meta.time < 40,
        "the world ran behind the screen: {} ticks",
        meta.time
    );
}
