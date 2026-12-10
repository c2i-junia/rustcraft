//! The item browser beside the open inventory: the catalog, its search and its chips, its layout
//! by window size and its drawer, the keyboard, its recipes, its Creative gestures, its
//! bookmarks, and the express recipe book: Ctrl+click, the ghost of a recipe, the recent crafts.

use web_time::Duration;

use accesskit::Role;
use bevy::{
    input::keyboard::KeyCode,
    input_focus::InputFocus,
    prelude::*,
    time::TimeUpdateStrategy,
    ui::{Checked, InteractionDisabled},
};
use shared::players::{inventory::craft_result, Inventory};
use shared::world::grid_slot;
use shared::world::{Ingredient, ItemCategory, ItemId, ItemTag, CRAFTING_GRID_SIZE};

use super::game::{enter_world, floating, hold_click, place_ahead, slot};
use super::harness::{Harness, SCREEN, SERVER};
use super::helpers::{ctrl, is_in};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::constants::ITEM_BROWSER_PATH;
use crate::i18n::{category_name, item_name, item_summary};
use crate::state::GameState;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::item_browser::bookmarks::{bookmark_message, ItemBrowserFile};
use crate::ui::hud::item_browser::catalog::{self, category_detail, count_label, NO_MATCH_HINT};
use crate::ui::hud::item_browser::creative::{creative_hint, TRASH_HINT};
use crate::ui::hud::item_browser::recipes::{
    back_label, bookmarked_detail, cards_of, catalog_keys_hint, empty_view_message,
    ingredient_label, tab_label, CRAFTABLE_NOTE,
};
use crate::ui::hud::item_browser::FILL_GRID;
use crate::ui::hud::item_browser::{
    BookmarkBar, BookmarkRow, BookmarkSlot, CatalogGrid, CatalogList, CatalogSlot, DrawerHandle,
    ItemBrowser, ItemBrowserState, ItemCount, ItemSearchField, ItemView, RecentBar, RecentRow,
    RecentSlot, RecipeCard, RecipeCards, RecipePanel, RecipeSlot, RecipeTab, TrashSlot,
    ITEM_BROWSER_TITLE, SEARCH_LABEL,
};
use crate::ui::hud::{
    CraftResultCell, CraftingGridCell, GhostIcon, GhostTint, GridGhost, HudBottom, InventoryCell,
    InventoryDialog, InventoryRoot, CRAFTING_TABLE_TITLE,
};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::menus::MenuState;
use crate::ui::theme;
use crate::ui::widgets::slot::{RefusalShake, SlotIcon};
use crate::ui::widgets::tooltip::TooltipRoot;
use crate::world::MaterialResource;
use shared::players::game_mode::GameMode;

/// The count of the catalog when it shows `shown` items, out of every item of the content.
fn of_every_item(shown: usize) -> String {
    count_label(shown, ItemId::all().count())
}

/// The count of the catalog when it shows every item.
fn every_item() -> String {
    of_every_item(ItemId::all().count())
}

/// The search field of the browser.
fn search_field() -> L {
    L::role(Role::TextInput, crate::i18n::tr(SEARCH_LABEL))
}

/// The slot of `item` in the catalog.
fn catalog_slot(item: ItemId) -> L {
    L::role(Role::GridCell, item_name(item)).within(L::marker::<ItemBrowser>())
}

/// The slots of `name` in the cards of the recipe view.
fn card_slot(name: &str) -> L {
    L::role(Role::GridCell, name).within(L::marker::<RecipeCard>())
}

/// The slot of `item` in the grid of the catalog.
fn catalog_grid_slot(item: ItemId) -> L {
    L::role(Role::GridCell, item_name(item)).within(L::marker::<CatalogGrid>())
}

/// The slot of `item` in the row of bookmarks.
fn bookmark_slot(item: ItemId) -> L {
    L::role(Role::GridCell, item_name(item)).within(L::marker::<BookmarkRow>())
}

/// The chip of `tab` in the view of `item`, which counts its recipes, as many as the content
/// gives it.
fn tab(item: ItemId, tab: RecipeTab) -> L {
    let count = cards_of(ItemView { item, tab }).len();
    L::role(Role::Button, &tab_label(tab, count))
}

/// The back button of the recipe view, to the view of `item`, or to the catalog.
fn back_to(item: Option<ItemId>) -> L {
    let history: Vec<ItemView> = item
        .map(|item| ItemView {
            item,
            tab: RecipeTab::Recipes,
        })
        .into_iter()
        .collect();
    L::role(Role::Button, &back_label(&history))
}

/// The chip that keeps the items craftable now.
fn craftable_chip() -> L {
    L::role_lang(Role::Button, "browser.craftable")
}

/// The chip of the category of the wood.
fn wood_chip() -> L {
    L::role(Role::Button, category_name(ItemCategory::Wood))
}

/// The cells and the tooltip of any planks on a card.
fn any_planks() -> String {
    ingredient_label(Ingredient::Tag(ItemTag::Planks))
}

/// What a card says it lacks: `count` of `item`.
fn missing(count: u32, item: ItemId) -> L {
    let items = format!("{count} {}", item_name(item));
    L::text(&crate::i18n::trf("browser.missing", &[("items", &items)]))
}

/// What the browser says when it destroys `count` of `item`.
fn destroyed(count: u32, item: ItemId) -> L {
    L::text(&crate::i18n::trf(
        "browser.destroyed",
        &[("count", &count), ("item", &item_name(item))],
    ))
}

/// What the recipes of `item`, which has none, say: where it comes from, and its uses.
fn gathered(item: ItemId) -> String {
    empty_view_message(ItemView {
        item,
        tab: RecipeTab::Recipes,
    })
}

/// How many items of the catalog the search `query` keeps.
fn matching(query: &str) -> usize {
    catalog::catalog()
        .into_iter()
        .filter(|&item| catalog::matches(query, item))
        .count()
}

/// How many items of the catalog are in `category`.
fn in_category(category: ItemCategory) -> usize {
    catalog::catalog()
        .into_iter()
        .filter(|&item| catalog::shown_in("", Some(category), item))
        .count()
}

impl Harness {
    /// Waits for the catalog to hold a slot per item: they come a few a frame as the browser
    /// shows (`keep_catalog_slots`), then two frames for them to be filtered and laid out. Some
    /// ten frames, which under the load of the full suite took longer than `SCREEN`.
    fn wait_for_catalog(&mut self) {
        let every = catalog::catalog().len();
        self.wait_until("every slot of the catalog", SERVER, |w| {
            let Some(mut slots) = w.try_query_filtered::<(), (
                With<CatalogSlot>,
                Without<BookmarkSlot>,
                Without<RecentSlot>,
            )>() else {
                return false;
            };
            slots.iter(w).count() == every
        });
        self.frames(2);
    }

