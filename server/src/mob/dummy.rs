//! The training dummy (`MobKind::TrainingDummy`, `docs/rfcs/combat.md` F4): a sack of straw on
//! a post, put down by its spawn egg, to practise the duel on. It never dies (each hurt is healed
//! at once), never moves, takes no breath between blows (a blow every 300 ms of a dagger lands),
//! and tells the player who strikes it, over its hotbar, the damage of each blow and how its
//! rhythm went (`blow_report`): the chain, the golden window kept or missed by how much.
//!
//! A right click sneaking sets it to spar, and back (a plain one raises the guard against it):
//! it then turns to the nearest player within `REACH`, raises its arm `WINDUP_TICKS` before its
//! blow (its Attack clip, a wind-up to read) and strikes every `SPAR_TICKS`, softly, telling the
//! player how its guard went (`guard_report`): raised in the window of a perfect parry, too early
//! by how much, or not at all.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::messages::{LangText, PlayerId};
use shared::players::fencing::{self, Blow, GOLDEN_MS};
use shared::players::game_mode::DamageSource;
use shared::players::shield::Parry;
use shared::players::Player;
use shared::world::{MobAction, MobKind, ServerMob};

use crate::world::data::ServerWorldMap;

/// The ticks the dummy's arm rises before its blow lands: 0.6 s, as its Attack clip.
pub const WINDUP_TICKS: u32 = 12;
/// The ticks between two blows of a dummy that spars.
pub const SPAR_TICKS: u32 = 50;
/// How far its blow reaches, from its middle to the player's, in blocks.
pub const REACH: f32 = 3.0;
/// The damage of its blow, and how hard it pushes.
pub const DAMAGE: u32 = 2;
const KNOCK_BACK: f32 = 2.5;
/// How near a player comes before the dummy turns to it, in blocks.
const LOOK_RANGE: f32 = 8.0;
/// The ticks a dummy struck shows its hurt: shorter than the recharge of any weapon, so that no
/// blow is swallowed.
pub const HURT_TICKS: u32 = 2;
/// A blow longer than this after the last one starts a new practice, in ms: no word of a late
/// chain.
const PRACTICE_MS: u32 = 3000;

/// Whether the dummy spars: a right click sneaking sets it and takes it back (`toggle`). It is
/// kept in the dummy's `sitting`, the flag a right click sets on a pet, saved with it.
pub fn spars(mob: &ServerMob) -> bool {
    mob.sitting
}

/// A right click on the dummy: it starts sparring, its first blow a whole pause away, or stops.
pub fn toggle(mob: &mut ServerMob) {
    mob.sitting = !mob.sitting;
    mob.attack_wait = SPAR_TICKS;
    mob.action = MobAction::Idle;
}

fn lang(key: &str, args: &[String]) -> LangText {
    LangText {
        key: key.to_string(),
        args: args.to_vec(),
    }
}

/// What a blow of `damage` on a dummy tells its striker: under crossing blades (`blow`, the blow
/// of the duel it was, the chain under way after it, and `before`, the time since the blow
/// before and its weapon's recharge, as they stood before it, `Fencing::cadence`), whether it
/// kept the rhythm of the golden window.
pub fn blow_report(
    damage: u32,
    blow: Option<Blow>,
    chain: u8,
    before: Option<(u32, u32)>,
) -> LangText {
    let damage = damage.to_string();
    match blow {
        Some(Blow::Finisher) => lang("dummy.blow.finisher", &[damage]),
        Some(Blow::Light) if chain >= 2 => {
            let into = before.map_or(0, |(rest, recharge)| rest.saturating_sub(recharge));
            lang("dummy.blow.chained", &[damage, into.to_string()])
        }
        Some(Blow::Light) => match before {
            Some((rest, recharge)) if rest > recharge + GOLDEN_MS && rest < PRACTICE_MS => {
                let late = rest - recharge - GOLDEN_MS;
                lang("dummy.blow.late", &[damage, late.to_string()])
            }
            _ => lang("dummy.blow.first", &[damage]),
        },
        _ => lang("dummy.blow", &[damage]),
    }
}

/// What a blow of a dummy tells the player who met it with a guard raised `raised_ms` before it
/// (0: none), which did `parry` (`Player::parry`; none: the blow landed).
pub fn guard_report(raised_ms: u32, parry: Option<Parry>) -> LangText {
    let raised = raised_ms.to_string();
    match parry {
        None if raised_ms == 0 => lang("dummy.guard.none", &[]),
        None => lang("dummy.guard.side", &[]),
        Some(Parry::Perfect { .. }) => lang("dummy.guard.perfect", &[raised]),
        Some(Parry::Broken) => lang("dummy.guard.broken", &[]),
        Some(Parry::Blocked | Parry::KnockedDown) if raised_ms > fencing::PERFECT_MS => {
            lang("dummy.guard.early", &[raised])
        }
        Some(Parry::Blocked | Parry::KnockedDown) => lang("dummy.guard.blocked", &[]),
    }
}

