//! The Ember Wings: worn, they show folded on the back of the model and their three flaps over
//! the hotbar; a jump while falling spreads them, and one while gliding beats them and spends a
//! flap.

use bevy::prelude::*;
use shared::players::armour::ArmourPiece;
use shared::players::constants::FLAPS;
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::{ItemId, ItemStack};

use super::game::enter_world;
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::armour::WornMesh;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::wings::{flaps_label, FlapsBar};

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

impl Harness {
    /// The label the feathers of the flaps give the accessibility tree.
    fn flaps_label(&mut self) -> String {
        let bar = self.get(&L::marker::<FlapsBar>());
        self.world()
            .get::<AccessibleLabel>(bar)
            .map(|label| label.0.clone())
            .unwrap_or_default()
    }
}

/// Pictures the player from `offset`, with the camera freed of it, at once: a glider moves on.
fn picture(h: &mut Harness, offset: Vec3, name: &str) {
    let w = h.world_mut();
    let mut cameras = w.query_filtered::<Entity, With<CameraController>>();
    let camera = cameras.single(w).unwrap();
    let at = player(h.world()).position;
    h.world_mut()
        .entity_mut(camera)
        .remove::<CameraController>()
        .insert(Transform::from_translation(at + offset).looking_at(at, Vec3::Y));
    h.frames(1);
    h.snapshot(name);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_wings_show_their_flaps_spread_to_glide_and_beat_on_a_flap() {
    let folder = GameFolder::new()
        .with_world("Wings")
        .with_player("Wings", "Tester", |player| {
            player.inventory.inner.insert(
                ArmourPiece::Chestplate.slot(),
                ItemStack {
                    item_id: ItemId::Elytra,
                    item_type: ItemId::Elytra.get_default_type(),
                    nb: 1,
                },
            );
        });
    let mut h = enter_world(folder, "Wings");
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.set_time("day");
    h.wait_until("the wings on the model", SCREEN, |w| {
        let mut worn = w.try_query_filtered::<(), With<WornMesh>>().unwrap();
        worn.iter(w).count() == 2
    });
    h.wait_for(&L::marker::<FlapsBar>(), SCREEN);
    assert_eq!(h.flaps_label(), flaps_label(FLAPS));
    h.frames(10);
    h.snapshot("flaps");
    // Folded along the back, seen from behind in third person
    for view in ["folded_back", "folded_front", "first_person"] {
        h.key_down(KeyCode::F5);
        h.frames(1);
        h.key_up(KeyCode::F5);
        h.frames(10);
        h.snapshot(view);
    }

    // Up in the air, a jump spreads them
    h.set_game_mode(GameMode::Creative);
    let ground = player(h.world()).position.y;
    h.double_jump();
    h.wait_until("the flight", SCREEN, |w| player(w).is_flying);
    h.key_down(KeyCode::Space);
    h.wait_until("30 blocks up", SERVER, |w| {
        player(w).position.y > ground + 30.0
    });
    h.key_up(KeyCode::Space);
    // In survival, out of the flight: a second press of jump soon after would toggle it again
    h.set_game_mode(GameMode::Survival);
    h.wait_until("falling", SERVER, |w| player(w).velocity.y < -2.0);
    h.press(KeyCode::Space);
    h.wait_until("the glide", SERVER, |w| player(w).is_gliding);
    assert_eq!(h.flaps_label(), flaps_label(FLAPS));

    // A press while gliding spends a flap
    h.frames(10);
    h.press(KeyCode::Space);
    h.wait_until("a flap spent", SERVER, |w| player(w).footwork.flaps == 1);
    h.frames(2);
    assert_eq!(h.flaps_label(), flaps_label(FLAPS - 1));
    h.key_down(KeyCode::F5);
    h.frames(1);
    h.key_up(KeyCode::F5);
    picture(&mut h, Vec3::new(0.0, 4.0, 3.0), "spread");
}
