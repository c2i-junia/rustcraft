//! The relief of a biome (`BiomeDef::relief`): a few operators that shape the height the noises
//! give a column of land (`TerrainNoises`), before the rivers, the lakes and the coast carve it.
//! Each defaults to nothing, so that a biome that says none keeps the land as it is.
//!
//! The operators apply in this order, each to what the previous one left:
//!
//! 1. `amplitude` and `offset`: the land is scaled around its base height (that of a flat
//!    land, before its hills), then lifted;
//! 2. `plateau`: the land above a height is pulled up (or down) onto a table, over a cliff;
//! 3. `canyons`: narrow valleys are cut along the lines where a noise crosses zero;
//! 4. `terraces`: the land above the sea climbs in flat steps;
//! 5. `dunes`: ridges across a wind are laid on it;
//! 6. `spires`: rare tall towers stand on it.
//!
//! `shape` holds their arithmetic; the noises that place the dunes, the canyons and the spires
//! are the terrain's, which gives each a value in `[0, 1]` (`Carve`).

use serde::{Deserialize, Serialize};

/// How the relief of a biome shapes its land. The default changes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Relief {
    /// How far the land rises and sinks around its base height, against today's: 1 keeps it,
    /// below 1 flattens it (a swamp), above 1 roughens it. Not below 0.
    pub amplitude: f64,
    /// Blocks the land is lifted by (sunk, below 0).
    pub offset: f64,
    pub plateau: Option<Plateau>,
    pub canyons: Option<Canyons>,
    pub terraces: Option<Terraces>,
    pub dunes: Option<Dunes>,
    pub spires: Option<Spires>,
}

impl Default for Relief {
    fn default() -> Self {
        Self {
            amplitude: 1.0,
            offset: 0.0,
            plateau: None,
            canyons: None,
            terraces: None,
            dunes: None,
            spires: None,
        }
    }
}

/// Land above `from` is pulled onto a table at `height`, which keeps a fifth of the land's own
/// rise (`PLATEAU_KEEP`): with `height` above `from`, a cliff of `height - from` blocks rings
/// the tables; with both equal, the land is only flattened from there up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plateau {
    pub from: f64,
    pub height: f64,
}

/// Canyons about `width` blocks wide at the top, cut `depth` blocks into the land, their floor
/// kept above the sea.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Canyons {
    pub depth: f64,
    pub width: f64,
}

/// The land above the sea in steps of `step` blocks: with `sharpness` 0 a smooth slope, up to 1
/// flat treads between steep risers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Terraces {
    pub step: f64,
    pub sharpness: f64,
}

/// Ridges of sand up to `height` blocks, `wavelength` blocks apart, across the wind of the
/// world, their crests bent and of uneven heights.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dunes {
    pub height: f64,
    pub wavelength: f64,
}

/// Towers up to `height` blocks above the land, up to `radius` blocks wide: one stands in each
/// square of `4 * radius` blocks with the chance `chance`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spires {
    pub chance: f64,
    pub height: f64,
    pub radius: f64,
}

/// The values of the noises a relief reads at a column, each in `[0, 1]`: how high the dune
/// there is, how deep the canyon, how high the spire, against their greatest.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Carve {
    pub dune: f64,
    pub canyon: f64,
    pub spire: f64,
}

/// The share of the land's rise above `Plateau::from` a table keeps.
pub const PLATEAU_KEEP: f64 = 0.2;
/// The rise of the land, in blocks, over which a table climbs to its height: the cliff.
const PLATEAU_CLIFF: f64 = 2.0;
/// How sharp `Terraces::sharpness` 1 is: the power of the curve within a step.
const TERRACE_POWER: f64 = 15.0;
/// How far above the sea a canyon's floor stays.
const CANYON_FLOOR: f64 = 2.0;

impl Relief {
    /// Whether it changes nothing.
    pub fn is_neutral(&self) -> bool {
        *self == Relief::default()
    }

    /// The height of land at `land`, whose base height is `base`, shaped by the relief, the
    /// noises reading `carve` at the column. `sea` is the sea level.
    pub fn shape(&self, land: f64, base: f64, sea: f64, carve: Carve) -> f64 {
        let mut height = base + self.amplitude * (land - base) + self.offset;
        if let Some(Plateau { from, height: top }) = self.plateau {
            let table = smoothstep(from - PLATEAU_CLIFF, from, height);
            if table > 0.0 {
                let flat = top + PLATEAU_KEEP * (height - from);
                height += (flat - height) * table;
            }
        }
        if let Some(Canyons { depth, .. }) = self.canyons {
            let floor = height.min(sea + CANYON_FLOOR);
            height = (height - depth * carve.canyon).max(floor);
        }
        if let Some(Terraces { step, sharpness }) = self.terraces {
            if height > sea {
                let steps = (height - sea) / step;
                let within = steps.fract();
                let power = 1.0 + TERRACE_POWER * sharpness;
                height = sea + step * (steps.trunc() + within.powf(power));
            }
        }
        if let Some(dunes) = self.dunes {
            height += dunes.height * carve.dune;
        }
        if let Some(spires) = self.spires {
            height += spires.height * carve.spire;
        }
        height
    }

