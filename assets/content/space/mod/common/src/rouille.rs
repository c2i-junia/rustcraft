//! Rouille, the rust planet: dunes of red dust, flat-topped mesas whose cliffs show the strata
//! of the rock, canyons winding between them, and caps of snow at its two poles.

use crate::ball::{vein, Ball, Spot, CORE};
use crate::hash::{noise_at, smoothstep, splitmix64};
use crate::Material;

pub const RADIUS: f32 = 240.0;
pub const STRENGTH: f32 = 0.6;
/// The density of its air: too thin to breathe, thick enough for a parachute.
pub const AIR: f32 = 0.3;
pub const CENTRE: [i32; 3] = [-4096, 4100, 2048];

/// The size of the mesas and of the canyons' bends, in blocks, the steps of a mesa, and how deep a
/// canyon goes.
const MESA_SPACING: f32 = 62.0;
const MESA_STEPS: [(f32, f32); 2] = [(0.28, 9.0), (0.5, 9.0)];
/// How steep the cliffs are: the share of the mesas' noise a step rises over.
const CLIFF: f32 = 0.035;
const CANYON_SPACING: f32 = 84.0;
const CANYON_WIDTH: f32 = 0.1;
const CANYON_DEPTH: f32 = 15.0;
/// The dunes: how far apart their crests are, how long, and how high.
const DUNE_ACROSS: f32 = 13.0;
const DUNE_ALONG: f32 = 46.0;
const DUNE_HEIGHT: f32 = 4.5;
/// The skin of dust, in blocks, and of the snow on the poles.
const DUST: f32 = 3.5;
const SNOW: f32 = 1.5;
/// How near the axis the snow starts, as the cosine.
const POLES: f32 = 0.9;
/// The thickness of a stratum, and the rocks of the strata in their order.
const STRATUM: f32 = 2.5;
const STRATA: [Material; 8] = [
    Material::RustRock,
    Material::RustRock,
    Material::OrangeClay,
    Material::RustRock,
    Material::RedClay,
    Material::RustRock,
    Material::BrownClay,
    Material::OrangeClay,
];
const ORES: [(u64, Material); 3] = [
    (16, Material::IronOre),
    (24, Material::CopperOre),
    (29, Material::GoldOre),
];

const SALT: u64 = 0x524F_5549;

/// Rouille, in a world.
#[derive(Debug, Clone)]
pub struct Rouille {
    pub ball: Ball,
    key: u64,
}

impl Rouille {
    pub fn new(seed: u64) -> Self {
        Self {
            ball: Ball {
                centre: CENTRE,
                radius: RADIUS,
            },
            key: splitmix64(seed ^ SALT),
        }
    }

    /// The height of the ground over the ball toward `way`, and whether it is a cliff.
    fn ground(&self, way: [f32; 3]) -> (f32, bool) {
        let on = way.map(|c| c * RADIUS);
        let noise = |salt: u64, at: [f32; 3], spacing: f32| noise_at(self.key, salt, at, spacing);
        // a finer noise frays the edges
        let fray = noise(1, on, 11.0) * 0.06;
        let high = noise(2, on, MESA_SPACING) + fray;
        let (mut mesa, mut cliff) = (0.0, false);
        for (from, step) in MESA_STEPS {
            let up = smoothstep(from, from + CLIFF, high);
            mesa += step * up;
            cliff |= up > 0.0 && up < 1.0;
        }
        let bend = noise(3, on, CANYON_SPACING).abs() + fray.abs();
        let dug = 1.0 - smoothstep(CANYON_WIDTH * 0.45, CANYON_WIDTH, bend);
        // no canyon through a mesa
        let dug = dug * (1.0 - smoothstep(0.1, MESA_STEPS[0].0, high));
        cliff |= dug > 0.02 && dug < 0.98;
        // the dunes: crests across the wind, which blows along x, bent by a wide noise
        let bent = noise(4, on, 37.0) * 9.0;
        let swept = [
            (on[0] + bent) / DUNE_ACROSS,
            on[1] / DUNE_ALONG,
            on[2] / DUNE_ALONG,
        ];
        let crest = 1.0 - noise(5, swept, 1.0).abs();
        let flat = (1.0 - dug) * (1.0 - smoothstep(0.1, MESA_STEPS[0].0, high));
        let dunes = DUNE_HEIGHT * crest * crest * crest * flat;
        (dunes + mesa - CANYON_DEPTH * dug, cliff)
    }

    /// What the cell `spot` is made of, if anything.
    pub fn material(&self, spot: Spot) -> Option<Material> {
        if spot.far < RADIUS - CORE {
            return Some(self.rock(spot));
        }
        let (ground, cliff) = self.ground(spot.way);
        let depth = RADIUS + ground - spot.far;
        if depth <= 0.0 {
            return None;
        }
        let fray = noise_at(self.key, 6, spot.way.map(|c| c * RADIUS), 17.0) * 0.03;
        if spot.way[1].abs() + fray > POLES {
            if depth < SNOW {
                return Some(Material::Snow);
            }
            if depth < 2.0 * SNOW {
                return Some(Material::Ice);
            }
        }
        Some(if depth < DUST && !cliff {
            Material::RustDust
        } else {
            self.rock(spot)
        })
    }

    /// The rock under its dust: strata as deep all around, a little bent, and ore.
    fn rock(&self, spot: Spot) -> Material {
        if let Some(ore) = vein(self.key, &ORES, spot.off) {
            return ore;
        }
        let on = spot.off.map(|c| c as f32);
        let bent = spot.far + noise_at(self.key, 7, on, 40.0) * 3.0;
        STRATA[(bent / STRATUM) as usize % STRATA.len()]
    }

    pub fn fill_chunk(&self, low: [i32; 3], put: &mut dyn FnMut(usize, Material)) -> bool {
        self.ball.meets(low) && self.ball.fill_chunk(low, &|spot| self.material(spot), put)
    }
}
