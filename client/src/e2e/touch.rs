//! The game played with the fingers (`crate::input::touch`): the look, the joystick, the taps and
//! long presses on the world, the buttons over the game, the inventory, and nothing left pressed.

use accesskit::Role;
use bevy::prelude::*;
use bevy::ui::{ScrollPosition, UiGlobalTransform};
use shared::world::ItemId;

use super::game::{aimed_cells, enter_world, floating, is_block, slot};
use super::harness::{Harness, SCREEN, SERVER, STARTUP};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::input::data::GameAction;
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::InventoryRoot;
use crate::ui::menus::settings::controls::{KeySlot, PRESS_A_KEY};
use crate::ui::widgets::slot::SlotNumber;

/// Where a finger looks: right of the middle, clear of the HUD.
fn look_point(h: &mut Harness) -> Vec2 {
    let window = h.window_size();
    Vec2::new(window.x * 0.7, window.y * 0.45)
}

/// Where the left thumb lands for the joystick.
fn stick_point(h: &mut Harness) -> Vec2 {
    let window = h.window_size();
    Vec2::new(window.x * 0.15, window.y * 0.7)
}

impl Harness {
    /// The size of the window, in physical pixels.
    fn window_size(&mut self) -> Vec2 {
        let world = self.world_mut();
        world
            .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
            .single(world)
            .unwrap()
            .physical_size()
            .as_vec2()
    }

    /// The camera and the local player.
    fn camera_and_player(&mut self) -> (Entity, Entity) {
        let world = self.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        let player = world
            .query_filtered::<Entity, With<CurrentPlayerMarker>>()
            .single(world)
            .unwrap();
        (camera, player)
    }
}

/// The key the player bound `action` to first.
fn key_of(w: &World, action: GameAction) -> KeyCode {
    w.resource::<KeyMap>().map[&action][0]
}

