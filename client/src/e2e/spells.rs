//! The spells: the ready glyph cast by the right button, the view free while it charges; the
//! spell wheel held (R), the view frozen, a glyph picked with the mouse, the mouse wheel or a key
//! 1 to 8, never cast nor paid for, the hotbar left alone, drawn about the crosshair while the
//! player walks; the right button closing it unchanged; a tap of the wheel swapping back;
//! sparks; a charge cancelled; a grand glyph held.

use std::time::Duration;

use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use shared::players::spells::Glyph;
use shared::players::spells::{Spell, MAX_ETHER};
use shared::players::Player;
use shared::world::ItemId;

use super::game::enter_world;
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::spells::{Phase, Ring, WheelPlaque};
use crate::ui::hud::hotbar::Hotbar;
use crate::world::GraphicsSettings;

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

fn ether(h: &Harness) -> f32 {
    player(h.world()).spellbook.ether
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

fn slot(w: &World) -> u32 {
    let mut hotbars = w.try_query::<&Hotbar>().unwrap();
    hotbars.single(w).unwrap().selected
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

/// Holds the spell wheel past the grace of a tap, in which the mouse is not read.
fn hold_wheel(h: &mut Harness) {
    h.key_down(KeyCode::KeyR);
    assert!(ring(h.world()).wheel_open(), "the wheel shows at once");
    // 7 frames of 16 ms: past the 90 ms in which the mouse is not read
    h.frames(6);
}

#[track_caller]
fn assert_nothing_paid(h: &Harness, what: &str) {
    let ether = ether(h);
    assert!(ether >= MAX_ETHER - 0.5, "{what}: {ether}");
}

/// How far the middle of the wheel is from the middle of the window, where the crosshair is, in
/// physical px.
fn off_the_crosshair(h: &mut Harness) -> f32 {
    let plaque = h.rect_of(&L::marker::<WheelPlaque>()).center();
    let world = h.world_mut();
    let mut windows = world.query_filtered::<&Window, With<bevy::window::PrimaryWindow>>();
    let middle = windows.single(world).unwrap().physical_size().as_vec2() / 2.0;
    plaque.distance(middle)
}

/// Right, toward the gust on the wheel (the third glyph of `RING`), past the middle.
const TOWARD_GUST: Vec2 = Vec2::new(80.0, 0.0);

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_ready_glyph_casts_and_the_spell_wheel_changes_it_without_a_cast() {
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
    assert_eq!(ring(h.world()).active(), Glyph::Fire, "the fire is ready");
    assert!(!ring(h.world()).wheel_open());
    assert_eq!(slot(h.world()), 0);
    h.snapshot("staff_in_hand");
    steady_time(&mut h, true);

    // the right button: the fire charges at once, and the view stays free
    let before = look(h.world());
    h.button_down(MouseButton::Right);
    assert_eq!(ring(h.world()).phase, Phase::Charging(Glyph::Fire));
    assert!(!ring(h.world()).frozen());
    flick(&mut h, Vec2::new(40.0, 0.0));
    assert_ne!(look(h.world()), before, "the view turns while charging");
    h.frames(10);
    h.snapshot("charging");
    h.button_up(MouseButton::Right);
    h.wait_until("the firebolt paid for", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 10.0
    });
    let paid = MAX_ETHER - ether(&h);
    let cost = Spell::Glyph(Glyph::Fire).cost(false);
    assert!(
        (paid - cost).abs() < 0.5,
        "a firebolt costs its plain price, no surcharge: {paid} for {cost}"
    );
    h.frames(3);
    h.snapshot("released");
    h.frames(10);
    h.snapshot("burst");

    // the wheel held: the view frozen, the gust lit, back to the middle, nothing changes
    h.wait_until("the ether back", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    hold_wheel(&mut h);
    assert!(ring(h.world()).frozen());
    assert_eq!(ring(h.world()).highlighted(), None);
    h.frames(4);
    h.snapshot("wheel_open");
    // drawn on the screen about the crosshair, and staying there while the player walks
    h.wait_for(&L::marker::<WheelPlaque>(), SCREEN);
    h.key_down(KeyCode::KeyW);
    for _ in 0..12 {
        h.frames(1);
        let off = off_the_crosshair(&mut h);
        assert!(off < 1.0, "the wheel drifts off the crosshair by {off} px");
    }
    h.key_up(KeyCode::KeyW);
    let before = look(h.world());
    flick(&mut h, TOWARD_GUST);
    assert_eq!(look(h.world()), before, "the view stays still on the wheel");
    assert_eq!(ring(h.world()).highlighted(), Some(Glyph::Gust));
    h.frames(5);
    h.snapshot("wheel_aimed");
    flick(&mut h, -TOWARD_GUST);
    assert!(ring(h.world()).pointer.length() < 45.0);
    assert_eq!(ring(h.world()).highlighted(), None);
    h.key_up(KeyCode::KeyR);
    assert!(!ring(h.world()).wheel_open());
    assert_eq!(
        ring(h.world()).active(),
        Glyph::Fire,
        "let go in the middle"
    );
    assert_eq!(ring(h.world()).phase, Phase::Idle);
    h.frames(10);
    assert_nothing_paid(&h, "the wheel casts nothing");

    // the wheel held, the gust lit, the right button: closed, nothing changed, nothing charged
    hold_wheel(&mut h);
    flick(&mut h, TOWARD_GUST);
    assert_eq!(ring(h.world()).highlighted(), Some(Glyph::Gust));
    h.button_down(MouseButton::Right);
    assert!(
        !ring(h.world()).wheel_open(),
        "the right button closes the wheel"
    );
    assert_eq!(ring(h.world()).phase, Phase::Spent, "and charges nothing");
    h.frames(5);
    h.key_up(KeyCode::KeyR);
    h.button_up(MouseButton::Right);
    h.frames(5);
    assert_eq!(ring(h.world()).active(), Glyph::Fire);
    assert_eq!(ring(h.world()).phase, Phase::Idle);
    assert_nothing_paid(&h, "a wheel closed by the right button casts nothing");

    // the wheel held, pushed toward the gust and let go: the gust is ready, nothing cast
    hold_wheel(&mut h);
    flick(&mut h, TOWARD_GUST);
    assert_eq!(ring(h.world()).highlighted(), Some(Glyph::Gust));
    h.key_up(KeyCode::KeyR);
    assert_eq!(ring(h.world()).active(), Glyph::Gust);
    assert_eq!(ring(h.world()).phase, Phase::Idle);
    h.frames(10);
    assert_nothing_paid(&h, "a glyph picked is not cast");

    // the right button now charges the gust; the left button cancels it
    h.button_down(MouseButton::Right);
    assert_eq!(ring(h.world()).phase, Phase::Charging(Glyph::Gust));
    h.frames(5);
    h.button_down(MouseButton::Left);
    assert_eq!(ring(h.world()).phase, Phase::Spent);
    h.button_up(MouseButton::Left);
    h.button_up(MouseButton::Right);
    h.frames(20);
    assert_eq!(ring(h.world()).phase, Phase::Idle);
    assert_nothing_paid(&h, "nothing cast after a cancel");

    // a quick tap, the mouse moving within its grace: back to the fire, the view still
    let before = look(h.world());
    h.key_down(KeyCode::KeyR);
    h.world_mut()
        .write_message(MouseMotion { delta: TOWARD_GUST });
    h.frames(1);
    assert_eq!(ring(h.world()).highlighted(), None, "no glyph lit by a tap");
    h.key_up(KeyCode::KeyR);
    assert_eq!(look(h.world()), before);
    assert!(!ring(h.world()).wheel_open());
    assert_eq!(ring(h.world()).active(), Glyph::Fire, "a tap swaps back");
    h.frames(10);
    assert_nothing_paid(&h, "a tap casts nothing");

    // R and 3: the gust at once, the wheel closed, the staff still in hand
    h.key_down(KeyCode::KeyR);
    h.key_down(KeyCode::Digit3);
    assert_eq!(ring(h.world()).active(), Glyph::Gust);
    assert!(!ring(h.world()).wheel_open());
    assert_eq!(slot(h.world()), 0, "the key picks a glyph, not a slot");
    h.key_up(KeyCode::Digit3);
    h.key_up(KeyCode::KeyR);
    assert_eq!(ring(h.world()).active(), Glyph::Gust);
    assert_eq!(slot(h.world()), 0);
    h.frames(10);
    assert_nothing_paid(&h, "a key casts nothing");
    // and a tap back to the fire
    h.press(KeyCode::KeyR);
    assert_eq!(ring(h.world()).active(), Glyph::Fire);

    // the mouse wheel turns the lit glyph, the hotbar stays; let go, it is ready
    h.key_down(KeyCode::KeyR);
    h.scroll(-1.0);
    assert_eq!(ring(h.world()).highlighted(), Some(Glyph::Gust));
    // over the glyphs not known (only the fire and the gust are)
    h.scroll(-1.0);
    assert_eq!(ring(h.world()).highlighted(), Some(Glyph::Fire));
    h.scroll(1.0);
    assert_eq!(ring(h.world()).highlighted(), Some(Glyph::Gust));
    assert_eq!(slot(h.world()), 0, "the mouse wheel turns the spells");
    h.frames(20);
    h.key_up(KeyCode::KeyR);
    assert_eq!(ring(h.world()).active(), Glyph::Gust);
    assert_eq!(ring(h.world()).phase, Phase::Idle);
    assert_eq!(slot(h.world()), 0);
    h.frames(10);
    assert_nothing_paid(&h, "the mouse wheel casts nothing");
    // R and 2: the fire again
    h.key_down(KeyCode::KeyR);
    h.press(KeyCode::Digit2);
    h.key_up(KeyCode::KeyR);
    assert_eq!(ring(h.world()).active(), Glyph::Fire);
    assert_eq!(slot(h.world()), 0);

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
    h.wait_until("the grand spell charged", SERVER, |w| ring(w).grand());
    h.snapshot("charged_grand");
    h.button_up(MouseButton::Right);
    h.wait_until("the meteor paid for", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 40.0
    });
    h.frames(30);
    h.snapshot("meteor_called");

    // under a render scale below 100 %, the wheel still about the crosshair
    h.world_mut()
        .resource_mut::<GraphicsSettings>()
        .set_render_scale(75);
    h.frames(10);
    hold_wheel(&mut h);
    h.frames(4);
    h.snapshot("ring_open_scaled");
    // held past a tap (250 ms), let go in the middle: the fire stays
    h.frames(10);
    h.key_up(KeyCode::KeyR);
    assert_eq!(ring(h.world()).active(), Glyph::Fire);
    h.frames(10);
    steady_time(&mut h, false);
}
