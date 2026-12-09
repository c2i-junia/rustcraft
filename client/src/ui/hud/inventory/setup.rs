use super::accessories::spawn_accessory_column;
use super::anvil::spawn_anvil_row;
use super::armour::spawn_armour_slots;
use super::engraving::spawn_engraving_row;
use super::furnace::spawn_furnace_row;
use super::ghost::{ghost_icon, ghost_tint};
use super::trade::spawn_trade_grid;
use crate::constants::MAX_HOTBAR_SLOTS;
use crate::i18n::{tr, trf};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::state::GameState;
use crate::ui::assets::load_font;
use crate::ui::hud::hotbar::{Hotbar, HotbarItemName};
use crate::ui::hud::{
    BackpackHeading, ChestGrid, CraftResultCell, CraftingGridCell, CraftingRow, FloatingStack,
    HudBottom, InventoryCell, InventoryDialog, InventoryRoot, InventoryTitle, UiDialog,
};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::ArrowNav;
use crate::ui::widgets::slot::{
    slot, slot_count, slot_durability, slot_gem, slot_icon, slot_node, SLOT_SIZE,
};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::{AtlasWrapper, MaterialResource};
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::ui_widgets::{observe, Activate};
use shared::players::inventory::{chest_slots, second_half_slots, InventoryAction};
use shared::players::Inventory;
use shared::world::{grid_slot, CRAFTING_GRID_SIZE};
use shared::MAX_INVENTORY_SLOTS;

pub const INVENTORY_TITLE: &str = "inventory.title";
pub const CRAFTING_TABLE_TITLE: &str = "inventory.crafting_table";
pub const CHEST_TITLE: &str = "inventory.chest";
/// The title of the dialog while a large chest, two chests side by side, is open.
pub const LARGE_CHEST_TITLE: &str = "inventory.large_chest";
/// The title of the dialog while the chest on the back of a donkey or a mule is open.
pub const PACK_TITLE: &str = "inventory.pack";
pub const ENDER_CHEST_TITLE: &str = "inventory.ender_chest";
/// The label of the button that sorts the open chest or the backpack, and its hint.
pub const SORT_LABEL: &str = "inventory.sort";
pub const SORT_HINT: &str = "inventory.sort.hint";

/// The height of the hotbar above the bottom of the window, in logical px.
fn hotbar_bottom() -> f32 {
    theme::space_l()
}
/// The room under the panel, above the bottom of the window, in logical px: the hotbar's, and
/// its margin. Open, the panel has as much above it (`style_inventory_panel`).
pub fn hud_bottom_padding() -> f32 {
    hotbar_bottom() + theme::space_s()
}
/// The top of the closed panel, the hotbar, above the bottom of the window, in logical px: the
/// bottom and the margin of the panel, its bevel and its padding, then a slot.
pub fn hotbar_top() -> f32 {
    hotbar_bottom() + theme::space_s() + theme::bevel_width() + theme::space_s() + SLOT_SIZE
}

/// The icon of a slot. It starts on any sprite of the items atlas, hidden.
pub(super) fn icon(atlas: &AtlasWrapper) -> ImageNode {
    ImageNode::from_atlas_image(
        atlas.texture.clone(),
        atlas.sprite("Dirt").unwrap_or_default(),
    )
}

/// A text of the panel in the game font.
fn panel_text(text: &str, font: &Handle<Font>, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_l()).into(),
            ..default()
        },
        TextColor(color),
    )
}