/// Whether a key or a mouse button is down.
fn anything_pressed(w: &World) -> bool {
    w.resource::<ButtonInput<KeyCode>>()
        .get_pressed()
        .next()
        .is_some()
        || w.resource::<ButtonInput<MouseButton>>()
            .get_pressed()
            .next()
            .is_some()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_drag_looks_the_joystick_walks_and_nothing_stays_pressed() {
    let folder = GameFolder::new().with_peaceful_world("Fingers");
    let mut h = enter_world(folder, "Fingers");
    let (camera, player) = h.camera_and_player();
    h.use_touch();
    // settled on the ground
    h.frames(30);

    // A drag across the look side turns the camera
    let angle = |h: &Harness| h.world().get::<CameraController>(camera).unwrap().angle_x;
    let before = angle(&h);
    let from = look_point(&mut h);
    h.touch_drag(1, from, from + Vec2::new(from.x * 0.2, 0.0), 4);
    assert_ne!(angle(&h), before, "a drag of a finger turns the camera");
    assert!(!anything_pressed(h.world()), "a drag presses nothing");

    // The thumb pushed up walks forward, and lets go of the key when it lifts
    let forward = key_of(h.world(), GameAction::MoveForward);
    let start = h.world().get::<Transform>(player).unwrap().translation;
    let thumb = stick_point(&mut h);
    let pushed = thumb - Vec2::new(0.0, h.window_size().y * 0.06);
    h.touch_down(2, thumb);
    h.touch_move(2, pushed);
    assert!(h
        .world()
        .resource::<ButtonInput<KeyCode>>()
        .pressed(forward));
    h.wait_until("the player walked", SERVER, |w| {
        let at = w.get::<Transform>(player).unwrap().translation;
        at.xz().distance(start.xz()) > 1.0
    });
    h.touch_up(2, pushed);
    assert!(
        !anything_pressed(h.world()),
        "the thumb lifted, nothing stays pressed"
    );

    // A thumb lost by the system lets go too
    h.touch_down(2, thumb);
    h.touch_move(2, pushed);
    assert!(h
        .world()
        .resource::<ButtonInput<KeyCode>>()
        .pressed(forward));
    h.touch_cancel(2, pushed);
    assert!(
        !anything_pressed(h.world()),
        "the thumb lost, nothing stays pressed"
    );

    // A dialog opened while the thumb walks lets go of everything
    h.touch_down(2, thumb);
    h.touch_move(2, pushed);
    assert!(h
        .world()
        .resource::<ButtonInput<KeyCode>>()
        .pressed(forward));
    // for review (`UI_SNAPSHOTS=1`): the thumb on the joystick, the group of More open, on a
    // screen and on a phone held sideways
    h.tap(&L::role_lang(Role::Button, "touch.more"));
    assert!(h.is_visible(&L::role_lang(Role::Button, "touch.drop")));
    h.snapshot("touch-controls");
    h.resize(1333, 600);
    h.frames(2);
    h.snapshot("touch-controls-phone");
    assert!(h
        .world()
        .resource::<ButtonInput<KeyCode>>()
        .pressed(forward));
    h.tap(&L::role_lang(Role::Button, "touch.pause"));
    h.wait_for(&L::role_lang(Role::Button, "pause.back"), SCREEN);
    h.frames(1);
    assert!(
        !anything_pressed(h.world()),
        "a dialog open, nothing stays pressed"
    );
    h.touch_up(2, pushed);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_tap_places_a_block_and_a_long_press_breaks_it() {
    let folder = GameFolder::new().with_peaceful_world("Taps").with_items(
        "Taps",
        "Tester",
        &[(0, ItemId::Dirt, 1)],
    );
    let mut h = enter_world(folder, "Taps");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Dirt, 1))
    });
    let (camera, player) = h.camera_and_player();
    h.use_touch();

    // Look down at the ground ahead, once settled on it
    h.world_mut()
        .get_mut::<CameraController>(camera)
        .unwrap()
        .angle_y = 0.9;
    h.wait_until("the ground within reach", SERVER, |w| {
        aimed_cells(w, camera, player).is_some_and(|(target, _)| {
            let centre = w.get::<Transform>(player).unwrap().translation;
            target.as_vec3().distance(centre) < 3.
        })
    });
    h.frames(30);

    // A tap uses the dirt in hand: it is placed
    let (_, placed) = aimed_cells(h.world(), camera, player).unwrap();
    let at = look_point(&mut h);
    h.tap_at(at);
    h.wait_until("the placed dirt", SERVER, |w| {
        is_block(w, placed) && slot(w, 0).is_none()
    });
    h.frames(5);
    assert_eq!(aimed_cells(h.world(), camera, player).unwrap().0, placed);
    assert!(!anything_pressed(h.world()), "a tap leaves nothing pressed");

    // A finger held still on it mines it
    h.touch_down(1, at);
    h.wait_until("the mined dirt to break", SERVER, |w| !is_block(w, placed));
    h.touch_up(1, at);
    assert!(
        !anything_pressed(h.world()),
        "the finger lifted, nothing stays pressed"
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_inventory_button_opens_it_taps_move_a_stack_and_the_key_hints_hide() {
    let folder = GameFolder::new().with_peaceful_world("Pockets").with_items(
        "Pockets",
        "Tester",
        &[(10, ItemId::Dirt, 5)],
    );
    let mut h = enter_world(folder, "Pockets");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 10) == Some((ItemId::Dirt, 5))
    });

    // The digits of the hotbar name keys: hidden while the fingers play, back with a key
    assert!(h.is_visible(&L::marker::<SlotNumber>()));
    h.use_touch();
    assert!(!h.is_visible(&L::marker::<SlotNumber>()));
    h.press(KeyCode::ShiftLeft);
    assert!(h.is_visible(&L::marker::<SlotNumber>()));
    assert!(!h.is_visible(&L::role_lang(Role::Button, "touch.inventory")));
    h.use_touch();
    assert!(!h.is_visible(&L::marker::<SlotNumber>()));

    // A tap on a slot of the hotbar selects it
    h.tap(&L::cell(2));
    h.wait_until("the third slot selected", SCREEN, |w| {
        w.try_query::<&Hotbar>()
            .and_then(|mut hotbar| hotbar.single(w).ok().map(|hotbar| hotbar.selected))
            == Some(2)
    });

    // Its button opens the inventory
    h.wait_for(&L::role_lang(Role::Button, "touch.inventory"), SCREEN);
    h.tap(&L::role_lang(Role::Button, "touch.inventory"));
    h.wait_for(&L::marker::<InventoryRoot>(), SCREEN);
    h.snapshot("touch-inventory");

    // A tap takes a stack, another puts it down
    h.tap(&L::cell(10));
    h.wait_until("the dirt held", SERVER, |w| {
        floating(w) == Some((ItemId::Dirt, 5))
    });
    h.tap(&L::cell(20));
    h.wait_until("the dirt in slot 20", SERVER, |w| {
        slot(w, 20) == Some((ItemId::Dirt, 5)) && slot(w, 10).is_none()
    });
    assert!(!anything_pressed(h.world()), "a tap leaves nothing pressed");

    // The close button closes it
    h.wait_for(&L::role_lang(Role::Button, "touch.close"), SCREEN);
    h.tap(&L::role_lang(Role::Button, "touch.close"));
    h.frames(1);
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::role_lang(Role::Button, "pause.back")));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_drag_scrolls_a_list_of_the_menus_without_clicking_the_button_it_began_on() {
    let mut h = Harness::new();
    h.use_touch();
    h.wait_for(&L::lang("home.settings"), STARTUP);
    h.tap(&L::lang("home.settings"));
    h.wait_for(&L::marker::<KeySlot>(), SCREEN);
    let scrolled = |w: &mut World| {
        w.query_filtered::<&ScrollPosition, With<bevy::ui_widgets::ScrollArea>>()
            .iter(w)
            .map(|position| position.y)
            .fold(0.0, f32::max)
    };
    assert_eq!(scrolled(h.world_mut()), 0.0);

    // Up from a key in the middle of the list: the list follows the finger, which lifts over
    // the same key
    let height = h.window_size().y;
    let centre = |h: &Harness, slot: Entity| {
        h.world()
            .get::<UiGlobalTransform>(slot)
            .unwrap()
            .translation
    };
    let slot = h
        .find(&L::marker::<KeySlot>())
        .into_iter()
        .min_by(|&a, &b| {
            let off = |slot| (centre(&h, slot).y - height / 2.0).abs();
            off(a).total_cmp(&off(b))
        })
        .unwrap();
    let from = centre(&h, slot);
    let to = from - Vec2::new(0.0, height * 0.15);
    h.touch_down(1, from);
    for step in 1..=4 {
        h.touch_move(1, from.lerp(to, step as f32 / 4.0));
    }
    // still for a moment, as a finger is before it lifts
    h.frames(3);
    h.touch_up(1, to);
    h.frames(2);
    assert!(scrolled(h.world_mut()) > 0.0, "the list scrolled");
    assert!(
        !h.is_visible(&L::lang(PRESS_A_KEY)),
        "the key the drag began on waits for no key"
    );

    // A tap on it does click it
    let at = centre(&h, slot);
    h.tap_at(at);
    h.wait_for(&L::lang(PRESS_A_KEY), SCREEN);
}
