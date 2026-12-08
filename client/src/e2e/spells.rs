//! The spells: a glyph flicked on the ring, its bolt and its burst; the ring shown to who waits;
//! sparks; a grand glyph held; a tap that casts the last glyph again.

use std::time::Duration;

use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use shared::players::spells::Glyph;
use shared::players::spells::{Spell, MAX_ETHER};
use shared::players::Player;
use shared::world::ItemId;

use super::game::enter_world;
use super::harness::{Harness, SERVER};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::spells::{Phase, Ring};
use crate::world::GraphicsSettings;

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

fn aim(h: &mut Harness, pitch: f32) {
    let w = h.world_mut();
    let mut cameras = w.query::<&mut CameraController>();
    cameras.single_mut(w).unwrap().angle_y = pitch;
}

fn look(w: &World) -> (f32, f32) {
    let mut cameras = w.try_query::<&CameraController>().unwrap();
    let camera = cameras.single(w).unwrap();
    (camera.angle_x, camera.angle_y)
}

fn ring(w: &World) -> &Ring {
    w.resource::<Ring>()
}

/// Moves the mouse by `by`, over a few frames.
fn flick(h: &mut Harness, by: Vec2) {
    for _ in 0..3 {
        h.world_mut().write_message(MouseMotion { delta: by / 3.0 });
        h.frames(1);
    }
}

/// Frames of 16 ms each, whatever the machine: the gestures are timed.
fn steady_time(h: &mut Harness, on: bool) {
    h.world_mut().insert_resource(if on {
        TimeUpdateStrategy::ManualDuration(Duration::from_millis(16))
    } else {
        TimeUpdateStrategy::Automatic
    });
}

/// Up and to the right, toward the fire on the ring.
const UP_RIGHT: Vec2 = Vec2::new(30.0, -30.0);

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_glyph_flicked_on_the_ring_casts_its_spell_and_a_click_a_spark() {
    let folder = GameFolder::new().with_world("Wizardry").with_items(
        "Wizardry",
        "Tester",
        &[(0, ItemId::WizardStaff, 1)],
    );
    let mut h = enter_world(folder, "Wizardry");
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.set_time("day");
    h.wait_until("the staff in hand", SERVER, |w| {
        player(w).inventory.inner.contains_key(&0)
    });
    aim(&mut h, 0.35);
    h.frames(20);
    h.snapshot("staff_in_hand");
    steady_time(&mut h, true);

    // a flick up and to the right: the fire, the view frozen until it is picked, free after
    let before = look(h.world());
    h.button_down(MouseButton::Right);
    assert!(ring(h.world()).frozen());
    h.world_mut().write_message(MouseMotion {
        delta: UP_RIGHT * 0.3,
    });
    h.frames(1);
    assert_eq!(
        look(h.world()),
        before,
        "the view stays still while choosing"
    );
    flick(&mut h, UP_RIGHT * 0.7);
    assert_eq!(ring(h.world()).phase, Phase::Charging(Glyph::Fire));
    h.world_mut().write_message(MouseMotion {
        delta: Vec2::new(40.0, 0.0),
    });
    h.frames(1);
    assert_ne!(
        look(h.world()),
        before,
        "the view turns once the glyph is picked"
    );
    h.frames(10);
    h.snapshot("charging");
    h.button_up(MouseButton::Right);
    h.wait_until("the firebolt paid for", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 10.0
    });
    h.frames(3);
    h.snapshot("released");
    h.frames(10);
    h.snapshot("burst");

    // held without a flick: the ring shows, with the names; released in the middle, nothing
    h.wait_until("the ether back", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    h.button_down(MouseButton::Right);
    h.wait_until("the ring shown", SERVER, |w| ring(w).open);
    h.frames(10);
    h.snapshot("ring_open");
    // pushed toward the fire, not far enough to pick it: lit on the ring
    flick(&mut h, UP_RIGHT * 0.6);
    assert_eq!(ring(h.world()).aimed(), Some(Glyph::Fire));
    assert!(ring(h.world()).frozen());
    h.frames(5);
    h.snapshot("ring_aimed");
    flick(&mut h, -UP_RIGHT * 0.6);
    h.button_up(MouseButton::Right);
    h.frames(10);
    assert_eq!(ring(h.world()).phase, Phase::Idle);
    assert!(
        player(h.world()).spellbook.ether >= MAX_ETHER - 0.5,
        "nothing cast"
    );

    // the left button: sparks, while it is held
    steady_time(&mut h, false);
    h.button_down(MouseButton::Left);
    h.wait_until("sparks cast", SERVER, |w| {
        player(w).spellbook.ether <= MAX_ETHER - 2.0 * Spell::Spark.cost(false)
    });
    h.snapshot("sparks");
    h.button_up(MouseButton::Left);

    // the fire held: the meteor
    h.wait_until("the ether back again", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    steady_time(&mut h, true);
    aim(&mut h, 0.08);
    h.frames(5);
    h.button_down(MouseButton::Right);
    flick(&mut h, UP_RIGHT);
    h.wait_until("the grand spell charged", SERVER, |w| ring(w).grand());
    h.snapshot("charged_grand");
    h.button_up(MouseButton::Right);
    h.wait_until("the meteor paid for", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 40.0
    });
    h.frames(30);
    h.snapshot("meteor_called");

    // a tap: the last glyph again, not grand, for a quarter more
    h.wait_until("the ether back once more", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    h.button_down(MouseButton::Right);
    h.button_up(MouseButton::Right);
    h.wait_until("the firebolt cast again", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 10.0
    });
    let ether = player(h.world()).spellbook.ether;
    assert!(
        ether > MAX_ETHER - 40.0,
        "a tap casts the last glyph, not its grand spell: {ether}"
    );

    // a left click while choosing cancels
    h.wait_until("the ether back at last", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    h.button_down(MouseButton::Right);
    flick(&mut h, UP_RIGHT);
    h.button_down(MouseButton::Left);
    assert_eq!(ring(h.world()).phase, Phase::Spent);
    h.button_up(MouseButton::Left);
    h.button_up(MouseButton::Right);
    h.frames(20);
    assert!(
        player(h.world()).spellbook.ether >= MAX_ETHER - 0.5,
        "nothing cast after a cancel"
    );

    // under a render scale below 100 %, the ring still about the crosshair
    h.world_mut()
        .resource_mut::<GraphicsSettings>()
        .set_render_scale(75);
    h.frames(10);
    h.button_down(MouseButton::Right);
    h.wait_until("the ring shown again", SERVER, |w| ring(w).open);
    h.frames(10);
    h.snapshot("ring_open_scaled");
    h.button_up(MouseButton::Right);
    h.frames(10);
    steady_time(&mut h, false);
}
