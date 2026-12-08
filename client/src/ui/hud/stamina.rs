//! The stamina of the local player's ice axes (`Footwork::climb_spent_ms`): a thin gauge over
//! the right of the hotbar, above the feathers of the wings, that empties as the player climbs
//! and fills again on the ground. Shown while it clings to a wall and until the gauge is full
//! again, the inventory closed; red once it is nearly empty.

use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::prelude::*;
use shared::players::ice_axes::stamina_left;
use shared::players::movement::Footwork;
use shared::players::Player;

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::food::food_band;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::wings::FEATHER_SIZE;
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;

/// The width of the gauge, in logical px: the three feathers of the wings under it.
const GAUGE_WIDTH: f32 = 54.0;
/// The height of its fill, in logical px, inside its bevel.
const FILL_HEIGHT: f32 = 4.0;
/// Under this part of the stamina left, the gauge turns red.
const LOW: f32 = 0.25;

/// The gauge, above the feathers.
#[derive(Component)]
pub struct StaminaGauge;

/// The fill of the gauge.
#[derive(Component)]
pub struct StaminaFill;

/// The gauge as the accessibility tree and the tests read it.
pub fn stamina_label(percent: u32) -> String {
    trf("hud.climb_stamina.label", &[("percent", &percent)])
}

/// What the gauge shows of `footwork`: whether it shows, and the stamina left in percent.
pub fn shown(footwork: &Footwork) -> (bool, u32) {
    let visible = footwork.cling.is_some() || footwork.climb_spent_ms > 0;
    let percent = (stamina_left(footwork.climb_spent_ms) * 100.0).round() as u32;
    (visible, percent)
}

/// Spawns the gauge over the hotbar, hidden until the local player climbs.
pub fn spawn_stamina_gauge(mut commands: Commands, hotbar: Query<Entity, With<Hotbar>>) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    commands.spawn((
        StaminaGauge,
        Name::new(tr("hud.climb_stamina")),
        AccessibleLabel::new(stamina_label(100)),
        Node {
            position_type: PositionType::Absolute,
            right: px(0.),
            bottom: percent(100.),
            width: px(GAUGE_WIDTH),
            height: px(FILL_HEIGHT + 2.0 * theme::bevel_width()),
            // Over the row of the feathers, as far over it as it is over the food row
            margin: UiRect::bottom(px(food_band() + 2.0 * theme::space_xs() + FEATHER_SIZE)),
            border: UiRect::all(px(theme::bevel_width())),
            // The fill empties toward the right, where the feathers start
            justify_content: JustifyContent::FlexEnd,
            ..default()
        },
        BackgroundColor(theme::slot()),
        BorderColor::all(theme::bevel_lo()),
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(hotbar),
        children![(
            StaminaFill,
            Node {
                width: percent(100.),
                height: percent(100.),
                border: UiRect::vertical(px(1.)),
                ..default()
            },
            BackgroundColor(theme::accent()),
            BorderColor {
                top: theme::accent_hi(),
                bottom: theme::accent_lo(),
                ..BorderColor::DEFAULT
            },
            Pickable::IGNORE,
        )],
    ));
}

/// Shows the stamina of the local player's ice axes while it climbs or gets it back, the
/// inventory closed. Writes nothing while neither changes.
pub fn update_stamina_gauge(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut gauge: Query<(Entity, &mut Visibility), With<StaminaGauge>>,
    mut fill: Query<(&mut Node, &mut BackgroundColor), With<StaminaFill>>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<StaminaGauge>)>,
    gate: HudGate,
    mut seen: Local<Option<(Entity, bool, u32)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((gauge, mut visibility))) = (player.single(), gauge.single_mut()) else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let (climbing, percent) = shown(&player.footwork);
    let visible = climbing && !inventory_open && !player.is_dead() && gate.shown(HudGauge::IceAxes);
    // The gauge of another session, or of a HUD spawned again, starts afresh
    let state = (gauge, visible, percent);
    if *seen == Some(state) {
        return;
    }
    *seen = Some(state);
    *visibility = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    commands
        .entity(gauge)
        .insert(AccessibleLabel::new(stamina_label(percent)));
    for (mut node, mut colour) in &mut fill {
        node.width = Val::Percent(percent as f32);
        colour.0 = if (percent as f32) < LOW * 100.0 {
            theme::danger()
        } else {
            theme::accent()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::constants::CLIMB_STAMINA_MS;
    use shared::players::ice_axes::Cling;

    #[test]
    fn the_label_gives_the_stamina_left() {
        assert_eq!(stamina_label(100), "Climbing stamina: 100%");
        assert_eq!(stamina_label(0), "Climbing stamina: 0%");
    }

    #[test]
    fn the_gauge_shows_while_climbing_and_until_the_stamina_is_back() {
        assert_eq!(shown(&Footwork::default()), (false, 100));
        let cling = Some(Cling {
            wall: Vec3::NEG_Z,
            slip_ms: 0,
            bite_ms: 0,
        });
        let climbing = Footwork {
            cling,
            ..Default::default()
        };
        assert_eq!(shown(&climbing), (true, 100));
        let spent = Footwork {
            climb_spent_ms: CLIMB_STAMINA_MS / 4,
            ..Default::default()
        };
        assert_eq!(shown(&spent), (true, 75));
        let empty = Footwork {
            cling,
            climb_spent_ms: CLIMB_STAMINA_MS,
            ..Default::default()
        };
        assert_eq!(shown(&empty), (true, 0));
    }
}