    /// Why its numbers make no relief, if they do not: the bounds of the heights it may give
    /// are the terrain's to check (`terrain::relief_bounds`).
    pub fn flaw(&self) -> Option<String> {
        let finite = [self.amplitude, self.offset]
            .into_iter()
            .chain(self.plateau.iter().flat_map(|p| [p.from, p.height]))
            .chain(self.canyons.iter().flat_map(|c| [c.depth, c.width]))
            .chain(self.terraces.iter().flat_map(|t| [t.step, t.sharpness]))
            .chain(self.dunes.iter().flat_map(|d| [d.height, d.wavelength]))
            .chain(
                self.spires
                    .iter()
                    .flat_map(|s| [s.chance, s.height, s.radius]),
            )
            .all(f64::is_finite);
        if !finite {
            return Some("a number is not finite".into());
        }
        if self.amplitude < 0.0 {
            return Some(format!("amplitude {} is below 0", self.amplitude));
        }
        if let Some(Plateau { from, height }) = self.plateau {
            if height < from {
                return Some(format!("plateau: height {height} is below from {from}"));
            }
        }
        if let Some(Canyons { depth, width }) = self.canyons {
            if depth <= 0.0 || width < 2.0 {
                return Some(format!(
                    "canyons: depth {depth} is not above 0 or width {width} is below 2"
                ));
            }
        }
        if let Some(Terraces { step, sharpness }) = self.terraces {
            if step < 1.0 || !(0.0..=1.0).contains(&sharpness) {
                return Some(format!(
                    "terraces: step {step} is below 1 or sharpness {sharpness} is not within 0 and 1"
                ));
            }
        }
        if let Some(Dunes { height, wavelength }) = self.dunes {
            if height <= 0.0 || wavelength < MIN_DUNE_WAVELENGTH {
                return Some(format!(
                    "dunes: height {height} is not above 0 or wavelength {wavelength} is below {MIN_DUNE_WAVELENGTH}"
                ));
            }
        }
        if let Some(Spires {
            chance,
            height,
            radius,
        }) = self.spires
        {
            if !(0.0..=1.0).contains(&chance)
                || height <= 0.0
                || !(1.0..=MAX_SPIRE_RADIUS).contains(&radius)
            {
                return Some(format!(
                    "spires: chance {chance} is not within 0 and 1, height {height} is not above 0 or radius {radius} is not within 1 and {MAX_SPIRE_RADIUS}"
                ));
            }
        }
        None
    }
}

/// The shortest wavelength of dunes, in blocks.
pub const MIN_DUNE_WAVELENGTH: f64 = 8.0;
/// The widest spire's radius, in blocks.
pub const MAX_SPIRE_RADIUS: f64 = 32.0;

/// `0` up to `edge0`, `1` from `edge1`, and a smooth S-curve in between.
fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEA: f64 = 62.0;

    #[test]
    fn the_default_relief_keeps_the_land() {
        let relief = Relief::default();
        assert!(relief.is_neutral());
        for land in [20.0, 61.5, 70.25, 140.0] {
            let carve = Carve {
                dune: 1.0,
                canyon: 1.0,
                spire: 1.0,
            };
            assert_eq!(relief.shape(land, 67.0, SEA, carve), land);
        }
    }

    #[test]
    fn terraces_flatten_the_land_into_steps_that_still_climb() {
        let relief = Relief {
            terraces: Some(Terraces {
                step: 6.0,
                sharpness: 1.0,
            }),
            ..Relief::default()
        };
        let mut last = f64::MIN;
        let mut on_a_tread = 0;
        let lands: Vec<f64> = (0..400).map(|i| SEA + i as f64 * 0.1).collect();
        for &land in &lands {
            let height = relief.shape(land, 67.0, SEA, Carve::default());
            assert!(height >= last && height <= land + 1e-9, "{land}: {height}");
            if ((height - SEA) / 6.0).fract() < 0.1 {
                on_a_tread += 1;
            }
            last = height;
        }
        assert!(on_a_tread * 2 > lands.len(), "{on_a_tread}");
    }

    #[test]
    fn a_plateau_lifts_the_land_above_its_foot_onto_a_table() {
        let relief = Relief {
            plateau: Some(Plateau {
                from: 72.0,
                height: 90.0,
            }),
            ..Relief::default()
        };
        let at = |land| relief.shape(land, 67.0, SEA, Carve::default());
        assert_eq!(at(65.0), 65.0);
        // a cliff: the table is reached within a few blocks of the land's rise
        assert_eq!(at(72.0 - PLATEAU_CLIFF), 72.0 - PLATEAU_CLIFF);
        assert!((at(72.0) - 90.0).abs() < 1e-9);
        // the table keeps a little of the land's rise
        assert!(at(82.0) > at(72.0) && at(82.0) - at(72.0) < 82.0 - 72.0);
    }

    #[test]
    fn a_canyon_floor_stays_above_the_sea() {
        let relief = Relief {
            canyons: Some(Canyons {
                depth: 30.0,
                width: 20.0,
            }),
            ..Relief::default()
        };
        let carve = Carve {
            canyon: 1.0,
            ..Carve::default()
        };
        assert_eq!(relief.shape(80.0, 67.0, SEA, carve), SEA + CANYON_FLOOR);
        assert_eq!(relief.shape(60.0, 67.0, SEA, carve), 60.0);
        assert_eq!(relief.shape(80.0, 67.0, SEA, Carve::default()), 80.0);
    }

    #[test]
    fn numbers_that_make_no_relief_are_named() {
        let flawed = [
            Relief {
                amplitude: -1.0,
                ..Relief::default()
            },
            Relief {
                offset: f64::NAN,
                ..Relief::default()
            },
            Relief {
                plateau: Some(Plateau {
                    from: 90.0,
                    height: 80.0,
                }),
                ..Relief::default()
            },
            Relief {
                terraces: Some(Terraces {
                    step: 0.5,
                    sharpness: 0.5,
                }),
                ..Relief::default()
            },
            Relief {
                spires: Some(Spires {
                    chance: 1.5,
                    height: 30.0,
                    radius: 5.0,
                }),
                ..Relief::default()
            },
        ];
        for relief in flawed {
            assert!(relief.flaw().is_some(), "{relief:?}");
        }
        assert_eq!(Relief::default().flaw(), None);
    }
}
