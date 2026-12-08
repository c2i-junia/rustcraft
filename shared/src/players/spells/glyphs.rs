//! The glyphs of the grimoire, and the ideal strokes the game draws them with. A wizard picks a
//! glyph on the ring of the staff (the client's `spells::ring`); no stroke is read.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

/// A glyph of the grimoire: each casts its own spell.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Glyph {
    /// ▲, a closed triangle: the firebolt, and the meteor when charged.
    Fire,
    /// ∩, an arch: the bulwark, columns of stone rising across the view.
    Wall,
    /// Z: the rime, which freezes water and creatures and raises spikes of ice.
    Frost,
    /// A stroke down: lightning on the spot.
    Storm,
    /// V: the shadow step, to the spot aimed at.
    Blink,
    /// ○, a circle: the bloom, which greens, heals and grows.
    Bloom,
    /// A stroke up: the updraft, a column of wind that lifts what stands in it.
    Lift,
    /// A stroke across, either way: the gust, which blows creatures away.
    Gust,
}

impl Glyph {
    pub const ALL: [Self; 8] = [
        Self::Fire,
        Self::Wall,
        Self::Frost,
        Self::Storm,
        Self::Blink,
        Self::Bloom,
        Self::Lift,
        Self::Gust,
    ];

    /// The glyph's bit in a set of glyphs (`GlyphSet`).
    pub const fn bit(self) -> u16 {
        1 << self as u16
    }

    /// The name of the glyph in commands and saves.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fire => "fire",
            Self::Wall => "wall",
            Self::Frost => "frost",
            Self::Storm => "storm",
            Self::Blink => "blink",
            Self::Bloom => "bloom",
            Self::Lift => "lift",
            Self::Gust => "gust",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|glyph| glyph.name() == name)
    }

    /// The ideal stroke of the glyph, in a unit square, y down: what the game draws when it
    /// shows the glyph (the flare of a cast, the grimoire, the glyph others see traced).
    pub fn ideal(self) -> Vec<Vec2> {
        let points: &[(f32, f32)] = match self {
            Self::Fire => &[(0.0, 1.0), (0.5, 0.0), (1.0, 1.0), (0.0, 1.0)],
            Self::Wall => return arch(),
            Self::Frost => &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)],
            Self::Storm => &[(0.5, 0.0), (0.5, 1.0)],
            Self::Blink => &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)],
            Self::Bloom => return circle(),
            Self::Lift => &[(0.5, 1.0), (0.5, 0.0)],
            Self::Gust => &[(0.0, 0.5), (1.0, 0.5)],
        };
        points.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
    }
}

/// A set of glyphs, one bit each (`Glyph::bit`): those a player knows.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct GlyphSet(pub u16);

impl GlyphSet {
    pub const ALL: Self = Self((1 << Glyph::ALL.len()) - 1);

    pub fn contains(self, glyph: Glyph) -> bool {
        self.0 & glyph.bit() != 0
    }

    pub fn insert(&mut self, glyph: Glyph) -> bool {
        let new = !self.contains(glyph);
        self.0 |= glyph.bit();
        new
    }

    pub fn iter(self) -> impl Iterator<Item = Glyph> {
        Glyph::ALL
            .into_iter()
            .filter(move |glyph| self.contains(*glyph))
    }

    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// An arch, ∩: two legs and a half circle over them.
fn arch() -> Vec<Vec2> {
    let mut points = vec![Vec2::new(0.0, 1.0)];
    for i in 0..=16 {
        let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
        points.push(Vec2::new(0.5 + 0.5 * a.cos(), 0.45 + 0.45 * a.sin()));
    }
    points.push(Vec2::new(1.0, 1.0));
    points
}

/// A circle, from its top round clockwise on screen.
fn circle() -> Vec<Vec2> {
    (0..=32)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / 32.0;
            Vec2::new(0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glyph_set_holds_the_glyphs_inserted() {
        let mut set = GlyphSet::default();
        assert!(set.insert(Glyph::Fire));
        assert!(!set.insert(Glyph::Fire));
        assert!(set.insert(Glyph::Gust));
        assert_eq!(set.iter().collect::<Vec<_>>(), [Glyph::Fire, Glyph::Gust]);
        assert_eq!(GlyphSet::ALL.len(), Glyph::ALL.len());
        for glyph in Glyph::ALL {
            assert_eq!(Glyph::from_name(glyph.name()), Some(glyph));
        }
    }

    #[test]
    fn every_glyph_has_a_stroke_in_the_unit_square() {
        for glyph in Glyph::ALL {
            let ideal = glyph.ideal();
            assert!(ideal.len() >= 2, "{glyph:?}");
            assert!(ideal
                .iter()
                .all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)));
        }
    }
}
