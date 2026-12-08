//! The gauge of the recharge of the blows, under the reticle: it fills as the weapon held
//! recharges (`melee::Recharge`), counted from the inputs as the server counts them, and is gone
//! once the blow is full. It shows as well the cooldown a mod of the server put on the item held
//! (`ServerToClientMessage::ItemCooldown`), the longer of the two.
//!
//! Under crossing blades the gauge follows the fencing the movement predicts (`fencing`), and
//! once full it stays a moment in gold, draining, through the golden window in which the next
//! blow chains. While a held blow charges it fills with the charge instead, in amber, then in
//! gold once charged. Below it, the posture of the local player shows while it is not full.

use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::players::{
    blocks::held_item,
    fencing,
    melee::{Recharge, WeaponClass},
    Player,
};
use shared::world::{CombatStyle, ItemId};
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
/// The gauge of the posture, under the recharge's.
const POSTURE_WIDTH: f32 = 40.0;
const POSTURE_HEIGHT: f32 = 2.0;
const POSTURE_BELOW: f32 = 24.0;
/// The colour of the gauge through the golden window, and of the posture, which turns red when
/// little is left.
const GOLDEN: Color = Color::srgb(1.0, 0.82, 0.25);
/// The colour of the gauge while a held blow charges; once charged it is `GOLDEN`.
const CHARGING: Color = Color::srgb(0.95, 0.58, 0.22);
const POSTURE: Color = Color::srgb(0.95, 0.72, 0.3);
const POSTURE_LOW: Color = Color::srgb(0.95, 0.3, 0.22);
/// The posture under which its gauge turns red.
const LOW_POSTURE: f32 = 30.0;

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

/// The gauge of the posture, and its fill.
#[derive(Component)]
pub struct PostureGauge;
#[derive(Component)]
pub struct PostureFill;

/// The gauge as the accessibility tree and the tests read it.
pub fn recharge_label(charge: f32) -> String {
    let percent = (charge * 100.0).round() as u32;
    trf("hud.recharge.label", &[("percent", &percent)])
}

/// The gauge of the posture as the accessibility tree reads it.
pub fn posture_label(posture: f32) -> String {
    let percent = posture.round() as u32;
    trf("hud.posture.label", &[("percent", &percent)])
}

/// What the gauge of `player` holding `held` shows under crossing blades: how far its blow is
/// recharged, and what is left of the golden window, for a melee weapon only.
pub fn crossed_gauge(player: &Player, held: Option<ItemId>) -> (f32, Option<f32>) {
    let golden = WeaponClass::of(held)
        .melee()
        .then(|| player.fencing.golden(held))
        .flatten();
    (player.fencing.recharge(held), golden)
}

/// What the fill of the gauge shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaugeShows {
    /// The recharge of the blow, or the cooldown of the item held.
    Recharge,
    /// What is left of the golden window.
    Golden,
    /// How far the held blow has charged.
    Charging,
    /// The held blow charged: let go, it strikes.
    Charged,
}

/// What the gauge of `player` shows, and how full, from 0 to 1: the charge of its held blow
/// while it charges under crossing blades; else what is left of the golden window `golden` once
/// `charge`, the recharge and the cooldowns of the item held, is full; else `charge`.
pub fn gauge_shows(player: &Player, charge: f32, golden: Option<f32>) -> (GaugeShows, f32) {
    let fencing = &player.fencing;
    if player.combat == CombatStyle::Crossed && fencing.charging() {
        let shows = if fencing.charged() {
            GaugeShows::Charged
        } else {
            GaugeShows::Charging
        };
        return (shows, fencing.charge_progress());
    }
    match golden.filter(|_| charge >= 1.0) {
        Some(left) => (GaugeShows::Golden, left),
        None => (GaugeShows::Recharge, charge),
    }
}

