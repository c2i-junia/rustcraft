//! The middle click of Creative on a block, through the integrated server: it selects the hotbar
//! slot of the block's item, or brings a full stack of it from the catalog.

use bevy::{input::keyboard::KeyCode, prelude::*};
use shared::players::game_mode::GameMode;
use shared::world::ItemId;

use super::game::{enter_world, hold_click, place_ahead, slot};
use super::harness::{Harness, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::ui::hud::hotbar::Hotbar;

/// The hotbar slot selected.
fn selected(h: &mut Harness) -> u32 {
    let world = h.world_mut();
    world.query::<&Hotbar>().single(world).unwrap().selected
}

/// A middle click on the block aimed at.
fn middle_click(h: &mut Harness) {
    hold_click(h, &L::marker::<Hotbar>(), MouseButton::Middle, 1);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_middle_click_in_creative_selects_or_takes_the_aimed_block() {
    let folder =
        GameFolder::new()
            .with_world("Pick")
            .with_items("Pick", "Tester", &[(0, ItemId::Glass, 5)]);
    let mut h = enter_world(folder, "Pick");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Glass, 5))
    });
    h.set_game_mode(GameMode::Creative);
    place_ahead(&mut h);

    // The hotbar holds glass: its slot is selected
    h.press(KeyCode::Digit3);
    assert_eq!(selected(&mut h), 2);
    middle_click(&mut h);
    assert_eq!(selected(&mut h), 0);

    // It no longer does: a full stack comes from the catalog into the empty selected slot
    h.key_down(KeyCode::ControlLeft);
    h.press(KeyCode::KeyQ);
    h.key_up(KeyCode::ControlLeft);
    h.wait_until("the glass thrown", SERVER, |w| slot(w, 0).is_none());
    h.press(KeyCode::Digit3);
    middle_click(&mut h);
    assert_eq!(selected(&mut h), 2);
    h.wait_until("the glass picked", SERVER, |w| {
        slot(w, 2) == Some((ItemId::Glass, 64))
    });
}
