//! The spells: a glyph traced with the mouse, its bolt and its burst; sparks; a grand glyph.

use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use shared::players::spells::{Spell, MAX_ETHER};
use shared::players::Player;
use shared::world::ItemId;

use super::game::enter_world;
use super::harness::{Harness, SERVER};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;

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

/// Moves the mouse through `corners`, from `at`, where the cursor of ink is, a few pixels a
/// frame.
fn trace(h: &mut Harness, mut at: Vec2, corners: &[Vec2]) {
    for corner in corners {
        let steps = (at.distance(*corner) / 12.0).ceil().max(1.0) as usize;
        let step = (*corner - at) / steps as f32;
        for _ in 0..steps {
            h.world_mut().write_message(MouseMotion { delta: step });
            h.frames(1);
        }
        at = *corner;
    }
}

/// The corners of a triangle `size` px high, from its top, which the cursor starts at.
fn triangle(size: f32) -> [Vec2; 3] {
    [
        Vec2::new(-0.6 * size, size),
        Vec2::new(0.6 * size, size),
        Vec2::ZERO,
    ]
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_traced_glyph_casts_its_spell_and_a_click_a_spark() {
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

    // a triangle: the firebolt, the view frozen while it is traced
    let look = |w: &World| {
        let mut cameras = w.try_query::<&CameraController>().unwrap();
        let camera = cameras.single(w).unwrap();
        (camera.angle_x, camera.angle_y)
    };
    let before = look(h.world());
    h.button_down(MouseButton::Right);
    h.frames(2);
    let corners = triangle(160.0);
    trace(&mut h, Vec2::ZERO, &corners[..2]);
    h.snapshot("tracing");
    trace(&mut h, corners[1], &corners[2..]);
    assert_eq!(
        look(h.world()),
        before,
        "the view stays still while tracing"
    );
    assert!(h.world().resource::<crate::spells::Trace>().active);
    h.button_up(MouseButton::Right);
    h.wait_until("the firebolt paid for", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 10.0
    });
    h.frames(3);
    h.snapshot("released");
    h.frames(10);
    h.snapshot("burst");

    // the left button: sparks, while it is held
    h.wait_until("the ether back", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    h.button_down(MouseButton::Left);
    h.wait_until("sparks cast", SERVER, |w| {
        player(w).spellbook.ether <= MAX_ETHER - 2.0 * Spell::Spark.cost(false)
    });
    h.snapshot("sparks");
    h.button_up(MouseButton::Left);

    // a large triangle: the meteor
    h.wait_until("the ether back again", SERVER, |w| {
        player(w).spellbook.ether >= MAX_ETHER - 0.5
    });
    aim(&mut h, 0.08);
    h.frames(5);
    h.button_down(MouseButton::Right);
    h.frames(2);
    trace(&mut h, Vec2::ZERO, &triangle(420.0));
    assert!(h.world().resource::<crate::spells::Trace>().grand);
    h.snapshot("tracing_grand");
    h.button_up(MouseButton::Right);
    h.wait_until("the meteor paid for", SERVER, |w| {
        player(w).spellbook.ether < MAX_ETHER - 40.0
    });
    h.frames(30);
    h.snapshot("meteor_called");
}
