//! The gauge of the recharge of the blows, under the reticle: it fills as the weapon held
//! recharges (`melee::Recharge`), counted from the inputs as the server counts them, and is gone
//! once the blow is full. It shows as well the cooldown a mod of the server put on the item held
//! (`ServerToClientMessage::ItemCooldown`), the longer of the two.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::players::{blocks::held_item, melee::Recharge, Player};
use shared::world::ItemId;
use shared::TICKS_PER_SECOND;

use super::reticle::Reticle;
use crate::i18n::{tr, trf};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::blows::LocalSwing;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::theme;

/// The size of the gauge, in logical px, and how far under the middle of the screen it is.
const GAUGE_WIDTH: f32 = 24.0;
const GAUGE_HEIGHT: f32 = 3.0;
const GAUGE_BELOW: f32 = 16.0;

/// The recharge of the local player's blows, as the server counts it.
#[derive(Resource, Default)]
pub struct LocalRecharge(pub Recharge);

/// The cooldowns a mod of the server put on items of the local player: of each item, when it
/// ends and how long it lasts, in seconds of the game's clock.
#[derive(Resource, Default)]
pub struct ModCooldowns(HashMap<ItemId, (f64, f64)>);

impl ModCooldowns {
    /// Starts a cooldown of `ticks` on `item` at `now`; 0 ends it.
    pub fn start(&mut self, item: ItemId, ticks: u32, now: f64) {
        if ticks == 0 {
            self.0.remove(&item);
            return;
        }
        let lasts = f64::from(ticks) / TICKS_PER_SECOND as f64;
        self.0.insert(item, (now + lasts, lasts));
    }

    /// How far the cooldown of `item` is done at `now`, from 0 to 1: 1 when it has none.
    pub fn charge(&self, item: Option<ItemId>, now: f64) -> f32 {
        let Some(&(ends, lasts)) = item.and_then(|item| self.0.get(&item)) else {
            return 1.0;
        };
        (1.0 - (ends - now) / lasts).clamp(0.0, 1.0) as f32
    }
}

/// How far the wait before the next rift pearl of `player` is done, from 0 to 1, while it holds
/// one (`Player::pearl_wait_ms`): 1 when it may throw.
pub fn pearl_charge(player: &Player, held: Option<ItemId>) -> f32 {
    if held != Some(ItemId::RiftPearl) || player.pearl_wait_ms == 0 {
        return 1.0;
    }
    let cooldown = player.pearl_cooldown_ms.max(player.pearl_wait_ms) as f32;
    1.0 - player.pearl_wait_ms as f32 / cooldown
}

/// The gauge, and its fill.
#[derive(Component)]
pub struct RechargeGauge;
#[derive(Component)]
pub struct RechargeFill;

/// The gauge as the accessibility tree and the tests read it.
pub fn recharge_label(charge: f32) -> String {
    let percent = (charge * 100.0).round() as u32;
    trf("hud.recharge.label", &[("percent", &percent)])
}

pub fn spawn_recharge_gauge(mut commands: Commands) {
    commands.spawn((
        RechargeGauge,
        Name::new(tr("hud.recharge")),
        AccessibleLabel::new(recharge_label(1.0)),
        DespawnOnExit(GameState::Game),
        Node {
            position_type: PositionType::Absolute,
            left: percent(50.),
            top: percent(50.),
            width: px(GAUGE_WIDTH + 2.0),
            height: px(GAUGE_HEIGHT + 2.0),
            margin: UiRect {
                left: px(-(GAUGE_WIDTH + 2.0) / 2.0),
                top: px(GAUGE_BELOW),
                ..default()
            },
            padding: UiRect::all(px(1.0)),
            ..default()
        },
        BackgroundColor(theme::bevel_lo()),
        Visibility::Hidden,
        Pickable::IGNORE,
        children![(
            RechargeFill,
            Node {
                width: percent(100.),
                height: percent(100.),
                ..default()
            },
            BackgroundColor(theme::reticle()),
            Pickable::IGNORE,
        )],
    ));
}

/// Counts the frame's input toward the recharge, as the server will, and tells of the swing it
/// makes (`LocalSwing`).
pub fn track_recharge(
    frame: Res<CurrentFrameInputs>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut recharge: ResMut<LocalRecharge>,
    mut swings: MessageWriter<LocalSwing>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let input = &frame.0;
    let pressed = input.is_pressed(shared::messages::NetworkAction::LeftClick);
    let held = held_item(player, input);
    if recharge.0.step(held, pressed, input.delta_ms).is_some() {
        swings.write(LocalSwing { held });
    }
}

/// Fills the gauge with the recharge of the item held, shown while it is not full and the
/// reticle shows.
pub fn update_recharge_gauge(
    frame: Res<CurrentFrameInputs>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    (recharge, cooldowns, time): (Res<LocalRecharge>, Res<ModCooldowns>, Res<Time>),
    reticle: Query<&Visibility, (With<Reticle>, Without<RechargeGauge>)>,
    mut gauge: Query<(Entity, &mut Visibility), With<RechargeGauge>>,
    mut fill: Query<&mut Node, With<RechargeFill>>,
    mut shown: Local<Option<(Entity, u32)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((entity, mut visibility))) = (player.single(), gauge.single_mut()) else {
        return;
    };
    let held = held_item(player, &frame.0);
    let charge = recharge
        .0
        .charge(held)
        .min(cooldowns.charge(held, time.elapsed_secs_f64()))
        .min(pearl_charge(player, held));
    let reticle_shown = reticle.iter().all(|v| *v != Visibility::Hidden);
    let wanted = if charge < 1.0 && reticle_shown && !player.is_dead() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    visibility.set_if_neq(wanted);
    let percent_full = (charge * 100.0).round() as u32;
    // The gauge of another session, or of a HUD spawned again, starts afresh
    if *shown == Some((entity, percent_full)) {
        return;
    }
    *shown = Some((entity, percent_full));
    if let Ok(mut node) = fill.single_mut() {
        node.width = percent(percent_full as f32);
    }
    commands
        .entity(entity)
        .insert(AccessibleLabel::new(recharge_label(charge)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_before_a_rift_pearl_fills_the_gauge_while_one_is_held() {
        let mut player = Player::new(1, "thrower".into(), Vec3::ZERO, Transform::default());
        let pearl = Some(ItemId::RiftPearl);
        assert_eq!(pearl_charge(&player, pearl), 1.0);
        player.pearl_cooldown_ms = 1000;
        player.pearl_wait_ms = 250;
        assert_eq!(pearl_charge(&player, pearl), 0.75);
        assert_eq!(pearl_charge(&player, Some(ItemId::Stick)), 1.0);
    }

    #[test]
    fn a_cooldown_fills_over_its_ticks_and_0_ends_it() {
        let mut cooldowns = ModCooldowns::default();
        let stick = Some(ItemId::Stick);
        assert_eq!(cooldowns.charge(stick, 10.0), 1.0);
        cooldowns.start(ItemId::Stick, 40, 10.0);
        assert_eq!(cooldowns.charge(stick, 10.0), 0.0);
        assert_eq!(cooldowns.charge(stick, 11.0), 0.5);
        assert_eq!(cooldowns.charge(stick, 13.0), 1.0);
        assert_eq!(cooldowns.charge(Some(ItemId::Dirt), 10.0), 1.0);
        assert_eq!(cooldowns.charge(None, 10.0), 1.0);
        cooldowns.start(ItemId::Stick, 0, 10.5);
        assert_eq!(cooldowns.charge(stick, 10.5), 1.0);
    }
}
