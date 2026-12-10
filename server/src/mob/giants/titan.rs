//! The Cairn Titan: a walker on two feet that roams far, stopping to look around. Its numbers,
//! at its native size (16 blocks: `mobs.ron`), are a first guess for the play test.

use bevy::math::Vec2;

use super::Walker;

/// Its feet, beside its centre, and how it wanders.
pub(super) const WALKER: Walker = Walker {
    // one foot then the other, a step (half its stride) apart
    landings: [&[Vec2::new(2.4, 0.0)], &[Vec2::new(-2.4, 0.0)]],
    foot: 1.4,
    knee: 6.0,
    goal: 80.0..=300.0,
    pause_ticks: 60..=240,
    roar_chance: 0.25,
};
