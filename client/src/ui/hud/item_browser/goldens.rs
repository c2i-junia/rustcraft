//! Golden screenshots of the item browser beside the open inventory, at the sizes where it docks
//! and where it is a drawer, in Creative, and of its recipe view. See `crate::ui::golden`. They need lavapipe, which is only installed
//! on Linux.

use bevy::prelude::*;
use shared::players::{game_mode::GameMode, Inventory, Player};
use shared::world::{ItemId, ItemStack};

use super::bookmarks::{show_shelf, Bookmarks};
use super::catalog::CatalogItems;
use super::layout::BrowserLayout;
use super::recent::RecentCrafts;
use super::{
    filter_catalog, keep_catalog_slots, layout_item_browser, mark_craftable_items,
    setup_item_browser, show_item_browser, show_item_icons, show_mode_footer, show_view,
    style_chips, style_fill_buttons, style_recipe_cards, update_craftable_now, CatalogPart,
    CraftableNow, FillGridButton, ItemBrowserState, ItemView, MissingTint, RecipeCard, RecipeSlot,
    RecipeTab, TagCell,
};
use crate::player::CurrentPlayerMarker;
use crate::ui::golden::UiGolden;
use crate::ui::hud::{
    display_crafting_system, display_furnace_system, display_inventory_system, display_trade,
    ghost_of, setup_inventory, show_armour_outlines, show_grid_ghost, style_inventory_panel,
    GridGhost, InventoryRoot, OpenTrade,
};
use crate::ui::widgets::list::hide_idle_scrollbars;
use crate::ui::widgets::slot::style_slots;
use crate::world::ClientWorldMap;

/// Builds the panel and the browser in `golden`, opens the inventory, and runs the systems that
/// show them, twice: the browser is laid out from the size of the window and of the panel.
///
/// The catalog lists a fixed few items (`CatalogItems::for_pictures`), unless `golden` already
/// has a `CatalogItems`: a golden that changed with every item added to the content would be
/// rewritten by every branch that adds one. Only `item_browser_whole_content_1280x720` lists
/// them all.
pub(crate) fn show_open_inventory(golden: &mut UiGolden, open: bool) {
    if !golden.world_mut().contains_resource::<CatalogItems>() {
        golden
            .world_mut()
            .insert_resource(CatalogItems::for_pictures());
    }
    golden.world_mut().init_resource::<ItemBrowserState>();
    golden.world_mut().init_resource::<BrowserLayout>();
    golden.world_mut().init_resource::<CraftableNow>();
    golden.world_mut().init_resource::<Bookmarks>();
    golden.world_mut().init_resource::<RecentCrafts>();
    golden.world_mut().init_resource::<GridGhost>();
    golden.world_mut().init_resource::<OpenTrade>();
    golden
        .world_mut()
        .init_resource::<crate::world::content::ContentGeneration>();
    golden
        .world_mut()
        .init_resource::<Messages<crate::world::TexturesRebuilt>>();
    golden
        .world_mut()
        .init_resource::<crate::ui::hud::CellGestures>();
    golden.run_system(setup_inventory);
    golden.run_system(setup_item_browser);
    if open {
        let mut root = golden
            .world_mut()
            .query_filtered::<&mut Visibility, With<InventoryRoot>>();
        *root.single_mut(golden.world_mut()).unwrap() = Visibility::Visible;
    }
    // A text not measured yet is flat, and leaves the catalog room enough that its scrollbar
    // hides, which only the systems of `show_frames` would bring back
    golden.wait_for_fonts();
    show_frames(golden);
}

