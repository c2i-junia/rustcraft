//! The shield: raised while the right button is held, it parries the blows and the shots that
//! come from the front of the player, and wears by what it stops. It is held in a hand: the main
//! one (the selected hotbar slot), or the off hand while the main one holds a melee weapon or
//! nothing. One left in the rest of the hotbar does nothing. An axe's blow (`WeaponClass::breaks_shields`) or a Roller's charge knocks
//! it down for `DISABLED_MS`.
//!
//! The raise is part of the movement the client predicts and replays
//! (`MovementState::shield_ms`), as it slows the player and the others see it.
//!
//! Under crossing blades (`CombatStyle::Crossed`) the shield is up at once and no blow knocks it
//! down: it guards as the guard of a melee weapon does (`fencing`), taking half the posture, and
//! a perfect parry with it sends an arrow back. It stops the blows whole, where the guard of a
//! weapon only halves their damage (`fencing::guarded_damage`).

use bevy::math::Vec3;

use super::blocks::held_item;
use super::fencing;
use super::game_mode::DamageSource;
use super::inventory::OFFHAND_SLOT;
use super::melee::WeaponClass;
use super::movement::MAX_FRAME_DELTA_MS;
use super::Player;
use crate::{
    messages::{NetworkAction, PlayerFrameInput},
    world::{CombatStyle, ItemId},
    HOTBAR_SLOTS,
};

/// How long the shield takes to be raised, in ms: a parry is no reflex.
pub const RAISE_MS: u32 = 250;
/// The speed of the player against its walk while it raises its shield.
pub const RAISED_SPEED_MULTIPLIER: f32 = 0.5;
/// How long a shield knocked down stays down, in ms of input.
pub const DISABLED_MS: u32 = 5000;
/// What the shield wears out at, in points of damage stopped.
pub const SHIELD_DURABILITY: u32 = 336;
/// The cosine of the widest angle from the look of the player a parried hit comes from.
const FRONT_COS: f32 = 0.0;

/// What a raised shield, or a guard under crossing blades, made of a hit. A shield stops the
/// damage of each; the guard of a weapon lets half of it through (`fencing::guarded_damage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parry {
    /// It met it.
    Blocked,
    /// It met it, but was knocked down for `DISABLED_MS`.
    KnockedDown,
    /// Raised just before (`fencing::PERFECT_MS`), it lost no posture, with a `shield` or the
    /// guard of a weapon, which staggers the striker.
    Perfect { shield: bool },
    /// It met it, but the posture is spent and the guard broke (`Fencing::drain`).
    Broken,
}

/// What hits a guard: a blow of `source` that drains `posture` from it, or a shot, which a shield
/// only stops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Blow {
        posture: f32,
        source: DamageSource,
    },
    /// The shockwave of a plunge (`fencing::Blow::Plunge`): a blow no guard parries perfectly.
    Shockwave {
        posture: f32,
        source: DamageSource,
    },
    Shot,
}

/// The slot of the shield `player` raises with the hotbar slot `selected`: that slot if it holds a
/// shield, else the off hand (`OFFHAND_SLOT`) if it holds one, while the main hand holds a melee
/// weapon or nothing.
pub fn shield_slot(player: &Player, selected: u32) -> Option<u32> {
    let holds = |slot: u32| {
        player
            .inventory
            .inner
            .get(&slot)
            .is_some_and(|stack| stack.item_id == ItemId::Shield)
    };
    if selected < HOTBAR_SLOTS && holds(selected) {
        return Some(selected);
    }
    let in_hand = player
        .inventory
        .inner
        .get(&selected)
        .map(|stack| stack.item_id);
    let free_hand = WeaponClass::of(in_hand).melee() || in_hand.is_none();
    (free_hand && holds(OFFHAND_SLOT)).then_some(OFFHAND_SLOT)
}

