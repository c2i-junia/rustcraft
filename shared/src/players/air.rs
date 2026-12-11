//! The air of a player: it runs out while the eyes are in a liquid, and then the player drowns,
//! or where there is no air to breathe (the void over the vault, `docs/rfcs/space-living.md`),
//! and then it suffocates. A whole space suit worn (`Inventory::wears_space_suit`) carries a
//! bottle of air (`Player::bottle`), which it breathes from in the void and which fills back
//! where the air can be breathed.

use super::constants::{EYE_HEIGHT, SLIDE_BODY_SCALE, SNEAK_BODY_SCALE};
use super::game_mode::DamageSource;
use super::Player;
use bevy::math::Vec3;

/// The air of a player who breathes, in ticks: 15 s, 10 bubbles of 30.
pub const MAX_AIR: u16 = 300;
/// The air a player gets back each tick it breathes.
pub const AIR_REFILL: u16 = 6;
/// The damage a player with no air left takes every `DROWNING_INTERVAL` ticks.
pub const DROWNING_DAMAGE: u32 = 2;
/// The ticks between two hits of a player with no air left.
pub const DROWNING_INTERVAL: u16 = 20;
/// The bubbles of a full air.
pub const BUBBLES: u16 = 10;
/// The ticks of air of a full bottle of the space suit: five minutes.
pub const MAX_BOTTLE: u32 = 5 * 60 * 20;
/// The ticks of air a bottle gets back each tick its wearer breathes: full in about 10 s.
pub const BOTTLE_REFILL: u32 = MAX_BOTTLE / 200;
/// Under this share of a full bottle, its gauge warns.
pub const LOW_BOTTLE: f32 = 0.25;

/// What the eyes of a player are in, for its breath (`Player::breathe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breath {
    /// Air it can breathe.
    Air,
    /// A liquid: it drowns.
    Liquid,
    /// No air it can breathe, the void's (`ChunkMap::breathable_air_at`), outside any
    /// pressurised room: it suffocates, but for the bottle of its suit.
    Vacuum,
}

/// What a bubble of the air row shows.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Bubble {
    Full,
    /// The last bubble, about to burst.
    Bursting,
    /// Gone: nothing is drawn.
    Empty,
}

/// The bubble `index` of the row for `air`, from the right. As in Minecraft, a bubble bursts
/// for the last 2 ticks of its 30 before it goes.
pub fn bubble(air: u16, index: u16) -> Bubble {
    let per_bubble = MAX_AIR / BUBBLES;
    let full = air.saturating_sub(2).div_ceil(per_bubble);
    let shown = air.div_ceil(per_bubble);
    if index < full {
        Bubble::Full
    } else if index < shown {
        Bubble::Bursting
    } else {
        Bubble::Empty
    }
}

pub(super) fn full_air() -> u16 {
    MAX_AIR
}

pub(super) fn full_bottle() -> u32 {
    MAX_BOTTLE
}

impl Player {
    /// Where the eyes of the player are, once its stance has settled: `EYE_HEIGHT` above the
    /// centre of its box along the up of its gravity, lower while it sneaks and lower still while
    /// it slides, as the camera of the client.
    pub fn eye_position(&self) -> Vec3 {
        let scale = if self.footwork.sliding {
            SLIDE_BODY_SCALE
        } else if self.is_sneaking {
            SNEAK_BODY_SCALE
        } else {
            1.0
        };
        // The body is squashed toward the feet, the eyes with it
        let body_centre = -self.height * (1.0 - scale) / 2.0;
        self.position
            + self
                .gravity
                .to_world(Vec3::Y * (body_centre + EYE_HEIGHT * scale))
    }

    /// Where the eyes of the player standing up are: `EYE_HEIGHT` above the centre of its box
    /// along the up of its gravity, whatever its stance.
    pub fn standing_eyes(&self) -> Vec3 {
        self.position + self.gravity.to_world(Vec3::Y * EYE_HEIGHT)
    }

