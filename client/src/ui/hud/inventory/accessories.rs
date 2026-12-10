//! The accessory slots of the inventory (`shared::players::accessories`), in a column at the
//! right of the panel, beside the armour: the back, the active slot with the key that uses it,
//! then the four passive slots, a padlock in those that are closed, whose tooltip names the
//! harness buckles that open them. Each empty slot shows the outline of what it takes. The column
//! shows with the player's own inventory and the crafting table, as the armour. While a game lent the accessories (`Inventory::accessories_locked`),
//! each slot shows a small padlock in its corner, and its tooltip says why it is locked.

use bevy::prelude::*;
use bevy::ui::prelude::AccessibleLabel;
use shared::players::accessories::{
    passive_slots, AccessoryMove, ACTIVE_SLOT, BACK_SLOT, BUCKLES, PASSIVE_SLOT_START,
};
use shared::players::{Inventory, Player};

use super::item_name;
use super::setup::icon;
use super::{CraftingRow, InventoryCell, InventoryDialog, InventoryRoot};
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::default_bindings;
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::theme;
use crate::ui::widgets::slot::{slot, ICON_SIZE, SLOT_SIZE};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::AtlasWrapper;

/// The column of the accessory slots.
#[derive(Component)]
pub struct AccessoryColumn;

/// The outline in the empty accessory slot `slot`: what it takes, or a padlock while it is a
/// closed passive slot.
#[derive(Component)]
pub struct AccessoryOutline {
    slot: u32,
    outline: Handle<Image>,
    padlock: Handle<Image>,
}

/// The badge of the active slot: the key that uses its accessory (`GameAction::UseAccessory`).
#[derive(Component)]
pub struct UseAccessoryKey;

/// The small padlock in the corner of an accessory slot, shown while a game lent the
/// accessories, which locks them.
#[derive(Component)]
pub struct AccessoryLock;

/// What the label of an accessory slot says of the lock, while a game lent the accessories.
const LOCKED: &str = "inventory.accessory.locked";

/// The label of the accessory slot `slot`, as the screen readers name it: a closed passive slot
/// (`opens` the buckles that would open it, `closed_detail`) says what opens it.
fn slot_label(slot: u32, opens: Option<&str>) -> String {
    match slot {
        BACK_SLOT => tr("inventory.slot.back").to_string(),
        ACTIVE_SLOT => tr("inventory.slot.active").to_string(),
        _ => {
            let n = slot - PASSIVE_SLOT_START + 1;
            match opens {
                None => trf("inventory.slot.passive", &[("n", &n)]),
                Some(opens) => format!(
                    "{}. {opens}",
                    trf("inventory.slot.passive.closed", &[("n", &n)])
                ),
            }
        }
    }
}

/// What opens the closed passive slots of `inventory`: the harness buckles it has not used yet,
/// by name.
fn closed_detail(inventory: &Inventory) -> String {
    let mut names: Vec<String> = inventory.unused_buckles().map(item_name).collect();
    if names.is_empty() {
        // Only buckles of old saves or of the tests: any
        names = BUCKLES.map(item_name).to_vec();
    }
    let buckles = names
        .into_iter()
        .reduce(|a, b| trf("inventory.slot.passive.or", &[("a", &a), ("b", &b)]))
        .unwrap_or_default();
    trf("inventory.slot.passive.opens", &[("buckles", &buckles)])
}

/// The tooltip of the empty accessory slot `slot` while a game lent the accessories (its name,
/// and why it is locked) or while it is a closed passive slot (its name, and the buckles that
/// open it). None for any other slot.
pub(super) fn closed_slot_tooltip(
    slot: u32,
    inventory: &Inventory,
    creative: bool,
) -> Option<Tooltip> {
    let accessory = shared::players::accessories::AccessorySlot::of(slot).is_some();
    if accessory && inventory.accessories_locked() && !inventory.inner.contains_key(&slot) {
        return Some(Tooltip {
            title: slot_label(slot, None),
            detail: tr(LOCKED).to_string(),
            ..default()
        });
    }
    let closed = passive_slots().contains(&slot)
        && slot >= PASSIVE_SLOT_START + inventory.open_passives(creative)
        && !inventory.inner.contains_key(&slot);
    closed.then(|| Tooltip {
        title: trf(
            "inventory.slot.passive.closed",
            &[("n", &(slot - PASSIVE_SLOT_START + 1))],
        ),
        detail: closed_detail(inventory),
        ..default()
    })
}