    /// The first slot of `name` in the cards of the recipe view.
    /// The highest one on screen, then the leftmost: a query gives them in no order, and the last
    /// cards are out of sight below the list.
    fn first_card_slot(&mut self, name: &str) -> Entity {
        let found = self.find(&card_slot(name));
        let center = |slot: &Entity| {
            let at = self.world().get::<UiGlobalTransform>(*slot).unwrap();
            at.translation
        };
        found
            .into_iter()
            .min_by(|a, b| {
                let (a, b) = (center(a), center(b));
                (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap()
            })
            .unwrap_or_else(|| panic!("no slot of {name:?} in the cards"))
    }

    /// What the count of the browser says.
    fn item_count(&mut self) -> String {
        self.text_of(&L::marker::<ItemCount>())
    }

    /// The items the catalog shows.
    fn shown_items(&mut self) -> Vec<ItemId> {
        let found = self.find(&L::marker::<CatalogSlot>());
        found
            .into_iter()
            .map(|entity| self.world().get::<CatalogSlot>(entity).unwrap().0)
            .collect()
    }

    /// How many columns the catalog shows: the distinct lefts of its slots.
    fn catalog_columns(&mut self) -> usize {
        let found = self.find(&L::marker::<CatalogSlot>());
        let mut lefts: Vec<i32> = found
            .into_iter()
            .map(|entity| {
                let world = self.world();
                let center = world.get::<UiGlobalTransform>(entity).unwrap().translation;
                let size = world.get::<ComputedNode>(entity).unwrap().size();
                (center.x - size.x / 2.0).round() as i32
            })
            .collect();
        lefts.sort_unstable();
        lefts.dedup();
        lefts.len()
    }

    /// Scrolls the catalog with the wheel until the slot `slot` finds is wholly in sight: the
    /// catalog holds more items than it shows, and a slot out of sight takes no click.
    fn reveal(&mut self, slot: &L) {
        let list = self.rect_of(&L::marker::<CatalogList>());
        for _ in 0..100 {
            let rect = self.rect_of(slot);
            if rect.min.y >= list.min.y && rect.max.y <= list.max.y {
                return;
            }
            self.hover_at(list.center());
            self.scroll(if rect.max.y > list.max.y { -1.0 } else { 1.0 });
        }
        panic!("{slot:?} never came into sight");
    }

    /// Erases `n` characters before the caret of the focused field.
    fn erase(&mut self, n: usize) {
        for _ in 0..n {
            self.press(KeyCode::Backspace);
        }
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_item_browser_lists_searches_and_filters_the_items() {
    let folder = GameFolder::new().with_world("Catalog").with_items(
        "Catalog",
        "Tester",
        &[(0, ItemId::Dirt, 5)],
    );
    let mut h = enter_world(folder, "Catalog");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Dirt, 5))
    });
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));

    // Beside the open inventory, every item, in 8 columns at 1280x720
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    assert_eq!(h.item_count(), every_item());
    assert_eq!(h.shown_items().len(), ItemId::all().count());
    assert_eq!(h.catalog_columns(), 8);
    let window = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let browser = h.rect_of(&L::marker::<ItemBrowser>());
    let panel = h.rect_of(&L::marker::<InventoryDialog>());
    assert!(window.contains(browser.min) && window.contains(browser.max));
    assert_eq!(window.max.x - browser.max.x, 16.0, "{browser:?}");
    assert!(
        browser.intersect(panel).is_empty(),
        "{browser:?} covers {panel:?}"
    );

    // Each word of the search narrows the list
    h.click(&search_field());
    h.type_text("spr pla");
    h.frames(1);
    assert_eq!(h.item_count(), of_every_item(1));
    assert_eq!(h.shown_items(), [ItemId::SprucePlanks]);
    h.erase(7);
    h.type_text("#tools");
    h.frames(1);
    let tools = catalog::catalog()
        .into_iter()
        .filter(|&item| catalog::matches("#tools", item))
        .count();
    assert_eq!(h.item_count(), of_every_item(tools));

    // Nothing matches
    h.type_text("zzz");
    h.wait_for(
        &L::text(&catalog::no_match_message("#toolszzz", None, false)),
        SCREEN,
    );
    assert!(h.is_visible(&L::lang(NO_MATCH_HINT)));
    assert!(h.shown_items().is_empty());
    h.erase(9);
    h.frames(1);
    assert_eq!(h.item_count(), every_item());
    assert!(!h.is_visible(&L::lang(NO_MATCH_HINT)));

    // A chip keeps one category
    h.click(&wood_chip());
    h.frames(1);
    assert_eq!(
        h.item_count(),
        of_every_item(in_category(ItemCategory::Wood))
    );
    let wood = h.get(&wood_chip());
    assert!(h.world().get::<Checked>(wood).is_some());
    h.click(&L::role_lang(Role::Button, "browser.all"));
    h.frames(1);
    assert_eq!(h.item_count(), every_item());
    assert!(h.world().get::<Checked>(wood).is_none());

    // The tooltip names the item and its category
    let tooltip = L::marker::<TooltipRoot>;
    h.reveal(&catalog_slot(ItemId::OakLog));
    h.hover(&catalog_slot(ItemId::OakLog));
    for text in [
        item_name(ItemId::OakLog).to_string(),
        category_detail(ItemId::OakLog),
    ] {
        h.wait_for(&L::text(&text).within(tooltip()), SCREEN);
    }
    h.reveal(&catalog_slot(ItemId::WoodenPickaxe));
    h.hover(&catalog_slot(ItemId::WoodenPickaxe));
    h.wait_for(
        &L::text(&category_detail(ItemId::WoodenPickaxe)).within(tooltip()),
        SCREEN,
    );

    // In Survival, a click on an item opens its recipes, and takes nothing; Escape goes back to
    // it
    let oak_log = h.get(&catalog_slot(ItemId::OakLog));
    h.reveal(&catalog_slot(ItemId::OakLog));
    h.click(&catalog_slot(ItemId::OakLog));
    h.wait_for(&L::text(&gathered(ItemId::OakLog)), SCREEN);
    h.frames(10);
    assert_eq!(slot(h.world(), 0), Some((ItemId::Dirt, 5)));
    assert_eq!(floating(h.world()), None);
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(h.is_visible(&L::text(&every_item())));
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(oak_log));

    // The search stays while the inventory is closed
    h.click(&search_field());
    h.type_text("oak");
    h.frames(1);
    h.click(&L::cell(20));
    h.press(KeyCode::KeyE);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    assert_eq!(h.value_of::<ItemSearchField>(), "oak");
    assert_eq!(h.item_count(), of_every_item(matching("oak")));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_item_browser_becomes_a_drawer_in_a_small_window() {
    let mut h = enter_world(GameFolder::new().with_world("Drawer"), "Drawer");
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();

    // Four columns still fit beside the panel and its accessories at 900x480
    h.resize(900, 480);
    h.frames(2);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    assert_eq!(h.catalog_columns(), 4);
    assert!(!h.is_visible(&L::marker::<DrawerHandle>()));

    // Not at 640x480: a handle at the right edge, at mid-height
    h.resize(640, 480);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    let handle = h.rect_of(&L::marker::<DrawerHandle>());
    assert_eq!(handle.max.x, 640.0, "{handle:?}");
    assert!((handle.center().y - 240.0).abs() <= 1.0, "{handle:?}");

    // B opens the drawer, flush right, over the panel; Escape closes it, not the inventory
    h.press(KeyCode::KeyB);
    h.frames(2);
    let drawer = h.rect_of(&L::marker::<ItemBrowser>());
    assert_eq!(drawer.max.x, 640.0, "{drawer:?}");
    assert_eq!(h.catalog_columns(), 6);
    assert!(!h.is_visible(&L::marker::<DrawerHandle>()));
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::marker::<PauseMenu>()));

    // The handle opens it; a click on the inventory closes it, one inside it does not
    h.click(&L::marker::<DrawerHandle>());
    h.wait_for(&L::marker::<ItemBrowser>(), SCREEN);
    h.click(&L::lang(ITEM_BROWSER_TITLE).within(L::marker::<ItemBrowser>()));
    h.frames(2);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    h.click(&L::cell(0));
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));

    // Closing the inventory closes the drawer: it opens closed
    h.press(KeyCode::KeyB);
    h.frames(2);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    h.press(KeyCode::KeyE);
    h.press(KeyCode::KeyE);
    h.wait_for(&L::marker::<InventoryRoot>(), SCREEN);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    assert!(h.is_visible(&L::marker::<DrawerHandle>()));

    // `/` opens it on the search; Escape leaves the search, then closes it
    h.type_on(KeyCode::Slash, '/');
    h.frames(2);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    let field = h.get(&search_field());
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(field));
    h.press(KeyCode::Escape);
    h.frames(1);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));

    // Wide again, it docks, and the handle goes
    h.resize(1280, 720);
    h.frames(2);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    assert!(!h.is_visible(&L::marker::<DrawerHandle>()));
}