/// Builds the panel at the bottom of the screen and the stack held by the cursor. The bottom row
/// of the panel is the hotbar; the inventory above it, hidden until opened, takes its room even
/// then. Opened, the panel moves to the middle of the window (`style_inventory_panel`).
pub fn setup_inventory(
    mut commands: Commands,
    materials: Res<MaterialResource>,
    asset_server: Res<AssetServer>,
) {
    let Some(atlas) = materials.items.as_ref() else {
        error!("The item textures are not loaded: the hotbar and the inventory cannot be shown");
        return;
    };
    let font = load_font(&asset_server);

    commands
        .spawn((
            HudBottom,
            DespawnOnExit(GameState::Game),
            // Over the whole window: the panel at the bottom, centred (in the middle while open),
            // and the item browser
            // beside it
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                right: px(0.),
                top: px(0.),
                bottom: px(0.),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::Center,
                padding: UiRect::bottom(px(hud_bottom_padding())),
                ..default()
            },
            Pickable::IGNORE,
            GlobalZIndex(1),
            // Tab stays among the slots of the open panel and the item browser
            TabGroup::modal(),
        ))
        .with_children(|bottom| {
            bottom
                .spawn((
                    InventoryDialog,
                    // Its right padding grows to hold the accessories while they show
                    // (`show_accessory_slots`)
                    Node {
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(px(theme::space_s())),
                        row_gap: px(theme::space_m()),
                        border: UiRect::all(px(theme::bevel_width())),
                        ..default()
                    },
                    // Drawn by `style_inventory_panel` while the inventory is open
                    BackgroundColor(Color::NONE),
                    BorderColor::all(Color::NONE),
                    // Closed, its room above the hotbar is empty; the slots stay pickable
                    Pickable::IGNORE,
                    // The arrows stay among its slots
                    ArrowNav,
                ))
                .with_children(|panel| {
                    panel
                        .spawn((
                            UiDialog,
                            InventoryRoot,
                            Visibility::Hidden,
                            Node {
                                // Out of the layout while closed (`lay_out_inventory_root`)
                                display: Display::None,
                                flex_direction: FlexDirection::Column,
                                row_gap: px(theme::space_m()),
                                ..default()
                            },
                        ))
                        .with_children(|inventory| {
                            inventory.spawn((
                                InventoryTitle,
                                panel_text(crate::i18n::tr(INVENTORY_TITLE), &font, theme::text()),
                            ));
                            spawn_sort_button(inventory, &font);
                            spawn_crafting_row(inventory, atlas, &font, &asset_server);
                            spawn_chest_grid(inventory, atlas, &font);
                            spawn_furnace_row(inventory, atlas, &font, &asset_server);
                            spawn_engraving_row(inventory, atlas, &font);
                            spawn_anvil_row(inventory, atlas, &font);
                            spawn_trade_grid(inventory, atlas, &font, &asset_server);
                            spawn_backpack_heading(inventory, &font);
                            spawn_backpack(inventory, atlas, &font);
                        });
                    spawn_hotbar(panel, atlas, &font);
                    spawn_accessory_column(panel, atlas, &font, &asset_server);
                });
        });

    commands.spawn((
        FloatingStack,
        DespawnOnExit(GameState::Game),
        Node {
            position_type: PositionType::Absolute,
            width: px(SLOT_SIZE),
            height: px(SLOT_SIZE),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        GlobalZIndex(3),
        Pickable::IGNORE,
        children![
            slot_icon(icon(atlas)),
            slot_durability(),
            slot_gem(),
            slot_count(font)
        ],
    ));
}

/// The button that sorts the open chest, or the backpack: at the top right of the panel, over
/// the line of the title.
#[derive(Component)]
pub struct SortButton;

fn spawn_sort_button(parent: &mut ChildSpawnerCommands, font: &Handle<Font>) {
    parent
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: px(0.),
            right: px(0.),
            ..default()
        })
        .with_children(|holder| {
            holder.spawn((
                SortButton,
                button(tr(SORT_LABEL), ButtonVariant::Ghost, font.clone()),
                Tooltip {
                    title: tr(SORT_HINT).to_string(),
                    ..default()
                },
                observe(sort_clicked),
            ));
        });
}

/// Sorts the open chest, else the backpack (`InventoryAction::Sort`).
fn sort_clicked(
    _: On<Activate>,
    inventory: Res<Inventory>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
) {
    frame_inputs
        .0
        .inventory_actions
        .push(InventoryAction::Sort {
            chest: inventory.has_chest_open(),
        });
}

/// The 3x9 slots of the open chest, hidden until one is open.
fn spawn_chest_grid(parent: &mut ChildSpawnerCommands, atlas: &AtlasWrapper, font: &Handle<Font>) {
    parent
        .spawn((
            ChestGrid,
            Node {
                display: Display::None,
                grid_template_columns: RepeatedGridTrack::auto(MAX_HOTBAR_SLOTS as u16),
                row_gap: px(theme::space_xs()),
                column_gap: px(theme::space_xs()),
                ..default()
            },
        ))
        .with_children(|grid| {
            // and those of the second half of a large chest, hidden until one is open
            // (`display_ejector_slots_system`)
            for (index, id) in chest_slots().chain(second_half_slots()).enumerate() {
                let label = trf("inventory.slot.chest", &[("n", &(index + 1))]);
                let mut cell = grid.spawn((
                    InventoryCell { id },
                    Tooltip::default(),
                    slot(&label, None, icon(atlas), font.clone()),
                ));
                if second_half_slots().contains(&id) {
                    cell.entry::<Node>()
                        .and_modify(|mut node| node.display = Display::None);
                }
            }
        });
}

/// A groove across the panel, then the name of the player's inventory: what is under it is the
/// player's, what is above it the open chest's (or furnace's, table's...). Hidden until one is
/// open (`display_crafting_system`).
fn spawn_backpack_heading(parent: &mut ChildSpawnerCommands, font: &Handle<Font>) {
    parent
        .spawn((
            BackpackHeading,
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                margin: UiRect::top(px(theme::space_xs())),
                ..default()
            },
        ))
        .with_children(|heading| {
            // engraved in the panel: dark over light, as the bevels of the slots
            heading.spawn((
                Node {
                    border: UiRect::vertical(px(theme::bevel_width() / 2.0)),
                    ..default()
                },
                BorderColor {
                    top: theme::bevel_lo(),
                    bottom: theme::bevel_hi(),
                    ..BorderColor::all(Color::NONE)
                },
            ));
            heading.spawn(panel_text(
                crate::i18n::tr(INVENTORY_TITLE),
                font,
                theme::text(),
            ));
        });
}