/// Raises the shield while the right button is down, and lowers it otherwise: part of the
/// movement, which a client replays. A press a block took (`Player::place_wait_ms`) raises
/// nothing, nor one while the bow is drawn or the shield knocked down, which counts down here,
/// nor, under crossing blades, while stunned or hooked aside by an axe (`Fencing::hooked`).
pub fn raise_shield(player: &mut Player, action: &PlayerFrameInput) {
    let delta = action.delta_ms.min(MAX_FRAME_DELTA_MS) as u32;
    player.shield_disabled_ms = player.shield_disabled_ms.saturating_sub(delta);
    let raised_ms = player.shield_ms;
    let raises = action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::LowerBow)
        && player.bow_draw_ms == 0
        && player.shield_disabled_ms == 0
        && !(player.combat == CombatStyle::Crossed
            && (player.fencing.stunned() || player.fencing.hooked()))
        && player.riding.is_none()
        && (raised_ms > 0 || player.place_wait_ms == 0)
        && shield_slot(player, action.hotbar_slot).is_some()
        // A held item with a use of its own keeps the button
        && !held_item(player, action).is_some_and(|item| item.food_value().is_some());
    player.shield_ms = if raises {
        (raised_ms + delta).min(RAISE_MS)
    } else {
        0
    };
}

/// Whether the shield of `player` is up, and parries: under crossing blades, at once.
pub fn is_raised(player: &Player) -> bool {
    match player.combat {
        CombatStyle::Classic => player.shield_ms >= RAISE_MS,
        CombatStyle::Crossed => player.shield_ms > 0,
    }
}

/// Whether a hit from `from` comes from the front of a player at `at` looking along `look`, on
/// the horizontal plane. One from right above or below is not.
pub fn in_front(look: Vec3, at: Vec3, from: Vec3) -> bool {
    let toward = (from - at).with_y(0.0).normalize_or_zero();
    let look = look.with_y(0.0).normalize_or_zero();
    toward != Vec3::ZERO && look.dot(toward) > FRONT_COS
}

impl Player {
    /// The raised shield of the player meets a blow of `source`, of `damage` points, coming from
    /// `from`: it parries it if it comes from the front, and wears by it; one that `knocks_down`
    /// also knocks it down. Returns `None` when the blow is not parried, and is to land. Under
    /// crossing blades it is a creature's blow on the guard (`Player::guard`, which takes from
    /// the health what the guard of a weapon lets through), a heavy one when it `knocks_down`.
    pub fn parry(
        &mut self,
        from: Vec3,
        damage: u32,
        source: DamageSource,
        knocks_down: bool,
    ) -> Option<Parry> {
        if self.combat == CombatStyle::Crossed {
            let posture = if knocks_down {
                fencing::HEAVY_CREATURE_POSTURE
            } else {
                fencing::CREATURE_POSTURE
            };
            return self.guard(from, damage, Hit::Blow { posture, source });
        }
        self.parry_classic(from, damage, knocks_down)
    }

    /// `parry` under the classic rules: the shield alone, for a blow as for a shot.
    fn parry_classic(&mut self, from: Vec3, damage: u32, knocks_down: bool) -> Option<Parry> {
        if self.is_dead() || !is_raised(self) {
            return None;
        }
        let look = self.camera_transform.forward().as_vec3();
        if !in_front(look, self.position, from) {
            return None;
        }
        let slot = shield_slot(self, self.hotbar_slot)?;
        self.wear_tool(slot, damage.max(1));
        self.parries = self.parries.wrapping_add(1);
        if knocks_down {
            self.shield_ms = 0;
            self.shield_disabled_ms = DISABLED_MS;
            return Some(Parry::KnockedDown);
        }
        Some(Parry::Blocked)
    }

    /// A shot coming from `from` meets the raised shield of the player (`parry`); under crossing
    /// blades a perfect parry sends it back (`Parry::Perfect`).
    pub fn parry_shot(&mut self, from: Vec3, damage: u32) -> Option<Parry> {
        match self.combat {
            CombatStyle::Classic => self.parry_classic(from, damage, false),
            CombatStyle::Crossed => self.guard(from, damage, Hit::Shot),
        }
    }