    /// One tick of breathing, the eyes in `breath`. A survival player in a liquid, or in the
    /// vacuum without air left in the bottle of a whole suit, loses a tick of air, and with none
    /// left takes `DROWNING_DAMAGE` every `DROWNING_INTERVAL` ticks, as drowning or suffocation;
    /// in the vacuum with air in its bottle, it breathes from it, a tick a tick. Else, or in
    /// creative or under water breathing, the air comes back `AIR_REFILL` a tick, and the bottle
    /// of a suit worn `BOTTLE_REFILL`. A dead player does not breathe.
    pub fn breathe(&mut self, breath: Breath) {
        if self.is_dead() {
            return;
        }
        let water_breathing = self
            .effects
            .level(super::effects::EffectKind::WaterBreathing)
            > 0;
        let suited = self.inventory.wears_space_suit();
        let breathes = match breath {
            Breath::Air => true,
            Breath::Liquid => water_breathing,
            Breath::Vacuum => false,
        };
        if breathes || !self.game_mode.takes_damage() {
            self.air = (self.air + AIR_REFILL).min(MAX_AIR);
            self.drowning_ticks = 0;
            if breathes && suited {
                self.bottle = (self.bottle + BOTTLE_REFILL).min(MAX_BOTTLE);
            }
            return;
        }
        if breath == Breath::Vacuum && suited && self.bottle > 0 {
            self.bottle -= 1;
            self.air = (self.air + AIR_REFILL).min(MAX_AIR);
            self.drowning_ticks = 0;
            return;
        }
        if self.air > 0 {
            // Respiration loses a tick of air in 1 + its level: the drowning counter, at 0
            // whenever the air runs out, counts the ticks between
            let respiration = self
                .inventory
                .worn_level(crate::world::Enchantment::Respiration);
            self.drowning_ticks += 1;
            if u32::from(self.drowning_ticks) > respiration {
                self.drowning_ticks = 0;
                self.air -= 1;
            }
            return;
        }
        self.drowning_ticks += 1;
        if self.drowning_ticks >= DROWNING_INTERVAL {
            self.drowning_ticks = 0;
            let source = if breath == Breath::Vacuum {
                DamageSource::Suffocation
            } else {
                DamageSource::Drowning
            };
            self.hurt(DROWNING_DAMAGE, source);
        }
    }

