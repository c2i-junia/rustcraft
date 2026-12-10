//! The photo camera (`crate::photo`): raised, it shows its viewfinder, and the wheel and the
//! number keys turn its rings, not the hotbar; a shot comes back from the server as a photo,
//! whose print its slot and the hand show.

use bevy::prelude::*;
use shared::players::{Inventory, Player};
use shared::world::photos::{Film, DEFAULT_FOCAL};
use shared::world::{ItemId, ItemType};
use shared::MAX_INVENTORY_SLOTS;

use super::game::enter_world;
use super::harness::{Harness, SCREEN, SERVER};
use super::seed::GameFolder;
use crate::photo::{Part, Prints, Viewfinder};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::hotbar::Hotbar;

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

fn viewfinder(h: &Harness) -> &Viewfinder {
    h.world().resource::<Viewfinder>()
}

fn slot(h: &mut Harness) -> u32 {
    let w = h.world_mut();
    let mut hotbars = w.query::<&Hotbar>();
    hotbars.single(w).unwrap().selected
}

fn click(h: &mut Harness, button: MouseButton) {
    h.button_down(button);
    h.frames(1);
    h.button_up(button);
    h.frames(1);
}

/// The nodes of the UI drawn this frame outside the viewfinder: the HUD that would be in a shot.
fn hud_drawn_outside_the_viewfinder(w: &mut World) -> usize {
    let nodes: Vec<Entity> = w
        .query_filtered::<(Entity, &InheritedVisibility), With<Node>>()
        .iter(w)
        .filter(|(_, visibility)| visibility.get())
        .map(|(entity, _)| entity)
        .collect();
    nodes
        .into_iter()
        .filter(|&node| {
            let mut root = node;
            while let Some(parent) = w.get::<ChildOf>(root) {
                root = parent.parent();
            }
            w.get::<Part>(root) != Some(&Part::Root)
                && w.get::<bevy::ui::UiTargetCamera>(root).is_none()
        })
        .count()
}

/// The slot and the print of the first photo of the local inventory.
fn photo(w: &World) -> Option<(u32, u32)> {
    let inventory = w.resource::<Inventory>();
    (0..MAX_INVENTORY_SLOTS).find_map(|slot| {
        let stack = inventory.inner.get(&slot)?;
        match (stack.item_id, stack.item_type) {
            (ItemId::Photo, ItemType::Photo { id }) => Some((slot, id)),
            _ => None,
        }
    })
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_raised_camera_shoots_a_print_that_comes_back_as_a_photo() {
    let folder = GameFolder::new().with_world("Studio").with_items(
        "Studio",
        "Tester",
        &[(0, ItemId::Camera, 1), (1, ItemId::Paper, 4)],
    );
    let mut h = enter_world(folder, "Studio");
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.set_time("day");
    h.wait_until("the camera in hand", SERVER, |w| {
        player(w).inventory.inner.contains_key(&0)
    });
    h.frames(10);
    assert!(!viewfinder(&h).raised());

    click(&mut h, MouseButton::Right);
    h.frames(10);
    assert!(
        viewfinder(&h).raised(),
        "the right button raises the camera"
    );
    h.snapshot("raised");
    assert_eq!(
        hud_drawn_outside_the_viewfinder(h.world_mut()),
        0,
        "the HUD hides under the viewfinder, so that a shot has none"
    );

    // The wheel zooms and the number keys load a film: the hotbar stays on the camera
    h.scroll(1.0);
    h.frames(2);
    assert!(viewfinder(&h).focal > DEFAULT_FOCAL, "the wheel zooms in");
    let film = Film::ALL[2];
    h.key_down(KeyCode::Digit3);
    h.frames(1);
    h.key_up(KeyCode::Digit3);
    h.frames(2);
    assert_eq!(viewfinder(&h).film, film);
    assert_eq!(slot(&mut h), 0, "the hotbar did not move");
    assert!(viewfinder(&h).raised());

    // The shot is of what the eye's camera draws: headless, into a picture
    h.draw_off_screen();
    click(&mut h, MouseButton::Left);
    h.wait_until("the photo printed", SERVER, |w| photo(w).is_some());
    let (photo_slot, id) = photo(h.world()).unwrap();
    h.wait_until("the print received", SCREEN, |w| {
        w.resource::<Prints>().picture(id).is_some()
    });
    h.frames(5);
    h.snapshot("shot");

    // Lowered, the photo in hand shows its print
    click(&mut h, MouseButton::Right);
    assert!(!viewfinder(&h).raised(), "the right button lowers it");
    let key = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ][photo_slot as usize];
    h.key_down(key);
    h.frames(1);
    h.key_up(key);
    h.wait_for(
        &super::locator::Locator::marker::<crate::photo::HeldPrint>(),
        SCREEN,
    );
    h.snapshot("photo_in_hand");
    h.assert_layout_sane();
}
