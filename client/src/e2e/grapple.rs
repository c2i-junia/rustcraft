//! The chain grapple: aimed at an overhang, the reticle shows it would catch; a right click
//! throws the hook, which catches and draws its chain from the hand; forward reels the player up
//! off the ground; let go, the chain is gone.

use bevy::input::{mouse::MouseButtonInput, ButtonState};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};
use shared::players::constants::ROPE_MIN_LENGTH;
use shared::players::{Inventory, Player};
use shared::world::ItemId;

use super::game::{enter_world, slot};
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::grapple::{ChainLink, GrappleHook};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::grapple_hint::GrappleHint;
use crate::ui::hud::hotbar::Hotbar;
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

fn right_button(h: &mut Harness, state: ButtonState) {
    let w = h.world_mut();
    let mut windows = w.query_filtered::<Entity, With<PrimaryWindow>>();
    let input = MouseButtonInput {
        button: MouseButton::Right,
        state,
        window: windows.single(w).unwrap(),
    };
    w.write_message(input);
    w.write_message(WindowEvent::MouseButtonInput(input));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_grapple_hooks_an_overhang_draws_its_chain_reels_and_lets_go() {
    let folder = GameFolder::new()
        .with_peaceful_world("Grapple")
        .with_items("Grapple", "Tester", &[(0, ItemId::ChainGrapple, 1)])
        .with_probe();
    let mut h = enter_world(folder, "Grapple");
    h.wait_until("the grapple in the hand", SERVER, |w| {
        slot(w, 0) == Some((ItemId::ChainGrapple, 1))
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
    h.wait_until("the hint on the reticle", SCREEN, |w| {
        shown::<GrappleHint>(w) == 1
    });
    h.snapshot("aimed");

    // A right click throws the hook: it catches under the roof, and the chain shows
    let center = h.center_of(&L::marker::<Hotbar>());
    h.move_cursor(center);
    h.frames(1);
    right_button(&mut h, ButtonState::Pressed);
    h.wait_until("the hook caught", SERVER, |w| {
        player(w).footwork.rope.is_some()
    });
    let rope = player(h.world()).footwork.rope.unwrap();
    assert_eq!(rope.block, cell);
    assert!((rope.anchor.y - cell.y as f32).abs() < 1e-3, "{rope:?}");
    h.wait_until("the chain drawn", SCREEN, |w| {
        shown::<ChainLink>(w) > 40 && shown::<GrappleHook>(w) == 1
    });
    // A hook that catches wears the grapple a point, by the server
    h.wait_until("the grapple worn", SERVER, |w| {
        let inventory = w.resource::<Inventory>();
        inventory
            .inner
            .get(&0)
            .and_then(|stack| stack.item_type.wear())
            == Some(1)
    });
    // No hint while the chain is out
    assert_eq!(shown::<GrappleHint>(h.world()), 0);
    h.snapshot("hooked");
    // Forward reels it in, all the way: off the ground, up under the roof, where the swing meets
    // no ledge to climb (a mantle lets the chain go) however long the frames are under load
    let ground = player(h.world()).position.y;
    h.key_down(KeyCode::KeyW);
    h.wait_until("reeled up", SERVER, |w| {
        let player = player(w);
        let reeled = player
            .footwork
            .rope
            .is_some_and(|rope| rope.length <= ROPE_MIN_LENGTH);
        reeled && !player.on_ground && player.position.y > ground + 2.0
    });
    h.key_up(KeyCode::KeyW);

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

    // Let go: the chain is gone, and the player falls
    right_button(&mut h, ButtonState::Released);
    h.wait_until("let go", SERVER, |w| player(w).footwork.rope.is_none());
    h.wait_until("the chain gone", SCREEN, |w| {
        shown::<ChainLink>(w) == 0 && shown::<GrappleHook>(w) == 0
    });
    h.wait_until("back on the ground", SERVER, |w| player(w).on_ground);
}
