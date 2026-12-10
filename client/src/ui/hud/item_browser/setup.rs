use std::collections::HashSet;

use crate::i18n::tr;
use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode, input_focus::tab_navigation::TabIndex, picking::hover::Hovered,
    prelude::*, text::EditableText, ui_widgets::Button as UiButton,
};
use shared::world::{ItemCategory, ItemId};

use super::catalog::{catalog, category_detail, pack_label, CatalogItems, NO_MATCH_HINT};
use super::creative::{TRASH_HINT, TRASH_LABEL};
use super::display::browser_shown;
use super::layout::BrowserLayout;
use super::recipes::item_keys_hint;
use super::{
    choose_category, clear_or_leave_search, cycle_pack, open_drawer, search_arrow_down,
    spawn_recipe_panel, submit_search, toggle_craftable, BookmarkBar, BookmarkRow, BookmarkSlot,
    BrowserTitle, CatalogGrid, CatalogList, CatalogPart, CatalogSlot, CategoryChip, CraftableChip,
    CraftableDot, DrawerHandle, ItemBrowser, ItemBrowserState, ItemCount, ItemSearchField,
    ModeFooter, NoMatch, NoMatchHint, NoMatchMessage, PackChip, RecentBar, RecentRow, RecentSlot,
    TrashSlot, ITEM_BROWSER_TITLE, SEARCH_LABEL,
};
use crate::ui::assets::{load_font, MONO_FONT_PATH};
use crate::ui::hud::{item_name, HudBottom, InventoryRoot};
use crate::ui::theme;
use crate::ui::widgets::focus::{ArrowNav, FocusRing};
use crate::ui::widgets::hints::key_cap;
use crate::ui::widgets::list::{ring_room, spawn_scroll_list, ScrollListParts, WheelStep};
use crate::ui::widgets::slot::{slot, SlotIcon, SLOT_SIZE};
use crate::ui::widgets::text_field::{set_text, spawn_text_field, TextField};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::content::ContentGeneration;
use crate::world::{AtlasWrapper, MaterialResource, TexturesRebuilt};

/// The most characters the search field takes.
const SEARCH_MAX_CHARACTERS: usize = 32;
/// The label of the chip keeping the items craftable now.
pub const CRAFTABLE_CHIP: &str = "browser.craftable";
/// The side of the dot of a craftable item, its border included.
const DOT_SIZE: f32 = 8.0;
/// The room above and below the label of a chip; beside it, `theme::space_xs()`, so that the chips
/// take three rows in four columns.
const CHIP_PADDING_Y: f32 = 2.0;
/// The width of the handle of the drawer.
const HANDLE_WIDTH: f32 = 34.0;
/// The room the title takes on the handle, turned a quarter: its width, upright.
const HANDLE_TITLE_LENGTH: f32 = 48.0;

/// A text in the game font.
fn label(text: &str, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// The icon of the catalog slot of `item`, on its sprite of the items atlas.
fn icon(atlas: &AtlasWrapper, item: ItemId) -> ImageNode {
    ImageNode::from_atlas_image(
        atlas.texture.clone(),
        atlas.sprite(&format!("{item:?}")).unwrap_or_default(),
    )
}

/// Builds the item browser, hidden, in `HudBottom` beside the inventory panel.
pub fn setup_item_browser(
    mut commands: Commands,
    materials: Res<MaterialResource>,
    asset_server: Res<AssetServer>,
    state: Res<ItemBrowserState>,
    bottom: Single<Entity, With<HudBottom>>,
) {
    let Some(atlas) = materials.items.as_ref() else {
        return;
    };
    let font = load_font(&asset_server);
    let glyph_font: Handle<Font> = asset_server.load(MONO_FONT_PATH);

    let panel = commands
        .spawn((
            ItemBrowser,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Group)),
            AccessibleLabel::new(crate::i18n::tr(ITEM_BROWSER_TITLE)),
            Node {
                position_type: PositionType::Absolute,
                top: px(theme::space_l()),
                bottom: px(theme::space_l()),
                right: px(theme::space_l()),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            },
            // A click outside it closes the drawer
            Hovered::default(),
            // The arrows move between its chips and its slots as they lie
            ArrowNav,
            Visibility::Hidden,
            ChildOf(*bottom),
        ))
        .id();

    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Baseline,
            column_gap: px(theme::space_s()),
            ..default()
        },
        ChildOf(panel),
        children![
            (
                BrowserTitle,
                label(
                    crate::i18n::tr(ITEM_BROWSER_TITLE),
                    &font,
                    theme::font_l(),
                    theme::text()
                )
            ),
            (ItemCount, label("", &font, theme::font_s(), theme::muted())),
        ],
    ));

    spawn_handle(&mut commands, *bottom, &font, &glyph_font);
    spawn_search_field(&mut commands, panel, &state, &font, &glyph_font);
    spawn_chips(&mut commands, panel, &state, &font);
    spawn_bookmark_bar(&mut commands, panel, &font);
    spawn_recent_bar(&mut commands, panel, &font);
    spawn_grid(&mut commands, panel, &font);
    spawn_recipe_panel(&mut commands, panel, atlas, &font, &glyph_font);

    spawn_footer(&mut commands, panel, &font, &glyph_font);
}