/// Whether the focus is on `HudBottom` or inside it: the inventory panel or the item browser.
fn focus_in_hud_bottom(w: &World) -> bool {
    let Some(mut entity) = w.resource::<InputFocus>().get() else {
        return false;
    };
    loop {
        if w.get::<HudBottom>(entity).is_some() {
            return true;
        }
        match w.get::<ChildOf>(entity) {
            Some(parent) => entity = parent.parent(),
            None => return false,
        }
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_keyboard_reaches_the_item_browser_and_typing_in_it_moves_nothing() {
    let folder = GameFolder::new().with_world("Keys").with_items(
        "Keys",
        "Tester",
        &[(0, ItemId::Dirt, 5), (12, ItemId::Sand, 3)],
    );
    let mut h = enter_world(folder, "Keys");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 12) == Some((ItemId::Sand, 3))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    let field = h.get(&search_field());
    let focused = |h: &Harness| h.world().resource::<InputFocus>().get();

    // `/` focuses the search, and is not typed in it
    h.type_on(KeyCode::Slash, '/');
    h.frames(1);
    assert_eq!(focused(&h), Some(field));
    assert_eq!(h.value_of::<ItemSearchField>(), "");

    // Over a slot, the game keys are only text: E, a digit, B and Space
    h.hover(&L::cell(12));
    h.type_text("e3b ");
    h.frames(10);
    assert_eq!(h.value_of::<ItemSearchField>(), "e3b ");
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));
    assert_eq!(slot(h.world(), 12), Some((ItemId::Sand, 3)));
    assert_eq!(slot(h.world(), 2), None);

    // Escape clears the search, then leaves it for the inventory
    h.press(KeyCode::Escape);
    h.frames(1);
    assert_eq!(h.value_of::<ItemSearchField>(), "");
    assert_eq!(focused(&h), Some(field));
    h.press(KeyCode::Escape);
    h.frames(1);
    assert_ne!(focused(&h), Some(field));
    assert!(focus_in_hud_bottom(h.world()));
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));

    // Ctrl+F focuses it too; Down goes to the first result, its ring and its tooltip showing
    ctrl(&mut h, KeyCode::KeyF);
    h.frames(1);
    assert_eq!(focused(&h), Some(field));
    h.type_text("planks");
    h.press(KeyCode::ArrowDown);
    h.frames(1);
    let oak_planks = h.get(&catalog_slot(ItemId::OakPlanks));
    assert_eq!(focused(&h), Some(oak_planks));
    assert_eq!(
        h.world().get::<Outline>(oak_planks).unwrap().color,
        theme::accent()
    );
    h.wait_for(
        &L::text(item_name(ItemId::OakPlanks)).within(L::marker::<TooltipRoot>()),
        SCREEN,
    );

    // The arrows move between the results
    h.press(KeyCode::ArrowRight);
    let spruce_planks = h.get(&catalog_slot(ItemId::SprucePlanks));
    assert_eq!(focused(&h), Some(spruce_planks));
    h.press(KeyCode::ArrowLeft);
    assert_eq!(focused(&h), Some(oak_planks));

    // Enter in the search acts as a click on the first result: in Survival, its recipes, the
    // focus on the back button; Escape goes back to the result
    h.click(&search_field());
    h.press(KeyCode::Enter);
    h.wait_for(&tab(ItemId::OakPlanks, RecipeTab::Recipes), SCREEN);
    assert_eq!(focused(&h), Some(h.get(&back_to(None))));
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&of_every_item(matching("planks"))), SCREEN);
    assert_eq!(focused(&h), Some(oak_planks));

    // Tab walks the inventory and the browser, and stays among them
    let (mut in_browser, mut in_inventory) = (false, false);
    for _ in 0..80 {
        h.press(KeyCode::Tab);
        let w = h.world();
        assert!(
            focus_in_hud_bottom(w),
            "Tab left the inventory and the browser"
        );
        let focus = w.resource::<InputFocus>().get().unwrap();
        in_browser |= w.get::<CatalogSlot>(focus).is_some();
        in_inventory |= w.get::<InventoryCell>(focus).is_some();
    }
    assert!(in_browser && in_inventory);

    // Closing lets go of the focus
    h.press(KeyCode::KeyE);
    h.frames(1);
    assert_eq!(focused(&h), None);
}