/// Runs the systems that show the panel and the browser, twice: the browser is laid out from the
/// size of the window and of the panel.
fn show_frames(golden: &mut UiGolden) {
    for _ in 0..2 {
        golden.frames(1);
        golden.run_system(display_inventory_system);
        golden.run_system(display_crafting_system);
        golden.run_system(crate::ui::hud::display_ejector_slots_system);
        golden.run_system(show_armour_outlines);
        golden.run_system(crate::ui::hud::show_accessory_slots);
        golden.run_system(show_grid_ghost);
        golden.run_system(display_furnace_system);
        golden.run_system(crate::ui::hud::display_engraving);
        golden.run_system(display_trade);
        golden.run_system(style_inventory_panel);
        golden.run_system(layout_item_browser);
        // a few slots a frame: all of them
        for _ in 0..10 {
            golden.run_system(keep_catalog_slots);
        }
        golden.run_system(show_item_icons);
        golden.run_system(update_craftable_now);
        golden.run_system(filter_catalog);
        golden.run_system(mark_craftable_items);
        golden.run_system(show_mode_footer);
        golden.run_system(show_view);
        golden.run_system(show_shelf::<Bookmarks>);
        golden.run_system(show_shelf::<RecentCrafts>);
        golden.run_system(show_item_icons);
        golden.run_system(mark_craftable_items);
        golden.run_system(style_recipe_cards);
        golden.run_system(show_item_browser);
        golden.run_system(style_chips);
        golden.run_system(style_fill_buttons);
        golden.run_system(style_slots);
        golden.run_system(hide_idle_scrollbars);
    }
}

fn stack(item_id: ItemId, nb: u32) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    }
}

/// An inventory holding these stacks, in these slots.
fn inventory_of(stacks: &[(u32, ItemId, u32)]) -> Inventory {
    let mut inventory = Inventory::new();
    for &(slot, item, nb) in stacks {
        inventory.inner.insert(slot, stack(item, nb));
    }
    inventory
}

/// The open inventory holding `inventory` and the browser beside it, in `state`, in a window of
/// `width` by `height`.
fn open_browser(
    (width, height): (u32, u32),
    inventory: Inventory,
    state: ItemBrowserState,
) -> UiGolden {
    let mut golden = UiGolden::with_size(width, height);
    golden.world_mut().insert_resource(inventory);
    golden.world_mut().init_resource::<ClientWorldMap>();
    golden.world_mut().insert_resource(state);
    show_open_inventory(&mut golden, true);
    golden
}

/// Renders the open inventory, holding a few stacks, and the browser beside it, in a window of
/// `width` by `height`, with the browser in `state`.
fn assert_browser_matches(name: &str, size: (u32, u32), state: ItemBrowserState) {
    let inventory = inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::Cobblestone, 40),
        (12, ItemId::OakLog, 12),
    ]);
    open_browser(size, inventory, state).assert_matches(name);
}

/// The browser showing `view`, with `history` behind it.
fn viewing(view: ItemView, history: &[ItemView]) -> ItemBrowserState {
    ItemBrowserState {
        view: Some(view),
        history: history.to_vec(),
        ..default()
    }
}

/// Five oak planks and a stack of logs: a pickaxe misses its sticks.
fn planks_and_logs() -> Inventory {
    inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::OakPlanks, 5),
        (12, ItemId::OakLog, 12),
    ])
}

const PICKAXE_RECIPES: ItemView = ItemView {
    item: ItemId::WoodenPickaxe,
    tab: RecipeTab::Recipes,
};

