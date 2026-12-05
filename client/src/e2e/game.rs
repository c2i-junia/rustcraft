//! The game, through the integrated server: the HUD, the hotbar, the inventory and its crafting
//! grid. The chat is in `chat`, the pause menu and leaving in `pause`.

use std::fs;

use accesskit::Role;

use bevy::{
    input::{keyboard::KeyCode, mouse::MouseButtonInput, ButtonState},
    prelude::*,
    ui::ComputedStackIndex,
    window::{PrimaryWindow, WindowEvent},
};
use shared::players::inventory::CHEST_SLOT_START;
use shared::players::{Inventory, ViewMode};
use shared::world::{grid_slot, raycast, FaceDirectionExt, ItemId};

use super::harness::{scaled, Harness, Options, SCREEN, SERVER, STARTUP};
use super::locator::{is_shown, Locator as L};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::constants::SAVE_PATH;
use crate::dropped_items::DroppedItemRoot;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::chat::ChatRoot;
use crate::ui::hud::debug::{Field, HudRoot, TargetIcon};
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::reticle::Reticle;
use crate::ui::hud::{
    CraftResultCell, FloatingStack, InventoryCell, InventoryDialog, InventoryRoot, CHEST_TITLE,
};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::widgets::slot::SlotIcon;
use crate::world::chest_lids::OpenLids;
use crate::world::{ClientWorldMap, MaterialResource};

/// A client in the game, in the world `world` of `folder`, with its hotbar on screen.
#[track_caller]
pub fn enter_world(folder: GameFolder, world: &str) -> Harness {
    enter_world_with(folder, world, Options::default())
}

/// A client started with `options` in the game, in the world `world` of `folder`, with its
/// hotbar on screen.
#[track_caller]
pub fn enter_world_with(folder: GameFolder, world: &str, options: Options) -> Harness {
    let mut h = enter_game(folder, world, options);
    h.wait_for(&L::marker::<Hotbar>(), SCREEN);
    h
}

/// A client in the game, in the world `world` of `folder`, which may not show its hotbar: a
/// player that dies within its first seconds sees the death screen instead.
#[track_caller]
pub fn enter_game(folder: GameFolder, world: &str, options: Options) -> Harness {
    let mut h = Harness::start(folder, options);
    h.wait_for(&L::text("Singleplayer"), STARTUP);
    h.click(&L::text("Singleplayer"));
    h.play_world(world);
    h.wait_for_game_state(GameState::Game, SERVER);
    h
}

/// The item and the count of a stack, which is all a player sees of it.
type Shown = Option<(ItemId, u32)>;

/// What the inventory of the client holds in slot `id`.
pub(super) fn slot(w: &World, id: u32) -> Shown {
    let stack = w.resource::<Inventory>().inner.get(&id).copied();
    stack.map(|stack| (stack.item_id, stack.nb))
}

/// What the cursor holds.
pub(super) fn floating(w: &World) -> Shown {
    let stack = w.resource::<Inventory>().floating;
    stack.map(|stack| (stack.item_id, stack.nb))
}

impl Harness {
    /// The visible nodes drawn as the two bars of the reticle, 20 by 2 pixels and 2 by 20. Only
    /// those of the reticle: a bar of the frame times of the debug overlay, 2 pixels wide, is 20
    /// high for a frame of some 13 ms.
    pub(super) fn reticle_bars(&mut self) -> usize {
        let world = self.world_mut();
        let bars: Vec<Entity> = world
            .query::<(Entity, &ComputedNode, &ChildOf)>()
            .iter(world)
            .filter(|(_, node, parent)| {
                let size = node.size();
                (size == Vec2::new(20., 2.) || size == Vec2::new(2., 20.))
                    && world.get::<Reticle>(parent.parent()).is_some()
            })
            .map(|(entity, _, _)| entity)
            .collect();
        bars.into_iter().filter(|&bar| is_shown(world, bar)).count()
    }

    /// The place in the UI stack of the one node carrying `C`, higher being nearer the viewer.
    #[track_caller]
    fn stack_index<C: Component>(&mut self) -> u32 {
        let world = self.world_mut();
        world
            .query_filtered::<&ComputedStackIndex, With<C>>()
            .single(world)
            .unwrap()
            .0
    }