/// The footer: in Survival the gestures of the catalog, where a click opens the recipes, and A,
/// which bookmarks; in
/// Creative the trash, beside what it is for.
fn spawn_footer(
    commands: &mut Commands,
    panel: Entity,
    font: &Handle<Font>,
    glyph_font: &Handle<Font>,
) {
    let footer = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::top(px(theme::space_s())),
                border: UiRect::top(px(theme::bevel_width())),
                ..default()
            },
            BorderColor::all(theme::bevel_lo()),
            Pickable::IGNORE,
            ChildOf(panel),
        ))
        .id();
    let row = commands
        .spawn((
            ModeFooter(true),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_xs()),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(footer),
        ))
        .id();
    for (index, (key, action)) in [
        ("LMB", "browser.footer.recipes"),
        ("RMB", "browser.footer.uses"),
        ("A", "browser.footer.bookmark"),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            commands.spawn((
                Node {
                    width: px(theme::space_s()),
                    ..default()
                },
                ChildOf(row),
            ));
        }
        commands.spawn((key_cap(key, font.clone(), glyph_font.clone()), ChildOf(row)));
        commands.spawn((
            label(tr(action), font, theme::font_s(), theme::muted()),
            ChildOf(row),
        ));
    }

    let creative = commands
        .spawn((
            ModeFooter(false),
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(footer),
        ))
        .id();
    commands
        .spawn((
            TrashSlot,
            slot(
                crate::i18n::tr(TRASH_LABEL),
                None,
                ImageNode::default(),
                font.clone(),
            ),
            ChildOf(creative),
        ))
        .with_child((
            label("X", font, theme::font_l(), theme::danger()),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
        ));
    commands.spawn((
        label(
            crate::i18n::tr(TRASH_HINT),
            font,
            theme::font_s(),
            theme::muted(),
        ),
        ChildOf(creative),
    ));
}

/// The handle of the drawer, at mid-height of the right edge: a `B` key cap over the title of the
/// browser, turned a quarter to read downwards. Shown by `show_item_browser`.
fn spawn_handle(
    commands: &mut Commands,
    bottom: Entity,
    font: &Handle<Font>,
    glyph_font: &Handle<Font>,
) {
    commands
        .spawn((
            DrawerHandle,
            // the widget before the label: its `Role::Button` must win over the label's node
            UiButton,
            AccessibleLabel::new(crate::i18n::tr(ITEM_BROWSER_TITLE)),
            TabIndex(-1),
            FocusRing,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                right: px(0),
                top: percent(50),
                width: px(HANDLE_WIDTH),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_s()),
                padding: UiRect::vertical(px(theme::space_s())),
                // against the edge of the window: no bevel on that side
                border: UiRect {
                    left: px(theme::bevel_width()),
                    right: px(0),
                    top: px(theme::bevel_width()),
                    bottom: px(theme::bevel_width()),
                },
                ..default()
            },
            UiTransform::from_translation(Val2::percent(0.0, -50.0)),
            BackgroundColor(theme::panel()),
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            },
            Visibility::Hidden,
            ChildOf(bottom),
            children![
                key_cap("B", font.clone(), glyph_font.clone()),
                (
                    Node {
                        width: px(theme::font_s()),
                        height: px(HANDLE_TITLE_LENGTH),
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![(
                        label(
                            crate::i18n::tr(ITEM_BROWSER_TITLE),
                            font,
                            theme::font_s(),
                            theme::text()
                        ),
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(50),
                            top: percent(50),
                            ..default()
                        },
                        UiTransform {
                            translation: Val2::percent(-50.0, -50.0),
                            rotation: Rot2::degrees(90.0),
                            ..default()
                        },
                    )],
                ),
            ],
        ))
        .observe(open_drawer);
}