/// How far the cards of the recipe view are scrolled down.
fn cards_scrolled(world: &mut World) -> f32 {
    let mut cards = world.query_filtered::<&ChildOf, With<RecipeCards>>();
    let list = cards.single(world).unwrap().parent();
    world.get::<ScrollPosition>(list).unwrap().y
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn recipes_and_uses_open_from_the_browser_and_the_history_walks_back() {
    let folder = GameFolder::new().with_world("Recipes").with_items(
        "Recipes",
        "Tester",
        &[(0, ItemId::OakPlanks, 5), (1, ItemId::OakLog, 2)],
    );
    let mut h = enter_world(folder, "Recipes");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 1) == Some((ItemId::OakLog, 2))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    let tooltip = L::marker::<TooltipRoot>;

    // A new player is in Survival: an item craftable now says so, and the keys of the browser
    h.reveal(&catalog_slot(ItemId::OakPlanks));
    h.hover(&catalog_slot(ItemId::OakPlanks));
    h.wait_for(&L::lang(CRAFTABLE_NOTE).within(tooltip()), SCREEN);
    assert!(h.is_visible(&L::text(&catalog_keys_hint(ItemId::OakPlanks, false)).within(tooltip())));

    // The Craftable chip, at the end of the chips, which wrap, is in view and keeps what can be
    // crafted now
    let browser = h.rect_of(&L::marker::<ItemBrowser>());
    let chip = h.rect_of(&craftable_chip());
    assert!(
        browser.contains(chip.min) && browser.contains(chip.max),
        "{chip:?} out of {browser:?}"
    );
    h.click(&craftable_chip());
    h.frames(1);
    assert_eq!(h.item_count(), of_every_item(8));
    let shown = h.shown_items();
    for item in [ItemId::OakPlanks, ItemId::Stick, ItemId::CraftingTable] {
        assert!(shown.contains(&item), "{item:?} not in {shown:?}");
    }
    h.click(&craftable_chip());
    h.frames(1);
    assert_eq!(h.item_count(), every_item());

    // A click on an item shows its recipes, with what the inventory lacks
    h.reveal(&catalog_slot(ItemId::WoodenPickaxe));
    h.click(&catalog_slot(ItemId::WoodenPickaxe));
    h.wait_for(&tab(ItemId::WoodenPickaxe, RecipeTab::Recipes), SCREEN);
    for shown in [
        L::lang("browser.recipes"),
        tab(ItemId::WoodenPickaxe, RecipeTab::Uses),
        back_to(None),
        missing(2, ItemId::Stick),
    ] {
        assert!(h.is_visible(&shown), "{shown:?}");
    }
    assert!(!h.is_visible(&L::text(&every_item())));

    // An ingredient shows its recipes, a right click its uses, each going on the history
    let stick = h.first_card_slot(item_name(ItemId::Stick));
    h.click_entity(stick, MouseButton::Left);
    h.wait_for(&back_to(Some(ItemId::WoodenPickaxe)), SCREEN);
    assert!(h.is_visible(&tab(ItemId::Stick, RecipeTab::Uses)));
    // the cell of a family shows its members in turn, a second each, and acts on the one shown:
    // a click on the oak planks, the whole turn taking longer than SCREEN
    let planks = h.first_card_slot(&any_planks());
    h.wait_until("the oak planks in the cell", Duration::from_secs(10), |w| {
        w.get::<RecipeSlot>(planks).map(|slot| slot.item) == Some(ItemId::OakPlanks)
    });
    h.click_entity(planks, MouseButton::Right);
    h.wait_for(&back_to(Some(ItemId::Stick)), SCREEN);
    assert!(h.is_visible(&L::lang("browser.uses")));
    assert!(h.is_visible(&tab(ItemId::OakPlanks, RecipeTab::Uses)));
    // scrolled down, its cards are left at the top of the next view
    let first = h.first_card_slot(&any_planks());
    h.hover_entity(first);
    h.scroll(-5.);
    h.frames(2);
    let over = h.rect_of(&L::marker::<RecipePanel>());
    let at = h
        .world()
        .get::<UiGlobalTransform>(first)
        .map(|t| t.translation);
    assert!(
        cards_scrolled(h.world_mut()) > 0.0,
        "not scrolled, the cursor at {at:?} in {over:?}"
    );

    // Escape and the back button walk the history back
    h.press(KeyCode::Escape);
    h.wait_for(&back_to(Some(ItemId::WoodenPickaxe)), SCREEN);
    h.frames(2);
    assert_eq!(cards_scrolled(h.world_mut()), 0.0);
    h.click(&back_to(Some(ItemId::WoodenPickaxe)));
    h.wait_for(&back_to(None), SCREEN);
    assert!(h.is_visible(&tab(ItemId::WoodenPickaxe, RecipeTab::Recipes)));

    // A tab shows the uses of the same item, without the history: a wooden tool burns
    h.click(&tab(ItemId::WoodenPickaxe, RecipeTab::Uses));
    h.wait_for(&L::lang("browser.burns_one"), SCREEN);
    assert!(h.is_visible(&back_to(None)));
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::marker::<PauseMenu>()));

    // A right click shows the uses; an item without recipe says where it comes from
    h.reveal(&catalog_slot(ItemId::Cobblestone));
    h.right_click(&catalog_slot(ItemId::Cobblestone));
    h.wait_for(&tab(ItemId::Cobblestone, RecipeTab::Uses), SCREEN);
    h.click(&tab(ItemId::Cobblestone, RecipeTab::Recipes));
    h.wait_for(&L::text(&gathered(ItemId::Cobblestone)), SCREEN);

    // `/` leaves the view for the search; then Escape leaves the search, and closes the inventory
    h.type_on(KeyCode::Slash, '/');
    h.frames(2);
    assert!(h.is_visible(&L::text(&every_item())));
    let field = h.get(&search_field());
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(field));
    h.press(KeyCode::Escape);
    h.frames(1);
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::marker::<PauseMenu>()));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn r_and_u_work_over_any_slot_in_both_modes_and_open_the_drawer() {
    let folder = GameFolder::new().with_world("Keys").with_items(
        "Keys",
        "Tester",
        &[(0, ItemId::OakPlanks, 5)],
    );
    let mut h = enter_world(folder, "Keys");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::OakPlanks, 5))
    });
    h.set_game_mode(GameMode::Creative);
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);

    // In Creative, no Craftable chip, and a click on an item takes it rather than showing its
    // recipes; a second one gives it back
    assert!(!h.is_visible(&craftable_chip()));
    h.reveal(&catalog_slot(ItemId::OakLog));
    h.click(&catalog_slot(ItemId::OakLog));
    h.wait_until("the logs on the cursor", SCREEN, |w| {
        floating(w) == Some((ItemId::OakLog, 64))
    });
    assert!(h.is_visible(&L::text(&every_item())));
    assert!(!h.is_visible(&L::marker::<RecipePanel>()));
    h.reveal(&catalog_slot(ItemId::OakLog));
    h.click(&catalog_slot(ItemId::OakLog));
    h.wait_until("an empty cursor", SCREEN, |w| floating(w).is_none());

    // R over a slot of the inventory shows the recipes of its item, U its uses
    h.hover(&L::cell(0));
    h.press(KeyCode::KeyR);
    h.wait_for(&tab(ItemId::OakPlanks, RecipeTab::Recipes), SCREEN);
    assert!(h.is_visible(&L::text(item_name(ItemId::OakPlanks)).within(L::marker::<RecipePanel>())));
    h.press(KeyCode::KeyU);
    h.wait_for(&tab(ItemId::OakPlanks, RecipeTab::Uses), SCREEN);
    assert!(h.is_visible(&back_to(Some(ItemId::OakPlanks))));

    // R over a slot of a card, and over one of the catalog
    let stick = h.first_card_slot(item_name(ItemId::Stick));
    h.hover_entity(stick);
    h.press(KeyCode::KeyR);
    h.wait_for(&tab(ItemId::Stick, RecipeTab::Uses), SCREEN);
    h.press(KeyCode::Escape);
    h.press(KeyCode::Escape);
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);
    h.reveal(&catalog_slot(ItemId::Chest));
    h.hover(&catalog_slot(ItemId::Chest));
    h.press(KeyCode::KeyR);
    h.wait_for(&tab(ItemId::Chest, RecipeTab::Recipes), SCREEN);
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);

    // In a drawer, U opens the drawer on the uses; Escape then goes back, closes the drawer, and
    // closes the inventory
    h.resize(640, 480);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    h.hover(&L::cell(0));
    h.press(KeyCode::KeyU);
    h.wait_for(&tab(ItemId::OakPlanks, RecipeTab::Uses), SCREEN);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);
    assert!(h.is_visible(&L::marker::<ItemBrowser>()));
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<ItemBrowser>()));
    assert!(h.is_visible(&L::marker::<InventoryRoot>()));
    h.press(KeyCode::Escape);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    assert!(!h.is_visible(&L::marker::<PauseMenu>()));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn creative_takes_from_the_catalog_and_the_list_destroys_the_held_stack() {
    let folder = GameFolder::new().with_world("Creative").with_items(
        "Creative",
        "Tester",
        &[(0, ItemId::Sand, 3)],
    );
    let mut h = enter_world(folder, "Creative");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Sand, 3))
    });
    h.set_game_mode(GameMode::Creative);
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    assert!(h.is_visible(&L::lang(TRASH_HINT)));
    let held = |h: &mut Harness, what: &str, expected: Option<(ItemId, u32)>| {
        h.wait_until(what, SERVER, |w| floating(w) == expected);
    };

    // The tooltip says what the gestures take
    h.reveal(&catalog_slot(ItemId::Dirt));
    h.hover(&catalog_slot(ItemId::Dirt));
    h.wait_for(
        &L::text_containing(&creative_hint(ItemId::Dirt)).within(L::marker::<TooltipRoot>()),
        SCREEN,
    );

    // A click takes a full stack; a click on the list destroys it, and says so
    h.reveal(&catalog_slot(ItemId::Dirt));
    h.click(&catalog_slot(ItemId::Dirt));
    held(&mut h, "a stack of dirt", Some((ItemId::Dirt, 64)));
    let list = h.rect_of(&L::marker::<CatalogList>());
    h.click_at(Vec2::new(list.center().x, list.max.y - 20.0));
    h.wait_for(&destroyed(64, ItemId::Dirt), SCREEN);
    held(&mut h, "an empty cursor", None);

    // A right click takes one, and one more each time; on another item it destroys them
    for _ in 0..3 {
        h.reveal(&catalog_slot(ItemId::Stone));
        h.right_click(&catalog_slot(ItemId::Stone));
        h.frames(1);
    }
    held(&mut h, "three stones", Some((ItemId::Stone, 3)));
    h.reveal(&catalog_slot(ItemId::Dirt));
    h.right_click(&catalog_slot(ItemId::Dirt));
    h.wait_for(&destroyed(3, ItemId::Stone), SCREEN);
    held(&mut h, "an empty cursor", None);

    // Shift+click puts a full stack into the inventory, the hotbar first: a tool comes alone
    h.key_down(KeyCode::ShiftLeft);
    h.reveal(&catalog_slot(ItemId::WoodenPickaxe));
    h.click(&catalog_slot(ItemId::WoodenPickaxe));
    h.key_up(KeyCode::ShiftLeft);
    h.wait_until("the pickaxe in the hotbar", SERVER, |w| {
        slot(w, 1) == Some((ItemId::WoodenPickaxe, 1))
    });
    assert_eq!(floating(h.world()), None);

    // The trash destroys the held stack too
    h.reveal(&catalog_slot(ItemId::Dirt));
    h.click(&catalog_slot(ItemId::Dirt));
    held(&mut h, "a stack of dirt", Some((ItemId::Dirt, 64)));
    h.click(&L::marker::<TrashSlot>());
    held(&mut h, "an empty cursor", None);

    // Enter in the search takes its first result, Shift+Enter puts it into the inventory
    h.type_on(KeyCode::Slash, '/');
    h.type_text("oak lo");
    h.press(KeyCode::Enter);
    held(&mut h, "a stack of logs", Some((ItemId::OakLog, 64)));
    h.click(&L::cell(5));
    held(&mut h, "an empty cursor", None);
    h.click(&search_field());
    h.key_down(KeyCode::ShiftLeft);
    h.press(KeyCode::Enter);
    h.key_up(KeyCode::ShiftLeft);
    h.wait_until("a second stack of logs", SERVER, |w| {
        slot(w, 2) == Some((ItemId::OakLog, 64))
    });
    assert_eq!(slot(h.world(), 5), Some((ItemId::OakLog, 64)));

    // In Survival, the list leaves the held stack alone, and the trash is gone
    h.press(KeyCode::Escape);
    h.press(KeyCode::Escape);
    h.press(KeyCode::KeyE);
    h.frames(2);
    h.set_game_mode(GameMode::Survival);
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    assert!(!h.is_visible(&L::lang(TRASH_HINT)));
    h.click(&L::cell(0));
    held(&mut h, "the sand", Some((ItemId::Sand, 3)));
    let list = h.rect_of(&L::marker::<CatalogList>());
    h.click_at(Vec2::new(list.center().x, list.max.y - 20.0));
    h.frames(20);
    assert_eq!(floating(h.world()), Some((ItemId::Sand, 3)));
    assert_eq!(slot(h.world(), 1), Some((ItemId::WoodenPickaxe, 1)));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn fill_grid_moves_a_recipe_into_the_grid() {
    let folder = GameFolder::new().with_world("Fill").with_items(
        "Fill",
        "Tester",
        &[(0, ItemId::OakLog, 1), (1, ItemId::OakPlanks, 6)],
    );
    let mut h = enter_world(folder, "Fill");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 1) == Some((ItemId::OakPlanks, 6))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);

    // The sticks can be made: their button is enabled
    h.reveal(&catalog_slot(ItemId::Stick));
    h.click(&catalog_slot(ItemId::Stick));
    h.wait_for(&tab(ItemId::Stick, RecipeTab::Recipes), SCREEN);
    h.frames(2);
    let enabled: Vec<Entity> = h
        .find(&L::role_lang(Role::Button, FILL_GRID))
        .into_iter()
        .filter(|&b| h.world().get::<InteractionDisabled>(b).is_none())
        .collect();
    assert_eq!(enabled.len(), 1);
    let fill = enabled[0];

    // A click fills the grid once, at its top left corner, in Survival
    h.click_entity(fill, MouseButton::Left);
    let planks = |n| Some((ItemId::OakPlanks, n));
    h.wait_until("one round in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == planks(1)
            && slot(w, grid_slot(1, 0)) == planks(1)
            && slot(w, 1) == planks(4)
    });
    let made = craft_result(h.world().resource::<Inventory>(), 2);
    assert_eq!(made.map(|stack| stack.item_id), Some(ItemId::Stick));

    // Shift: as many rounds as the inventory holds, the grid back into it first
    h.key_down(KeyCode::ShiftLeft);
    h.click_entity(fill, MouseButton::Left);
    h.key_up(KeyCode::ShiftLeft);
    h.wait_until("three rounds in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == planks(3) && slot(w, grid_slot(1, 0)) == planks(3)
    });
    assert_eq!(slot(h.world(), 1), None);
    assert_eq!(slot(h.world(), 0), Some((ItemId::OakLog, 1)));

    // The result is crafted as usual, one item from each cell
    h.click(&L::marker::<CraftResultCell>());
    h.wait_until("the sticks on the cursor", SERVER, |w| {
        floating(w) == Some((ItemId::Stick, 4))
            && slot(w, grid_slot(0, 0)) == planks(2)
            && slot(w, grid_slot(1, 0)) == planks(2)
    });
}