    /// The index in the items atlas of the icon shown by the result cell.
    #[track_caller]
    fn result_icon(&mut self) -> Option<usize> {
        let icon = self.get(&L::marker::<SlotIcon>().within(L::marker::<CraftResultCell>()));
        self.world()
            .get::<ImageNode>(icon)?
            .texture_atlas
            .as_ref()
            .map(|atlas| atlas.index)
    }

    /// The index in the items atlas of the icon of `item`.
    fn icon_index(&self, item: ItemId) -> Option<usize> {
        let atlas = self.world().resource::<MaterialResource>().items.as_ref()?;
        Some(atlas.sprite(&format!("{item:?}"))?.index)
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_hud_shows_and_f3_toggles_the_debug_overlay() {
    let mut h = enter_world(GameFolder::new().with_world("Hud"), "Hud");
    let cells = L::marker::<InventoryCell>().within(L::marker::<Hotbar>());
    assert_eq!(h.find(&cells).len(), 9);
    assert_eq!(h.reticle_bars(), 2);

    // The overlay starts hidden, F3 shows it and hides it again
    let overlay = L::marker::<HudRoot>();
    assert!(!h.is_visible(&overlay));
    h.press(KeyCode::F3);
    assert!(h.is_visible(&overlay));
    h.press(KeyCode::F3);
    assert!(!h.is_visible(&overlay));
    h.snapshot("hud");

    // Shown, the overlay stays under the pause menu, the inventory and the chat
    h.press(KeyCode::F3);
    h.press(KeyCode::Escape);
    assert!(h.stack_index::<HudRoot>() < h.stack_index::<PauseMenu>());
    h.press(KeyCode::Escape);
    h.press(KeyCode::KeyE);
    assert!(h.stack_index::<HudRoot>() < h.stack_index::<InventoryDialog>());
    // Nothing to aim at: the reticle does not show through the panel
    assert_eq!(h.reticle_bars(), 0);
    h.press(KeyCode::KeyE);
    assert_eq!(h.reticle_bars(), 2);
    h.press(KeyCode::KeyT);
    assert!(h.stack_index::<HudRoot>() < h.stack_index::<ChatRoot>());
    // The chat leaves the reticle
    assert_eq!(h.reticle_bars(), 2);
    h.press(KeyCode::Escape);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn shift_f3_goes_through_the_modes_of_the_debug_overlay() {
    let mut h = enter_world(GameFolder::new().with_world("Modes"), "Modes");
    let overlay = L::marker::<HudRoot>();
    let performance = L::text("Performance");
    let network = L::text("Entities & network");

    // F3 shows the standard cards
    h.press(KeyCode::F3);
    h.frames(2);
    assert!(h.is_visible(&performance));
    assert!(!h.is_visible(&network));
    h.snapshot("standard");

    // Shift+F3 adds the entities and the network, then folds everything into one line
    let shift_f3 = |h: &mut Harness| {
        h.key_down(KeyCode::ShiftLeft);
        h.press(KeyCode::F3);
        h.key_up(KeyCode::ShiftLeft);
        h.frames(2);
    };
    shift_f3(&mut h);
    assert!(h.is_visible(&performance));
    assert!(h.is_visible(&network));
    // Looking down, the target card names the ground and shows its icon
    {
        let w = h.world_mut();
        let mut cameras = w.query::<&mut CameraController>();
        cameras.single_mut(w).unwrap().angle_y = 1.4;
    }
    h.wait_until("a block aimed at", SERVER, |w| {
        w.try_query::<(&Field, &Text)>()
            .unwrap()
            .iter(w)
            .any(|(field, text)| *field == Field::TargetName && text.0 != "Nothing in reach")
    });
    h.frames(2);
    assert!(h.is_visible(&L::marker::<TargetIcon>()));
    h.snapshot("full");
    shift_f3(&mut h);
    assert!(h.is_visible(&overlay));
    assert!(!h.is_visible(&performance));
    assert!(!h.is_visible(&network));
    h.snapshot("compact");

    // F3 alone hides the overlay, which comes back in the mode it had
    h.press(KeyCode::F3);
    assert!(!h.is_visible(&overlay));
    h.press(KeyCode::F3);
    h.frames(2);
    assert!(h.is_visible(&overlay));
    assert!(!h.is_visible(&performance));
    shift_f3(&mut h);
    assert!(h.is_visible(&performance));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_wheel_moves_the_hotbar_selection() {
    let mut h = enter_world(GameFolder::new().with_world("Wheel"), "Wheel");
    let selected = |h: &mut Harness| {
        h.world_mut()
            .query::<&Hotbar>()
            .single(h.world())
            .unwrap()
            .selected
    };
    assert_eq!(selected(&mut h), 0);
    h.scroll(-1.);
    assert_eq!(selected(&mut h), 1);
    h.scroll(1.);
    h.scroll(1.);
    assert_eq!(selected(&mut h), 8);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_inventory_opens_closes_and_moves_stacks() {
    let planks = ItemId::OakPlanks;
    let folder = GameFolder::new().with_world("Bag").with_items(
        "Bag",
        "Tester",
        &[
            (0, ItemId::Stick, 3),
            (10, ItemId::Dirt, 5),
            (grid_slot(0, 0), planks, 1),
            (grid_slot(0, 1), planks, 1),
            (grid_slot(1, 0), planks, 1),
            (grid_slot(1, 1), planks, 1),
        ],
    );
    let mut h = enter_world(folder, "Bag");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 10) == Some((ItemId::Dirt, 5))
    });

    h.press(KeyCode::KeyE);
    h.wait_for(&L::marker::<InventoryRoot>(), SCREEN);
    h.snapshot("inventory");

    // A stack of the inventory goes to another slot
    h.click(&L::cell(10));
    h.wait_for(
        &L::marker::<SlotIcon>().within(L::marker::<FloatingStack>()),
        SCREEN,
    );
    h.click(&L::cell(20));
    h.wait_until("the dirt in slot 20", SERVER, |w| {
        slot(w, 20) == Some((ItemId::Dirt, 5)) && slot(w, 10).is_none()
    });

    // A stack of the hotbar goes into the inventory
    h.click(&L::cell(0));
    h.wait_until("the sticks held", SERVER, |w| {
        floating(w) == Some((ItemId::Stick, 3))
    });
    h.click(&L::cell(30));
    h.wait_until("the sticks in slot 30", SERVER, |w| {
        slot(w, 30) == Some((ItemId::Stick, 3)) && slot(w, 0).is_none()
    });

    // Four planks make a crafting table, a single one: no count is shown
    assert_eq!(h.text_of(&L::marker::<CraftResultCell>()), "");
    assert_eq!(h.result_icon(), h.icon_index(ItemId::CraftingTable));
    h.click(&L::marker::<CraftResultCell>());
    h.wait_until("the crafting table held", SERVER, |w| {
        let grid = [(0, 0), (0, 1), (1, 0), (1, 1)];
        floating(w) == Some((ItemId::CraftingTable, 1))
            && grid
                .iter()
                .all(|&(row, col)| slot(w, grid_slot(row, col)).is_none())
    });

    // Closing puts the held stack back into the inventory
    h.press(KeyCode::KeyE);
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    h.wait_until("the crafting table in a slot", SERVER, |w| {
        let inventory = w.resource::<Inventory>();
        inventory.floating.is_none()
            && inventory
                .inner
                .values()
                .any(|stack| stack.item_id == ItemId::CraftingTable)
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn escape_closes_the_inventory() {
    let mut h = enter_world(GameFolder::new().with_world("Escape"), "Escape");
    // Escape opens the pause menu during gameplay
    h.press(KeyCode::Escape);
    assert!(h.is_visible(&L::role(Role::Button, "Back to game")));
    h.press(KeyCode::Escape);
    assert!(!h.is_visible(&L::role(Role::Button, "Back to game")));

    h.press(KeyCode::KeyE);
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));
    h.press(KeyCode::Escape);
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::role(Role::Button, "Back to game")));
}

/// Whether the client world holds a block at `position`.
pub(super) fn is_block(w: &World, position: IVec3) -> bool {
    w.resource::<ClientWorldMap>()
        .blocks
        .get_block(position)
        .is_some()
}

/// The aimed block and the cell a block placed against it takes, once the aimed one is loaded.
pub(super) fn aimed_cells(w: &World, camera: Entity, player: Entity) -> Option<(IVec3, IVec3)> {
    let target = raycast(
        &w.resource::<ClientWorldMap>().blocks,
        w.get::<Transform>(camera)?,
        &w.get::<Transform>(player)?.translation,
        *w.resource::<ViewMode>(),
    )?;
    Some((target.position, target.position + target.face.to_ivec3()))
}

/// Presses `button` over `locator`, holds it for `frames` frames, then releases it.
#[track_caller]
pub(super) fn hold_click(h: &mut Harness, locator: &L, button: MouseButton, frames: usize) {
    let center = h.center_of(locator);
    h.move_cursor(center);
    h.frames(1);
    let window = h
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(h.world())
        .unwrap();
    for (state, held) in [(ButtonState::Pressed, frames), (ButtonState::Released, 1)] {
        let input = MouseButtonInput {
            button,
            state,
            window,
        };
        h.world_mut().write_message(input);
        h.world_mut()
            .write_message(WindowEvent::MouseButtonInput(input));
        h.frames(held);
    }
}

/// Looks down at the ground ahead of the player, once settled on it, and places the block of the
/// selected hotbar slot there with a right click, whatever the ground is. Returns where the block
/// stands, which the player then aims at.
#[track_caller]
pub(super) fn place_ahead(h: &mut Harness) -> IVec3 {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world.get_mut::<CameraController>(camera).unwrap().angle_y = 0.9;
    h.wait_until("the ground within reach", SERVER, |w| {
        aimed_cells(w, camera, player).is_some_and(|(target, _)| {
            let centre = w.get::<Transform>(player).unwrap().translation;
            target.as_vec3().distance(centre) < 3.
        })
    });
    // Settled on the ground
    h.frames(30);
    let (_, placed) = aimed_cells(h.world(), camera, player).unwrap();
    hold_click(h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_until("the placed block", SERVER, |w| is_block(w, placed));
    h.frames(5);
    assert_eq!(aimed_cells(h.world(), camera, player).unwrap().0, placed);
    placed
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_click_that_closes_a_ui_does_not_reach_the_world() {
    let folder =
        GameFolder::new()
            .with_world("Held")
            .with_items("Held", "Tester", &[(0, ItemId::Dirt, 64)]);
    let mut h = enter_world(folder, "Held");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Dirt, 64))
    });

    // Look down ahead of the player, at the top of a block, and wait for it to land within reach of the ground it
    // aims at: the cell a block placed there takes
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world.get_mut::<CameraController>(camera).unwrap().angle_y = 0.9;
    h.wait_until("the ground within reach", SERVER, |w| {
        aimed_cells(w, camera, player).is_some_and(|(target, _)| {
            let feet = w.get::<Transform>(player).unwrap().translation;
            target.as_vec3().distance(feet) < 3.
        })
    });
    // Settled on the ground
    h.frames(30);
    let (target, cell) = aimed_cells(h.world(), camera, player).unwrap();
    assert!(is_block(h.world(), target) && !is_block(h.world(), cell));

    // The click that closes the chat
    h.press(KeyCode::KeyT);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 6);
    assert!(!h.is_visible(&L::marker::<ChatRoot>()));
    assert!(is_block(h.world(), target) && !is_block(h.world(), cell));

    // The click that resumes the game
    h.press(KeyCode::Escape);
    // A held left button would start breaking the aimed block, which shows in its breaking
    // progress
    hold_click(
        &mut h,
        &L::role(Role::Button, "Back to game"),
        MouseButton::Left,
        6,
    );
    assert!(!h.is_visible(&L::role(Role::Button, "Back to game")));
    assert!(is_block(h.world(), target) && !is_block(h.world(), cell));
    let progress = h
        .world()
        .resource::<ClientWorldMap>()
        .blocks
        .get_block(target)
        .unwrap()
        .breaking_progress;
    assert_eq!(progress, 0);

    // A new click in gameplay does place a block there
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 6);
    h.wait_until("the placed block", SERVER, |w| is_block(w, cell));
}