pub fn spawn_recharge_gauge(mut commands: Commands) {
    commands.spawn((
        PostureGauge,
        Name::new(tr("hud.posture")),
        AccessibleLabel::new(posture_label(fencing::MAX_POSTURE)),
        DespawnOnExit(GameState::Game),
        Node {
            position_type: PositionType::Absolute,
            left: percent(50.),
            top: percent(50.),
            width: px(POSTURE_WIDTH + 2.0),
            height: px(POSTURE_HEIGHT + 2.0),
            margin: UiRect {
                left: px(-(POSTURE_WIDTH + 2.0) / 2.0),
                top: px(POSTURE_BELOW),
                ..default()
            },
            padding: UiRect::all(px(1.0)),
            ..default()
        },
        BackgroundColor(theme::bevel_lo()),
        Visibility::Hidden,
        Pickable::IGNORE,
        children![(
            PostureFill,
            Node {
                width: percent(100.),
                height: percent(100.),
                ..default()
            },
            BackgroundColor(POSTURE),
            Pickable::IGNORE,
        )],
    ));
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
/// makes (`LocalSwing`) under the classic rules; under crossing blades the movement's prediction
/// tells it (`fencing`).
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
    let swung = recharge.0.step(held, pressed, input.delta_ms).is_some();
    if swung && player.combat == CombatStyle::Classic {
        swings.write(LocalSwing { held });
    }
}

/// Fills the gauge with the recharge of the item held, shown while it is not full and the
/// reticle shows; under crossing blades, golden and draining through the golden window, and
/// filling with the charge of a held blow (`gauge_shows`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_recharge_gauge(
    frame: Res<CurrentFrameInputs>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    (recharge, cooldowns, time): (Res<LocalRecharge>, Res<ModCooldowns>, Res<Time>),
    reticle: Query<&Visibility, (With<Reticle>, Without<RechargeGauge>)>,
    mut gauge: Query<(Entity, &mut Visibility), With<RechargeGauge>>,
    mut fill: Query<(&mut Node, &mut BackgroundColor), With<RechargeFill>>,
    mut shown: Local<Option<(Entity, u32, GaugeShows)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((entity, mut visibility))) = (player.single(), gauge.single_mut()) else {
        return;
    };
    let held = held_item(player, &frame.0);
    let (charge, golden) = match player.combat {
        CombatStyle::Classic => (recharge.0.charge(held), None),
        CombatStyle::Crossed => crossed_gauge(player, held),
    };
    let charge = charge
        .min(cooldowns.charge(held, time.elapsed_secs_f64()))
        .min(pearl_charge(player, held));
    let (shows, filled) = gauge_shows(player, charge, golden);
    let reticle_shown = reticle.iter().all(|v| *v != Visibility::Hidden);
    let full = shows == GaugeShows::Recharge && filled >= 1.0;
    let wanted = if !full && reticle_shown && !player.is_dead() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    visibility.set_if_neq(wanted);
    let percent_full = (filled * 100.0).round() as u32;
    // The gauge of another session, or of a HUD spawned again, starts afresh
    if *shown == Some((entity, percent_full, shows)) {
        return;
    }
    *shown = Some((entity, percent_full, shows));
    if let Ok((mut node, mut colour)) = fill.single_mut() {
        node.width = percent(percent_full as f32);
        colour.0 = match shows {
            GaugeShows::Recharge => theme::reticle(),
            GaugeShows::Charging => CHARGING,
            GaugeShows::Golden | GaugeShows::Charged => GOLDEN,
        };
    }
    let label = match shows {
        GaugeShows::Recharge => recharge_label(filled),
        GaugeShows::Golden => tr("hud.recharge.golden").to_owned(),
        GaugeShows::Charging => trf("hud.recharge.charging", &[("percent", &percent_full)]),
        GaugeShows::Charged => tr("hud.recharge.charged").to_owned(),
    };
    commands.entity(entity).insert(AccessibleLabel::new(label));
}