/// Where the outline of the empty accessory slot `slot` is.
fn outline_path(slot: u32) -> &'static str {
    match slot {
        BACK_SLOT => "./graphics/hud/slot_back.png",
        ACTIVE_SLOT => "./graphics/hud/slot_active.png",
        _ => "./graphics/hud/slot_passive.png",
    }
}

/// The column, at the bottom right of the panel, in the room its right padding makes for it while
/// it shows (`show_accessory_slots`).
pub(super) fn spawn_accessory_column(
    parent: &mut ChildSpawnerCommands,
    atlas: &AtlasWrapper,
    font: &Handle<Font>,
    assets: &AssetServer,
) {
    let inset = px((SLOT_SIZE - 2.0 * theme::bevel_width() - ICON_SIZE) / 2.0);
    let padlock: Handle<Image> = assets.load("./graphics/hud/slot_locked.png");
    let lock = padlock.clone();
    let cell = |column: &mut ChildSpawnerCommands, id: u32| {
        let outline = AccessoryOutline {
            slot: id,
            outline: assets.load(outline_path(id)),
            padlock: padlock.clone(),
        };
        let image = ImageNode::new(outline.outline.clone());
        column
            .spawn((
                InventoryCell { id },
                Tooltip::default(),
                slot(&slot_label(id, None), None, icon(atlas), font.clone()),
            ))
            .with_child((
                outline,
                image,
                Node {
                    position_type: PositionType::Absolute,
                    left: inset,
                    top: inset,
                    width: px(ICON_SIZE),
                    height: px(ICON_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_child((
                AccessoryLock,
                ImageNode::new(lock.clone()),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(-theme::space_xs()),
                    top: px(-theme::space_xs()),
                    width: px(ICON_SIZE / 2.0),
                    height: px(ICON_SIZE / 2.0),
                    ..default()
                },
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .id()
    };
    parent
        .spawn((
            AccessoryColumn,
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                right: px(theme::space_s()),
                bottom: px(theme::space_s()),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
        ))
        .with_children(|column| {
            cell(column, BACK_SLOT);
            let active = cell(column, ACTIVE_SLOT);
            column.commands().entity(active).with_child(key_badge(font));
            // Level with the rows of the backpack and the hotbar, the back and the active slot
            // with those of the armour of the inventory
            for slot in passive_slots() {
                let gap = match slot - PASSIVE_SLOT_START {
                    0 => theme::space_l(),
                    3 => theme::space_m(),
                    _ => theme::space_xs(),
                };
                let cell = cell(column, slot);
                column
                    .commands()
                    .entity(cell)
                    .entry::<Node>()
                    .and_modify(move |mut node| {
                        node.margin.top = px(gap - theme::space_xs());
                    });
            }
        });
}

/// The badge of the key of the active slot, over its top-right corner: in the column, and on the
/// slot beside the hotbar (`hud::active_accessory`).
pub(crate) fn key_badge(font: &Handle<Font>) -> impl Bundle {
    (
        UseAccessoryKey,
        Text::new("V"),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(theme::panel()),
        BackgroundColor(theme::accent()),
        Node {
            position_type: PositionType::Absolute,
            right: px(-theme::space_xs()),
            top: px(-theme::space_xs()),
            padding: UiRect::horizontal(px(theme::bevel_width())),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Shows the column while the inventory is open with the crafting row, the outlines of the
/// empty slots, a padlock in a closed passive slot, and the key of the active slot.
#[allow(clippy::type_complexity)]
pub fn show_accessory_slots(
    inventory: Res<Inventory>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    key_map: Option<Res<KeyMap>>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    crafting_row: Query<&Node, (With<CraftingRow>, Without<AccessoryColumn>)>,
    mut column: Query<&mut Node, (With<AccessoryColumn>, Without<InventoryDialog>)>,
    mut dialog: Query<&mut Node, (With<InventoryDialog>, Without<CraftingRow>)>,
    mut outlines: Query<
        (&AccessoryOutline, &ChildOf, &mut ImageNode, &mut Visibility),
        Without<InventoryRoot>,
    >,
    labels: Query<&AccessibleLabel, With<InventoryCell>>,
    mut badge: Query<&mut Text, With<UseAccessoryKey>>,
    mut locks: Query<
        &mut Visibility,
        (
            With<AccessoryLock>,
            Without<AccessoryOutline>,
            Without<InventoryRoot>,
        ),
    >,
    mut commands: Commands,
) {
    let is_open = inventory_root
        .single()
        .is_ok_and(|visibility| *visibility == Visibility::Visible);
    let crafting = crafting_row
        .single()
        .is_ok_and(|node| node.display != Display::None);
    let display = if is_open && crafting {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut column {
        if node.display != display {
            node.display = display;
        }
    }
    let room = if display == Display::None {
        px(theme::space_s())
    } else {
        px(theme::space_s() + theme::space_m() + SLOT_SIZE)
    };
    for mut node in &mut dialog {
        if node.padding.right != room {
            node.padding.right = room;
        }
    }
    if display == Display::None {
        return;
    }
    let creative = player
        .single()
        .is_ok_and(|player| player.game_mode.is_creative());
    let open_end = PASSIVE_SLOT_START + inventory.open_passives(creative);
    let opens = closed_detail(&inventory);
    let locked = inventory.accessories_locked();
    for mut visibility in &mut locks {
        visibility.set_if_neq(if locked {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (outline, child_of, mut image, mut visibility) in &mut outlines {
        let open = outline.slot < open_end;
        let shown = if open {
            &outline.outline
        } else {
            &outline.padlock
        };
        if image.image != *shown {
            image.image = shown.clone();
        }
        visibility.set_if_neq(if inventory.inner.contains_key(&outline.slot) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        let cell = child_of.parent();
        let mut name = slot_label(outline.slot, (!open).then_some(opens.as_str()));
        if locked {
            name = format!("{name}. {}", tr(LOCKED));
        }
        if labels.get(cell).is_ok_and(|label| label.0 != name) {
            commands.entity(cell).insert(AccessibleLabel::new(name));
        }
    }
    let key = use_accessory_key(key_map.as_deref());
    for mut text in &mut badge {
        if text.0 != key {
            text.0.clone_from(&key);
        }
    }
}

/// The name of the first key bound to `GameAction::UseAccessory`, the default one without a key
/// map: what the badges of the active slot show.
pub(crate) fn use_accessory_key(key_map: Option<&KeyMap>) -> String {
    bound_key(key_map, GameAction::UseAccessory)
}

/// The name of the first key bound to `action`, the default one without a key map.
pub(crate) fn bound_key(key_map: Option<&KeyMap>, action: GameAction) -> String {
    key_map
        .and_then(|map| map.map.get(&action)?.first().copied())
        .or_else(|| default_bindings().map[&action].first().copied())
        .map_or_else(String::new, key_label)
}

/// The keys the moves of the accessories are made with, as the texts that tell them name them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MoveKeys {
    /// The key of the accessory worn in the active slot (`GameAction::UseAccessory`).
    pub accessory: String,
    /// The key of the slide and the roll (`GameAction::SlideOrRoll`).
    pub slide: String,
    /// The key of the dampeners of the jetpack (`GameAction::ToggleDampeners`).
    pub dampeners: String,
}

impl MoveKeys {
    /// The keys of `key_map`, the default ones without it.
    pub(crate) fn of(key_map: Option<&KeyMap>) -> Self {
        MoveKeys {
            accessory: use_accessory_key(key_map),
            slide: bound_key(key_map, GameAction::SlideOrRoll),
            dampeners: bound_key(key_map, GameAction::ToggleDampeners),
        }
    }

    /// The key `granted` is made with, which its text names.
    pub(crate) fn of_move(&self, granted: AccessoryMove) -> &str {
        match granted {
            AccessoryMove::Roll | AccessoryMove::Slide => &self.slide,
            AccessoryMove::Jetpack => &self.dampeners,
            _ => &self.accessory,
        }
    }
}