/// How many items lying in the world the client shows.
fn dropped_items(w: &mut World) -> usize {
    w.query::<&DroppedItemRoot>().iter(w).count()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_broken_block_drops_an_item_that_the_player_picks_up() {
    let folder = GameFolder::new().with_world("Drops").with_items(
        "Drops",
        "Tester",
        &[(0, ItemId::Dirt, 1)],
    );
    let mut h = enter_world(folder, "Drops");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Dirt, 1))
    });

    // Look down, at the ground ahead of the player
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world.get_mut::<CameraController>(camera).unwrap().angle_y = 0.9;
    h.wait_until("the ground within reach", SERVER, |w| {
        aimed_cells(w, camera, player).is_some_and(|(target, _)| {
            let centre = w.get::<Transform>(player).unwrap().translation;
            target.as_vec3().distance(centre) < 3.
        })
    });
    // Settled on the ground
    h.frames(30);

    // Place the dirt, whatever the ground is, and aim at it. A click, not a hold: a loaded
    // client draws a few frames in more than the time a held button takes to place again, and
    // predicts a second dirt over the first while the server has not yet told it the dirt is
    // spent; the server refuses that one and takes it back, but the aim meanwhile is on it
    let (_, target) = aimed_cells(h.world(), camera, player).unwrap();
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_until("the placed dirt", SERVER, |w| {
        is_block(w, target) && slot(w, 0).is_none()
    });
    assert_eq!(aimed_cells(h.world(), camera, player).unwrap().0, target);

    // Mine it: the block goes, and nothing reaches the inventory at once
    let center = h.center_of(&L::marker::<Hotbar>());
    h.move_cursor(center);
    h.frames(1);
    let window = h
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(h.world())
        .unwrap();
    let click = |state| MouseButtonInput {
        button: MouseButton::Left,
        state,
        window,
    };
    let pressed = click(ButtonState::Pressed);
    h.world_mut().write_message(pressed);
    h.world_mut()
        .write_message(WindowEvent::MouseButtonInput(pressed));
    h.wait_until("the mined block to break", SERVER, |w| !is_block(w, target));
    let released = click(ButtonState::Released);
    h.world_mut().write_message(released);
    h.world_mut()
        .write_message(WindowEvent::MouseButtonInput(released));
    assert_eq!(slot(h.world(), 0), None);

    // Its item appears where the block was, then the player walks to it and picks it up. One
    // that fell within reach may be picked up in the frame it is shown: a client under load
    // draws few frames, and the pick-up waits only half a second.
    h.wait_until("the dropped item", SERVER, |w| {
        let shown = w
            .try_query::<&DroppedItemRoot>()
            .is_some_and(|mut items| items.iter(w).count() == 1);
        shown || slot(w, 0) == Some((ItemId::Dirt, 1))
    });
    // It pops out in a random direction: the player turns toward it on every frame
    h.key_down(KeyCode::KeyW);
    let start = std::time::Instant::now();
    while slot(h.world(), 0) != Some((ItemId::Dirt, 1)) {
        assert!(
            start.elapsed() < scaled(SERVER),
            "timed out waiting for the picked up item"
        );
        let world = h.world_mut();
        let item = world
            .query_filtered::<&Transform, With<DroppedItemRoot>>()
            .iter(world)
            .next()
            .map(|at| at.translation);
        let me = world.get::<Transform>(player).unwrap().translation;
        if let Some(item) = item.filter(|item| item.xz().distance(me.xz()) > 0.1) {
            let to = item - me;
            world.get_mut::<CameraController>(camera).unwrap().angle_x = (-to.x).atan2(-to.z);
        }
        h.frames(1);
    }
    h.key_up(KeyCode::KeyW);
    h.frames(30);
    assert_eq!(dropped_items(h.world_mut()), 0);
}

