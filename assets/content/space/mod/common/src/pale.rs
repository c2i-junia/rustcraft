//! The Pâle, the moon: a ball of radius `RADIUS` whose home hangs at `CENTRE_Y`, `DISTANCE` blocks
//! from the origin's column in a direction drawn from the seed (where the cube it was hung: what
//! was built there stays). A skin of regolith a few blocks deep over anorthosite with veins of
//! meteoric iron, and craters all over.
//!
//! A crater is a parabolic bowl rising to a raised rim at its radius and falling back to the ball
//! at `RIM_REACH` radii. The younger (smaller) cut the older. The deeper ones hold ice on their
//! floors and some a lit gravity crystal in their wall. Dark seas lie under the craters, a little
//! lower than the rest.

use crate::ball::{vein, Ball, Spot, CORE};
use crate::hash::{apart, dot, hash, noise_at, smoothstep, splitmix64, unit, way};
use crate::{Material, Way};

/// Its radius, in blocks; the share of the world's gravity it pulls with; the height of its
/// home's centre, and how far it is from the origin's column.
pub const RADIUS: f32 = 192.0;
pub const STRENGTH: f32 = 0.4;
pub const CENTRE_Y: i32 = 4200;
pub const DISTANCE: i32 = 800;

/// How many craters are drawn, and their radii, the smallest more often.
const CRATERS: i32 = 190;
const SMALLEST_CRATER: f32 = 4.0;
const LARGEST_CRATER: f32 = 44.0;
/// Where a crater's rim falls back to the ball, in radii.
const RIM_REACH: f32 = 1.5;
/// A crater's depth and the height of its rim, as shares of its radius, plus a block.
const DEPTH_SHARE: f32 = 0.3;
const RIM_SHARE: f32 = 0.11;
/// A crater at least this deep holds ice on its floor, within this share of its radius, so deep.
const ICY_DEPTH: f32 = 7.0;
const ICY_FLOOR: f32 = 0.45;
const ICE_DEPTH: f32 = 2.0;
/// A crater of at least this radius may hold gravity crystals in its wall: this chance in a
/// hundred, one or two.
const CRYSTAL_RADIUS: f32 = 12.0;
const CRYSTAL_CHANCE: u64 = 45;
/// The skin of regolith, in blocks: this, and up to two more in patches of `SKIN_PATCH` blocks.
const SKIN: f32 = 3.0;
const SKIN_PATCH: i32 = 5;
/// The seas, plains of dark rock a little lower than the rest: how far apart, and how low.
const SEA_SPACING: f32 = 120.0;
const SEA_DEPTH: f32 = 3.0;
const ORES: [(u64, Material); 1] = [(14, Material::MeteoricIron)];

const SALT_PLACE: u64 = 0x5041_4C45;
const SALT_CRATER: u64 = 1;
const SALT_CRYSTAL: u64 = 2;
const SALT_SKIN: u64 = 4;
const SALT_SEA: u64 = 5;

/// A crater: its middle on the ball, its radius, the depth of its bowl and the height of its rim.
#[derive(Debug, Clone, Copy)]
struct Crater {
    middle: [f32; 3],
    radius: f32,
    depth: f32,
    rim: f32,
}

impl Crater {
    fn icy(&self) -> bool {
        self.depth >= ICY_DEPTH
    }
}

/// The Pâle of a world.
#[derive(Debug, Clone)]
pub struct Pale {
    pub ball: Ball,
    key: u64,
    /// The larger first: the smaller, younger, cut them.
    craters: Vec<Crater>,
    /// The lit gravity crystals, by their offset from the centre, each with its way.
    crystals: Vec<([i32; 3], Way)>,
}

