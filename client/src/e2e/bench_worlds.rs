//! The bench's menu (`ui::menus::bench`): the games of the network and the packs of the
//! content in a category each, and the Abyss, opened on a new world in Creative at the edge of
//! its shaft (`server::bench`). The data folder of the tests is the checkout's: it has the
//! sources of the network's games and of the Abyss.

use accesskit::Role;
use bevy::prelude::*;

use super::harness::{Harness, SCREEN, SERVER};
use super::helpers::main_menu_with;
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::constants::INTERFACE_SETTINGS_PATH;
use crate::i18n::tr;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::menus::bench::BENCH_TITLE;
use crate::ui::menus::home::BENCH_LABEL;
use shared::players::game_mode::GameMode;
use shared::players::Player;

/// The bench's screen, opened from the home menu, where the developer mode shows it.
fn bench_menu() -> Harness {
    let folder = GameFolder::new().with_file(INTERFACE_SETTINGS_PATH, "(developer_mode: true)");
    let mut h = main_menu_with(folder);
    h.click_when_ready(&L::role(Role::Button, tr(BENCH_LABEL)));
    h.wait_for(&L::text(tr(BENCH_TITLE)), SCREEN);
    h.frames(2);
    h
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_bench_lists_the_network_and_the_content_packs_apart() {
    let mut h = bench_menu();
    for title in ["bench.network", "bench.worlds"] {
        assert!(h.is_visible(&L::text(tr(title))), "{title}");
    }
    // the lobby first
    assert!(
        h.focus_label()
            .is_some_and(|label| label.starts_with("Lobby")),
        "{:?}",
        h.focus_label()
    );
    assert_eq!(h.find(&L::text_containing("The Abyss · ")).len(), 1);
    h.hover_at(Vec2::ZERO);
    h.snapshot("bench");
}

/// The Abyss's mods are those of the data folder, built by `just build-mods`.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_abyss_opens_from_the_bench_in_creative_looking_into_the_shaft() {
    let abyss = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/content/abyss");
    server::mods::testing::assert_built(&abyss);
    let mut h = bench_menu();
    h.click(&L::text_containing("The Abyss · "));
    h.wait_for_game_state(GameState::Game, SERVER);
    // turned to the shaft at its first input: the pitch of the rim, down
    h.wait_until("the look into the shaft", SERVER, |w| {
        let mut cameras = w.try_query::<&CameraController>();
        cameras.as_mut().is_some_and(|cameras| {
            cameras
                .iter(w)
                .any(|camera| (camera.angle_y - 0.35).abs() < 1e-3)
        })
    });
    h.wait_until("the game mode", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>();
        players.as_mut().is_some_and(|players| {
            players
                .iter(w)
                .any(|player| player.game_mode == GameMode::Creative)
        })
    });
    h.frames(120);
    h.snapshot("abyss_rim");
}