    /// The share of a full bottle left, from 0 to 1.
    pub fn bottle_left(&self) -> f32 {
        self.bottle.min(MAX_BOTTLE) as f32 / MAX_BOTTLE as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::game_mode::{DeathCause, GameMode, MAX_HEALTH};
    use bevy::prelude::Transform;

    fn survivor() -> Player {
        Player::new(1, "diver".into(), Vec3::ZERO, Transform::default())
    }

    /// `ticks` of breathing, the damage timers counted down first as on the server.
    fn breathe(player: &mut Player, eyes_in_liquid: bool, ticks: u32) {
        let breath = if eyes_in_liquid {
            Breath::Liquid
        } else {
            Breath::Air
        };
        breathe_in(player, breath, ticks);
    }

    fn breathe_in(player: &mut Player, breath: Breath, ticks: u32) {
        for _ in 0..ticks {
            player.tick_damage_timers();
            player.breathe(breath);
        }
    }

    #[test]
    fn a_new_player_has_all_its_air() {
        assert_eq!(survivor().air, MAX_AIR);
    }

    #[test]
    fn eyes_in_a_liquid_lose_a_tick_of_air_each_tick() {
        let mut player = survivor();
        breathe(&mut player, true, 1);
        assert_eq!(player.air, MAX_AIR - 1);
        breathe(&mut player, true, 99);
        assert_eq!(player.air, MAX_AIR - 100);
        assert_eq!(player.health, MAX_HEALTH);
    }

    #[test]
    fn respiration_makes_the_air_last_a_time_longer_per_level() {
        use crate::players::armour::ArmourPiece;
        use crate::world::{Enchantment, ItemId, ItemStack};
        let mut player = survivor();
        let mut helmet = ItemStack {
            item_id: ItemId::IronHelmet,
            item_type: ItemId::IronHelmet.get_default_type(),
            nb: 1,
        };
        helmet = helmet.enchanted(Enchantment::Respiration).unwrap();
        helmet = helmet.enchanted(Enchantment::Respiration).unwrap();
        let slot = ArmourPiece::Helmet.slot();
        player.inventory.inner.insert(slot, helmet);
        breathe(&mut player, true, 300);
        assert_eq!(player.air, MAX_AIR - 100);
        // It runs out three times as late, then drowns as without
        breathe(&mut player, true, 3 * MAX_AIR as u32 - 300);
        assert_eq!(player.air, 0);
        assert_eq!(player.health, MAX_HEALTH);
        breathe(&mut player, true, DROWNING_INTERVAL as u32);
        assert_eq!(player.health, MAX_HEALTH - DROWNING_DAMAGE);
    }

    #[test]
    fn eyes_out_of_a_liquid_lose_no_air() {
        let mut player = survivor();
        breathe(&mut player, false, 50);
        assert_eq!(player.air, MAX_AIR);
    }

    #[test]
    fn the_air_comes_back_six_a_tick_up_to_the_full() {
        let mut player = survivor();
        player.air = 10;
        breathe(&mut player, false, 1);
        assert_eq!(player.air, 16);
        breathe(&mut player, false, 100);
        assert_eq!(player.air, MAX_AIR);
    }

    #[test]
    fn with_no_air_left_two_damage_every_twenty_ticks() {
        let mut player = survivor();
        breathe(&mut player, true, MAX_AIR as u32);
        assert_eq!(player.air, 0);
        assert_eq!(player.health, MAX_HEALTH);

        breathe(&mut player, true, DROWNING_INTERVAL as u32 - 1);
        assert_eq!(player.health, MAX_HEALTH, "a hit before its time");
        breathe(&mut player, true, 1);
        assert_eq!(player.health, MAX_HEALTH - DROWNING_DAMAGE);
        breathe(&mut player, true, DROWNING_INTERVAL as u32);
        assert_eq!(player.health, MAX_HEALTH - 2 * DROWNING_DAMAGE);
    }

    #[test]
    fn a_breath_starts_the_count_to_the_next_hit_again() {
        let mut player = survivor();
        player.air = 0;
        breathe(&mut player, true, DROWNING_INTERVAL as u32 - 1);
        breathe(&mut player, false, 1);
        player.air = 0;
        breathe(&mut player, true, DROWNING_INTERVAL as u32 - 1);
        assert_eq!(player.health, MAX_HEALTH);
    }

    #[test]
    fn a_player_who_drowns_dies_of_drowning() {
        let mut player = survivor();
        player.air = 0;
        player.health = DROWNING_DAMAGE;
        breathe(&mut player, true, DROWNING_INTERVAL as u32);
        assert!(player.is_dead());
        assert_eq!(player.death_cause, Some(DeathCause::Drowning));

        // The dead breathe no more
        breathe(&mut player, false, 10);
        assert_eq!(player.air, 0);
    }

    #[test]
    fn creative_never_loses_air() {
        let mut player = Player {
            game_mode: GameMode::Creative,
            ..survivor()
        };
        breathe(&mut player, true, 1000);
        assert_eq!(player.air, MAX_AIR);
        assert_eq!(player.health, MAX_HEALTH);
    }

    #[test]
    fn a_respawn_refills_the_air() {
        let mut player = survivor();
        player.air = 0;
        breathe(&mut player, true, 5);
        player.health = 0;
        player.respawn(Vec3::Y * 70.0);
        assert_eq!(player.air, MAX_AIR);
        assert_eq!(player.drowning_ticks, 0);
    }

    #[test]
    fn the_bubbles_go_from_the_right_and_each_bursts_before_it_goes() {
        let row = |air| (0..BUBBLES).map(|i| bubble(air, i)).collect::<Vec<_>>();
        assert!(row(MAX_AIR).iter().all(|&b| b == Bubble::Full));
        assert!(row(0).iter().all(|&b| b == Bubble::Empty));
        // 271 to 300 is the tenth bubble: it bursts for its last 2 ticks
        assert_eq!(row(MAX_AIR - 1)[9], Bubble::Full);
        assert_eq!(row(273)[9], Bubble::Full);
        assert_eq!(row(272)[9], Bubble::Bursting);
        assert_eq!(row(271)[9], Bubble::Bursting);
        assert_eq!(row(270)[9], Bubble::Empty);
        assert_eq!(row(270)[8], Bubble::Full);
        assert_eq!(&row(1)[..2], [Bubble::Bursting, Bubble::Empty]);
    }

    #[test]
    fn the_eyes_are_lower_while_sneaking() {
        let mut player = Player {
            position: Vec3::new(0.5, 65.0, 0.5),
            ..survivor()
        };
        assert_eq!(
            player.eye_position(),
            Vec3::new(0.5, 65.0 + EYE_HEIGHT, 0.5)
        );
        player.is_sneaking = true;
        let feet = player.position.y - player.height / 2.0;
        let eye = player.eye_position().y;
        assert!(eye < 65.0 + EYE_HEIGHT && eye > feet, "{eye}");
        // The squashed body keeps its feet: the eyes keep their height above them, scaled
        let standing = EYE_HEIGHT + player.height / 2.0;
        assert!((eye - feet - standing * SNEAK_BODY_SCALE).abs() < 1e-5);
    }

    #[test]
    fn the_eyes_are_along_the_up_of_the_gravity() {
        let mut player = Player {
            position: Vec3::new(0.5, 65.0, 0.5),
            gravity: crate::gravity::Gravity::East,
            ..survivor()
        };
        // Pulled east, the head is to the west of the centre
        let eyes = Vec3::new(0.5 - EYE_HEIGHT, 65.0, 0.5);
        assert_eq!(player.eye_position(), eyes);
        assert_eq!(player.standing_eyes(), eyes);
        player.is_sneaking = true;
        let eye = player.eye_position();
        assert!(eye.x > eyes.x && eye.x < 0.5, "{eye}");
        assert_eq!((eye.y, eye.z), (65.0, 0.5));
        assert_eq!(player.standing_eyes(), eyes, "whatever the stance");
    }

    /// A survivor wearing the pieces of the space suit `pieces`.
    fn suited(pieces: &[crate::world::ItemId]) -> Player {
        let mut player = survivor();
        for &item_id in pieces {
            let slot = item_id.worn_piece().unwrap().slot();
            let stack = crate::world::ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(slot, stack);
        }
        player
    }

    const SUIT: [crate::world::ItemId; 4] = [
        crate::world::ItemId::SpaceHelmet,
        crate::world::ItemId::SpaceSuit,
        crate::world::ItemId::SpaceTrousers,
        crate::world::ItemId::SpaceBoots,
    ];

    #[test]
    fn in_the_vacuum_a_player_runs_out_of_air_and_suffocates() {
        let mut player = survivor();
        breathe_in(&mut player, Breath::Vacuum, 1);
        assert!(player.air < MAX_AIR);
        breathe_in(&mut player, Breath::Vacuum, u32::from(MAX_AIR));
        assert_eq!(player.air, 0);
        player.health = DROWNING_DAMAGE;
        breathe_in(&mut player, Breath::Vacuum, u32::from(DROWNING_INTERVAL));
        assert!(player.is_dead());
        assert_eq!(player.death_cause, Some(DeathCause::Suffocated));
    }

    #[test]
    fn creative_never_runs_out_of_air_in_the_vacuum() {
        let mut player = Player {
            game_mode: GameMode::Creative,
            ..survivor()
        };
        breathe_in(&mut player, Breath::Vacuum, 3 * u32::from(MAX_AIR));
        assert_eq!(player.air, MAX_AIR);
        assert_eq!(player.health, MAX_HEALTH);
    }

    #[test]
    fn a_suited_player_keeps_its_air_while_the_bottle_lasts_and_runs_out_after() {
        let mut player = suited(&SUIT);
        assert!(player.inventory.wears_space_suit());
        let bottle = player.bottle;
        breathe_in(&mut player, Breath::Vacuum, bottle - 1);
        assert_eq!(player.air, MAX_AIR, "the bottle keeps the air full");
        assert!(player.bottle > 0 && player.bottle < bottle);
        breathe_in(&mut player, Breath::Vacuum, 1);
        assert_eq!(player.bottle, 0);
        breathe_in(&mut player, Breath::Vacuum, 1);
        assert!(player.air < MAX_AIR, "an empty bottle gives no air");
        breathe_in(&mut player, Breath::Vacuum, u32::from(MAX_AIR));
        assert_eq!(player.air, 0);
        assert_eq!(player.health, MAX_HEALTH);
    }

    #[test]
    fn the_bottle_fills_back_where_the_air_is_breathed_and_not_under_water() {
        let mut player = suited(&SUIT);
        player.bottle = 0;
        breathe_in(&mut player, Breath::Liquid, 20);
        assert_eq!(player.bottle, 0, "no air to fill it from under water");
        breathe_in(&mut player, Breath::Air, 1);
        assert!(player.bottle > 0);
        // full again in well under a minute
        breathe_in(&mut player, Breath::Air, 60 * 20);
        assert_eq!(player.bottle, MAX_BOTTLE);
        // nor does the bottle help under water: it drowns as without
        breathe_in(&mut player, Breath::Liquid, 10);
        assert!(player.air < MAX_AIR);
        assert_eq!(player.bottle, MAX_BOTTLE);
    }

    #[test]
    fn three_pieces_are_not_a_suit_and_keep_their_bottle_as_it_is() {
        for missing in 0..SUIT.len() {
            let pieces: Vec<_> = (0..SUIT.len())
                .filter(|&i| i != missing)
                .map(|i| SUIT[i])
                .collect();
            let mut player = suited(&pieces);
            assert!(!player.inventory.wears_space_suit(), "{pieces:?}");
            player.bottle = MAX_BOTTLE / 2;
            breathe_in(&mut player, Breath::Vacuum, 10);
            assert!(player.air < MAX_AIR, "{pieces:?}");
            assert_eq!(player.bottle, MAX_BOTTLE / 2, "{pieces:?}");
            breathe_in(&mut player, Breath::Air, 10);
            assert_eq!(player.bottle, MAX_BOTTLE / 2, "{pieces:?}");
        }
    }
}