    /// Under crossing blades, the guard of the player meets `hit` of `damage` points coming
    /// from `from`: its shield, up, or else the guard of its weapon (`Fencing::guard_ms`), which
    /// stops no shot. From the front only. A shield stops the damage and wears by it; the guard
    /// of a weapon lets half of it through, taken here from the health
    /// (`fencing::guarded_damage`), which may kill. Raised just before (`fencing::is_perfect`)
    /// the guard loses nothing more; else a blow drains the posture, half of it from a shield,
    /// and may break the guard (`Fencing::drain`). Returns `None` when the hit meets no guard,
    /// and is to land.
    pub fn guard(&mut self, from: Vec3, damage: u32, hit: Hit) -> Option<Parry> {
        if self.is_dead() {
            return None;
        }
        let shield = is_raised(self)
            .then(|| shield_slot(self, self.hotbar_slot))
            .flatten();
        let raised_ms = match shield {
            Some(_) => self.shield_ms,
            None if hit == Hit::Shot => return None,
            None => u32::from(self.fencing.guard_ms),
        };
        let look = self.camera_transform.forward().as_vec3();
        if raised_ms == 0 || !in_front(look, self.position, from) {
            return None;
        }
        match (shield, hit) {
            (Some(slot), _) => {
                self.wear_tool(slot, damage.max(1));
            }
            (None, Hit::Blow { source, .. } | Hit::Shockwave { source, .. }) => {
                self.hurt_crossed(fencing::guarded_damage(damage), source);
            }
            (None, Hit::Shot) => {}
        }
        self.parries = self.parries.wrapping_add(1);
        if fencing::is_perfect(raised_ms) && !matches!(hit, Hit::Shockwave { .. }) {
            return Some(Parry::Perfect {
                shield: shield.is_some(),
            });
        }
        let (Hit::Blow { posture, .. } | Hit::Shockwave { posture, .. }) = hit else {
            return Some(Parry::Blocked);
        };
        let posture = if shield.is_some() {
            posture * fencing::SHIELD_POSTURE
        } else {
            posture
        };
        if self.fencing.drain(posture) {
            self.shield_ms = 0;
            return Some(Parry::Broken);
        }
        Some(Parry::Blocked)
    }