/// The indices in the items atlas of the icons of `cells`, and the index of the icon of `item`.
fn icons_of(w: &World, cells: &[Entity], item: ItemId) -> (Vec<Option<usize>>, Option<usize>) {
    let atlas = w.resource::<MaterialResource>().items.as_ref();
    let shown = cells
        .iter()
        .map(|&cell| {
            let children = w.get::<Children>(cell)?;
            let icon = children
                .iter()
                .find(|&child| w.get::<SlotIcon>(child).is_some())?;
            Some(w.get::<ImageNode>(icon)?.texture_atlas.as_ref()?.index)
        })
        .collect();
    let expected = atlas.and_then(|atlas| Some(atlas.sprite(&format!("{item:?}"))?.index));
    (shown, expected)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn fill_grid_mixes_the_species_of_planks_at_a_table() {
    let folder = GameFolder::new().with_world("Species").with_items(
        "Species",
        "Tester",
        &[
            (0, ItemId::CraftingTable, 1),
            (9, ItemId::OakPlanks, 5),
            (10, ItemId::SprucePlanks, 4),
        ],
    );
    let mut h = enter_world(folder, "Species");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 10) == Some((ItemId::SprucePlanks, 4))
    });
    place_ahead(&mut h);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_for(&L::lang(CRAFTING_TABLE_TITLE), SCREEN);
    h.wait_for_catalog();

    // One card makes the chest, its ring any planks, the species counted together
    h.reveal(&catalog_slot(ItemId::Chest));
    h.click(&catalog_slot(ItemId::Chest));
    h.wait_for(&tab(ItemId::Chest, RecipeTab::Recipes), SCREEN);
    h.frames(2);
    let ring = h.find(&card_slot(&any_planks()));
    assert_eq!(ring.len(), 8);
    assert!(h.is_visible(&L::lang("browser.grid_table")));
    let tooltip = L::marker::<TooltipRoot>;
    h.hover_entity(ring[0]);
    h.wait_for(&L::text(&any_planks()).within(tooltip()), SCREEN);

    // The planks of the ring show each species in turn, all in step
    for species in [
        ItemId::SprucePlanks,
        ItemId::JunglePlanks,
        ItemId::OakPlanks,
    ] {
        // a frame under load may skip a second: the cycle comes round again
        h.wait_until(
            "the ring showing the next species",
            Duration::from_secs(10),
            |w| {
                let (shown, expected) = icons_of(w, &ring, species);
                expected.is_some() && shown.iter().all(|icon| *icon == expected)
            },
        );
        for &cell in &ring {
            assert_eq!(h.world().get::<RecipeSlot>(cell).unwrap().item, species);
        }
    }

    // Filled, the grid takes all the oak, then the spruce
    let fill = h.get(&L::role_lang(Role::Button, FILL_GRID));
    assert!(h.world().get::<InteractionDisabled>(fill).is_none());
    h.click_entity(fill, MouseButton::Left);
    let oak = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 2)];
    let spruce = [(2, 0), (2, 1), (2, 2)];
    h.wait_until("the ring in the grid", SERVER, |w| {
        oak.iter()
            .all(|&(row, col)| slot(w, grid_slot(row, col)) == Some((ItemId::OakPlanks, 1)))
            && spruce
                .iter()
                .all(|&(row, col)| slot(w, grid_slot(row, col)) == Some((ItemId::SprucePlanks, 1)))
            && slot(w, 9).is_none()
            && slot(w, 10) == Some((ItemId::SprucePlanks, 1))
    });
    let made = craft_result(h.world().resource::<Inventory>(), CRAFTING_GRID_SIZE);
    assert_eq!(made.map(|stack| stack.item_id), Some(ItemId::Chest));

    // And the mixed ring makes a chest
    h.click(&L::marker::<CraftResultCell>());
    h.wait_until("the chest on the cursor", SERVER, |w| {
        floating(w) == Some((ItemId::Chest, 1))
            && oak
                .iter()
                .chain(&spruce)
                .all(|&(row, col)| slot(w, grid_slot(row, col)).is_none())
    });
}

