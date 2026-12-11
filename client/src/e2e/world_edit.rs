//! The Architect mode through the integrated server: the player of a solo world, its operator,
//! turns it on in Creative, builds with two right clicks and the wheel between them, and takes
//! the edit back with Alt+Z.

use bevy::{input::keyboard::KeyCode, prelude::*};
use shared::players::game_mode::GameMode;
use shared::world::ItemId;

use super::game::{aimed_cells, enter_world, hold_click, is_block, slot};
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::mobs::look_at_the_ground_ahead;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::hotbar::Hotbar;
use crate::world_edit::{Architect, ArchitectPanel};

/// The cell a block placed against the block aimed at would take.
fn cell_in_front(h: &mut Harness) -> IVec3 {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    aimed_cells(h.world(), camera, player).unwrap().1
}

fn selected_slot(h: &mut Harness) -> u32 {
    let world = h.world_mut();
    world.query::<&Hotbar>().single(world).unwrap().selected
}

fn right_click(h: &mut Harness) {
    hold_click(h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_architect_builds_with_two_right_clicks_raised_by_the_wheel_and_alt_z_takes_it_back() {
    let folder = GameFolder::new().with_world("Architect").with_items(
        "Architect",
        "Tester",
        &[(0, ItemId::Glass, 5)],
    );
    let mut h = enter_world(folder, "Architect");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Glass, 5))
    });
    h.set_game_mode(GameMode::Creative);
    look_at_the_ground_ahead(&mut h);
    h.wait_until("the server's leave to edit", SERVER, |w| {
        w.resource::<Architect>().access
    });

    h.press(KeyCode::Tab);
    h.wait_for(&L::marker::<ArchitectPanel>(), SCREEN);
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("panel");
    let cell = cell_in_front(&mut h);
    let selected = selected_slot(&mut h);

    // Two clicks at the same place, the wheel between them raising the box: nothing placed by
    // the first click alone, and the wheel leaves the hotbar alone
    right_click(&mut h);
    h.frames(10);
    assert!(
        !is_block(h.world(), cell),
        "the first click only starts the drawing"
    );
    h.scroll(2.0);
    h.frames(2);
    assert_eq!(selected_slot(&mut h), selected, "the wheel raises the box");
    h.snapshot("drawing");
    right_click(&mut h);
    let above = cell + IVec3::Y * 2;
    h.wait_until("the box built", SERVER, |w| {
        is_block(w, cell) && is_block(w, above)
    });

    // Alt held shows the letters in the panel
    h.key_down(KeyCode::AltLeft);
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("alt_held");
    h.press(KeyCode::KeyZ);
    h.key_up(KeyCode::AltLeft);
    h.wait_until("the edit undone", SERVER, |w| {
        !is_block(w, cell) && !is_block(w, above)
    });

    // Tab again leaves the mode
    h.press(KeyCode::Tab);
    assert!(!h.world().resource::<Architect>().on);
}