/// The nearest living player to `at` within `range`.
fn nearest(players: &HashMap<PlayerId, Player>, at: Vec3, range: f32) -> Option<PlayerId> {
    players
        .values()
        .filter(|player| !player.is_dead() && player.position.is_finite())
        .map(|player| (player.id, player.position.distance(at)))
        .filter(|&(_, distance)| distance <= range)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// The step of one dummy: healed, still, turned to the nearest player; sparring, its wind-up and
/// its blow, with what the player it struck is told.
fn step(
    mob: &mut ServerMob,
    players: &mut HashMap<PlayerId, Player>,
    reports: &mut Vec<(PlayerId, LangText)>,
) {
    mob.damage = 0;
    mob.velocity.x = 0.0;
    mob.velocity.z = 0.0;
    // Its swing ends a little after its blow (`action_ticks`, set on its wind-up)
    mob.action_ticks = mob.action_ticks.saturating_sub(1);
    if mob.action == MobAction::Flee || mob.action == MobAction::Attack && mob.action_ticks == 0 {
        mob.action = MobAction::Idle;
    }
    if let Some(id) = nearest(players, mob.position, LOOK_RANGE) {
        super::hostile::face(mob, players[&id].position);
    }
    if !spars(mob) {
        return;
    }
    let target = nearest(players, mob.position, REACH);
    if mob.attack_wait == WINDUP_TICKS {
        if target.is_none() {
            // nobody to spar with: it waits, its arm down
            mob.attack_wait = WINDUP_TICKS + 1;
            return;
        }
        mob.action = MobAction::Attack;
        mob.action_ticks = WINDUP_TICKS + 8;
    }
    if mob.attack_wait > 0 {
        return;
    }
    mob.attack_wait = SPAR_TICKS;
    let Some(player) = target.and_then(|id| players.get_mut(&id)) else {
        return;
    };
    let raised = if player.shield_ms > 0 {
        player.shield_ms
    } else {
        u32::from(player.fencing.guard_ms)
    };
    let source = DamageSource::Mob(MobKind::TrainingDummy);
    let parry = player.parry(mob.position, DAMAGE, source, false);
    let away = (player.position - mob.position).with_y(0.0);
    match parry {
        None => {
            player.hurt(DAMAGE, source);
            player.knock_back(away, KNOCK_BACK);
        }
        Some(Parry::Perfect { .. }) => {
            mob.attack_wait += super::hostile::PARRIED_STAGGER_TICKS;
        }
        Some(_) => player.knock_back(away, KNOCK_BACK * 0.3),
    }
    reports.push((player.id, guard_report(raised, parry)));
}

/// Each tick, after the mobs moved: each training dummy awake takes its step (`step`). What its
/// strikers and its preys are told goes out with the blows of the tick
/// (`combat::send_strikes_system`).
pub fn training_dummy_system(mut world_map: ResMut<ServerWorldMap>) {
    let ServerWorldMap {
        mobs,
        players,
        changed_mobs,
        training_reports,
        ..
    } = world_map.as_mut();
    for (&id, mob) in mobs.iter_mut() {
        if !mob.kind.is_dummy() {
            continue;
        }
        let before = (mob.rotation, mob.action, mob.damage);
        step(mob, players, training_reports);
        if before != (mob.rotation, mob.action, mob.damage) {
            changed_mobs.insert(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blow_on_the_dummy_tells_its_damage_and_its_rhythm() {
        let args = |text: LangText| (text.key, text.args);
        // the first of a chain, a second in the golden window, and a finisher
        assert_eq!(
            args(blow_report(6, Some(Blow::Light), 1, None)),
            ("dummy.blow.first".to_string(), vec!["6".to_string()])
        );
        assert_eq!(
            args(blow_report(6, Some(Blow::Light), 2, Some((580, 500)))),
            (
                "dummy.blow.chained".to_string(),
                vec!["6".to_string(), "80".to_string()]
            )
        );
        assert_eq!(
            args(blow_report(9, Some(Blow::Finisher), 0, None)).0,
            "dummy.blow.finisher"
        );
        // struck 900 ms after a 500 ms recharge: 150 ms late for the window, the chain lost
        assert_eq!(
            args(blow_report(6, Some(Blow::Light), 1, Some((900, 500)))),
            (
                "dummy.blow.late".to_string(),
                vec!["6".to_string(), "150".to_string()]
            )
        );
        // long after: a new practice, no word of lateness
        assert_eq!(
            args(blow_report(6, Some(Blow::Light), 1, Some((5000, 500)))).0,
            "dummy.blow.first"
        );
        // the classic rule and the other blows: the damage alone
        assert_eq!(args(blow_report(4, None, 0, None)).0, "dummy.blow");
        assert_eq!(
            args(blow_report(8, Some(Blow::Lunge), 0, None)).0,
            "dummy.blow"
        );
    }

    #[test]
    fn a_blow_of_the_dummy_tells_how_the_guard_went() {
        let key = |text: LangText| text.key;
        assert_eq!(key(guard_report(0, None)), "dummy.guard.none");
        assert_eq!(key(guard_report(400, None)), "dummy.guard.side");
        let perfect = guard_report(120, Some(Parry::Perfect { shield: false }));
        assert_eq!(
            (perfect.key.as_str(), perfect.args),
            ("dummy.guard.perfect", vec!["120".to_string()])
        );
        assert_eq!(
            key(guard_report(450, Some(Parry::Blocked))),
            "dummy.guard.early"
        );
        assert_eq!(
            key(guard_report(450, Some(Parry::Broken))),
            "dummy.guard.broken"
        );
    }

    fn dummy() -> ServerMob {
        let mut mob = ServerMob::new(MobKind::TrainingDummy, Vec3::new(0.5, 65.0, 0.5));
        mob.on_ground = true;
        mob
    }

    #[test]
    fn a_sparring_dummy_winds_up_then_strikes_and_a_guard_just_raised_parries_it() {
        let mut mob = dummy();
        toggle(&mut mob);
        assert!(spars(&mob));
        let mut player = Player::new(
            7,
            "ann".into(),
            Vec3::new(2.5, 65.9, 0.5),
            Transform::default().looking_to(Vec3::NEG_X, Vec3::Y),
        );
        player.combat = shared::world::CombatStyle::Crossed;
        let mut players = HashMap::default();
        players.insert(7, player);
        let mut reports = Vec::new();
        // the wind-up shows WINDUP_TICKS before the blow
        mob.attack_wait = WINDUP_TICKS;
        step(&mut mob, &mut players, &mut reports);
        assert_eq!(mob.action, MobAction::Attack);
        assert!(reports.is_empty());
        // no guard: the blow lands
        mob.attack_wait = 0;
        step(&mut mob, &mut players, &mut reports);
        assert_eq!(players[&7].health, 20 - DAMAGE);
        assert_eq!(mob.attack_wait, SPAR_TICKS);
        assert_eq!(
            reports.pop().map(|(id, text)| (id, text.key)),
            Some((7, "dummy.guard.none".to_string()))
        );
        // a guard raised 100 ms before: a perfect parry, the dummy staggers, and half the blow
        let player = players.get_mut(&7).unwrap();
        player.fencing.guard_ms = 100;
        player.health = 20;
        player.invulnerable_ticks = 0;
        mob.attack_wait = 0;
        step(&mut mob, &mut players, &mut reports);
        let taken = 20 - players[&7].health;
        assert!(taken > 0 && taken < DAMAGE, "{taken}");
        assert_eq!(
            mob.attack_wait,
            SPAR_TICKS + super::super::hostile::PARRIED_STAGGER_TICKS
        );
        assert_eq!(
            reports.pop().map(|(_, text)| text.key),
            Some("dummy.guard.perfect".to_string())
        );
        // its swing over, it stands idle again
        for _ in 0..WINDUP_TICKS + 8 {
            step(&mut mob, &mut players, &mut reports);
        }
        assert_eq!(mob.action, MobAction::Idle);
    }

    #[test]
    fn a_dummy_heals_at_once_stands_still_and_waits_for_someone_to_spar_with() {
        let mut mob = dummy();
        mob.damage = 15;
        mob.velocity = Vec3::new(3.0, 1.0, 0.0);
        let mut players = HashMap::default();
        let mut reports = Vec::new();
        step(&mut mob, &mut players, &mut reports);
        assert_eq!(mob.damage, 0);
        assert_eq!((mob.velocity.x, mob.velocity.z), (0.0, 0.0));
        toggle(&mut mob);
        mob.attack_wait = WINDUP_TICKS;
        step(&mut mob, &mut players, &mut reports);
        assert_eq!(mob.attack_wait, WINDUP_TICKS + 1, "nobody near: it waits");
        assert_ne!(mob.action, MobAction::Attack);
        toggle(&mut mob);
        assert!(!spars(&mob));
    }
}
