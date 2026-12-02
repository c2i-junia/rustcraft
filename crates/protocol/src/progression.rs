//! The Braise level of an account of the official network, from its experience (XP): the hub
//! counts the experience of each round (`hub/src/network/progression.rs`), and the game shows
//! the level it makes, with how far the next one is.
//!
//! The curve is gentle, for a small group of friends: the second level takes 100 XP, about two
//! rounds, and each one after takes 25 more, up to [`MAX_STEP`] from the level
//! [`STEADY_LEVEL`] on: the tenth is about 35 rounds in, the twentieth about 120.

/// The experience from the first level to the second.
pub const FIRST_STEP: u64 = 100;
/// How much more each level takes than the one before.
pub const STEP_GROWTH: u64 = 25;
/// The most a level takes, from [`STEADY_LEVEL`] on.
pub const MAX_STEP: u64 = 500;
/// The first level whose step is [`MAX_STEP`].
pub const STEADY_LEVEL: u32 = 17;

/// The experience from `level` to the next one.
pub fn step(level: u32) -> u64 {
    let level = u64::from(level.max(1));
    (FIRST_STEP + STEP_GROWTH * (level - 1)).min(MAX_STEP)
}

/// The experience, all of it, at which `level` begins: 0 for the first.
pub fn level_start(level: u32) -> u64 {
    let below = u64::from(level.clamp(1, STEADY_LEVEL)) - 1;
    let growing = FIRST_STEP * below + STEP_GROWTH * below * below.saturating_sub(1) / 2;
    growing + MAX_STEP * u64::from(level.saturating_sub(STEADY_LEVEL))
}

/// The level of `xp`, from 1.
pub fn level_of(xp: u64) -> u32 {
    let steady = level_start(STEADY_LEVEL);
    if xp >= steady {
        let above = (xp - steady) / MAX_STEP;
        return STEADY_LEVEL.saturating_add(u32::try_from(above).unwrap_or(u32::MAX));
    }
    let mut level = 1;
    while level_start(level + 1) <= xp {
        level += 1;
    }
    level
}

/// Where `xp` stands: its level, the experience it has into it, and what the level takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelProgress {
    pub level: u32,
    pub into: u64,
    pub step: u64,
}

impl LevelProgress {
    pub fn of(xp: u64) -> Self {
        let level = level_of(xp);
        Self {
            level,
            into: xp - level_start(level),
            step: step(level),
        }
    }

    /// How full the bar of the level is, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        (self.into as f32 / self.step.max(1) as f32).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_take_100_xp_then_25_more_each_up_to_500() {
        assert_eq!(step(1), 100);
        assert_eq!(step(2), 125);
        assert_eq!(step(16), 475);
        assert_eq!(step(STEADY_LEVEL), 500);
        assert_eq!(step(80), 500);
        assert_eq!(level_start(1), 0);
        assert_eq!(level_start(2), 100);
        assert_eq!(level_start(3), 225);
        assert_eq!(level_start(10), 1800);
        assert_eq!(level_start(18), level_start(17) + 500);
    }

    #[test]
    fn a_level_begins_where_the_one_before_ends() {
        for level in 1..60 {
            assert_eq!(level_start(level + 1), level_start(level) + step(level));
            assert_eq!(level_of(level_start(level)), level, "{level}");
            assert_eq!(level_of(level_start(level + 1) - 1), level, "{level}");
        }
        assert!(level_of(u64::MAX) > 1000);
    }

    #[test]
    fn the_bar_shows_how_far_the_next_level_is() {
        let progress = LevelProgress::of(150);
        assert_eq!(
            progress,
            LevelProgress {
                level: 2,
                into: 50,
                step: 125
            }
        );
        assert!((progress.fraction() - 0.4).abs() < 1e-6);
        assert_eq!(LevelProgress::of(0).fraction(), 0.0);
    }
}