/// The 3x9 slots after those of the hotbar.
fn spawn_backpack(parent: &mut ChildSpawnerCommands, atlas: &AtlasWrapper, font: &Handle<Font>) {
    parent
        .spawn(Node {
            display: Display::Grid,
            grid_template_columns: RepeatedGridTrack::auto(MAX_HOTBAR_SLOTS as u16),
            row_gap: px(theme::space_xs()),
            column_gap: px(theme::space_xs()),
            ..default()
        })
        .with_children(|grid| {
            for id in MAX_HOTBAR_SLOTS..MAX_INVENTORY_SLOTS {
                let label = trf(
                    "inventory.slot.backpack",
                    &[("n", &(id - MAX_HOTBAR_SLOTS + 1))],
                );
                grid.spawn((
                    InventoryCell { id },
                    Tooltip::default(),
                    slot(&label, None, icon(atlas), font.clone()),
                ));
            }
        });
}

/// The bottom row of the panel, numbered 1 to 9.
fn spawn_hotbar(parent: &mut ChildSpawnerCommands, atlas: &AtlasWrapper, font: &Handle<Font>) {
    parent
        .spawn((
            Hotbar { selected: 0 },
            Node {
                column_gap: px(theme::space_xs()),
                ..default()
            },
        ))
        .with_children(|bar| {
            // Over the row, centred; shown by `show_selected_item_name`
            bar.spawn((
                HotbarItemName::default(),
                Text::new(""),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(theme::font_m()).into(),
                    ..default()
                },
                TextColor(theme::text()),
                TextLayout::justify(Justify::Center),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: theme::bevel_lo(),
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.),
                    right: px(0.),
                    bottom: percent(100.),
                    margin: UiRect::bottom(px(theme::space_s())),
                    ..default()
                },
                Visibility::Hidden,
                Pickable::IGNORE,
            ));
            // Over the name, the line of a mod (`action_bar`)
            bar.spawn(crate::ui::hud::action_bar::action_bar_line(font.clone()));
            for id in 0..MAX_HOTBAR_SLOTS {
                let label = trf("inventory.slot.hotbar", &[("n", &(id + 1))]);
                bar.spawn((
                    InventoryCell { id },
                    Tooltip::default(),
                    slot(&label, Some(id + 1), icon(atlas), font.clone()),
                ));
            }
        });
}

/// The crafting grid, an arrow, the cell of what the grid makes and, at the right end, the
/// armour slots.
fn spawn_crafting_row(
    parent: &mut ChildSpawnerCommands,
    atlas: &AtlasWrapper,
    font: &Handle<Font>,
    assets: &AssetServer,
) {
    parent
        .spawn((
            CraftingRow,
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_l()),
                ..default()
            },
        ))
        .with_children(|row| {
            // The grid has as many rows and columns as its shown cells reach
            row.spawn(Node {
                display: Display::Grid,
                row_gap: px(theme::space_xs()),
                column_gap: px(theme::space_xs()),
                ..default()
            })
            .with_children(|grid| {
                for row in 0..CRAFTING_GRID_SIZE {
                    for col in 0..CRAFTING_GRID_SIZE {
                        let label = trf(
                            "inventory.slot.grid",
                            &[("row", &(row + 1)), ("col", &(col + 1))],
                        );
                        // Placed by hand: a hidden cell leaves the grid, which would move
                        // the next ones in its place
                        grid.spawn((
                            InventoryCell {
                                id: grid_slot(row, col),
                            },
                            CraftingGridCell { row, col },
                            Tooltip::default(),
                            slot(&label, None, icon(atlas), font.clone()),
                        ))
                        .insert(Node {
                            grid_row: GridPlacement::start(row as i16 + 1),
                            grid_column: GridPlacement::start(col as i16 + 1),
                            ..slot_node()
                        })
                        // after the icon and the count: drawn over them
                        .with_children(|cell| {
                            cell.spawn(ghost_tint());
                            cell.spawn(ghost_icon(icon(atlas)));
                        });
                    }
                }
            });
            row.spawn(panel_text("->", font, theme::muted()));
            row.spawn((
                CraftResultCell,
                Tooltip::default(),
                slot(tr("inventory.slot.result"), None, icon(atlas), font.clone()),
            ));
            spawn_armour_slots(row, atlas, font, assets);
        });
}
