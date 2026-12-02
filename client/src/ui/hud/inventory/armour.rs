//! The armour slots of the inventory, at the right of the crafting row: two rows of two, the
//! outline of their piece showing in those that are empty, and beside them the slot of the off
//! hand, with the outline of a shield.

use bevy::prelude::*;
use shared::players::armour::ArmourPiece;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::Inventory;

use super::setup::icon;
use crate::ui::hud::InventoryCell;
use crate::ui::theme;
use crate::ui::widgets::slot::{slot, ICON_SIZE, SLOT_SIZE};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::AtlasWrapper;

/// The outline in the empty slot of a piece, or of the off hand (`None`).
#[derive(Component)]
pub struct ArmourOutline(Option<ArmourPiece>);

impl ArmourOutline {
    fn slot(&self) -> u32 {
        self.0.map_or(OFFHAND_SLOT, ArmourPiece::slot)
    }
}

/// Where the outline of `piece` is.
fn outline_path(piece: ArmourPiece) -> String {
    format!("./graphics/hud/slot_{}.png", piece.name().to_lowercase())
}

pub(super) fn spawn_armour_slots(
    parent: &mut ChildSpawnerCommands,
    atlas: &AtlasWrapper,
    font: &Handle<Font>,
    assets: &AssetServer,
) {
    let inset = px((SLOT_SIZE - 2.0 * theme::bevel_width() - ICON_SIZE) / 2.0);
    parent
        .spawn(Node {
            display: Display::Grid,
            grid_template_columns: RepeatedGridTrack::auto(2),
            row_gap: px(theme::space_xs()),
            column_gap: px(theme::space_xs()),
            margin: UiRect::left(auto()),
            ..default()
        })
        .with_children(|grid| {
            for piece in ArmourPiece::ALL {
                grid.spawn((
                    InventoryCell { id: piece.slot() },
                    Tooltip::default(),
                    slot(
                        crate::i18n::armour_piece_name(piece),
                        None,
                        icon(atlas),
                        font.clone(),
                    ),
                ))
                .with_child(outline(Some(piece), assets, inset));
            }
        });
    // The off hand, level with the lower row of the armour
    parent
        .spawn((
            InventoryCell { id: OFFHAND_SLOT },
            Tooltip::default(),
            slot(
                crate::i18n::tr("inventory.slot.off_hand"),
                None,
                icon(atlas),
                font.clone(),
            ),
        ))
        .insert(Node {
            align_self: AlignSelf::FlexEnd,
            margin: UiRect::left(px(theme::space_s())),
            ..crate::ui::widgets::slot::slot_node()
        })
        .with_child(outline(None, assets, inset));
}

/// The outline of the empty slot of `piece`, or of the off hand, `inset` in its cell.
fn outline(piece: Option<ArmourPiece>, assets: &AssetServer, inset: Val) -> impl Bundle {
    let path = piece.map_or("./graphics/hud/slot_shield.png".to_string(), outline_path);
    (
        ArmourOutline(piece),
        ImageNode::new(assets.load(path)),
        Node {
            position_type: PositionType::Absolute,
            left: inset,
            top: inset,
            width: px(ICON_SIZE),
            height: px(ICON_SIZE),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Shows the outlines of the pieces that are not worn.
pub fn show_armour_outlines(
    inventory: Res<Inventory>,
    mut outlines: Query<(&ArmourOutline, &mut Visibility)>,
) {
    for (outline, mut visibility) in &mut outlines {
        visibility.set_if_neq(if inventory.inner.contains_key(&outline.slot()) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}