/// The search field, holding the search of the state, with a `/` key cap at its right end.
fn spawn_search_field(
    commands: &mut Commands,
    panel: Entity,
    state: &ItemBrowserState,
    font: &Handle<Font>,
    glyph_font: &Handle<Font>,
) {
    let field = spawn_text_field(
        commands,
        &TextField {
            label: crate::i18n::tr(SEARCH_LABEL),
            placeholder: crate::i18n::tr(SEARCH_LABEL),
            max_characters: Some(SEARCH_MAX_CHARACTERS),
            font: font.clone(),
            font_size: theme::font_s(),
            reserve_error: false,
        },
    );
    commands
        .entity(field.root)
        .insert((CatalogPart, ChildOf(panel)));
    // the cap at the right end: the placeholder sits at the left of the field
    commands
        .entity(field.frame)
        .entry::<Node>()
        .and_modify(|mut node| node.align_items = AlignItems::Center);
    commands.spawn((
        key_cap("/", font.clone(), glyph_font.clone()),
        ChildOf(field.frame),
    ));
    let mut input = commands.entity(field.input);
    input
        .insert(ItemSearchField)
        .observe(submit_search)
        .observe(search_arrow_down)
        .observe(clear_or_leave_search);
    if !state.query.is_empty() {
        let query = state.query.clone();
        input
            .entry::<EditableText>()
            .and_modify(move |mut text| set_text(&mut text, &query));
    }
}

/// The label of the bookmarks, and of their row.
pub const BOOKMARKS_LABEL: &str = "browser.bookmarks";
/// The label of the recent crafts, and of their row.
pub const RECENT_LABEL: &str = "browser.recent";

