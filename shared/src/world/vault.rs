//! The vault of the world (`docs/rfcs/space-rising.md`, section 1): a worldgen pack may say
//! that the world's own weight fades with height, whole up to `fade_bottom`, falling linearly
//! to nothing at `void_bottom`, and nothing above it. Down stays down. The server asks it of the
//! packs at load and sends it at login, so that the client and the server weigh alike
//! (`ChunkMap::world_pull`).

use serde::{Deserialize, Serialize};

/// Where the world's weight fades: heights in blocks, `fade_bottom` under `void_bottom`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vault {
    pub fade_bottom: i32,
    pub void_bottom: i32,
}

impl Vault {
    /// The vault from `fade_bottom` to `void_bottom`; none unless the second is above the
    /// first.
    pub fn new(fade_bottom: i32, void_bottom: i32) -> Option<Self> {
        (void_bottom > fade_bottom).then_some(Self {
            fade_bottom,
            void_bottom,
        })
    }

    /// The share of the world's weight at the height `y`: 1 up to `fade_bottom`, 0 from
    /// `void_bottom` up, and linear between, never rising with height. Plain arithmetic: the
    /// client and the server compute it bit for bit alike.
    pub fn weight_at(&self, y: f32) -> f32 {
        if y <= self.fade_bottom as f32 {
            return 1.0;
        }
        if y >= self.void_bottom as f32 {
            return 0.0;
        }
        // exact in integers, so never 0 however high the vault lies
        let span = (i64::from(self.void_bottom) - i64::from(self.fade_bottom)) as f32;
        ((self.void_bottom as f32 - y) / span).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vault_upside_down_or_flat_is_none() {
        assert!(Vault::new(400, 1500).is_some());
        assert_eq!(Vault::new(400, 400), None);
        assert_eq!(Vault::new(1500, 400), None);
    }

    #[test]
    fn the_weight_is_whole_below_the_fade_none_above_the_void_and_never_rises_between() {
        for (fade, void) in [(400, 1500), (-20, 3), (0, 1), (1_000_000, 1_000_007)] {
            let vault = Vault::new(fade, void).unwrap();
            for below in [fade as f32, fade as f32 - 0.5, fade as f32 - 300.0] {
                assert_eq!(vault.weight_at(below), 1.0, "{vault:?} {below}");
            }
            for above in [void as f32, void as f32 + 0.5, void as f32 + 9000.0] {
                assert_eq!(vault.weight_at(above), 0.0, "{vault:?} {above}");
            }
            let mut last = 1.0;
            let steps = 997;
            for step in 0..=steps {
                let y = fade as f32 + (void - fade) as f32 * step as f32 / steps as f32;
                let weight = vault.weight_at(y);
                assert!((0.0..=1.0).contains(&weight), "{vault:?} {y}: {weight}");
                assert!(weight <= last, "{vault:?}: {weight} at {y} over {last}");
                last = weight;
            }
            // halfway, it weighs about half
            let middle = vault.weight_at((fade as f32 + void as f32) / 2.0);
            assert!((0.25..=0.75).contains(&middle), "{vault:?}: {middle}");
        }
    }
}