/// The tooltip of an item says what it is for, the same in the inventory and in the browser, and
/// that of an ordinary block says nothing of the kind.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn hovering_an_item_says_what_it_is_for_in_the_inventory_and_the_browser() {
    let worn = [ItemId::ChainGrapple, ItemId::IronChestplate, ItemId::Shield];
    let held: Vec<(u32, ItemId, u32)> = (12..).zip(worn).map(|(at, item)| (at, item, 1)).collect();
    let folder = GameFolder::new()
        .with_world("Summaries")
        .with_items("Summaries", "Tester", &held);
    let mut h = enter_world(folder, "Summaries");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 12) == Some((worn[0], 1))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    for (cell, item, _) in held {
        let summary = item_summary(item).expect("a summary");
        let shown = L::text(summary).within(L::marker::<TooltipRoot>());
        h.hover(&L::cell(cell));
        h.wait_for(&shown, SCREEN);
        h.snapshot(&format!("summary_inventory_{item:?}"));
        // an ordinary block only has its name and its category
        h.reveal(&catalog_grid_slot(ItemId::OakLog));
        h.hover(&catalog_grid_slot(ItemId::OakLog));
        let name = L::text(item_name(ItemId::OakLog)).within(L::marker::<TooltipRoot>());
        h.wait_for(&name, SCREEN);
        assert!(!h.is_visible(&shown));
        h.reveal(&catalog_grid_slot(item));
        h.hover(&catalog_grid_slot(item));
        h.wait_for(&shown, SCREEN);
        h.snapshot(&format!("summary_browser_{item:?}"));
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_bookmarks_any_item_and_the_bookmarks_are_kept_per_world() {
    let folder = GameFolder::new()
        .with_world("Bookmarks")
        .with_world("Elsewhere")
        .with_items("Bookmarks", "Tester", &[(0, ItemId::WoodenPickaxe, 1)]);
    let mut h = enter_world(folder, "Bookmarks");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::WoodenPickaxe, 1))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    let tooltip = L::marker::<TooltipRoot>;
    let saved = |h: &Harness| -> ItemBrowserFile {
        let text = std::fs::read_to_string(h.folder().join(ITEM_BROWSER_PATH)).unwrap();
        ron::from_str(&text).unwrap()
    };

    // A over a slot of the catalog bookmarks its item, says so, and saves it for this world
    h.reveal(&catalog_grid_slot(ItemId::Chest));
    h.hover(&catalog_grid_slot(ItemId::Chest));
    h.wait_for(
        &L::text(&catalog_keys_hint(ItemId::Chest, false)).within(tooltip()),
        SCREEN,
    );
    h.press(KeyCode::KeyA);
    h.wait_for(&L::text(&bookmark_message(ItemId::Chest, true)), SCREEN);
    // the row of bookmarks shows above the grid, which moves down
    h.frames(2);
    h.reveal(&catalog_grid_slot(ItemId::Chest));
    h.hover(&catalog_grid_slot(ItemId::Chest));
    h.wait_for(
        &L::text(&catalog_keys_hint(ItemId::Chest, true)).within(tooltip()),
        SCREEN,
    );
    assert_eq!(saved(&h).worlds["Bookmarks"], [ItemId::Chest]);

    // The recipe view says so under the item's name
    h.press(KeyCode::KeyR);
    h.wait_for(
        &L::text(&bookmarked_detail(ItemId::Chest, true)).within(L::marker::<RecipePanel>()),
        SCREEN,
    );
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);

    // A over a slot of the inventory too
    h.hover(&L::cell(0));
    h.press(KeyCode::KeyA);
    h.wait_for(
        &L::text(&bookmark_message(ItemId::WoodenPickaxe, true)),
        SCREEN,
    );
    assert_eq!(
        saved(&h).worlds["Bookmarks"],
        [ItemId::Chest, ItemId::WoodenPickaxe]
    );
    h.press(KeyCode::KeyA);
    h.wait_for(
        &L::text(&bookmark_message(ItemId::WoodenPickaxe, false)),
        SCREEN,
    );
    assert_eq!(saved(&h).worlds["Bookmarks"], [ItemId::Chest]);

    // The bookmarks show between the chips and the grid, and act as the catalog's slots
    h.wait_for(&bookmark_slot(ItemId::Chest), SCREEN);
    assert!(h.is_visible(&L::lang("browser.bookmarks").within(L::marker::<BookmarkBar>())));
    assert_eq!(h.find(&L::marker::<BookmarkSlot>()).len(), 1);
    h.click(&bookmark_slot(ItemId::Chest));
    h.wait_for(&tab(ItemId::Chest, RecipeTab::Recipes), SCREEN);
    assert!(!h.is_visible(&L::marker::<BookmarkBar>()));
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);
    assert!(h.is_visible(&bookmark_slot(ItemId::Chest)));

    // The arrows reach them from the grid. A on the focused one removes it, and the focus goes
    // to the slot of its item in the grid, where A bookmarks it again
    let focused = |h: &Harness| h.world().resource::<InputFocus>().get();
    h.type_on(KeyCode::Slash, '/');
    h.press(KeyCode::ArrowDown);
    h.frames(1);
    h.press(KeyCode::ArrowUp);
    h.frames(1);
    assert_eq!(focused(&h), Some(h.get(&bookmark_slot(ItemId::Chest))));
    h.press(KeyCode::KeyA);
    h.wait_for(&L::text(&bookmark_message(ItemId::Chest, false)), SCREEN);
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<BookmarkBar>()));
    assert_eq!(focused(&h), Some(h.get(&catalog_grid_slot(ItemId::Chest))));
    h.press(KeyCode::KeyA);
    h.wait_for(&bookmark_slot(ItemId::Chest), SCREEN);
    assert_eq!(saved(&h).worlds["Bookmarks"], [ItemId::Chest]);

    // They are there again when the world is entered again, and only in that world
    leave_and_enter(&mut h, "Bookmarks");
    h.press(KeyCode::KeyE);
    h.wait_for(&bookmark_slot(ItemId::Chest), SCREEN);
    leave_and_enter(&mut h, "Elsewhere");
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<BookmarkBar>()));
    assert!(h.find(&L::marker::<BookmarkSlot>()).is_empty());
    let file = saved(&h);
    assert_eq!(file.worlds.keys().collect::<Vec<_>>(), ["Bookmarks"]);
    assert!(file.servers.is_empty());
}

