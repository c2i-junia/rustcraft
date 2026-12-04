//! The flaps of the Ember Wings left to the local player (`Footwork::flaps`): three feathers
//! over the right of the hotbar, where the bubbles of the air show, bright while the flap is
//! left and dimmed once spent. Shown while the wings are worn and the inventory is closed, but
//! under water, where the bubbles take their place. The texture is drawn by
//! `scripts/generate_ember_wings.py`.

use bevy::prelude::*;
use shared::players::air::MAX_AIR;
use shared::players::constants::FLAPS;
use shared::players::{Inventory, Player};
use shared::world::ItemId;

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::food::food_band;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;

pub const FLAP_PATH: &str = "./graphics/hud/flap.png";

/// The side of a feather on screen, in logical px: twice its texture, like the bubbles.
const FEATHER_SIZE: f32 = 18.0;
/// The tint of a feather whose flap is spent.
const SPENT: Color = Color::srgba(0.3, 0.3, 0.3, 0.55);

/// The row of feathers, above the food row.
#[derive(Component)]
pub struct FlapsBar;

/// The feather `index` of the row, from the right.
#[derive(Component)]
pub struct FlapFeather {
    index: u8,
}

/// The feathers as the accessibility tree and the tests read them.
pub fn flaps_label(left: u8) -> String {
    trf("hud.flaps.label", &[("left", &left), ("FLAPS", &FLAPS)])
}

/// Spawns the feathers over the hotbar, hidden until the local player wears the wings.
pub fn spawn_flaps_bar(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    assets: Res<AssetServer>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    let feather: Handle<Image> = assets.load(FLAP_PATH);
    let row = commands
        .spawn((
            FlapsBar,
            Name::new(tr("hud.flaps")),
            AccessibleLabel::new(flaps_label(FLAPS)),
            Node {
                position_type: PositionType::Absolute,
                right: px(0.),
                bottom: percent(100.),
                margin: UiRect::bottom(px(food_band() + theme::space_xs())),
                // The first feather on the right
                flex_direction: FlexDirection::RowReverse,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(hotbar),
        ))
        .id();
    for index in 0..FLAPS {
        commands.spawn((
            FlapFeather { index },
            ImageNode::new(feather.clone()),
            Node {
                width: px(FEATHER_SIZE),
                height: px(FEATHER_SIZE),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(row),
        ));
    }
}

/// Shows the flaps left to the local player while it wears the wings, the inventory closed and
/// its air full. Writes nothing while none of these changes.
pub fn update_flaps_bar(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    worn: Res<Inventory>,
    mut bar: Query<(Entity, &mut Visibility), With<FlapsBar>>,
    mut feathers: Query<(&FlapFeather, &mut ImageNode)>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<FlapsBar>)>,
    mut shown: Local<Option<(Entity, u8, bool)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((bar, mut visibility))) = (player.single(), bar.single_mut()) else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let wears = worn.worn().0.contains(&Some(ItemId::Elytra));
    let visible = wears && !inventory_open && player.air == MAX_AIR;
    let left = FLAPS.saturating_sub(player.footwork.flaps);
    // The bar of another session, or of a HUD spawned again, starts afresh
    let state = (bar, left, visible);
    if *shown == Some(state) {
        return;
    }
    *shown = Some(state);

    *visibility = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    commands
        .entity(bar)
        .insert(AccessibleLabel::new(flaps_label(left)));
    for (feather, mut image) in &mut feathers {
        image.color = if feather.index < left {
            Color::WHITE
        } else {
            SPENT
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_counts_the_flaps_left() {
        assert_eq!(flaps_label(3), "Wing flaps: 3 of 3");
        assert_eq!(flaps_label(0), "Wing flaps: 0 of 3");
    }
}
