//! The shop of a mod (`ServerToClientMessage::Shop`, `client.set-shop`): a screen of tabs of
//! offers, a card each with its icon, its name, a note and its cost, red while the player cannot
//! pay it. A click on a card, or the keys 1 to 9, 0, - and = on the first twelve offers of the tab
//! shown (each card shows its key, `SCREEN_KEYS`), run the shop's command with the offer's id (`/buy 12`), as a line of the chat; the
//! mod answers with the shop again. Left and Right change the tab, wherever the focus is; the
//! cards of a tab that holds more than fit scroll under the wheel. The resources the shop asks
//! for are counted in its header (only those carried, when they are many).
//!
//! A shop that `open`s opens the screen; another only updates the screen open, and is dropped
//! once the player closed it (Escape). `None` closes it.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        FocusGained, InputFocus,
    },
    picking::hover::Hovered,
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{observe, Activate, Button as UiButton, ScrollArea, ScrollIntoView},
};
use shared::messages::{ShopOfferView, ShopView};
use shared::players::Inventory;
use shared::world::ItemId;

use crate::i18n::{tr, tr_lang};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::chat::ChatOpensOver;
use crate::ui::hud::hotbar::{screen_key_index, screen_key_label};
use crate::ui::hud::inventory::item_name;
use crate::ui::hud::round_intro::GOLD;
use crate::ui::hud::waiting_room::WaitingRoomCommand;
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::theme;
use crate::ui::widgets::button::{ButtonVariant, ThemedButton};
use crate::ui::widgets::focus::{keep_focus_inside, release_focus, FocusRing};
use crate::ui::widgets::hints::{hint_bar, Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::list::spawn_scrollbar_shown;
use crate::ui::widgets::slot::{count_label, slot_gem, slot_node, ENCHANTED_TINT, ICON_SIZE};
use crate::ui::widgets::tabs::{spawn_tabs, TabChange, TabsOnArrows};
use crate::ui::widgets::{raised_bevel, sunken_bevel};
use crate::world::MaterialResource;

const HINTS: [Hint; 3] = [
    Hint {
        keys: "1-9",
        action: "Buy",
    },
    Hint {
        keys: "←→",
        action: "Tabs",
    },
    Hint {
        keys: "Esc",
        action: "Close",
    },
];

const PANEL_WIDTH: f32 = 900.0;
const PANEL_HEIGHT: f32 = 600.0;
/// The cards of a row of the grid.
const COLUMNS: u16 = 3;
/// The side of the small icon of a cost, and of a resource of the header.
const SMALL_ICON: f32 = 18.0;

/// The shop the screen shows, while it is open.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct ModShop(pub Option<ShopView>);

/// What the server said of the shop, applied to `ModShop` as `open` asks.
pub struct ShopUpdate(pub Option<ShopView>);

impl Command for ShopUpdate {
    type Out = ();

    fn apply(self, world: &mut World) {
        let mut shop = world.resource_mut::<ModShop>();
        match self.0 {
            Some(view) if view.open || shop.0.is_some() => shop.0 = Some(view),
            Some(_) => {}
            None => shop.0 = None,
        }
    }
}

/// The root of the screen, and the tab it shows.
#[derive(Component)]
pub struct ShopRoot {
    tab: usize,
}

/// The parts filled again when the shop, the tab or the inventory change.
#[derive(Component)]
struct ShopHeader;
#[derive(Component)]
struct ShopGrid;
/// The column the grid scrolls in.
#[derive(Component)]
struct ShopScroll;

pub fn shop_plugin(app: &mut App) {
    app.init_resource::<ModShop>().add_systems(
        Update,
        (
            shop_keys,
            show_shop.run_if(resource_changed::<ModShop>.or_else(resource_changed::<Inventory>)),
        )
            .chain()
            .run_if(in_state(GameState::Game)),
    );
}

/// Forgets the shop of an earlier session.
pub fn forget_shop(mut shop: ResMut<ModShop>) {
    shop.0 = None;
}

/// The line a click on the offer `id` of `view` sends, made once for each.
fn command(view: &ShopView, id: u32) -> WaitingRoomCommand {
    static LINES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let line = format!("{} {id}", view.command);
    let mut lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    let lines = lines.get_or_insert_with(HashSet::new);
    let line = match lines.get(line.as_str()) {
        Some(&known) => known,
        None => {
            let made: &'static str = Box::leak(line.into_boxed_str());
            lines.insert(made);
            made
        }
    };
    WaitingRoomCommand(line)
}

/// How many of `item` the player carries.
fn carried(inventory: &Inventory, item: ItemId) -> u32 {
    inventory
        .inner
        .values()
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

/// Whether the player can have `offer` now: it is enabled, and the player pays its cost.
pub fn affordable(offer: &ShopOfferView, inventory: &Inventory) -> bool {
    offer.enabled && carried(inventory, offer.cost) >= offer.cost_count
}

/// The items the offers of `view` cost, each once, in the order they first come.
fn resources(view: &ShopView) -> Vec<ItemId> {
    let mut items = Vec::new();
    for offer in view.tabs.iter().flat_map(|tab| &tab.offers) {
        if offer.cost_count > 0 && !items.contains(&offer.cost) {
            items.push(offer.cost);
        }
    }
    items
}

/// The name of an offer: its own, else its item's.
fn offer_name(offer: &ShopOfferView) -> String {
    if offer.name.key.is_empty() {
        item_name(offer.goods)
    } else {
        tr_lang(&offer.name)
    }
}

/// Escape closes the screen; the keys 1 to 9, 0, - and = (`SCREEN_KEYS`) buy the offers of the
/// tab shown.
fn shop_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Option<Res<UIMode>>,
    roots: Query<&ShopRoot>,
    inventory: Res<Inventory>,
    mut shop: ResMut<ModShop>,
    mut sent: MessageWriter<WaitingRoomCommand>,
) {
    let (Ok(root), Some(view)) = (roots.single(), &shop.0) else {
        return;
    };
    // a text field has the keys
    if ui_mode.is_some_and(|mode| *mode == UIMode::Typing) {
        return;
    }
    if is_action_just_pressed(GameAction::Escape, &keys, &key_map) {
        shop.0 = None;
        return;
    }
    let Some(index) = screen_key_index(&keys) else {
        return;
    };
    let offer = view
        .tabs
        .get(root.tab)
        .and_then(|tab| tab.offers.get(index));
    if let Some(offer) = offer.filter(|offer| affordable(offer, &inventory)) {
        sent.write(command(view, offer.id));
    }
}

/// What the open screen shows of the shop: the shop and its tab, how many of each resource the
/// player carries (the header), and which offers it can have (the cards).
#[derive(PartialEq)]
struct Shown {
    view: ShopView,
    tab: usize,
    carried: Vec<u32>,
    affordable: Vec<bool>,
}

impl Shown {
    fn of(view: &ShopView, tab: usize, inventory: &Inventory) -> Self {
        Self {
            view: view.clone(),
            tab,
            carried: resources(view)
                .into_iter()
                .map(|item| carried(inventory, item))
                .collect(),
            affordable: view
                .tabs
                .iter()
                .flat_map(|tab| &tab.offers)
                .map(|offer| affordable(offer, inventory))
                .collect(),
        }
    }
}

/// Opens the screen when a shop comes, fills its header or its cards again when what they show
/// changes, and closes it when it goes. A change of the inventory that changes nothing of them
/// leaves them as they are: the cards are rebuilt when filled again, and a card rebuilt between
/// the press and the release of a click is never clicked.
#[allow(clippy::too_many_arguments)]
fn show_shop(
    shop: Res<ModShop>,
    inventory: Res<Inventory>,
    materials: Res<MaterialResource>,
    mut roots: Query<(Entity, &mut ShopRoot)>,
    headers: Query<Entity, With<ShopHeader>>,
    grids: Query<Entity, With<ShopGrid>>,
    assets: Res<AssetServer>,
    mut focus: ResMut<InputFocus>,
    parents: Query<&ChildOf>,
    mut filled: Local<Option<Shown>>,
    mut commands: Commands,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let Some(view) = &shop.0 else {
        for (root, _) in &roots {
            release_focus(root, &mut focus, &parents);
            commands.entity(root).despawn();
        }
        *filled = None;
        return;
    };
    let Ok((_, mut root)) = roots.single_mut() else {
        spawn_shop(&mut commands, &assets, view, &inventory, &materials);
        *filled = Some(Shown::of(view, 0, &inventory));
        return;
    };
    if root.tab >= view.tabs.len() {
        root.tab = 0;
    }
    let now = Shown::of(view, root.tab, &inventory);
    let (same_header, same_cards) = filled.as_ref().map_or((false, false), |before| {
        let same_view = before.view == now.view;
        (
            same_view && before.carried == now.carried,
            same_view && before.tab == now.tab && before.affordable == now.affordable,
        )
    });
    *filled = Some(now);
    if !same_header {
        for header in &headers {
            fill_header(&mut commands, header, view, &inventory, &materials, &font);
        }
    }
    if !same_cards {
        for grid in &grids {
            fill_grid(
                &mut commands,
                grid,
                view,
                root.tab,
                &inventory,
                &materials,
                &font,
            );
        }
    }
}

fn text(content: impl Into<String>, size: f32, color: Color, font: &Handle<Font>) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// The icon of `item`, `size` wide, hidden when the atlas has none.
fn item_icon(
    item: ItemId,
    size: f32,
    materials: &MaterialResource,
) -> (ImageNode, Node, Visibility, Pickable) {
    let atlas = materials.items.as_ref();
    let sprite = atlas.and_then(|atlas| atlas.sprite(&format!("{item:?}")));
    let image = match (atlas, sprite.clone()) {
        (Some(atlas), Some(sprite)) => ImageNode::from_atlas_image(atlas.texture.clone(), sprite),
        _ => ImageNode::default(),
    };
    (
        image,
        Node {
            width: px(size),
            height: px(size),
            ..default()
        },
        if sprite.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
        Pickable::IGNORE,
    )
}

/// The screen of `view`, on its first tab.
fn spawn_shop(
    commands: &mut Commands,
    assets: &AssetServer,
    view: &ShopView,
    inventory: &Inventory,
    materials: &MaterialResource,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let title = tr_lang(&view.title);
    let root = commands
        .spawn((
            ShopRoot { tab: 0 },
            UiDialog,
            ChatOpensOver,
            Visibility::Visible,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(title.clone()),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect {
                    top: px(theme::space_xl()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_xl()),
                    left: px(theme::space_l()),
                    right: px(theme::space_l()),
                },
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.55)),
            GlobalZIndex(6),
            TabGroup::modal(),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                width: px(PANEL_WIDTH),
                max_width: percent(100),
                height: px(PANEL_HEIGHT),
                max_height: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                padding: UiRect::all(px(theme::space_l())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(root),
        ))
        .id();
    let header = commands
        .spawn((
            ShopHeader,
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    fill_header(commands, header, view, inventory, materials, &font);
    let labels: Vec<String> = view.tabs.iter().map(|tab| tr_lang(&tab.name)).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let bar = spawn_tabs(
        commands,
        &crate::ui::widgets::tabs::Tabs {
            label: &title,
            tabs: &labels,
            selected: 0,
        },
        font.clone(),
    );
    commands
        .entity(bar)
        .insert((ChildOf(panel), TabsOnArrows))
        .observe(choose_tab);
    // the cards scroll under the wheel where a tab holds more than fit, a scrollbar beside them
    let frame = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    // a column that scrolls, the grid in it: the layout measures a grid's content wrong
    let list = commands
        .spawn((
            ShopScroll,
            ScrollArea,
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ChildOf(frame),
        ))
        .observe(|gained: On<FocusGained>, mut commands: Commands| {
            commands.trigger(ScrollIntoView {
                entity: gained.original_event_target(),
            });
        })
        .id();
    let grid = commands
        .spawn((
            ShopGrid,
            AccessibilityNode(accesskit::Node::new(Role::List)),
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(COLUMNS, 1.0),
                grid_auto_rows: vec![GridTrack::auto()],
                row_gap: px(theme::space_s()),
                column_gap: px(theme::space_s()),
                flex_shrink: 0.0,
                align_content: AlignContent::Start,
                ..default()
            },
            ChildOf(list),
        ))
        .id();
    // most tabs fit: no scrollbar until one does not
    spawn_scrollbar_shown(commands, list, frame, Display::None);
    fill_grid(commands, grid, view, 0, inventory, materials, &font);
    commands.spawn((
        hint_bar(&HINTS, font, assets.load(MONO_FONT_PATH)),
        ChildOf(root),
    ));
    keep_focus_inside(commands, root, Some(bar));
}

/// The resources the header counts all, zeros too; past them, only those carried.
const PURSE_ALL: usize = 6;

/// The title, and how many of each resource the shop asks for the player carries.
fn fill_header(
    commands: &mut Commands,
    header: Entity,
    view: &ShopView,
    inventory: &Inventory,
    materials: &MaterialResource,
    font: &Handle<Font>,
) {
    commands.entity(header).despawn_related::<Children>();
    commands.spawn((
        text(tr_lang(&view.title), theme::font_xl(), GOLD, font),
        ChildOf(header),
    ));
    let purse = commands
        .spawn((
            Node {
                column_gap: px(theme::space_m()),
                row_gap: px(theme::space_xs()),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::FlexEnd,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 1.0,
                ..default()
            },
            ChildOf(header),
        ))
        .id();
    // a shop that asks for many things (the merchant of Skyblock buys all a farm yields) counts
    // only those the player carries: its 25 zeros ran off the panel
    let mut counted = resources(view);
    if counted.len() > PURSE_ALL {
        counted.retain(|&item| carried(inventory, item) > 0);
    }
    for item in counted {
        commands.spawn((
            Node {
                column_gap: px(theme::space_xs()),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(purse),
            children![
                item_icon(item, SMALL_ICON, materials),
                text(
                    carried(inventory, item).to_string(),
                    theme::font_m(),
                    theme::text(),
                    font
                ),
            ],
        ));
    }
}

/// The cards of the offers of the tab `tab`, the first twelve marked with their keys.
fn fill_grid(
    commands: &mut Commands,
    grid: Entity,
    view: &ShopView,
    tab: usize,
    inventory: &Inventory,
    materials: &MaterialResource,
    font: &Handle<Font>,
) {
    commands.entity(grid).despawn_related::<Children>();
    let Some(tab) = view.tabs.get(tab) else {
        return;
    };
    for (index, offer) in tab.offers.iter().enumerate() {
        spawn_card(
            commands, grid, view, index, offer, inventory, materials, font,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_card(
    commands: &mut Commands,
    grid: Entity,
    view: &ShopView,
    index: usize,
    offer: &ShopOfferView,
    inventory: &Inventory,
    materials: &MaterialResource,
    font: &Handle<Font>,
) {
    let name = offer_name(offer);
    let pays = carried(inventory, offer.cost) >= offer.cost_count;
    let line = command(view, offer.id);
    let card = commands
        .spawn((
            UiButton,
            AccessibleLabel::new(name.clone()),
            TabIndex(0),
            Hovered::default(),
            FocusRing,
            ThemedButton(ButtonVariant::Default),
            Node {
                border: UiRect::all(px(theme::bevel_width())),
                padding: UiRect::all(px(theme::space_s())),
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(grid),
            observe(
                move |_: On<Activate>, mut sent: MessageWriter<WaitingRoomCommand>| {
                    sent.write(line);
                },
            ),
        ))
        .id();
    if !offer.enabled || !pays {
        commands.entity(card).insert(InteractionDisabled);
    }
    // the icon in its slot, the count over it, the key in its corner, and the gem of an
    // enchanted item in the other, its icon tinted as in a slot of the inventory
    let count = if offer.goods_count > 1 {
        count_label(offer.goods_count)
    } else {
        String::new()
    };
    let key = screen_key_label(index);
    let mut icon = item_icon(offer.goods, ICON_SIZE, materials);
    if offer.enchanted {
        icon.0.color = ENCHANTED_TINT;
    }
    let slot = commands
        .spawn((
            Node {
                flex_shrink: 0.0,
                ..slot_node()
            },
            BackgroundColor(theme::slot()),
            sunken_bevel(),
            Pickable::IGNORE,
            ChildOf(card),
            children![
                icon,
                (
                    text(count, theme::font_s(), theme::text(), font),
                    Node {
                        position_type: PositionType::Absolute,
                        right: px(theme::bevel_width()),
                        bottom: px(theme::bevel_width()),
                        ..default()
                    },
                ),
                (
                    text(key, theme::font_s(), GOLD, font),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(theme::bevel_width() + 1.0),
                        top: px(theme::bevel_width()),
                        ..default()
                    },
                ),
            ],
        ))
        .id();
    if offer.enchanted {
        let gem = commands.spawn((slot_gem(), ChildOf(slot))).id();
        commands.entity(gem).insert(Visibility::Inherited);
    }
    let words = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                min_width: px(0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(card),
        ))
        .id();
    let tint = if offer.enabled {
        theme::text()
    } else {
        theme::muted()
    };
    commands.spawn((text(name, theme::font_m(), tint, font), ChildOf(words)));
    if !offer.note.key.is_empty() {
        commands.spawn((
            text(tr_lang(&offer.note), theme::font_s(), theme::muted(), font),
            ChildOf(words),
        ));
    }
    if offer.enabled && offer.cost_count > 0 {
        let colour = if pays { theme::ok() } else { theme::danger() };
        commands.spawn((
            Node {
                column_gap: px(theme::space_xs()),
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(words),
            children![
                item_icon(offer.cost, SMALL_ICON, materials),
                text(
                    format!("{} {}", offer.cost_count, item_name(offer.cost)),
                    theme::font_s(),
                    colour,
                    font
                ),
            ],
        ));
    } else if offer.enabled {
        commands.spawn((
            text(tr("shop.free"), theme::font_s(), theme::ok(), font),
            ChildOf(words),
        ));
    }
}

/// Shows the tab chosen.
fn choose_tab(
    change: On<TabChange>,
    mut roots: Query<&mut ShopRoot>,
    grids: Query<Entity, With<ShopGrid>>,
    lists: Query<Entity, With<ShopScroll>>,
    shop: Res<ModShop>,
    inventory: Res<Inventory>,
    materials: Res<MaterialResource>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (Ok(mut root), Some(view)) = (roots.single_mut(), &shop.0) else {
        return;
    };
    root.tab = change.index;
    let font: Handle<Font> = assets.load(FONT_PATH);
    // each tab from its top
    for list in &lists {
        commands.entity(list).insert(ScrollPosition::default());
    }
    for grid in &grids {
        fill_grid(
            &mut commands,
            grid,
            view,
            root.tab,
            &inventory,
            &materials,
            &font,
        );
    }
}

#[cfg(test)]
mod tests {
    use shared::messages::{LangText, ShopTabView};
    use shared::world::{ItemStack, ItemType};

    use super::*;

    fn lang(key: &str) -> LangText {
        LangText {
            key: key.to_string(),
            args: vec![],
        }
    }

    fn offer(id: u32, goods: ItemId, cost: ItemId, cost_count: u32) -> ShopOfferView {
        ShopOfferView {
            id,
            goods,
            goods_count: 1,
            name: lang(""),
            cost,
            cost_count,
            note: lang(""),
            enabled: true,
            enchanted: false,
        }
    }

    pub(crate) fn shop(open: bool) -> ShopView {
        ShopView {
            title: lang("Shop"),
            command: "buy".to_string(),
            tabs: vec![ShopTabView {
                name: lang("Blocks"),
                icon: Some(ItemId::OrangeWool),
                offers: vec![
                    ShopOfferView {
                        goods_count: 16,
                        ..offer(1, ItemId::OrangeWool, ItemId::IronIngot, 4)
                    },
                    offer(2, ItemId::StoneSword, ItemId::IronIngot, 10),
                    ShopOfferView {
                        enchanted: true,
                        ..offer(3, ItemId::IronSword, ItemId::GoldIngot, 7)
                    },
                    ShopOfferView {
                        enabled: false,
                        note: lang("Owned"),
                        ..offer(4, ItemId::IronChestplate, ItemId::GoldIngot, 12)
                    },
                ],
            }],
            open,
        }
    }

    fn iron(nb: u32) -> Inventory {
        let mut inventory = Inventory::new();
        inventory.inner.insert(
            3,
            ItemStack {
                item_id: ItemId::IronIngot,
                item_type: ItemType::Generic,
                nb,
            },
        );
        inventory
    }

    #[test]
    fn a_shop_opens_only_when_it_says_so_and_updates_the_one_open() {
        let mut world = World::new();
        world.init_resource::<ModShop>();
        ShopUpdate(Some(shop(false))).apply(&mut world);
        assert_eq!(world.resource::<ModShop>().0, None, "not open: dropped");
        ShopUpdate(Some(shop(true))).apply(&mut world);
        assert!(world.resource::<ModShop>().0.is_some());
        let mut updated = shop(false);
        updated.tabs[0].offers.pop();
        ShopUpdate(Some(updated.clone())).apply(&mut world);
        assert_eq!(world.resource::<ModShop>().0, Some(updated));
        ShopUpdate(None).apply(&mut world);
        assert_eq!(world.resource::<ModShop>().0, None);
    }

    #[test]
    fn an_offer_is_had_when_it_is_enabled_and_paid_and_sends_its_command() {
        let view = shop(true);
        let offers = &view.tabs[0].offers;
        assert!(affordable(&offers[0], &iron(4)));
        assert!(!affordable(&offers[0], &iron(3)));
        assert!(!affordable(&offers[3], &iron(64)), "owned");
        assert_eq!(resources(&view), [ItemId::IronIngot, ItemId::GoldIngot]);
        assert_eq!(command(&view, 12).0, "buy 12");
        assert!(std::ptr::eq(command(&view, 12).0, command(&view, 12).0));
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_a_shop() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().insert_resource(iron(9));
        golden
            .world_mut()
            .commands()
            .queue(move |world: &mut World| {
                let assets = world.resource::<AssetServer>().clone();
                let materials = MaterialResource::default();
                let inventory = world.resource::<Inventory>().clone();
                spawn_shop(
                    &mut world.commands(),
                    &assets,
                    &shop(true),
                    &inventory,
                    &materials,
                );
                world.flush();
            });
        golden.world_mut().flush();
        golden.world_mut().resource_mut::<InputFocus>().clear();
        golden.wait_for_fonts();
        golden.frames(1);
        golden.assert_matches("shop");
    }

    /// A tab of more cards than fit, as the quick buy of Bed Wars (15 and the card that edits
    /// it): its cards scroll, so that the last can be reached.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_cards_of_a_long_tab_scroll() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().insert_resource(iron(9));
        let mut view = shop(true);
        let first = view.tabs[0].offers[1].clone();
        view.tabs[0].offers = (0..16)
            .map(|id| ShopOfferView {
                id,
                ..first.clone()
            })
            .collect();
        golden
            .world_mut()
            .commands()
            .queue(move |world: &mut World| {
                let assets = world.resource::<AssetServer>().clone();
                let inventory = world.resource::<Inventory>().clone();
                spawn_shop(
                    &mut world.commands(),
                    &assets,
                    &view,
                    &inventory,
                    &MaterialResource::default(),
                );
                world.flush();
            });
        golden.world_mut().flush();
        golden.wait_for_fonts();
        golden.frames(2);
        assert_eq!(cards(&mut golden).len(), 16);
        let world = golden.world_mut();
        let mut lists = world.query_filtered::<(&Node, &ComputedNode), With<ShopScroll>>();
        let (node, computed) = lists.single(world).unwrap();
        assert_eq!(node.overflow, Overflow::scroll_y());
        assert!(
            computed.content_size().y > computed.size().y,
            "more cards than fit: {:?} in {:?}",
            computed.content_size(),
            computed.size()
        );
    }

    /// The cards of an open shop, in their order.
    fn cards(golden: &mut crate::ui::golden::UiGolden) -> Vec<Entity> {
        let world = golden.world_mut();
        let mut grids = world.query_filtered::<&Children, With<ShopGrid>>();
        grids.single(world).unwrap().iter().collect()
    }

    /// The server sends the inventory every tick, and a pickup changes it: the cards are made
    /// again only when an offer can be had or no longer, so that a click lands on the card it
    /// pressed (a card made again between the press and the release is never clicked).
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_cards_stay_while_the_inventory_changes_nothing_they_show() {
        let mut golden = crate::ui::golden::UiGolden::new();
        let world = golden.world_mut();
        world.init_resource::<InputFocus>();
        world.insert_resource(MaterialResource::default());
        world.insert_resource(iron(5));
        world.insert_resource(ModShop(Some(shop(true))));
        // one system, whose memory of what it filled lasts from a run to the next
        let show = world.register_system(show_shop);
        let run = |golden: &mut crate::ui::golden::UiGolden| {
            golden.world_mut().run_system(show).unwrap();
        };
        run(&mut golden);
        let first = cards(&mut golden);
        assert_eq!(first.len(), 4);
        // the same inventory sent again, then one more ingot that pays for nothing more
        for nb in [5, 6] {
            golden.world_mut().insert_resource(iron(nb));
            run(&mut golden);
            assert_eq!(cards(&mut golden), first, "{nb} ingots");
        }
        // ten ingots pay for the stone sword: the cards are made again, its own enabled
        golden.world_mut().insert_resource(iron(10));
        run(&mut golden);
        let again = cards(&mut golden);
        assert_eq!(again.len(), 4);
        assert!(again.iter().all(|card| !first.contains(card)));
        assert!(golden
            .world_mut()
            .get::<InteractionDisabled>(again[1])
            .is_none());
    }
}
