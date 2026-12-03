//! The seasons of the official network: six weeks of UTC each, from a Monday the hub is told
//! (`network.toml`). A season has a free track of [`TIERS`] tiers, climbed with the experience
//! earned in it (the same as the Braise level's, nothing to buy): each tier gives
//! [`TIER_SHARDS`] shards, and every [`REWARD_EVERY`]th tier a cosmetic of the Workshop too,
//! earned (`crate::cosmetics::Unlock::Season`). The hub counts it
//! (`hub/src/network/seasons.rs`), and the game shows the tier with how far the next one is.
//!
//! A tier takes [`TIER_XP`]: the whole track is about 6000 experience, some 18 evenings of a pair
//! that plays a handful of rounds and a challenge or two, three evenings a week, before the
//! doubled experience of the featured mode.

use crate::cosmetics::{Cosmetic, Unlock, COSMETICS};

/// The weeks of a season.
pub const WEEKS: u32 = 6;
/// The tiers of the track of a season.
pub const TIERS: u32 = 30;
/// The experience from a tier to the next.
pub const TIER_XP: u64 = 200;
/// The shards each tier gives.
pub const TIER_SHARDS: u32 = 10;
/// Every this many tiers, a cosmetic.
pub const REWARD_EVERY: u32 = 5;

/// The tier the experience `xp` of a season reaches, from 0 (none yet) to [`TIERS`].
pub fn tier_of(xp: u64) -> u32 {
    u32::try_from(xp / TIER_XP).unwrap_or(u32::MAX).min(TIERS)
}

/// The shards of the tiers passed from the experience `before` to `after`.
pub fn shards_between(before: u64, after: u64) -> u32 {
    tier_of(after).saturating_sub(tier_of(before)) * TIER_SHARDS
}

/// The cosmetic the tier `tier` of the season `season` gives, if it gives one.
pub fn cosmetic_of_tier(season: u32, tier: u32) -> Option<&'static Cosmetic> {
    COSMETICS
        .iter()
        .find(|cosmetic| cosmetic.unlock == Unlock::Season { season, tier })
}

/// Where the experience of a season stands: its tier, the experience it has into the next one,
/// and what a tier takes. At the last tier, the track is done and its bar full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierProgress {
    pub tier: u32,
    pub into: u64,
    pub step: u64,
}

impl TierProgress {
    pub fn of(xp: u64) -> Self {
        let tier = tier_of(xp);
        Self {
            tier,
            into: if tier >= TIERS {
                TIER_XP
            } else {
                xp - u64::from(tier) * TIER_XP
            },
            step: TIER_XP,
        }
    }

    /// How full the bar of the tier is, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        (self.into as f32 / self.step.max(1) as f32).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_track_has_thirty_tiers_of_200_experience() {
        assert_eq!(tier_of(0), 0);
        assert_eq!(tier_of(199), 0);
        assert_eq!(tier_of(200), 1);
        assert_eq!(tier_of(5_999), 29);
        assert_eq!(tier_of(6_000), TIERS);
        assert_eq!(tier_of(u64::MAX), TIERS, "the track ends at its last tier");
        assert_eq!(
            TierProgress::of(450),
            TierProgress {
                tier: 2,
                into: 50,
                step: 200
            }
        );
        assert!((TierProgress::of(450).fraction() - 0.25).abs() < 1e-6);
        assert_eq!(TierProgress::of(9_000).fraction(), 1.0);
    }

    #[test]
    fn each_tier_passed_gives_its_shards_once() {
        assert_eq!(shards_between(0, 199), 0);
        assert_eq!(shards_between(150, 450), 2 * TIER_SHARDS);
        assert_eq!(shards_between(5_900, 20_000), TIER_SHARDS);
        assert_eq!(shards_between(6_000, 20_000), 0);
    }

    #[test]
    fn every_fifth_tier_of_season_one_gives_a_cosmetic_and_no_other() {
        for tier in 1..=TIERS {
            assert_eq!(
                cosmetic_of_tier(1, tier).is_some(),
                tier % REWARD_EVERY == 0,
                "tier {tier}"
            );
        }
        assert!(cosmetic_of_tier(2, 5).is_none());
        // a cosmetic of a season names a tier of its track
        for cosmetic in COSMETICS {
            if let Unlock::Season { season, tier } = cosmetic.unlock {
                assert!(
                    season >= 1 && (1..=TIERS).contains(&tier),
                    "{}",
                    cosmetic.id
                );
            }
        }
    }
}
