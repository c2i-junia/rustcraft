//! The chain grapple, worn in the active slot and shown beside the hotbar: aimed at an
//! overhang, a mark on the point says it would catch there; a press of the key of the accessory
//! (V) throws the hook, which catches and draws its chain from the hand, and holds on its own;
//! the key held pulls the player up off the ground; a press of jump lets go and the chain is
//! gone. It never wears.

use bevy::prelude::*;
use shared::players::accessories::ACTIVE_SLOT;
use shared::players::constants::ROPE_MIN_LENGTH;
use shared::players::{Inventory, Player};
use shared::world::ItemId;

use super::game::enter_world;
use super::harness::{SCREEN, SERVER};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::grapple::{ChainLink, GrappleHook};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::active_accessory::ActiveAccessorySlot;
use crate::ui::hud::grapple_mark::{GrappleMark, MarkLook};
use crate::world::ClientWorldMap;

/// A command of the probe's mod (`e2e::seed::GameFolder::with_probe`): a stone roof 5 wide, 7
/// blocks over the feet of its author, from 5 to 9 blocks north of it.
const ROOF: &str = "/probe fill -2 7 -9 2 7 -5 stone";

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

/// What the mark of the grapple shows.
fn mark(w: &World) -> MarkLook {
    let Some(mut query) = w.try_query_filtered::<&MarkLook, With<GrappleMark>>() else {
        return MarkLook::Hidden;
    };
    query.iter(w).next().copied().unwrap_or_default()
}

/// How many of `M` are shown.
fn shown<M: Component>(w: &World) -> usize {
    let Some(mut query) = w.try_query_filtered::<&Visibility, With<M>>() else {
        return 0;
    };
    query
        .iter(w)
        .filter(|visibility| **visibility != Visibility::Hidden)
        .count()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_grapple_hooks_an_overhang_draws_its_chain_pulls_and_lets_go() {
    let folder = GameFolder::new()
        .with_peaceful_world("Grapple")
        .with_items(
            "Grapple",
            "Tester",
            &[(ACTIVE_SLOT, ItemId::ChainGrapple, 1)],
        )
        .with_probe();
    let mut h = enter_world(folder, "Grapple");
    h.wait_until("the grapple worn", SERVER, |w| {
        w.resource::<Inventory>().active() == Some(ItemId::ChainGrapple)
    });
    h.wait_until("the grapple beside the hotbar", SCREEN, |w| {
        shown::<ActiveAccessorySlot>(w) == 1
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
    h.command(ROOF);
    let cell = feet + IVec3::new(0, 7, -7);
    h.wait_until("the roof", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(cell)
            .is_some()
    });
    let anchor = cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    h.aim_at(anchor, cell);
    h.wait_until("the mark on the point", SCREEN, |w| {
        shown::<GrappleMark>(w) == 1 && mark(w) == MarkLook::Catch { ledge: false }
    });
    h.snapshot("aimed");

    // A press of the key of the accessory throws the hook: it catches under the roof, the chain
    // shows, and holds the key let go
    let standing = player(h.world()).position.y;
    h.key_down(KeyCode::KeyV);
    h.wait_until("the hook caught", SERVER, |w| {
        player(w).footwork.rope.is_some()
    });
    h.key_up(KeyCode::KeyV);
    let rope = player(h.world()).footwork.rope.unwrap();
    assert_eq!(rope.block, cell);
    assert!((rope.anchor.y - cell.y as f32).abs() < 1e-3, "{rope:?}");
    h.wait_until("the chain drawn", SCREEN, |w| {
        shown::<ChainLink>(w) > 40 && shown::<GrappleHook>(w) == 1
    });
    h.frames(20);
    assert!(player(h.world()).footwork.rope.is_some());
    h.snapshot("hooked");
    // Held, the key pulls it in, all the way: off the ground, up under the roof, where no ledge
    // sets the player down however long the frames are under load. Above where it stood, not
    // where the press finds it: the chain's lift may have raised it a few blocks already
    h.key_down(KeyCode::KeyV);
    h.wait_until("pulled up", SERVER, |w| {
        let player = player(w);
        let pulled = player
            .footwork
            .rope
            .is_some_and(|rope| rope.length <= ROPE_MIN_LENGTH);
        pulled && !player.on_ground && player.position.y > standing + 3.0
    });
    h.key_up(KeyCode::KeyV);

    // Hanging, seen from the side in third person: the arm up the chain. The camera turns, not
    // the player, which a turned look does not move
    h.key_down(KeyCode::F5);
    h.frames(1);
    h.key_up(KeyCode::F5);
    let w = h.world_mut();
    let mut cameras = w.query::<&mut CameraController>();
    let mut controller = cameras.single_mut(w).unwrap();
    controller.angle_x = std::f32::consts::FRAC_PI_2;
    controller.angle_y = 0.2;
    h.frames(10);
    let hanging = player(h.world());
    assert!(hanging.footwork.rope.is_some(), "{:?}", hanging.footwork);
    h.snapshot("hanging");

    // A press of jump lets go: the chain is gone, and the player falls
    h.key_down(KeyCode::Space);
    h.wait_until("let go", SERVER, |w| player(w).footwork.rope.is_none());
    h.key_up(KeyCode::Space);
    h.wait_until("the chain gone", SCREEN, |w| {
        shown::<ChainLink>(w) == 0 && shown::<GrappleHook>(w) == 0
    });
    h.wait_until("back on the ground", SERVER, |w| player(w).on_ground);
    // A hook that caught wore nothing
    let inventory = h.world().resource::<Inventory>();
    let worn = inventory.inner.get(&ACTIVE_SLOT).unwrap();
    assert_eq!(worn.item_type.wear(), None, "{worn:?}");
}