/// Closes the inventory, saves and quits to the title, and plays the world `world`.
fn leave_and_enter(h: &mut Harness, world: &str) {
    h.press(KeyCode::KeyE);
    h.frames(2);
    h.press(KeyCode::Escape);
    h.click(&L::role_lang(Role::Button, "pause.save_quit"));
    h.wait_until("the title", SERVER, |w| {
        is_in(w, GameState::Menu) && *w.resource::<State<MenuState>>().get() == MenuState::Main
    });
    h.click(&L::lang("home.singleplayer"));
    h.play_world(world);
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::marker::<Hotbar>(), SCREEN);
}

/// The slot of `item` in the row of recent crafts.
fn recent_slot(item: ItemId) -> L {
    L::role(Role::GridCell, item_name(item)).within(L::marker::<RecentRow>())
}

impl Harness {
    /// Clicks `locator` with the left button while `keys` are held.
    fn click_holding(&mut self, keys: &[KeyCode], locator: &L) {
        for &key in keys {
            self.key_down(key);
        }
        self.click(locator);
        for &key in keys {
            self.key_up(key);
        }
    }

    /// The items of the row of recent crafts, in order.
    fn recent_items(&mut self) -> Vec<ItemId> {
        let found = self.find(&L::marker::<RecentSlot>());
        found
            .into_iter()
            .map(|entity| self.world().get::<CatalogSlot>(entity).unwrap().0)
            .collect()
    }
}