    /// `hurt` under crossing blades: a blow of a player neither waits for the moment untouchable
    /// a creature or a fall gave nor gives one, its hitstun stands for it.
    pub fn hurt_crossed(&mut self, damage: u32, source: DamageSource) -> bool {
        if !matches!(source, DamageSource::Player(_)) {
            return self.hurt(damage, source);
        }
        let untouchable = std::mem::take(&mut self.invulnerable_ticks);
        let hurt = self.hurt(damage, source);
        self.invulnerable_ticks = untouchable;
        hurt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{ItemStack, ItemType};
    use bevy::prelude::Transform;

    const FOE: DamageSource = DamageSource::Player(2);

    /// A player holding `items`, under the classic rules, which these tests pin.
    fn guard(items: &[(u32, ItemId)]) -> Player {
        let mut player = Player::new(1, "guard".into(), Vec3::ZERO, Transform::default());
        player.combat = CombatStyle::Classic;
        // Looking along -Z
        player.camera_transform = Transform::default().looking_to(Vec3::NEG_Z, Vec3::Y);
        for &(slot, item_id) in items {
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(slot, stack);
        }
        player
    }

    fn hold_right(player: &mut Player, slot: u32, ms: u64) {
        let mut input = PlayerFrameInput {
            delta_ms: 50,
            hotbar_slot: slot,
            ..Default::default()
        };
        input.inputs.insert(NetworkAction::RightClick);
        for _ in 0..ms / 50 {
            raise_shield(player, &input);
        }
        player.hotbar_slot = slot;
    }

    #[test]
    fn a_raised_shield_parries_from_the_front_only_and_wears() {
        let mut player = guard(&[(0, ItemId::Shield)]);
        hold_right(&mut player, 0, 100);
        assert!(!is_raised(&player), "not yet up");
        assert_eq!(player.parry(Vec3::new(0.0, 0.0, -3.0), 4, FOE, false), None);
        hold_right(&mut player, 0, 300);
        assert!(is_raised(&player));
        assert_eq!(
            player.parry(Vec3::new(1.0, 1.0, -3.0), 4, FOE, false),
            Some(Parry::Blocked)
        );
        assert_eq!(
            player.inventory.inner[&0].item_type,
            ItemType::Tool { wear: 4 }
        );
        assert_eq!(
            player.parry(Vec3::new(0.0, 0.0, 3.0), 4, FOE, false),
            None,
            "behind"
        );
        assert_eq!(
            player.parry(Vec3::new(3.0, 0.0, 0.1), 4, FOE, false),
            None,
            "beside"
        );
        assert_eq!(player.parries, 1);
    }

    #[test]
    fn a_shield_left_in_the_hotbar_is_never_raised() {
        let mut player = guard(&[(0, ItemId::IronSword), (5, ItemId::Shield)]);
        for (slot, what) in [(0, "beside a sword"), (2, "beside an empty hand")] {
            assert_eq!(shield_slot(&player, slot), None, "{what}");
            hold_right(&mut player, slot, 300);
            assert!(!is_raised(&player), "{what}");
        }
        hold_right(&mut player, 5, 300);
        assert!(is_raised(&player), "in the main hand");
    }

    #[test]
    fn a_shield_in_the_off_hand_is_raised_beside_a_sword_but_not_beside_a_bow() {
        let mut player = guard(&[
            (0, ItemId::IronSword),
            (1, ItemId::Bow),
            (OFFHAND_SLOT, ItemId::Shield),
        ]);
        assert_eq!(shield_slot(&player, 0), Some(OFFHAND_SLOT));
        assert_eq!(shield_slot(&player, 1), None, "the bow takes both hands");
        assert_eq!(shield_slot(&player, 2), Some(OFFHAND_SLOT), "an empty hand");
        hold_right(&mut player, 0, 300);
        assert!(is_raised(&player));
    }

    #[test]
    fn an_axe_knocks_the_shield_down_for_a_while() {
        let mut player = guard(&[(0, ItemId::Shield)]);
        hold_right(&mut player, 0, 300);
        let from = Vec3::new(0.0, 0.0, -2.0);
        assert_eq!(player.parry(from, 6, FOE, true), Some(Parry::KnockedDown));
        assert!(!is_raised(&player));
        hold_right(&mut player, 0, 1000);
        assert!(!is_raised(&player), "still down");
        hold_right(&mut player, 0, DISABLED_MS as u64);
        assert!(is_raised(&player));
    }

    /// A shield raised by `ms` of the right button under crossing blades, toward -Z.
    fn crossed(items: &[(u32, ItemId)]) -> Player {
        let mut player = guard(items);
        player.combat = CombatStyle::Crossed;
        player
    }

    #[test]
    fn under_crossing_blades_the_shield_is_up_at_once_and_its_perfect_parry_stops_all() {
        let ahead = Vec3::new(0.0, 0.0, -2.0);
        let mut player = crossed(&[(0, ItemId::Shield)]);
        hold_right(&mut player, 0, 50);
        assert!(is_raised(&player));
        let blow = Hit::Blow {
            posture: 30.0,
            source: FOE,
        };
        assert_eq!(
            player.guard(ahead, 4, blow),
            Some(Parry::Perfect { shield: true })
        );
        assert_eq!(player.fencing.posture, fencing::MAX_POSTURE);
        // Up 200 ms: a plain block, which takes half the posture
        hold_right(&mut player, 0, 150);
        assert_eq!(player.guard(ahead, 4, blow), Some(Parry::Blocked));
        assert_eq!(player.fencing.posture, fencing::MAX_POSTURE - 15.0);
        // An axe's blow knocks nothing down: the shield stays up
        assert_eq!(player.parry(ahead, 4, FOE, true), Some(Parry::Blocked));
        assert!(is_raised(&player));
        assert_eq!(
            player.guard(Vec3::new(0.0, 0.0, 2.0), 4, blow),
            None,
            "behind"
        );
        // A shot raised against just before
        player.shield_ms = 0;
        hold_right(&mut player, 0, 50);
        assert_eq!(
            player.parry_shot(ahead, 4),
            Some(Parry::Perfect { shield: true })
        );
    }

    #[test]
    fn under_crossing_blades_a_spent_posture_breaks_the_shield_guard() {
        let ahead = Vec3::new(0.0, 0.0, -2.0);
        let mut player = crossed(&[(0, ItemId::Shield)]);
        hold_right(&mut player, 0, 300);
        player.fencing.posture = 10.0;
        let blow = Hit::Blow {
            posture: 30.0,
            source: FOE,
        };
        assert_eq!(player.guard(ahead, 4, blow), Some(Parry::Broken));
        assert!(!is_raised(&player));
        assert!(player.fencing.stunned());
        assert_eq!(player.fencing.posture, fencing::BROKEN_POSTURE);
        // Staggered, it cannot raise it again
        hold_right(&mut player, 0, 300);
        assert!(!is_raised(&player));
    }

    #[test]
    fn the_guard_of_a_sword_halves_the_damage_of_a_blow_where_a_shield_stops_it() {
        let ahead = Vec3::new(0.0, 0.0, -2.0);
        // raised just before, long before, and about to break
        for (raised_ms, posture) in [(50, 100.0), (400, 100.0), (400, 1.0)] {
            for source in [FOE, DamageSource::Mob(crate::world::MobKind::Drowner)] {
                let blow = Hit::Blow {
                    posture: 18.0,
                    source,
                };
                let mut sword = crossed(&[(0, ItemId::IronSword)]);
                sword.fencing.guard_ms = raised_ms;
                sword.fencing.posture = posture;
                let full = sword.health;
                assert!(sword.guard(ahead, 6, blow).is_some());
                assert_eq!(full - sword.health, 3, "{raised_ms} ms, {source:?}");
                let mut shield = crossed(&[(0, ItemId::Shield)]);
                shield.shield_ms = u32::from(raised_ms);
                shield.fencing.posture = posture;
                assert!(shield.guard(ahead, 6, blow).is_some());
                assert_eq!(shield.health, full, "{raised_ms} ms, {source:?}");
            }
        }
        // the guard saves no one from a blow whose half is enough to kill
        let mut player = crossed(&[(0, ItemId::IronSword)]);
        player.fencing.guard_ms = 50;
        player.health = 2;
        let blow = Hit::Blow {
            posture: 18.0,
            source: FOE,
        };
        player.guard(ahead, 6, blow);
        assert!(player.is_dead());
    }

    #[test]
    fn the_guard_of_a_sword_meets_blows_but_not_shots() {
        let ahead = Vec3::new(0.0, 0.0, -2.0);
        let mut player = crossed(&[(0, ItemId::IronSword)]);
        player.fencing.guard_ms = 100;
        assert_eq!(player.parry_shot(ahead, 4), None);
        let blow = Hit::Blow {
            posture: 18.0,
            source: FOE,
        };
        assert_eq!(
            player.guard(ahead, 4, blow),
            Some(Parry::Perfect { shield: false })
        );
        player.fencing.guard_ms = 400;
        assert_eq!(player.guard(ahead, 4, blow), Some(Parry::Blocked));
        assert_eq!(player.fencing.posture, fencing::MAX_POSTURE - 18.0);
        player.fencing.guard_ms = 0;
        assert_eq!(player.guard(ahead, 4, blow), None, "lowered");
    }

    #[test]
    fn no_guard_parries_the_shockwave_of_a_plunge_perfectly() {
        let ahead = Vec3::new(0.0, 0.0, -2.0);
        let wave = Hit::Shockwave {
            posture: 40.0,
            source: FOE,
        };
        let mut player = crossed(&[(0, ItemId::IronSword)]);
        player.fencing.guard_ms = 50;
        assert_eq!(player.guard(ahead, 7, wave), Some(Parry::Blocked));
        assert_eq!(player.fencing.posture, fencing::MAX_POSTURE - 40.0);
        let mut player = crossed(&[(0, ItemId::Shield)]);
        hold_right(&mut player, 0, 50);
        assert_eq!(player.guard(ahead, 7, wave), Some(Parry::Blocked));
        assert_eq!(player.fencing.posture, fencing::MAX_POSTURE - 20.0);
    }
}
