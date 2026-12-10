//! The Stone Behemoth: a walker on four feet that trots in short walks and grazes between them.
//! Its numbers, at its native size (12 blocks: `mobs.ron`), are a first guess for the play test.

use bevy::math::Vec2;

use super::Walker;

/// Its feet, beside and before its centre, and how it wanders.
pub(super) const WALKER: Walker = Walker {
    // a trot: the diagonal pairs land together, one pair at each half of its stride
    landings: [
        &[Vec2::new(2.6, 5.0), Vec2::new(-2.6, -5.0)],
        &[Vec2::new(-2.6, 5.0), Vec2::new(2.6, -5.0)],
    ],
    foot: 1.5,
    knee: 4.0,
    goal: 20.0..=80.0,
    // it grazes, idle, a long while
    pause_ticks: 100..=400,
    roar_chance: 0.1,
};