/// Fills the gauge of the posture of the local player under crossing blades, shown while it is
/// not full and the reticle shows; red when little is left.
pub fn update_posture_gauge(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    reticle: Query<&Visibility, (With<Reticle>, Without<PostureGauge>)>,
    mut gauge: Query<(Entity, &mut Visibility), With<PostureGauge>>,
    mut fill: Query<(&mut Node, &mut BackgroundColor), With<PostureFill>>,
    gate: HudGate,
    mut shown: Local<Option<(Entity, u32)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((entity, mut visibility))) = (player.single(), gauge.single_mut()) else {
        return;
    };
    let posture = player.fencing.posture;
    let reticle_shown = reticle.iter().all(|v| *v != Visibility::Hidden);
    let wanted = player.combat == CombatStyle::Crossed
        && posture < fencing::MAX_POSTURE
        && reticle_shown
        && !player.is_dead()
        && gate.shown(HudGauge::Posture);
    visibility.set_if_neq(if wanted {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let percent_full = (posture / fencing::MAX_POSTURE * 100.0).round() as u32;
    if *shown == Some((entity, percent_full)) {
        return;
    }
    *shown = Some((entity, percent_full));
    if let Ok((mut node, mut colour)) = fill.single_mut() {
        node.width = percent(percent_full as f32);
        colour.0 = if posture < LOW_POSTURE {
            POSTURE_LOW
        } else {
            POSTURE
        };
    }
    commands
        .entity(entity)
        .insert(AccessibleLabel::new(posture_label(posture)));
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

    #[test]
    fn under_crossing_blades_the_gauge_fills_with_the_charge_of_a_held_blow_until_it_is_charged() {
        let mut player = Player::new(1, "fencer".into(), Vec3::ZERO, Transform::default());
        player.combat = CombatStyle::Crossed;
        let hold = |player: &mut Player, ms: u32| {
            for _ in 0..ms / 10 {
                player.fencing.step(&fencing::Hands {
                    held: Some(ItemId::IronSword),
                    attack: true,
                    on_ground: true,
                    delta_ms: 10,
                    ..Default::default()
                });
            }
        };
        // Not before the hold, whatever the recharge shows
        hold(&mut player, fencing::HOLD_MS);
        assert_eq!(gauge_shows(&player, 0.5, None), (GaugeShows::Recharge, 0.5));
        // The charge, over the recharge not yet full
        hold(&mut player, fencing::CHARGED_MS / 2);
        assert_eq!(gauge_shows(&player, 0.9, None), (GaugeShows::Charging, 0.5));
        hold(&mut player, fencing::CHARGED_MS / 2);
        assert_eq!(gauge_shows(&player, 1.0, None), (GaugeShows::Charged, 1.0));
        // Under the classic rules, only the recharge
        player.combat = CombatStyle::Classic;
        assert_eq!(gauge_shows(&player, 1.0, None), (GaugeShows::Recharge, 1.0));
        // The golden window once recharged, and no charge
        player.combat = CombatStyle::Crossed;
        player.fencing = default();
        assert_eq!(
            gauge_shows(&player, 1.0, Some(0.4)),
            (GaugeShows::Golden, 0.4)
        );
        assert_eq!(
            gauge_shows(&player, 0.4, Some(0.4)),
            (GaugeShows::Recharge, 0.4)
        );
    }

    #[test]
    fn under_crossing_blades_the_gauge_shows_the_golden_window_of_a_weapon_only() {
        let mut player = Player::new(1, "fencer".into(), Vec3::ZERO, Transform::default());
        let sword = Some(ItemId::IronSword);
        let hands = |attack| fencing::Hands {
            held: sword,
            attack,
            on_ground: true,
            delta_ms: 50,
            ..Default::default()
        };
        player.fencing.step(&hands(true));
        assert_eq!(crossed_gauge(&player, sword), (0.0, None));
        for _ in 0..10 {
            player.fencing.step(&hands(false));
        }
        let (charge, golden) = crossed_gauge(&player, sword);
        assert_eq!(charge, 1.0);
        assert_eq!(golden, Some(1.0));
        // Not for a tool, which mines
        assert_eq!(crossed_gauge(&player, Some(ItemId::IronPickaxe)).1, None);
        for _ in 0..6 {
            player.fencing.step(&hands(false));
        }
        assert_eq!(crossed_gauge(&player, sword), (1.0, None));
    }
}