/// The category chips, All first, then Craftable, then the pack chip showing the pack of `state`:
/// they wrap, so that every one is in view.
fn spawn_chips(
    commands: &mut Commands,
    panel: Entity,
    state: &ItemBrowserState,
    font: &Handle<Font>,
) {
    let row = commands
        .spawn((
            AccessibilityNode(accesskit::Node::new(Role::Toolbar)),
            AccessibleLabel::new(tr("browser.categories")),
            CatalogPart,
            Node {
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(theme::space_xs()),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let chips = std::iter::once(None).chain(ItemCategory::ALL.map(Some));
    for category in chips {
        let name = category.map_or(tr("browser.all"), crate::i18n::category_name);
        commands
            .spawn((
                // the widget before the label: its `Role::Button` must win over the label's node
                UiButton,
                AccessibleLabel::new(name),
                CategoryChip(category),
                TabIndex(0),
                FocusRing,
                Hovered::default(),
                Node {
                    flex_shrink: 0.0,
                    padding: UiRect::axes(px(theme::space_xs()), px(CHIP_PADDING_Y)),
                    border: UiRect::all(px(theme::bevel_width())),
                    ..default()
                },
                BackgroundColor(theme::raise()),
                BorderColor {
                    top: theme::bevel_hi(),
                    left: theme::bevel_hi(),
                    bottom: theme::bevel_lo(),
                    right: theme::bevel_lo(),
                },
                ChildOf(row),
                children![label(name, font, theme::font_s(), theme::muted())],
            ))
            .observe(choose_category);
    }
    commands
        .spawn((
            // the widget before the label: its `Role::Button` must win over the label's node
            UiButton,
            AccessibleLabel::new(crate::i18n::tr(CRAFTABLE_CHIP)),
            CraftableChip,
            TabIndex(0),
            FocusRing,
            Hovered::default(),
            Node {
                flex_shrink: 0.0,
                padding: UiRect::axes(px(theme::space_xs()), px(CHIP_PADDING_Y)),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::raise()),
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            },
            ChildOf(row),
            children![label(
                crate::i18n::tr(CRAFTABLE_CHIP),
                font,
                theme::font_s(),
                theme::muted()
            )],
        ))
        .observe(toggle_craftable);
    let pack = pack_label(state.pack.as_deref());
    commands
        .spawn((
            // the widget before the label: its `Role::Button` must win over the label's node
            UiButton,
            AccessibleLabel::new(pack.clone()),
            PackChip,
            TabIndex(0),
            FocusRing,
            Hovered::default(),
            Node {
                flex_shrink: 0.0,
                padding: UiRect::axes(px(theme::space_xs()), px(CHIP_PADDING_Y)),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::raise()),
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            },
            ChildOf(row),
            children![label(&pack, font, theme::font_s(), theme::muted())],
        ))
        .observe(cycle_pack);
}

/// The slot of `item` in the catalog, in `parent`: the grid or the row of bookmarks. Its tooltip
/// and the dot of an item craftable now are kept up to date by `mark_craftable_items`.
pub(super) fn spawn_catalog_slot(
    commands: &mut Commands,
    parent: Entity,
    item: ItemId,
    atlas: &AtlasWrapper,
    font: &Handle<Font>,
) -> Entity {
    let name = item_name(item);
    commands
        .spawn((
            CatalogSlot(item),
            Tooltip {
                title: name.clone(),
                about: crate::i18n::item_summary(item)
                    .unwrap_or_default()
                    .to_string(),
                detail: category_detail(item),
                note: String::new(),
                hint: item_keys_hint(false),
            },
            slot(&name, None, icon(atlas, item), font.clone()),
            ChildOf(parent),
        ))
        // after the icon and the count: drawn over them
        .with_child((
            CraftableDot,
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                top: px(1),
                right: px(1),
                width: px(DOT_SIZE),
                height: px(DOT_SIZE),
                border: UiRect::all(px(1)),
                ..default()
            },
            BackgroundColor(theme::ok()),
            BorderColor::all(theme::bevel_lo()),
            Pickable::IGNORE,
        ))
        .id()
}

/// The most slots of the catalog made in a frame: making all of them at once as the browser opens
/// takes some 45 ms (spawning, then laying out and measuring their nodes).
const SLOTS_PER_FRAME: usize = 48;

/// Gives the catalog a slot per item while the browser shows, and none while it is hidden: the
/// slots are some 3600 UI nodes, which Bevy lays out at every frame even hidden (2.2 ms of the
/// main thread a frame, measured in game). They come as the browser opens, `SLOTS_PER_FRAME` a
/// frame in the order of the catalog, the first rows first, before the systems that fill and
/// filter them run (`Added<CatalogSlot>`).
///
/// While it shows, the catalog gets a slot for each item the content gained, as the item of a
/// block only the content files define, read again while the game runs, after the others; and
/// the slots of the items only the files define their icons again, whose textures may have been
/// loaded since (`TexturesRebuilt`). The items are those of `CatalogItems` when there is one, as
/// in the goldens.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn keep_catalog_slots(
    mut commands: Commands,
    materials: Res<MaterialResource>,
    asset_server: Res<AssetServer>,
    layout: Res<BrowserLayout>,
    state: Res<ItemBrowserState>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    content: Res<ContentGeneration>,
    mut rebuilt: MessageReader<TexturesRebuilt>,
    mut done: Local<Option<bool>>,
    grid: Single<Entity, With<CatalogGrid>>,
    slots: Query<(Entity, &CatalogSlot, &Children), (Without<BookmarkSlot>, Without<RecentSlot>)>,
    mut icons: Query<&mut ImageNode, With<SlotIcon>>,
    fixed: Option<Res<CatalogItems>>,
) {
    let open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    let shown = browser_shown(open, &layout, &state);
    let textures = rebuilt.read().count() > 0;
    // `Some(false)` once emptied while hidden, `Some(true)` once full while shown
    if *done == Some(shown) && !content.is_changed() && !textures {
        return;
    }
    if !shown {
        for (slot, ..) in &slots {
            commands.entity(slot).despawn();
        }
        *done = Some(false);
        return;
    }
    let Some(atlas) = materials.items.as_ref() else {
        return;
    };
    let mut listed = HashSet::new();
    for (_, slot, children) in &slots {
        listed.insert(slot.0);
        if !textures || slot.0.index() < ItemId::ENGINE.len() {
            continue;
        }
        for child in children.iter() {
            if let Ok(mut icon) = icons.get_mut(child) {
                icon.texture_atlas = atlas.sprite(&format!("{:?}", slot.0));
            }
        }
    }
    let font = load_font(&asset_server);
    let items = fixed.map_or_else(catalog, |fixed| fixed.0.clone());
    let missing: Vec<ItemId> = items
        .into_iter()
        .filter(|item| !listed.contains(item))
        .collect();
    for &item in missing.iter().take(SLOTS_PER_FRAME) {
        spawn_catalog_slot(&mut commands, *grid, item, atlas, &font);
    }
    *done = Some(missing.len() <= SLOTS_PER_FRAME);
}