impl Pale {
    /// The Pâle of the world of `seed`.
    pub fn new(seed: u64) -> Self {
        let key = splitmix64(seed ^ SALT_PLACE);
        // a point of the circle of `DISTANCE` around the origin's column, in integers
        let dx = (key % (2 * DISTANCE as u64 + 1)) as i32 - DISTANCE;
        let left = DISTANCE * DISTANCE - dx * dx;
        let mut dz = (left as f64).sqrt() as i32;
        while dz * dz > left {
            dz -= 1;
        }
        while (dz + 1) * (dz + 1) <= left {
            dz += 1;
        }
        if (key >> 32) & 1 == 1 {
            dz = -dz;
        }
        let mut pale = Self {
            ball: Ball {
                centre: [dx, CENTRE_Y, dz],
                radius: RADIUS,
            },
            key,
            craters: plan_craters(key),
            crystals: Vec::new(),
        };
        pale.crystals = pale.plan_crystals();
        pale
    }

    /// The lit gravity crystals, by their offset from the centre, each with its way.
    pub fn crystals(&self) -> impl Iterator<Item = ([i32; 3], Way)> + '_ {
        self.crystals.iter().copied()
    }

    /// How much of a sea there is at `on`, a point of the ball: 0 to 1 over its shore.
    fn sea(&self, on: [f32; 3]) -> f32 {
        let shore = noise_at(self.key, SALT_SEA, on, 13.0) * 0.07;
        let low = noise_at(self.key, SALT_SEA + 1, on, SEA_SPACING);
        smoothstep(0.2, 0.26, low + shore)
    }

    /// Whether a crater or a sea may change the cells at `off` from its centre.
    pub fn is_dug(&self, off: [i32; 3]) -> bool {
        let on = Spot::at(off).way.map(|c| c * RADIUS);
        let dug = |c: &Crater| apart(on, c.middle) < RIM_REACH * c.radius;
        self.sea(on) > 0.0 || self.craters.iter().any(dug)
    }

    /// The height of the ground over the ball toward `way`, and what lies on it.
    fn ground(&self, way: [f32; 3], craters: &[Crater]) -> (f32, Material) {
        let on = way.map(|c| c * RADIUS);
        let sea = self.sea(on);
        let floor = -SEA_DEPTH * sea;
        let mut ground = floor;
        let mut skin = if sea > 0.5 {
            Material::DarkRock
        } else {
            Material::Regolith
        };
        for crater in craters {
            let t = apart(on, crater.middle) / crater.radius;
            if t < 1.0 {
                ground = floor - crater.depth + (crater.depth + crater.rim) * t * t;
                skin = if crater.icy() && t < ICY_FLOOR {
                    Material::Ice
                } else {
                    Material::Regolith
                };
            } else if t < RIM_REACH {
                let f = (RIM_REACH - t) / (RIM_REACH - 1.0);
                let rim = floor + crater.rim * f * f;
                if rim > ground {
                    (ground, skin) = (rim, Material::Regolith);
                }
            }
        }
        (ground, skin)
    }

    /// What the cell `spot` is made of, if anything, but for the crystals.
    fn rock(&self, spot: Spot, craters: &[Crater]) -> Option<Material> {
        if spot.far < RADIUS - CORE {
            return Some(self.core(spot.off));
        }
        let (ground, skin) = self.ground(spot.way, craters);
        let depth = RADIUS + ground - spot.far;
        if depth <= 0.0 {
            return None;
        }
        if skin == Material::Ice && depth < ICE_DEPTH {
            return Some(Material::Ice);
        }
        let patch = spot.off.map(|c| c.div_euclid(SKIN_PATCH));
        let deep = SKIN + (hash(self.key, SALT_SKIN, patch) % 3) as f32;
        Some(if depth < deep && skin != Material::Ice {
            skin
        } else {
            self.core(spot.off)
        })
    }

    fn core(&self, off: [i32; 3]) -> Material {
        vein(self.key, &ORES, off).unwrap_or(Material::Anorthosite)
    }

    /// What the cell at `off` from its centre is made of, if anything: one cell, for the tests.
    pub fn material_at(&self, off: [i32; 3]) -> Option<Material> {
        let crystal = self.crystals.iter().find(|(at, _)| *at == off);
        crystal
            .map(|&(_, way)| Material::Crystal(way))
            .or_else(|| self.rock(Spot::at(off), &self.craters))
    }

    pub fn fill_chunk(&self, low: [i32; 3], put: &mut dyn FnMut(usize, Material)) -> bool {
        if !self.ball.meets(low) {
            return false;
        }
        let first = [0, 1, 2].map(|i| low[i] - self.ball.centre[i]);
        let middle = first.map(|c| c as f32 + 7.5);
        // the craters over or under the chunk: a ball around it, seen from the centre
        let on = Spot::at(middle.map(|c| c as i32)).way.map(|c| c * RADIUS);
        let near: Vec<Crater> = self
            .craters
            .iter()
            .filter(|c| apart(on, c.middle) < RIM_REACH * c.radius + 24.0)
            .copied()
            .collect();
        let crystals: Vec<([i32; 3], Way)> = self
            .crystals()
            .filter(|(at, _)| (0..3).all(|i| (first[i]..first[i] + 16).contains(&at[i])))
            .collect();
        self.ball.fill_chunk(
            low,
            &|spot| {
                let crystal = crystals.iter().find(|(at, _)| *at == spot.off);
                crystal
                    .map(|&(_, way)| Material::Crystal(way))
                    .or_else(|| self.rock(spot, &near))
            },
            put,
        )
    }

    /// The lit gravity crystals of the walls of the larger craters: each in the air over the
    /// bowl's slope, most of the way out to the rim, facing a block that holds it.
    fn plan_crystals(&self) -> Vec<([i32; 3], Way)> {
        let mut crystals: Vec<([i32; 3], Way)> = Vec::new();
        for (index, crater) in self.craters.iter().enumerate() {
            let h = |k: i32| hash(self.key, SALT_CRYSTAL, [index as i32, k, 0]);
            if crater.radius < CRYSTAL_RADIUS || h(0) % 100 >= CRYSTAL_CHANCE {
                continue;
            }
            for k in 0..1 + (h(1) % 2) as i32 {
                // a step across the bowl, toward a drawn side
                let side = way(self.key, SALT_CRYSTAL, [index as i32, k]);
                let up = crater.middle.map(|c| c / RADIUS);
                let along = dot(side, up);
                let across = [0, 1, 2].map(|i| side[i] - along * up[i]);
                let length = dot(across, across).sqrt();
                if length < 0.2 {
                    continue;
                }
                let at =
                    [0, 1, 2].map(|i| crater.middle[i] + across[i] / length * 0.8 * crater.radius);
                let out = dot(at, at).sqrt();
                let over = |far: f32| at.map(|c| (c / out * far).round() as i32);
                let solid = |off: [i32; 3]| self.rock(Spot::at(off), &self.craters).is_some();
                // the first cell of air over the ground there
                let mut far = RADIUS - crater.depth - 2.0;
                while solid(over(far)) {
                    far += 0.5;
                }
                let at = over(far);
                let holder = [0, 1, 2]
                    .into_iter()
                    .flat_map(|axis| [Way::along(axis, 1), Way::along(axis, -1)])
                    .find(|way| {
                        let step = way.step();
                        solid([0, 1, 2].map(|i| at[i] + step[i]))
                    });
                if let Some(way) = holder {
                    if crystals.iter().all(|(other, _)| *other != at) {
                        crystals.push((at, way));
                    }
                }
            }
        }
        crystals
    }
}

/// The craters of the Pâle of `key`, the larger first, so that the smaller, younger, cut them.
fn plan_craters(key: u64) -> Vec<Crater> {
    let mut craters: Vec<Crater> = Vec::new();
    for index in 0..CRATERS {
        let t = unit(hash(key, SALT_CRATER, [index, -1, 0]));
        let radius = SMALLEST_CRATER + (LARGEST_CRATER - SMALLEST_CRATER) * t * t * t;
        // overlaps, but no crater nearly on another's middle
        let middle = (0..8)
            .map(|attempt| way(key, SALT_CRATER, [index, attempt]).map(|c| c * RADIUS))
            .find(|&middle| {
                craters
                    .iter()
                    .all(|c| apart(c.middle, middle) >= 0.6 * (c.radius + radius))
            });
        craters.extend(middle.map(|middle| Crater {
            middle,
            radius,
            depth: DEPTH_SHARE * radius + 1.0,
            rim: RIM_SHARE * radius + 1.0,
        }));
    }
    craters.sort_by(|a, b| b.radius.total_cmp(&a.radius));
    craters
}