/// How many entities hold `C`, and how many of them are displayed.
fn count<C: Component>(golden: &mut UiGolden) -> (usize, usize) {
    let mut nodes = golden.world_mut().query_filtered::<&Node, With<C>>();
    let world = golden.world_mut();
    let all = nodes.iter(world).count();
    let shown = nodes
        .iter(world)
        .filter(|node| node.display != Display::None)
        .count();
    (all, shown)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_view_hides_the_catalog_and_builds_its_cards() {
    let state = viewing(PICKAXE_RECIPES, &[]);
    let mut golden = open_browser((1280, 720), planks_and_logs(), state);
    assert_eq!(count::<CatalogPart>(&mut golden), (3, 0));
    // One card for every species of planks
    assert_eq!(count::<RecipeCard>(&mut golden).0, 1);
    // Five ingredients and the output, three of them any planks
    assert_eq!(count::<RecipeSlot>(&mut golden).0, 6);
    assert_eq!(count::<TagCell>(&mut golden).0, 3);
    // The two sticks
    assert_eq!(count::<MissingTint>(&mut golden), (5, 2));

    golden.world_mut().resource_mut::<ItemBrowserState>().back();
    show_frames(&mut golden);
    assert_eq!(count::<CatalogPart>(&mut golden), (3, 3));
    assert_eq!(count::<RecipeCard>(&mut golden).0, 0);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_recipes_of_the_wooden_pickaxe_at_1280x720() {
    let stick = ItemView {
        item: ItemId::Stick,
        tab: RecipeTab::Recipes,
    };
    let state = viewing(PICKAXE_RECIPES, &[stick]);
    open_browser((1280, 720), planks_and_logs(), state)
        .assert_matches("item_browser_recipes_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_uses_of_oak_planks_at_900x480() {
    let uses = ItemView {
        item: ItemId::OakPlanks,
        tab: RecipeTab::Uses,
    };
    open_browser((900, 480), planks_and_logs(), viewing(uses, &[]))
        .assert_matches("item_browser_uses_900x480");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_sheet_of_the_iron_sword_at_1280x720() {
    let sheet = ItemView {
        item: ItemId::IronSword,
        tab: RecipeTab::Sheet,
    };
    open_browser((1280, 720), planks_and_logs(), viewing(sheet, &[]))
        .assert_matches("item_browser_sheet_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_sheet_of_the_furnace_in_french_at_900x480() {
    let sheet = ItemView {
        item: ItemId::Furnace,
        tab: RecipeTab::Sheet,
    };
    crate::i18n::in_language(crate::i18n::Language::French, || {
        open_browser((900, 480), planks_and_logs(), viewing(sheet, &[]))
            .assert_matches("item_browser_sheet_fr_900x480");
    });
}

const LOG_USES: ItemView = ItemView {
    item: ItemId::OakLog,
    tab: RecipeTab::Uses,
};

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_cards_of_the_furnace_have_no_fill_button_nor_tint() {
    // The planks of the log, the campfire it lacks the rest of, the fish smoker it lacks the
    // furnace of, the zipline post it lacks the iron of, its charcoal, its burning
    let mut golden = open_browser((1280, 720), planks_and_logs(), viewing(LOG_USES, &[]));
    assert_eq!(count::<RecipeCard>(&mut golden).0, 6);
    assert_eq!(count::<FillGridButton>(&mut golden).0, 4);
    assert_eq!(count::<MissingTint>(&mut golden).0, 7 + 5 + 3);
    // the log of the planks, the campfire, the fish smoker, the zipline post, the log in and the
    // charcoal out, the log burning
    assert_eq!(count::<RecipeSlot>(&mut golden).0, 2 + 7 + 6 + 4 + 2 + 1);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_uses_of_an_oak_log_at_1280x720() {
    open_browser((1280, 720), planks_and_logs(), viewing(LOG_USES, &[]))
        .assert_matches("item_browser_log_uses_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_smelting_of_charcoal_at_900x480() {
    let recipes = ItemView {
        item: ItemId::Charcoal,
        tab: RecipeTab::Recipes,
    };
    open_browser((900, 480), planks_and_logs(), viewing(recipes, &[]))
        .assert_matches("item_browser_charcoal_900x480");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_creative_panel_at_1280x720() {
    let mut golden = UiGolden::with_size(1280, 720);
    golden.world_mut().insert_resource(inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::Cobblestone, 40),
        (12, ItemId::OakLog, 12),
    ]));
    golden.world_mut().init_resource::<ClientWorldMap>();
    golden.world_mut().init_resource::<ItemBrowserState>();
    let mut player = Player::new(1, "tester".into(), Vec3::ZERO, Transform::default());
    player.game_mode = GameMode::Creative;
    golden.world_mut().spawn((player, CurrentPlayerMarker {}));
    show_open_inventory(&mut golden, true);
    golden.assert_matches("item_browser_creative_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_item_browser_docks_eight_columns_at_1280x720() {
    assert_browser_matches(
        "item_browser_1280x720",
        (1280, 720),
        ItemBrowserState::default(),
    );
}

/// The one golden of the whole content: every item of the game in the catalog, and its count. It
/// changes with each item added, and is rewritten when one decides to, alone:
/// `UPDATE_GOLDEN=1 cargo test -p client --lib -- --exact
/// ui::hud::item_browser::goldens::the_whole_content_in_the_catalog_at_1280x720`. Every other
/// golden of the inventory lists a fixed few items (`show_open_inventory`).
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_whole_content_in_the_catalog_at_1280x720() {
    let inventory = inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::Cobblestone, 40),
        (12, ItemId::OakLog, 12),
    ]);
    let mut golden = UiGolden::with_size(1280, 720);
    golden
        .world_mut()
        .insert_resource(CatalogItems::whole_content());
    golden.world_mut().insert_resource(inventory);
    golden.world_mut().init_resource::<ClientWorldMap>();
    golden.world_mut().init_resource::<ItemBrowserState>();
    show_open_inventory(&mut golden, true);
    golden.assert_matches("item_browser_whole_content_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_bookmark_row_at_1280x720() {
    let mut golden = UiGolden::with_size(1280, 720);
    golden.world_mut().insert_resource(Bookmarks {
        key: None,
        items: vec![ItemId::WoodenPickaxe, ItemId::Chest],
    });
    golden.world_mut().insert_resource(inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::Cobblestone, 40),
        (12, ItemId::OakLog, 12),
    ]));
    golden.world_mut().init_resource::<ClientWorldMap>();
    golden.world_mut().init_resource::<ItemBrowserState>();
    show_open_inventory(&mut golden, true);
    golden.assert_matches("item_browser_bookmarks_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_recent_row_under_the_bookmarks_at_1280x720() {
    let mut golden = UiGolden::with_size(1280, 720);
    golden.world_mut().insert_resource(Bookmarks {
        key: None,
        items: vec![ItemId::WoodenPickaxe, ItemId::Chest],
    });
    golden.world_mut().insert_resource(RecentCrafts {
        items: vec![ItemId::Torch, ItemId::Stick, ItemId::OakPlanks],
    });
    golden.world_mut().insert_resource(inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::Cobblestone, 40),
        (12, ItemId::OakLog, 12),
    ]));
    golden.world_mut().init_resource::<ClientWorldMap>();
    golden.world_mut().init_resource::<ItemBrowserState>();
    show_open_inventory(&mut golden, true);
    golden.assert_matches("item_browser_recent_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_ghost_of_a_torch_over_the_grid_at_1280x720() {
    // A stick and no coal: the coal's cell is red, the stick's only faint
    let inventory = inventory_of(&[
        (0, ItemId::WoodenPickaxe, 1),
        (1, ItemId::Stick, 1),
        (12, ItemId::OakLog, 12),
    ]);
    let torch = shared::world::recipes_for(ItemId::Torch).next().unwrap();
    let ghost = ghost_of(&inventory, torch.index, 2);
    assert!(ghost.is_some());
    let mut golden = UiGolden::with_size(1280, 720);
    golden.world_mut().insert_resource(GridGhost(ghost));
    golden.world_mut().insert_resource(inventory);
    golden.world_mut().init_resource::<ClientWorldMap>();
    let recipes = ItemView {
        item: ItemId::Torch,
        tab: RecipeTab::Recipes,
    };
    golden.world_mut().insert_resource(viewing(recipes, &[]));
    show_open_inventory(&mut golden, true);
    golden.assert_matches("inventory_ghost_torch_1280x720");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_item_browser_docks_four_columns_at_900x480() {
    assert_browser_matches(
        "item_browser_900x480",
        (900, 480),
        ItemBrowserState::default(),
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_drawer_is_a_handle_at_640x480() {
    assert_browser_matches(
        "item_browser_drawer_closed_640x480",
        (640, 480),
        ItemBrowserState::default(),
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_open_drawer_covers_the_right_of_the_inventory_at_640x480() {
    let state = ItemBrowserState {
        drawer_open: true,
        ..default()
    };
    assert_browser_matches("item_browser_drawer_open_640x480", (640, 480), state);
}
