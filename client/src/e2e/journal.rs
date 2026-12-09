//! The Journal in the game: its key opens it and closes it, each of its tabs shows its content
//! within the window, the key of the map shows the map in it, and Escape goes back to where it
//! was opened from: the game, or the pause menu.

use accesskit::Role;
use bevy::prelude::*;

use super::game::enter_world;
use super::harness::{Harness, SCREEN};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::input::data::GameAction;
use crate::state::KeyMap;
use crate::ui::hud::codex::CodexRoot;
use crate::ui::hud::minimap::world_map::WorldMapRoot;
use crate::ui::menus::journal::{JournalBody, JournalRoot, JournalTab, JournalTabs};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::menus::progress::ProgressRoot;
use crate::ui::menus::rules::RulesEditor;

const SIZES: [(u32, u32); 2] = [(1280, 720), (800, 600)];

/// The first key of `action`, as the player's keys have it.
fn key_of(h: &Harness, action: GameAction) -> KeyCode {
    h.world().resource::<KeyMap>().map[&action][0]
}

/// Waits for the Journal to show `tab`.
#[track_caller]
fn wait_for_tab(h: &mut Harness, tab: JournalTab) {
    h.wait_until("the tab of the Journal", SCREEN, move |w| {
        let mut bodies = w.try_query::<&JournalBody>().unwrap();
        bodies.iter(w).any(|body| body.shown == Some(tab))
    });
    h.frames(2);
}

/// The content of `tab`, by its marker.
fn content_of(tab: JournalTab) -> L {
    match tab {
        JournalTab::Progress => L::marker::<ProgressRoot>(),
        JournalTab::Codex => L::marker::<CodexRoot>(),
        JournalTab::Map => L::marker::<WorldMapRoot>(),
        JournalTab::Rules => L::marker::<RulesEditor>(),
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_journal_shows_each_tab_and_closes_back_to_where_it_was_opened() {
    let mut h = enter_world(GameFolder::new().with_world("Journal"), "Journal");
    let journal = L::marker::<JournalRoot>();
    let pause = L::marker::<PauseMenu>();
    let (journal_key, map_key) = (
        key_of(&h, GameAction::OpenCodex),
        key_of(&h, GameAction::OpenMap),
    );

    // its key opens it over the game, and closes it without pausing
    h.press(journal_key);
    h.wait_for(&journal, SCREEN);
    h.press(journal_key);
    h.frames(2);
    assert!(h.find(&journal).is_empty());
    assert!(h.find(&pause).is_empty());

    // each tab shows its content, and only its own, within the window
    h.press(journal_key);
    h.wait_for(&journal, SCREEN);
    for tab in JournalTab::ALL {
        h.click(&L::role_lang(Role::Tab, tab.key()).within(L::marker::<JournalTabs>()));
        wait_for_tab(&mut h, tab);
        for other in JournalTab::ALL {
            assert_eq!(
                h.is_visible(&content_of(other)),
                other == tab,
                "{other:?} on the tab {tab:?}"
            );
        }
        for (width, height) in SIZES {
            h.resize(width, height);
            h.frames(2);
            h.assert_layout_sane();
            h.snapshot(&format!("{tab:?}"));
        }
        h.resize(SIZES[0].0, SIZES[0].1);
        h.frames(2);
    }

    // Escape closes it back to the game; its key opens it again on the tab seen last
    let last = JournalTab::ALL[JournalTab::ALL.len() - 1];
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(h.find(&journal).is_empty());
    assert!(h.find(&pause).is_empty());
    h.press(journal_key);
    h.wait_for(&journal, SCREEN);
    wait_for_tab(&mut h, last);

    // the key of the map shows the map in the Journal open, then closes it; from the game, it
    // opens the Journal on the map
    h.press(map_key);
    wait_for_tab(&mut h, JournalTab::Map);
    h.press(map_key);
    h.frames(2);
    assert!(h.find(&journal).is_empty());
    h.press(map_key);
    h.wait_for(&journal, SCREEN);
    wait_for_tab(&mut h, JournalTab::Map);
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(h.find(&journal).is_empty());

    // from the pause menu, Escape goes back to it, the focus on the button that opened it
    h.press(KeyCode::Escape);
    h.wait_for(&pause, SCREEN);
    h.click(&L::role_lang(Role::Button, "journal.title").within(L::marker::<PauseMenu>()));
    h.wait_for(&journal, SCREEN);
    // on the tab seen last
    wait_for_tab(&mut h, JournalTab::Map);
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(h.find(&journal).is_empty());
    assert!(h.is_visible(&pause));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("journal.title"))
    );
}