/// The slots of the crafting grid whose ghost tint shows, and those whose ghost icon shows.
fn ghost_shown(w: &World) -> (Vec<u32>, Vec<u32>) {
    let mut cells = w
        .try_query_filtered::<(&InventoryCell, &Children), With<CraftingGridCell>>()
        .unwrap();
    let (mut tinted, mut iconed) = (Vec::new(), Vec::new());
    for (cell, children) in cells.iter(w) {
        for child in children.iter() {
            let shown = w.get::<Visibility>(child) != Some(&Visibility::Hidden);
            if shown && w.get::<GhostTint>(child).is_some() {
                tinted.push(cell.id);
            }
            if shown && w.get::<GhostIcon>(child).is_some() {
                iconed.push(cell.id);
            }
        }
    }
    tinted.sort_unstable();
    iconed.sort_unstable();
    (tinted, iconed)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn ctrl_click_fills_the_grid_from_the_browser() {
    let folder = GameFolder::new().with_world("Express").with_items(
        "Express",
        "Tester",
        &[(9, ItemId::OakPlanks, 6)],
    );
    let mut h = enter_world(folder, "Express");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 9) == Some((ItemId::OakPlanks, 6))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    let planks = |n| Some((ItemId::OakPlanks, n));
    let ctrl = [KeyCode::ControlLeft];

    // The tooltip says so
    h.reveal(&catalog_slot(ItemId::Stick));
    h.hover(&catalog_slot(ItemId::Stick));
    h.wait_for(
        &L::text(&catalog_keys_hint(ItemId::Stick, false)).within(L::marker::<TooltipRoot>()),
        SCREEN,
    );

    // Ctrl+click fills one round of the sticks, and opens no view
    h.reveal(&catalog_slot(ItemId::Stick));
    h.click_holding(&ctrl, &catalog_slot(ItemId::Stick));
    h.wait_until("one round of sticks in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == planks(1)
            && slot(w, grid_slot(1, 0)) == planks(1)
            && slot(w, 9) == planks(4)
    });
    assert!(!h.is_visible(&L::marker::<RecipePanel>()));
    assert_eq!(h.world().resource::<ItemBrowserState>().view, None);

    // Ctrl+Shift: as many rounds as the inventory holds, the grid put back first
    h.click_holding(
        &[KeyCode::ControlLeft, KeyCode::ShiftLeft],
        &catalog_slot(ItemId::Stick),
    );
    h.wait_until("three rounds of sticks in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == planks(3)
            && slot(w, grid_slot(1, 0)) == planks(3)
            && slot(w, 9).is_none()
    });

    // Nothing makes dirt: its slot shakes, and nothing is sent. A clock of 20 ms a frame: the
    // shake lasts twelve frames, however long they take
    h.world_mut()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            20,
        )));
    let dirt = h.get(&catalog_slot(ItemId::Dirt));
    h.reveal(&catalog_slot(ItemId::Dirt));
    h.click_holding(&ctrl, &catalog_slot(ItemId::Dirt));
    h.wait_until("the dirt shaking", SCREEN, |w| {
        w.get::<RefusalShake>(dirt).is_some()
    });
    h.world_mut().insert_resource(TimeUpdateStrategy::Automatic);
    h.frames(20);
    assert_eq!(slot(h.world(), grid_slot(0, 0)), planks(3));
    assert_eq!(h.world().resource::<ItemBrowserState>().view, None);

    // In Creative, Ctrl+click fills too, and takes nothing out of the catalog
    h.press(KeyCode::KeyE);
    h.frames(2);
    h.set_game_mode(GameMode::Creative);
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    h.reveal(&catalog_slot(ItemId::CraftingTable));
    h.click_holding(&ctrl, &catalog_slot(ItemId::CraftingTable));
    h.wait_until("the square of planks in the grid", SERVER, |w| {
        [(0, 0), (0, 1), (1, 0), (1, 1)]
            .iter()
            .all(|&(row, col)| slot(w, grid_slot(row, col)) == planks(1))
    });
    h.frames(10);
    assert_eq!(floating(h.world()), None);
    let made = craft_result(h.world().resource::<Inventory>(), 2);
    assert_eq!(made.map(|stack| stack.item_id), Some(ItemId::CraftingTable));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_card_missing_ingredients_lays_a_ghost_until_the_grid_changes() {
    let folder = GameFolder::new().with_world("Ghost").with_items(
        "Ghost",
        "Tester",
        &[
            (9, ItemId::Stick, 1),
            (10, ItemId::OakPlanks, 4),
            (11, ItemId::Dirt, 3),
        ],
    );
    let mut h = enter_world(folder, "Ghost");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 11) == Some((ItemId::Dirt, 3))
    });
    let open_torches = |h: &mut Harness| {
        h.press(KeyCode::KeyE);
        h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
        h.wait_for_catalog();
        h.frames(2);
        h.reveal(&catalog_slot(ItemId::Torch));
        h.click(&catalog_slot(ItemId::Torch));
        h.wait_for(&tab(ItemId::Torch, RecipeTab::Recipes), SCREEN);
        h.frames(2);
    };
    let fill_buttons = |h: &mut Harness| -> Vec<Entity> {
        let buttons = h.find(&L::role_lang(Role::Button, FILL_GRID));
        for &b in &buttons {
            assert!(h.world().get::<InteractionDisabled>(b).is_none());
        }
        buttons
    };
    let (coal, stick) = (grid_slot(0, 0), grid_slot(1, 0));
    let laid = (vec![coal], vec![coal, stick]);
    let no_ghost = (vec![], vec![]);
    open_torches(&mut h);
    assert!(h.is_visible(&missing(1, ItemId::Coal)));

    // The button of a card missing its coal is enabled: it lays the ghost and sends nothing
    let buttons = fill_buttons(&mut h);
    h.click_entity(buttons[0], MouseButton::Left);
    h.wait_until("the ghost of the torch", SCREEN, |w| ghost_shown(w) == laid);
    h.frames(20);
    assert_eq!(ghost_shown(h.world()), laid);
    assert_eq!(slot(h.world(), 9), Some((ItemId::Stick, 1)));
    assert_eq!(slot(h.world(), coal), None);

    // A stack put into the grid takes it away
    h.click(&L::cell(11));
    h.click(&L::cell(grid_slot(1, 1)));
    h.wait_until("the ghost gone with the dirt", SERVER, |w| {
        slot(w, grid_slot(1, 1)) == Some((ItemId::Dirt, 3)) && ghost_shown(w) == no_ghost
    });

    // Laid again, closing the inventory takes it away; with the dirt in the grid, the stick's
    // cell is still empty
    h.click_entity(buttons[0], MouseButton::Left);
    h.wait_until("the ghost again", SCREEN, |w| ghost_shown(w) == laid);
    h.press(KeyCode::KeyE);
    h.frames(2);
    assert_eq!(h.world().resource::<GridGhost>().0, None);
    assert_eq!(ghost_shown(h.world()), no_ghost);

    // Another ghost replaces it: the charcoal's
    open_torches(&mut h);
    let buttons = fill_buttons(&mut h);
    h.click_entity(buttons[0], MouseButton::Left);
    h.wait_until("the ghost of the torch of coal", SCREEN, |w| {
        ghost_shown(w) == laid
    });
    h.click_entity(buttons[1], MouseButton::Left);
    h.wait_until("the ghost of the torch of charcoal", SCREEN, |w| {
        w.resource::<GridGhost>()
            .0
            .as_ref()
            .is_some_and(|ghost| ghost.cells[0].ingredient == Ingredient::Item(ItemId::Charcoal))
    });
    assert_eq!(ghost_shown(h.world()), laid);

    // And a fill replaces it: Ctrl+click on the crafting table puts the grid back and fills it
    h.press(KeyCode::Escape);
    h.wait_for(&L::text(&every_item()), SCREEN);
    h.reveal(&catalog_slot(ItemId::CraftingTable));
    h.click_holding(
        &[KeyCode::ControlLeft],
        &catalog_slot(ItemId::CraftingTable),
    );
    h.wait_until("the square of planks in the grid", SERVER, |w| {
        [(0, 0), (0, 1), (1, 0), (1, 1)]
            .iter()
            .all(|&(row, col)| slot(w, grid_slot(row, col)) == Some((ItemId::OakPlanks, 1)))
    });
    assert_eq!(h.world().resource::<GridGhost>().0, None);
    assert_eq!(ghost_shown(h.world()), no_ghost);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_items_crafted_go_into_recent() {
    let folder = GameFolder::new().with_world("Recent").with_items(
        "Recent",
        "Tester",
        &[(9, ItemId::OakLog, 2)],
    );
    let mut h = enter_world(folder, "Recent");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 9) == Some((ItemId::OakLog, 2))
    });
    h.press(KeyCode::KeyE);
    h.wait_for(&L::lang(ITEM_BROWSER_TITLE), SCREEN);
    h.wait_for_catalog();
    h.frames(2);
    assert!(!h.is_visible(&L::marker::<RecentBar>()));
    let ctrl = [KeyCode::ControlLeft];
    let craft_all = |h: &mut Harness| {
        h.key_down(KeyCode::ShiftLeft);
        h.click(&L::marker::<CraftResultCell>());
        h.key_up(KeyCode::ShiftLeft);
    };

    // Planks from a log, then sticks: the newest first
    h.reveal(&catalog_grid_slot(ItemId::OakPlanks));
    h.click_holding(&ctrl, &catalog_grid_slot(ItemId::OakPlanks));
    h.wait_until("a log in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == Some((ItemId::OakLog, 1))
    });
    craft_all(&mut h);
    h.wait_for(&recent_slot(ItemId::OakPlanks), SCREEN);
    assert!(h.is_visible(&L::lang("browser.recent").within(L::marker::<RecentBar>())));
    h.wait_until("four planks", SERVER, |w| {
        (0..36).any(|n| slot(w, n) == Some((ItemId::OakPlanks, 4)))
    });
    h.reveal(&catalog_grid_slot(ItemId::Stick));
    h.click_holding(&ctrl, &catalog_grid_slot(ItemId::Stick));
    h.wait_until("planks in the grid", SERVER, |w| {
        slot(w, grid_slot(1, 0)) == Some((ItemId::OakPlanks, 1))
    });
    craft_all(&mut h);
    h.wait_for(&recent_slot(ItemId::Stick), SCREEN);
    assert_eq!(h.recent_items(), [ItemId::Stick, ItemId::OakPlanks]);

    // Planks again: once, and first
    h.wait_until("an empty grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)).is_none() && slot(w, grid_slot(1, 0)).is_none()
    });
    h.reveal(&catalog_grid_slot(ItemId::OakPlanks));
    h.click_holding(&ctrl, &catalog_grid_slot(ItemId::OakPlanks));
    h.wait_until("the other log in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == Some((ItemId::OakLog, 1))
    });
    craft_all(&mut h);
    h.wait_until("the planks first again", SCREEN, |w| {
        let mut slots = w
            .try_query_filtered::<&CatalogSlot, With<RecentSlot>>()
            .unwrap();
        let items: Vec<ItemId> = slots.iter(w).map(|slot| slot.0).collect();
        items == [ItemId::OakPlanks, ItemId::Stick]
    });
    h.frames(2);
    assert_eq!(h.recent_items(), [ItemId::OakPlanks, ItemId::Stick]);

    // A recent slot acts as the catalog's: Ctrl+click fills the grid with its recipe
    h.click_holding(&ctrl, &recent_slot(ItemId::Stick));
    h.wait_until("planks for sticks in the grid", SERVER, |w| {
        slot(w, grid_slot(0, 0)) == Some((ItemId::OakPlanks, 1))
            && slot(w, grid_slot(1, 0)) == Some((ItemId::OakPlanks, 1))
    });
}
