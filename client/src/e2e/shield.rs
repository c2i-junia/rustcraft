//! The shield raised is seen: in first person it comes up before the eye, from the hand that
//! holds it, and the model holds it up before its body for the others; a player who dies bursts
//! where the server says it died. Review pictures with `UI_SNAPSHOTS=1`: `shield_*` and
//! `burst_*`.

use bevy::prelude::*;
use shared::messages::PlayerSlain;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::Player;
use shared::world::ItemId;

use super::game::{enter_world, slot};
use super::harness::{Harness, SCREEN, SERVER};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::burst::{PlayerSlainSeen, Shard};
use crate::player::hand::HandMotion;
use crate::player::model::PlayerAnimation;
use crate::player::off_hand::OffHandViewModel;
use crate::player::{CurrentPlayerMarker, PlayerBody};

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

/// How far the shield in the off hand's view model is up, and the model's.
fn raised(w: &World) -> (f32, f32) {
    let mut hands = w
        .try_query_filtered::<&HandMotion, With<OffHandViewModel>>()
        .unwrap();
    let hand = hands.single(w).unwrap().shield;
    let mut bodies = w
        .try_query_filtered::<&PlayerAnimation, With<CurrentPlayerMarker>>()
        .unwrap();
    (hand, bodies.single(w).unwrap().shield)
}

fn shards(w: &World) -> usize {
    w.try_query::<&Shard>().map_or(0, |mut q| q.iter(w).count())
}

/// Puts the camera `distance` blocks ahead of the player, looking back at it.
fn look_at_the_player(h: &mut Harness, distance: f32) {
    let at = player(h.world()).position;
    let w = h.world_mut();
    let (camera, transform) = w
        .query_filtered::<(Entity, &Transform), With<CameraController>>()
        .single(w)
        .map(|(camera, transform)| (camera, *transform))
        .unwrap();
    let front = at + transform.forward() * distance + Vec3::Y * 0.4;
    w.entity_mut(camera)
        .remove::<CameraController>()
        .insert(Transform::from_translation(front).looking_at(at, Vec3::Y));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_raised_shield_comes_up_before_the_eye_and_before_the_body_then_down_again() {
    let folder = GameFolder::new().with_world("Shield").with_items(
        "Shield",
        "Tester",
        &[(0, ItemId::IronSword, 1), (OFFHAND_SLOT, ItemId::Shield, 1)],
    );
    let mut h = enter_world(folder, "Shield");
    h.wait_until("the shield in the off hand", SERVER, |w| {
        slot(w, OFFHAND_SLOT).is_some_and(|(item, _)| item == ItemId::Shield)
    });
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.set_time("day");
    h.frames(30);
    h.snapshot("shield_lowered");

    h.button_down(MouseButton::Right);
    h.wait_until("the shield raised", SERVER, |w| player(w).shield_ms > 0);
    h.wait_until("the shield up before the eye and the body", SCREEN, |w| {
        let (hand, body) = raised(w);
        hand >= 1.0 && body > 0.95
    });
    h.snapshot("shield_first_person");

    // The others see it: the model holds it up, seen from ahead and from aside
    h.key_down(KeyCode::F5);
    h.frames(1);
    h.key_up(KeyCode::F5);
    h.frames(10);
    h.snapshot("shield_third_person_back");
    // from ahead, as who it faces sees it
    h.key_down(KeyCode::F5);
    h.frames(1);
    h.key_up(KeyCode::F5);
    h.frames(10);
    assert!(raised(h.world()).1 > 0.95, "still up");
    h.snapshot("shield_third_person_front");

    h.button_up(MouseButton::Right);
    h.wait_until("the shield down again", SCREEN, |w| raised(w) == (0.0, 0.0));
    h.snapshot("shield_third_person_lowered");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_player_the_server_says_died_bursts_where_it_died_and_the_pieces_go() {
    let mut h = enter_world(GameFolder::new().with_world("Burst"), "Burst");
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.set_time("day");
    h.key_down(KeyCode::F5);
    h.frames(1);
    h.key_up(KeyCode::F5);
    look_at_the_player(&mut h, 4.0);
    h.frames(10);
    let me = player(h.world());
    let died = PlayerSlain {
        id: me.id,
        at: me.position,
        yaw: 0.0,
        height: me.height,
    };
    // its body out of the way, as the model of a dead player is (`model::hide_bodies`)
    let w = h.world_mut();
    let bodies: Vec<Entity> = w
        .query_filtered::<Entity, With<PlayerBody>>()
        .iter(w)
        .collect();
    for body in bodies {
        w.entity_mut(body).insert(Visibility::Hidden);
    }
    h.world_mut().write_message(PlayerSlainSeen(died));
    h.wait_until("the body bursting", SCREEN, |w| shards(w) > 0);
    h.snapshot("burst_flash");
    h.frames(8);
    h.snapshot("burst_flying");
    h.frames(20);
    h.snapshot("burst_falling");
    h.wait_until("the pieces gone", SCREEN, |w| shards(w) == 0);
}
