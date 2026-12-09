//! The fuel of the local player's Rocket Boots (`Footwork::rocket_spent_ms`): a flame and a
//! small upright gauge over the right of the hotbar, on the left of the feathers of the wings,
//! that empties as the boots thrust and fills again on the ground. Shown while they thrust and
//! until the gauge is full again, the inventory closed and the air full (the bubbles take the
//! row under water); red once it is nearly empty. The flame is drawn by
//! `tools/assetgen/generate_air_accessories.py`.

use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::prelude::*;
use shared::players::accessories::AccessoryMove;
use shared::players::air::MAX_AIR;
use shared::players::air_moves::fuel_left;
use shared::players::constants::FLAPS;
use shared::players::movement::Footwork;
use shared::players::wings::WingKind;
use shared::players::{Inventory, Player};

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::food::food_band;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::wings::FEATHER_SIZE;
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;

pub const FLAME_PATH: &str = "./graphics/hud/rocket_fuel.png";

/// The width of the upright gauge, in logical px, inside its bevel.
const FILL_WIDTH: f32 = 4.0;
/// Under this part of the fuel left, the gauge turns red.
const LOW: f32 = 0.25;
/// The colours of the fuel: a flame, lit on top and darker under.
const FUEL: Color = Color::srgb(1.0, 0.59, 0.2);
const FUEL_HI: Color = Color::srgb(1.0, 0.86, 0.45);
const FUEL_LO: Color = Color::srgb(0.75, 0.24, 0.05);

/// The flame and its gauge, on the left of the feathers.
#[derive(Component)]
pub struct RocketFuelGauge;

/// The fill of the gauge.
#[derive(Component)]
pub struct RocketFuelFill;

/// The gauge as the accessibility tree and the tests read it.
pub fn fuel_label(percent: u32) -> String {
    trf("hud.rocket_fuel.label", &[("percent", &percent)])
}

/// What the gauge shows of `footwork`, for a player whose boots may thrust (`may`): whether it
/// shows, and the fuel left in percent.
pub fn shown(footwork: &Footwork, may: bool) -> (bool, u32) {
    let visible = may && (footwork.rocketing || footwork.rocket_spent_ms > 0);
    let percent = (fuel_left(footwork.rocket_spent_ms) * 100.0).round() as u32;
    (visible, percent)
}

/// How far from the right of the hotbar the gauge stands, in logical px: on the left of the
/// feathers of the wings `wings`, and of the bolt of the Storm Wings, or at the right without.
pub fn right_of(wings: Option<WingKind>) -> f32 {
    let row = match wings {
        None => return 0.0,
        Some(WingKind::Storm) => u32::from(FLAPS) + 1,
        Some(_) => u32::from(FLAPS),
    };
    row as f32 * FEATHER_SIZE + theme::space_xs()
}

/// Spawns the flame and its gauge over the hotbar, hidden until the local player's boots thrust.
pub fn spawn_rocket_fuel_gauge(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    assets: Res<AssetServer>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    commands.spawn((
        RocketFuelGauge,
        Name::new(tr("hud.rocket_fuel")),
        AccessibleLabel::new(fuel_label(100)),
        Node {
            position_type: PositionType::Absolute,
            right: px(0.),
            bottom: percent(100.),
            // On the row of the feathers
            margin: UiRect::bottom(px(food_band() + theme::space_xs())),
            height: px(FEATHER_SIZE),
            column_gap: px(theme::space_xs() / 2.0),
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(hotbar),
        children![
            (
                ImageNode::new(assets.load(FLAME_PATH)),
                Node {
                    width: px(FEATHER_SIZE),
                    height: px(FEATHER_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                Node {
                    width: px(FILL_WIDTH + 2.0 * theme::bevel_width()),
                    height: percent(100.),
                    border: UiRect::all(px(theme::bevel_width())),
                    // The fill empties from the top
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::FlexEnd,
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::bevel_lo()),
                Pickable::IGNORE,
                children![(
                    RocketFuelFill,
                    Node {
                        width: percent(100.),
                        height: percent(100.),
                        border: UiRect::horizontal(px(1.)),
                        ..default()
                    },
                    BackgroundColor(FUEL),
                    BorderColor {
                        left: FUEL_HI,
                        right: FUEL_LO,
                        ..BorderColor::DEFAULT
                    },
                    Pickable::IGNORE,
                )],
            ),
        ],
    ));
}

/// Shows the fuel of the local player's Rocket Boots while they thrust or fill again, the
/// inventory closed and the air full. Writes nothing while none of these changes.
pub fn update_rocket_fuel_gauge(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    worn: Res<Inventory>,
    mut gauge: Query<(Entity, &mut Node, &mut Visibility), With<RocketFuelGauge>>,
    mut fill: Query<
        (&mut Node, &mut BackgroundColor),
        (With<RocketFuelFill>, Without<RocketFuelGauge>),
    >,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<RocketFuelGauge>)>,
    gate: HudGate,
    mut seen: Local<Option<(Entity, bool, u32, Option<WingKind>)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((gauge, mut node, mut visibility))) = (player.single(), gauge.single_mut())
    else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let (thrusting, percent) = shown(&player.footwork, player.may(AccessoryMove::Rocket));
    let visible = thrusting
        && !inventory_open
        && !player.is_dead()
        && player.air == MAX_AIR
        && gate.shown(HudGauge::RocketFuel);
    let wings = worn.wings();
    // The gauge of another session, or of a HUD spawned again, starts afresh
    let state = (gauge, visible, percent, wings);
    if *seen == Some(state) {
        return;
    }
    *seen = Some(state);
    *visibility = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    node.right = px(right_of(wings));
    commands
        .entity(gauge)
        .insert(AccessibleLabel::new(fuel_label(percent)));
    for (mut node, mut colour) in &mut fill {
        node.height = Val::Percent(percent as f32);
        colour.0 = if (percent as f32) < LOW * 100.0 {
            theme::danger()
        } else {
            FUEL
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::constants::ROCKET_FUEL_MS;

    #[test]
    fn the_label_gives_the_fuel_left() {
        assert_eq!(fuel_label(100), "Rocket fuel: 100%");
        assert_eq!(fuel_label(0), "Rocket fuel: 0%");
    }

    #[test]
    fn the_gauge_shows_while_thrusting_and_until_the_fuel_is_back() {
        assert_eq!(shown(&Footwork::default(), true), (false, 100));
        let thrusting = Footwork {
            rocketing: true,
            ..Default::default()
        };
        assert_eq!(shown(&thrusting, true), (true, 100));
        let spent = Footwork {
            rocket_spent_ms: ROCKET_FUEL_MS / 4,
            ..Default::default()
        };
        assert_eq!(shown(&spent, true), (true, 75));
        // Boots taken off, or forbidden: nothing shows
        assert_eq!(shown(&spent, false), (false, 75));
        let empty = Footwork {
            rocket_spent_ms: ROCKET_FUEL_MS,
            ..Default::default()
        };
        assert_eq!(shown(&empty, true), (true, 0));
    }

    #[test]
    fn the_gauge_stands_on_the_left_of_the_feathers_and_the_bolt() {
        assert_eq!(right_of(None), 0.0);
        let ember = right_of(Some(WingKind::Ember));
        assert_eq!(ember, right_of(Some(WingKind::Veil)));
        assert_eq!(right_of(Some(WingKind::Storm)), ember + FEATHER_SIZE);
        assert!(ember >= f32::from(FLAPS) * FEATHER_SIZE);
    }
}
