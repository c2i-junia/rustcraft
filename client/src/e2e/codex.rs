//! The Codex in the game, a tab of the Journal: the key of the Journal opens it, its sections list
//! their pages, a link clicked opens its page, Backspace goes back, and Escape closes the Journal
//! without pausing; the pause menu opens it too, and gets the focus back.

use accesskit::Role;
use bevy::prelude::*;

use super::game::enter_world;
use super::harness::{SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::input::data::GameAction;
use crate::state::KeyMap;
use crate::ui::hud::codex::{CodexList, CodexPage, CodexPageBody, CodexRoot, CodexState};
use crate::ui::menus::pause::PauseMenu;
use shared::world::ItemId;

fn page(w: &World) -> Option<CodexPage> {
    w.resource::<CodexState>().page.clone()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_journal_opens_on_the_codex_whose_links_lead_from_page_to_page() {
    let mut h = enter_world(GameFolder::new().with_world("Codex"), "Codex");
    // No creature comes: the first one met builds the list and the page again, and a client
    // under load, on which the server's time runs on, once lost the click on a link that went
    // with it, and the Backspace taken by the search, given the focus of the card gone
    h.command("/gamerule mob_spawning false");
    // the answer of the server, which is not translated
    h.wait_for(&L::text_containing("mob_spawning set to false"), SERVER);
    // the Codex is the tab the Journal first opens on
    let key = h.world().resource::<KeyMap>().map[&GameAction::OpenCodex][0];
    h.press(key);
    h.wait_for(&L::marker::<CodexRoot>(), SCREEN);
    h.snapshot("items");

    h.click(&L::role_lang(Role::Button, "codex.section.biomes"));
    h.wait_for(
        &L::lang("biome.plains").within(L::marker::<CodexList>()),
        SCREEN,
    );
    h.click(&L::lang("biome.plains").within(L::marker::<CodexList>()));
    h.wait_for(&L::lang("codex.biome.plains"), SCREEN);
    h.snapshot("plains");

    // the ground of the plains is a link to its item
    // its cell is wider than the word, which starts at its left. Clicked once the page holds
    // still: on a loaded machine, its pictures come in frames after its texts, and move them
    let link = || L::lang("item.Grass").within(L::marker::<CodexPageBody>());
    let start = web_time::Instant::now();
    let mut grass = h.rect_of(&link());
    loop {
        h.frames(5);
        let now = h.rect_of(&link());
        if now == grass {
            break;
        }
        assert!(
            start.elapsed() < super::harness::scaled(super::harness::SERVER),
            "the page never held still"
        );
        grass = now;
    }
    h.click_at(Vec2::new(grass.min.x + 8.0, grass.center().y));
    h.wait_until("the page of grass", SCREEN, |w| {
        page(w) == Some(CodexPage::Item(ItemId::Grass))
    });
    h.snapshot("grass");
    h.press(KeyCode::Backspace);
    h.wait_until("back on the plains", SCREEN, |w| {
        page(w) == Some(CodexPage::Biome("plains".into()))
    });

    // Escape closes it, and does not pause
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(h.find(&L::marker::<CodexRoot>()).is_empty());
    assert!(h.find(&L::marker::<PauseMenu>()).is_empty());

    // from the Journal of the pause menu, on its tab seen last, the Codex; the pause menu gets
    // the focus back on its button
    h.press(KeyCode::Escape);
    h.wait_for(&L::marker::<PauseMenu>(), SCREEN);
    h.click(&L::role_lang(Role::Button, "journal.title"));
    h.wait_for(&L::marker::<CodexRoot>(), SCREEN);
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(h.find(&L::marker::<CodexRoot>()).is_empty());
    assert!(h.is_visible(&L::marker::<PauseMenu>()));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("journal.title"))
    );
}
