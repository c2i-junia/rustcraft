//! The bottle of air of the local player's space suit (`Player::bottle`,
//! `docs/rfcs/space-living.md`): the helmet of the suit and a gauge that empties as the player
//! breathes from it in the void, over the right of the hotbar, over the row of the air. Shown
//! while the whole suit is worn and the bottle is not full, the inventory closed; red under a
//! quarter, when a soft alarm sounds once.

use bevy::prelude::*;
use shared::players::air::LOW_BOTTLE;
use shared::players::Player;

use crate::audio::{PlaySound, Sound};
use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::food::food_band;
use crate::ui::hud::gauges::HudGate;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::wings::FEATHER_SIZE;
use crate::ui::hud::InventoryRoot;
use crate::ui::settings::HudGauge;
use crate::ui::theme;

pub const HELMET_PATH: &str = "./graphics/base_textures/items/SpaceHelmet.png";

/// The width of the gauge, in logical px, inside its bevel, and the height of its fill.
const GAUGE_WIDTH: f32 = 90.0;
const FILL_HEIGHT: f32 = 6.0;
/// The colours of the air: a pale sky blue, lit on its top and darker under.
const AIR: Color = Color::srgb(0.7, 0.88, 1.0);
const AIR_HI: Color = Color::srgb(0.9, 0.97, 1.0);
const AIR_LO: Color = Color::srgb(0.45, 0.65, 0.85);

/// The helmet and the gauge of the bottle.
#[derive(Component)]
pub struct BottleGauge;

/// The fill of the gauge.
#[derive(Component)]
pub struct BottleFill;

/// The gauge as the accessibility tree and the tests read it.
pub fn bottle_label(percent: u32) -> String {
    trf("hud.bottle.label", &[("percent", &percent)])
}

/// What the gauge shows of `player`: whether it shows, and the air left in its bottle in
/// percent. It shows while the whole suit is worn, in survival, and its bottle is not full.
pub fn shown(player: &Player) -> (bool, u32) {
    let left = player.bottle_left();
    let visible = player.inventory.wears_space_suit()
        && player.game_mode.takes_damage()
        && !player.is_dead()
        && left < 1.0;
    (visible, (left * 100.0).ceil() as u32)
}

/// Whether the alarm sounds as the bottle goes from `before` to `now` of a full one: once, as
/// it falls under `LOW_BOTTLE`.
pub fn alarm(before: f32, now: f32) -> bool {
    before >= LOW_BOTTLE && now < LOW_BOTTLE
}

