//! Givre, the frozen planet: plates of ice under a thin snow, each a little higher or lower than
//! the next, cracked apart by deep crevasses, with spires of lit crystal standing on them.

use crate::ball::{vein, Ball, Spot, CORE};
use crate::hash::{apart, dot, hash, noise_at, smoothstep, splitmix64, unit, way};
use crate::Material;

pub const RADIUS: f32 = 208.0;
pub const STRENGTH: f32 = 0.5;
pub const CENTRE: [i32; 3] = [3072, 4150, 4096];

/// How far apart the middles of the plates are, how much higher one may be than another, how
/// wide the crevasses between them and how deep.
const PLATE: f32 = 56.0;
const PLATE_STEP: f32 = 7.0;
const CREVASSE_WIDTH: f32 = 5.5;
const CREVASSE_DEPTH: f32 = 17.0;
/// The snow, where it lies, and how deep the ice goes over the rock.
const SNOW: f32 = 1.5;
const ICE: f32 = 22.0;
/// The groups of spires, the most spires in one, how wide a group is, and their sizes.
const GROUPS: i32 = 70;
const MOST_SPIRES: u64 = 5;
const GROUP_WIDTH: f32 = 9.0;
const SMALLEST_SPIRE: f32 = 5.0;
const LARGEST_SPIRE: f32 = 23.0;
const ORES: [(u64, Material); 3] = [
    (6, Material::DiamondOre),
    (16, Material::MeteoricIron),
    (26, Material::IronOre),
];

const SALT: u64 = 0x4749_5652;

/// A spire: its foot on the ball, the way it leans, how high and how wide at its foot.
#[derive(Debug, Clone, Copy)]
struct Spire {
    foot: [f32; 3],
    way: [f32; 3],
    height: f32,
    width: f32,
}

impl Spire {
    /// Whether it holds the cell at `off` from the planet's centre.
    fn holds(&self, off: [f32; 3]) -> bool {
        let from = [0, 1, 2].map(|i| off[i] - self.foot[i]);
        let up = dot(from, self.way);
        if !(-4.0..self.height).contains(&up) {
            return false;
        }
        let aside = dot(from, from) - up * up;
        let width = self.width * (1.0 - up.max(0.0) / self.height) + 0.35;
        aside < width * width
    }
}

/// Givre, in a world.
#[derive(Debug, Clone)]
pub struct Givre {
    pub ball: Ball,
    key: u64,
    spires: Vec<Spire>,
}

impl Givre {
    pub fn new(seed: u64) -> Self {
        let key = splitmix64(seed ^ SALT);
        let mut givre = Self {
            ball: Ball {
                centre: CENTRE,
                radius: RADIUS,
            },
            key,
            spires: Vec::new(),
        };
        givre.spires = givre.plan_spires();
        givre
    }

    fn plan_spires(&self) -> Vec<Spire> {
        let mut spires = Vec::new();
        for group in 0..GROUPS {
            let middle = way(self.key, 1, [group, 0]);
            let h = hash(self.key, 2, [group, 0, 0]);
            for index in 0..2 + (h % (MOST_SPIRES - 1)) as i32 {
                let draw = |k: i32| unit(hash(self.key, 3, [group, index, k]));
                let aside = way(self.key, 4, [group, index]);
                let place = |share: f32| {
                    let v = [0, 1, 2].map(|i| middle[i] + aside[i] * share);
                    let length = dot(v, v).sqrt();
                    v.map(|c| c / length)
                };
                let foot = place(draw(0) * GROUP_WIDTH / RADIUS);
                // none in a crevasse
                let (ground, crevasse) = self.ground(foot);
                if crevasse > 0.0 {
                    continue;
                }
                let t = draw(1);
                let height = SMALLEST_SPIRE + (LARGEST_SPIRE - SMALLEST_SPIRE) * t * t;
                spires.push(Spire {
                    foot: foot.map(|c| c * (RADIUS + ground)),
                    way: place(0.35),
                    height,
                    width: 1.0 + height * 0.14,
                });
            }
        }
        spires
    }

    /// The height of the ground over the ball toward `way`, and how far down a crevasse it is, 0
    /// to 1.
    fn ground(&self, way: [f32; 3]) -> (f32, f32) {
        let on = way.map(|c| c * RADIUS);
        // the edges of the plates are broken, not straight
        let bent = [11, 12, 13].map(|salt| noise_at(self.key, salt, on, 12.0) * 3.5);
        let at = [0, 1, 2].map(|i| on[i] + bent[i]);
        let cell = at.map(|c| (c / PLATE).floor() as i32);
        let (mut first, mut second, mut plate) = (f32::MAX, f32::MAX, 0);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let next = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                    let h = hash(self.key, 14, next);
                    let middle = [0, 1, 2].map(|i| {
                        (next[i] as f32 + 0.1 + 0.8 * unit(h.rotate_left(17 * i as u32))) * PLATE
                    });
                    let far = apart(middle, at);
                    if far < first {
                        (second, first, plate) = (first, far, h);
                    } else if far < second {
                        second = far;
                    }
                }
            }
        }
        // a crack opens and closes along its way
        let open = smoothstep(-0.45, 0.25, noise_at(self.key, 17, on, 48.0));
        let width = CREVASSE_WIDTH * (0.25 + 0.75 * open);
        let crevasse = open * (1.0 - smoothstep(width * 0.4, width, second - first));
        let step = unit(splitmix64(plate)) * PLATE_STEP;
        let rough = noise_at(self.key, 15, on, 19.0) * 1.2;
        (step + rough - (CREVASSE_DEPTH + step) * crevasse, crevasse)
    }

    /// What the cell `spot` is made of, if anything, with `spires` those that may hold it.
    fn material(&self, spot: Spot, spires: &[Spire]) -> Option<Material> {
        if spot.far < RADIUS - CORE {
            return Some(self.rock(spot.off));
        }
        let (ground, crevasse) = self.ground(spot.way);
        let depth = RADIUS + ground - spot.far;
        let off = spot.off.map(|c| c as f32);
        if spires.iter().any(|spire| spire.holds(off)) {
            return Some(Material::FrostCrystal);
        }
        if depth <= 0.0 {
            return None;
        }
        // the wind bares the ice in places
        let drift = noise_at(self.key, 16, spot.way.map(|c| c * RADIUS), 23.0);
        Some(if depth < SNOW && crevasse <= 0.0 && drift > -0.25 {
            Material::Snow
        } else if RADIUS - spot.far < ICE {
            Material::FrostIce
        } else {
            self.rock(spot.off)
        })
    }

    fn rock(&self, off: [i32; 3]) -> Material {
        vein(self.key, &ORES, off).unwrap_or(Material::DarkRock)
    }

    /// What the cell at `off` from its centre is made of, if anything: one cell, for the tests.
    pub fn material_at(&self, off: [i32; 3]) -> Option<Material> {
        self.material(Spot::at(off), &self.spires)
    }

    pub fn fill_chunk(&self, low: [i32; 3], put: &mut dyn FnMut(usize, Material)) -> bool {
        if !self.ball.meets(low) {
            return false;
        }
        let middle = [0, 1, 2].map(|i| (low[i] - self.ball.centre[i]) as f32 + 7.5);
        let near: Vec<Spire> = self
            .spires
            .iter()
            .filter(|spire| apart(spire.foot, middle) < spire.height + spire.width + 16.0)
            .copied()
            .collect();
        self.ball
            .fill_chunk(low, &|spot| self.material(spot, &near), put)
    }
}
