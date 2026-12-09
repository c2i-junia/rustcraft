//! The flaps of the wings left to the local player (`Footwork::flaps`): three feathers over the
//! right of the hotbar, where the bubbles of the air show, bright while the flap is left and
//! dimmed once spent. The Veil Wings, which hover rather than flap, show the hover left in thirds
//! (`Footwork::hover_ms`); the Storm Wings add a bolt, lit once their charge is full
//! (`Footwork::storm_charge_ms`). Shown while wings are worn and the inventory is closed, but
//! under water, where the bubbles take their place. The textures are drawn by
//! `tools/assetgen/generate_ember_wings.py`.

use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::prelude::*;
use shared::players::air::MAX_AIR;
use shared::players::constants::{FLAPS, STORM_CHARGE_MS, VEIL_HOVER_MS};
use shared::players::movement::Footwork;
use shared::players::wings::WingKind;
use shared::players::{Inventory, Player};

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::food::food_band;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;

pub const FLAP_PATH: &str = "./graphics/hud/flap.png";
pub const STORM_CHARGE_PATH: &str = "./graphics/hud/storm_charge.png";

/// The side of a feather on screen, in logical px: twice its texture, like the bubbles.
pub const FEATHER_SIZE: f32 = 18.0;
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

/// The bolt of the charge of the Storm Wings, at the left end of the row.
#[derive(Component)]
pub struct StormBolt;

/// The feathers as the accessibility tree and the tests read them.
pub fn flaps_label(left: u8) -> String {
    trf("hud.flaps.label", &[("left", &left), ("FLAPS", &FLAPS)])
}

/// What the row shows of `footwork` on the wings `kind`: the feathers lit, of `FLAPS`, and
/// whether the bolt shows, and lit. The Veil Wings light a feather for each third of their hover
/// left, rounded up.
pub fn shown(kind: WingKind, footwork: &Footwork) -> (u8, Option<bool>) {
    let feathers = match kind {
        WingKind::Veil => {
            let left = VEIL_HOVER_MS.saturating_sub(footwork.hover_ms);
            left.saturating_mul(u32::from(FLAPS))
                .div_ceil(VEIL_HOVER_MS) as u8
        }
        WingKind::Ember | WingKind::Storm => FLAPS.saturating_sub(footwork.flaps),
    };
    let bolt = (kind == WingKind::Storm).then_some(footwork.storm_charge_ms >= STORM_CHARGE_MS);
    (feathers, bolt)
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
    // After the feathers: on their left
    commands.spawn((
        StormBolt,
        Name::new(tr("hud.storm_charge")),
        ImageNode::new(assets.load(STORM_CHARGE_PATH)),
        Node {
            width: px(FEATHER_SIZE),
            height: px(FEATHER_SIZE),
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(row),
    ));
}

/// Shows the flaps left to the local player while it wears the wings, the inventory closed and
/// its air full. Writes nothing while none of these changes.
pub fn update_flaps_bar(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    worn: Res<Inventory>,
    mut bar: Query<(Entity, &mut Visibility), With<FlapsBar>>,
    mut feathers: Query<(&FlapFeather, &mut ImageNode), Without<StormBolt>>,
    mut bolt: Query<(&mut ImageNode, &mut Visibility), (With<StormBolt>, Without<FlapsBar>)>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<FlapsBar>, Without<StormBolt>)>,
    gate: HudGate,
    mut seen: Local<Option<(Entity, u8, Option<bool>, bool)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((bar, mut visibility))) = (player.single(), bar.single_mut()) else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let wings = worn.wings();
    let visible =
        wings.is_some() && !inventory_open && player.air == MAX_AIR && gate.shown(HudGauge::Wings);
    let (left, charged) = wings.map_or((FLAPS, None), |kind| shown(kind, &player.footwork));
    // The bar of another session, or of a HUD spawned again, starts afresh
    let state = (bar, left, charged, visible);
    if *seen == Some(state) {
        return;
    }
    *seen = Some(state);
    for (mut image, mut shows) in &mut bolt {
        *shows = if charged.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        image.color = if charged == Some(true) {
            Color::WHITE
        } else {
            SPENT
        };
    }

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

    #[test]
    fn the_row_shows_the_flaps_the_hover_or_the_charge_of_each_species() {
        let footwork = Footwork {
            flaps: 1,
            hover_ms: 1000,
            storm_charge_ms: STORM_CHARGE_MS,
            ..Default::default()
        };
        assert_eq!(shown(WingKind::Ember, &footwork), (2, None));
        assert_eq!(shown(WingKind::Storm, &footwork), (2, Some(true)));
        assert_eq!(shown(WingKind::Veil, &footwork), (2, None));
        let spent = Footwork {
            hover_ms: VEIL_HOVER_MS - 1,
            storm_charge_ms: 10,
            ..Default::default()
        };
        assert_eq!(shown(WingKind::Veil, &spent), (1, None));
        assert_eq!(shown(WingKind::Storm, &spent), (3, Some(false)));
        let gone = Footwork {
            hover_ms: VEIL_HOVER_MS,
            ..Default::default()
        };
        assert_eq!(shown(WingKind::Veil, &gone).0, 0);
    }
}
