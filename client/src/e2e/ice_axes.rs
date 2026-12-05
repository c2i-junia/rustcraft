//! The ice axes: one in each hand, a player who walks into a wall bites into it and climbs it,
//! the stamina gauge showing over the hotbar; back down on the ground, it lets go and the gauge
//! fills and goes.

use bevy::prelude::*;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::Player;
use shared::world::ItemId;

use super::game::{enter_world, slot};
use super::harness::{SCREEN, SERVER};
use super::seed::GameFolder;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::stamina::StaminaGauge;
use crate::world::ClientWorldMap;

/// A command of the probe's mod (`e2e::seed::GameFolder::with_probe`): a stone wall 5 wide and
/// 12 high, 2 blocks north of its author's feet.
const WALL: &str = "/probe fill -2 0 -2 2 11 -2 stone";

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

fn gauge_shown(w: &World) -> bool {
    let Some(mut query) = w.try_query_filtered::<&Visibility, With<StaminaGauge>>() else {
        return false;
    };
    query
        .iter(w)
        .any(|visibility| *visibility != Visibility::Hidden)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn two_ice_axes_climb_a_wall_and_the_stamina_shows_until_it_is_back() {
    let folder = GameFolder::new()
        .with_peaceful_world("Axes")
        .with_items(
            "Axes",
            "Tester",
            &[(0, ItemId::IceAxe, 1), (OFFHAND_SLOT, ItemId::IceAxe, 1)],
        )
        .with_probe();
    let mut h = enter_world(folder, "Axes");
    h.wait_until("an axe in the hand", SERVER, |w| {
        slot(w, 0) == Some((ItemId::IceAxe, 1))
    });
    h.wait_until("the player on the ground", SERVER, |w| {
        let blocks = &w.resource::<ClientWorldMap>().blocks;
        let player = player(w);
        let ground = blocks.get_height_ground(player.position);
        player.on_ground && ground > 0 && player.position.y < ground as f32 + 2.5
    });
    h.set_time("day");
    h.frames(30);
    let feet = player(h.world()).position.floor().as_ivec3();
    h.command(WALL);
    let cell = feet + IVec3::new(0, 1, -2);
    h.wait_until("the wall", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(cell)
            .is_some()
    });
    assert!(!gauge_shown(h.world()));
    // Facing the wall, level
    let ahead = cell.as_vec3() + Vec3::new(0.5, 0.5, 1.0);
    h.aim_at(ahead.with_y(player(h.world()).position.y + 0.7), cell);

    // Forward: into the wall, then up it
    let ground = player(h.world()).position.y;
    h.key_down(KeyCode::KeyW);
    h.wait_until("clinging to the wall", SERVER, |w| {
        player(w).footwork.cling.is_some()
    });
    h.wait_until("the gauge shown", SCREEN, gauge_shown);
    h.wait_until("climbed 3 blocks", SERVER, |w| {
        let player = player(w);
        player.footwork.cling.is_some() && player.position.y > ground + 3.0
    });
    h.key_up(KeyCode::KeyW);
    let climbing = player(h.world());
    assert!(
        climbing.footwork.climb_spent_ms > 0,
        "{:?}",
        climbing.footwork
    );
    h.snapshot("climbing");

    // Back: down to the ground, which lets go, and the stamina comes back
    h.key_down(KeyCode::KeyS);
    h.wait_until("down on the ground, let go", SERVER, |w| {
        let player = player(w);
        player.on_ground && player.footwork.cling.is_none()
    });
    h.key_up(KeyCode::KeyS);
    h.wait_until("the stamina back", SERVER, |w| {
        player(w).footwork.climb_spent_ms == 0
    });
    h.wait_until("the gauge gone", SCREEN, |w| !gauge_shown(w));
}