/// What the chest at `position` holds in its slot `index`, as the client knows it.
fn in_chest(w: &World, position: IVec3, index: usize) -> Shown {
    let chest = w.resource::<ClientWorldMap>().blocks.container(position)?;
    chest.slots[index].map(|stack| (stack.item_id, stack.nb))
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_chest_keeps_what_is_put_in_it() {
    let folder = GameFolder::new().with_world("Chest").with_items(
        "Chest",
        "Tester",
        &[(0, ItemId::Chest, 1), (10, ItemId::Stone, 5)],
    );
    let mut h = enter_world(folder, "Chest");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Chest, 1))
    });

    // Look down, at the ground ahead of the player
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world.get_mut::<CameraController>(camera).unwrap().angle_y = 0.9;
    h.wait_until("the ground within reach", SERVER, |w| {
        aimed_cells(w, camera, player).is_some_and(|(target, _)| {
            let centre = w.get::<Transform>(player).unwrap().translation;
            target.as_vec3().distance(centre) < 3.
        })
    });
    // Settled on the ground
    h.frames(30);

    // Place the chest, whatever the ground is: it is aimed at then, and opens on a right click
    let (_, chest) = aimed_cells(h.world(), camera, player).unwrap();
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_until("the placed chest", SERVER, |w| {
        is_block(w, chest) && slot(w, 0).is_none()
    });
    h.frames(5);
    assert_eq!(aimed_cells(h.world(), camera, player).unwrap().0, chest);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_for(&L::text(CHEST_TITLE), SCREEN);
    // Its lid opens: the chest is drawn as a model of its own, out of the chunk meshes
    let lid_open = |w: &World| {
        w.resource::<OpenLids>().0 == [chest]
            && w.resource::<ClientWorldMap>()
                .blocks
                .open_lids
                .contains(&chest)
    };
    h.wait_until("the lid open", SERVER, lid_open);
    h.wait_until("its empty slots", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .container(chest)
            .is_some_and(|contents| contents.is_empty())
    });

    // Shift+click moves the stone into the chest
    h.key_down(KeyCode::ShiftLeft);
    h.click(&L::cell(10));
    h.key_up(KeyCode::ShiftLeft);
    h.wait_until("the stone in the chest", SERVER, |w| {
        in_chest(w, chest, 0) == Some((ItemId::Stone, 5)) && slot(w, 10).is_none()
    });
    // The server agrees: its updates keep it there
    h.frames(30);
    assert_eq!(in_chest(h.world(), chest, 0), Some((ItemId::Stone, 5)));

    // Closed and opened again, the chest still holds it, and a click takes it out
    h.press(KeyCode::KeyE);
    h.frames(3);
    assert!(!h.is_visible(&L::text(CHEST_TITLE)));
    // its lid shuts, and the chunk meshes draw the chest again
    let lid_shut = |w: &World| {
        w.resource::<OpenLids>().0.is_empty()
            && !w
                .resource::<ClientWorldMap>()
                .blocks
                .open_lids
                .contains(&chest)
    };
    h.wait_until("the lid shut", SERVER, lid_shut);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_for(&L::text(CHEST_TITLE), SCREEN);
    h.click(&L::cell(CHEST_SLOT_START));
    h.wait_until("the stone in the cursor", SERVER, |w| {
        floating(w) == Some((ItemId::Stone, 5)) && in_chest(w, chest, 0).is_none()
    });
    h.click(&L::cell(CHEST_SLOT_START + 26));
    h.frames(30);
    assert_eq!(in_chest(h.world(), chest, 26), Some((ItemId::Stone, 5)));

    // For a human (`UI_SNAPSHOTS=1`): a chest and a large chest a few blocks ahead, drawn by
    // this client alone, facing the player, and a large chest on the left facing right, along the view, shut,
    // then open, then shut again
    h.press(KeyCode::KeyE);
    h.wait_until("the lid shut", SERVER, lid_shut);
    if std::env::var_os("UI_SNAPSHOTS").is_some_and(|value| value == "1") {
        use shared::world::{BlockData, BlockDirection, BlockId};
        let world = h.world_mut();
        world.get_mut::<CameraController>(camera).unwrap().angle_y = 0.45;
        let at = |x, z| chest + IVec3::new(x, 0, z);
        let placed = [
            (at(-2, -3), BlockDirection::Back),
            (at(1, -3), BlockDirection::Back),
            (at(2, -3), BlockDirection::Back),
            (at(-2, -1), BlockDirection::Right),
            (at(-2, 0), BlockDirection::Right),
        ];
        let mut map = world.resource_mut::<ClientWorldMap>();
        for (pos, direction) in placed {
            map.blocks
                .set_block(pos, BlockData::new(BlockId::Chest, direction));
            shared::world::join_placed_chest(&mut map.blocks, pos);
        }
        let lids: Vec<IVec3> = [at(-2, -3), at(1, -3), at(-2, -1)]
            .map(|pos| shared::world::chest_lid(&map.blocks, pos))
            .into();
        h.frames(30);
        h.snapshot("chest_shut");
        h.world_mut().insert_resource(OpenLids(lids));
        h.frames(5);
        h.snapshot("chest_opening");
        h.frames(30);
        h.snapshot("chest_open");
        h.world_mut().insert_resource(OpenLids(vec![]));
        h.frames(60);
        h.snapshot("chest_shut_again");
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn dropping_the_harness_in_game_stops_the_local_server() {
    let folder = GameFolder::new().with_world("Drop");
    let world = folder.path().join(SAVE_PATH).join("Drop/world.ron");
    // The folder outlives the harness, which deletes its own copy when dropped
    let _kept = folder.clone();
    let written = || fs::metadata(&world).unwrap().modified().unwrap();
    let h = enter_world(folder, "Drop");
    let before = written();
    drop(h);
    assert!(
        written() > before,
        "world.ron was not saved when the harness was dropped"
    );
}