/// The bookmarks, hidden until there is one: a label over a row of slots, which wraps as the
/// chips do. `show_shelf` fills the row.
fn spawn_bookmark_bar(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    spawn_shelf_bar(
        commands,
        panel,
        font,
        crate::i18n::tr(BOOKMARKS_LABEL),
        BookmarkBar,
        BookmarkRow,
    );
}

/// The recent crafts, under the bookmarks, hidden until there is one, as the bookmarks.
fn spawn_recent_bar(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    spawn_shelf_bar(
        commands,
        panel,
        font,
        crate::i18n::tr(RECENT_LABEL),
        RecentBar,
        RecentRow,
    );
}

/// A shelf of the catalog named `name`, hidden: `bar`, a label over `row`, which wraps.
fn spawn_shelf_bar(
    commands: &mut Commands,
    panel: Entity,
    font: &Handle<Font>,
    name: &'static str,
    bar: impl Component,
    row: impl Component,
) {
    commands.spawn((
        bar,
        Node {
            display: Display::None,
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        ChildOf(panel),
        children![
            label(name, font, theme::font_s(), theme::muted()),
            (
                row,
                // the role before the label: the label's default node must not win
                AccessibilityNode(accesskit::Node::new(Role::Grid)),
                AccessibleLabel::new(name),
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(theme::space_xs()),
                    row_gap: px(theme::space_xs()),
                    // under the grid's columns, which leave room for the focus ring
                    padding: UiRect::horizontal(px(ring_room())),
                    ..default()
                },
            ),
        ],
    ));
}

/// The scrolling grid of the catalog, and what it says when nothing matches. The slots come
/// while the browser shows (`keep_catalog_slots`).
fn spawn_grid(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    let ScrollListParts { frame, well, list } =
        spawn_scroll_list(commands, WheelStep::Px(SLOT_SIZE + theme::space_xs()));
    commands
        .entity(frame)
        .insert((CatalogPart, CatalogList, Hovered::default(), ChildOf(panel)));
    // the slots sit on the panel, as in the inventory: no well around them
    commands
        .entity(well)
        .insert((BackgroundColor(Color::NONE), BorderColor::all(Color::NONE)));
    commands
        .entity(well)
        .entry::<Node>()
        .and_modify(|mut node| node.border = UiRect::ZERO);
    commands.spawn((
        CatalogGrid,
        AccessibilityNode(accesskit::Node::new(Role::Grid)),
        AccessibleLabel::new(crate::i18n::tr(ITEM_BROWSER_TITLE)),
        Node {
            display: Display::Grid,
            grid_template_columns: RepeatedGridTrack::px(1, SLOT_SIZE),
            row_gap: px(theme::space_xs()),
            column_gap: px(theme::space_xs()),
            padding: UiRect::vertical(px(ring_room())),
            ..default()
        },
        ChildOf(list),
    ));
    commands.spawn((
        NoMatch,
        Node {
            display: Display::None,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            padding: UiRect::vertical(px(theme::space_s())),
            ..default()
        },
        ChildOf(list),
        children![
            (
                NoMatchMessage,
                label("", font, theme::font_s(), theme::text())
            ),
            (
                NoMatchHint,
                label(
                    crate::i18n::tr(NO_MATCH_HINT),
                    font,
                    theme::font_s(),
                    theme::muted()
                )
            ),
        ],
    ));
}