/// Spawns the helmet and its gauge over the hotbar, hidden until the local player breathes from
/// its bottle.
pub fn spawn_bottle_gauge(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    assets: Res<AssetServer>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    commands.spawn((
        BottleGauge,
        Name::new(tr("hud.bottle")),
        AccessibleLabel::new(bottle_label(100)),
        Node {
            position_type: PositionType::Absolute,
            right: px(0.),
            bottom: percent(100.),
            // Over the row of the air, as far over it as it is over the food row
            margin: UiRect::bottom(px(food_band() + 2.0 * theme::space_xs() + FEATHER_SIZE)),
            height: px(FEATHER_SIZE),
            column_gap: px(theme::space_xs() / 2.0),
            align_items: AlignItems::Center,
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(hotbar),
        children![
            (
                ImageNode::new(assets.load(HELMET_PATH)),
                Node {
                    width: px(FEATHER_SIZE),
                    height: px(FEATHER_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                Node {
                    width: px(GAUGE_WIDTH + 2.0 * theme::bevel_width()),
                    height: px(FILL_HEIGHT + 2.0 * theme::bevel_width()),
                    border: UiRect::all(px(theme::bevel_width())),
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::bevel_lo()),
                Pickable::IGNORE,
                children![(
                    BottleFill,
                    Node {
                        width: percent(100.),
                        height: percent(100.),
                        border: UiRect::vertical(px(1.)),
                        ..default()
                    },
                    BackgroundColor(AIR),
                    BorderColor {
                        top: AIR_HI,
                        bottom: AIR_LO,
                        ..BorderColor::DEFAULT
                    },
                    Pickable::IGNORE,
                )],
            ),
        ],
    ));
}

/// Shows the bottle of the local player while it breathes from it or it fills again, the
/// inventory closed, and sounds the alarm once as it runs low. Writes nothing while none of
/// these changes.
#[allow(clippy::type_complexity)]
pub fn update_bottle_gauge(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut gauge: Query<(Entity, &mut Visibility), With<BottleGauge>>,
    mut fill: Query<(&mut Node, &mut BackgroundColor), (With<BottleFill>, Without<BottleGauge>)>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<BottleGauge>)>,
    gate: HudGate,
    mut sounds: MessageWriter<PlaySound>,
    mut last_left: Local<Option<f32>>,
    mut seen: Local<Option<(Entity, bool, u32)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((gauge, mut visibility))) = (player.single(), gauge.single_mut()) else {
        return;
    };
    let left = player.bottle_left();
    if player.inventory.wears_space_suit()
        && player.game_mode.takes_damage()
        && last_left.is_some_and(|before| alarm(before, left))
    {
        sounds.write(PlaySound::here(Sound::BottleAlarm));
    }
    *last_left = Some(left);
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let (shows, percent) = shown(player);
    let visible = shows && !inventory_open && gate.shown(HudGauge::Bottle);
    // The gauge of another session, or of a HUD spawned again, starts afresh
    let state = (gauge, visible, percent);
    if seen.as_ref() == Some(&state) {
        return;
    }
    *seen = Some(state);
    visibility.set_if_neq(if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    commands
        .entity(gauge)
        .insert(AccessibleLabel::new(bottle_label(percent)));
    for (mut node, mut colour) in &mut fill {
        if node.width != Val::Percent(percent as f32) {
            node.width = Val::Percent(percent as f32);
        }
        colour.set_if_neq(BackgroundColor(if left < LOW_BOTTLE {
            theme::danger()
        } else {
            AIR
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::air::MAX_BOTTLE;
    use shared::players::game_mode::GameMode;
    use shared::world::{ItemId, ItemStack};

    fn suited() -> Player {
        let mut player = Player::new(1, "spacer".into(), Vec3::ZERO, Transform::default());
        for item_id in [
            ItemId::SpaceHelmet,
            ItemId::SpaceSuit,
            ItemId::SpaceTrousers,
            ItemId::SpaceBoots,
        ] {
            let slot = item_id.worn_piece().unwrap().slot();
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(slot, stack);
        }
        player
    }

    #[test]
    fn the_gauge_shows_while_the_suit_breathes_from_its_bottle() {
        let mut player = suited();
        assert!(!shown(&player).0, "a full bottle");
        player.bottle = MAX_BOTTLE / 2;
        let (visible, percent) = shown(&player);
        assert!(visible && percent > 0 && percent < 100);
        // in creative, or without the whole suit, nothing shows
        let creative = Player {
            game_mode: GameMode::Creative,
            ..player.clone()
        };
        assert!(!shown(&creative).0);
        let helmet = ItemId::SpaceHelmet.worn_piece().unwrap().slot();
        player.inventory.inner.remove(&helmet);
        assert!(!shown(&player).0);
        assert!(!bottle_label(50).contains('{'));
    }

    #[test]
    fn the_alarm_sounds_once_as_the_bottle_runs_low() {
        let full = 1.0;
        let low = LOW_BOTTLE / 2.0;
        assert!(alarm(LOW_BOTTLE, low));
        assert!(!alarm(full, LOW_BOTTLE), "not yet low");
        assert!(!alarm(low, low / 2.0), "already sounded");
        assert!(!alarm(low, full), "filling back");
    }
}
