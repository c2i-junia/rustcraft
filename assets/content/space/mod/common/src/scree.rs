//! The Éboulis: asteroids sown through the band of the Void, at most one in each cell of `CELL`
//! blocks, drawn from the seed and the cell, wholly inside its cell, and none whose box comes
//! within the Pâle's field. Each is a lumpy rounded rock: a shape between a ball and a rounded
//! cube, stretched along its axes and deformed by a value noise, of stone and a darker rock,
//! with some ore, and ice at the heart of some. They have no field: one drifts to them.

use crate::hash::{hash, noise, unit};
use crate::{Box3, Material, Pale, Space, BAND_BOTTOM, BAND_TOP};

/// The side of a cell of the Éboulis, in blocks.
pub const CELL: i32 = 48;
/// The chance in a hundred that a cell holds an asteroid: a sky sown, not crowded.
const CHANCE: u64 = 10;
/// The half sizes of the asteroids, the smaller more often, and how far each axis is stretched.
const SMALLEST: f32 = 3.0;
const LARGEST: f32 = 14.0;
const STRETCH: (f32, f32) = (0.8, 1.1);
/// How far the noise moves the surface, as a share of the shape's norm, and the spacing of its
/// lattice, in blocks.
const LUMP: f32 = 0.35;
const LATTICE: i32 = 5;
/// The most blocks an asteroid reaches from its centre along an axis: its centre is kept that far
/// inside its cell.
const MOST_REACH: i32 = 19;
/// How far past the Pâle's field an asteroid's box stays, in blocks.
const MARGIN: f32 = 32.0;
/// The patches of the second rock, in blocks, and their chance in a hundred; the grains of ore,
/// in blocks, and the chances in a thousand of meteoric iron, iron and copper ore.
const PATCH: i32 = 3;
const PATCH_CHANCE: u64 = 35;
const GRAIN: i32 = 2;
const ORES: [(u64, Material); 3] = [
    (25, Material::MeteoricIron),
    (40, Material::IronOre),
    (55, Material::CopperOre),
];
/// How deep the ice of an icy asteroid's heart reaches, as a share of its norm.
const ICY_HEART: f32 = 0.55;

const SALT_CELL: u64 = 0x524F_434B;
const SALT_NOISE: u64 = 11;
const SALT_PATCH: u64 = 12;
const SALT_ORE: u64 = 13;

/// What an asteroid is mostly made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Stone, patched with the darker rock.
    Rocky,
    /// The darker rock, patched with stone.
    Dark,
    /// Stone over a heart of ice.
    Icy,
}

/// An asteroid of the Éboulis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Asteroid {
    /// Its centre cell.
    pub centre: [i32; 3],
    axes: [f32; 3],
    /// How far it reaches from its centre along any axis, in blocks.
    pub reach: i32,
    key: u64,
    kind: Kind,
}

impl Asteroid {
    /// The box of cells it may fill.
    pub fn cell_box(&self) -> Box3 {
        (
            self.centre.map(|c| c - self.reach),
            self.centre.map(|c| c + self.reach),
        )
    }

    /// What the cell `cell` of the world is made of, if it is in it.
    pub fn material_at(&self, cell: [i32; 3]) -> Option<Material> {
        let rel = [0, 1, 2].map(|i| (cell[i] - self.centre[i]) as f32 / self.axes[i]);
        let square = rel.map(|r| r * r);
        let squares = square[0] + square[1] + square[2];
        let fourths = square[0] * square[0] + square[1] * square[1] + square[2] * square[2];
        // between a ball (the squares) and a rounded cube (the fourth powers)
        let norm = 0.5 * squares + 0.5 * fourths.sqrt();
        let threshold = 1.0 + LUMP * noise(self.key, SALT_NOISE, cell, LATTICE);
        if norm >= threshold {
            return None;
        }
        if self.kind == Kind::Icy && norm < ICY_HEART * threshold {
            return Some(Material::Ice);
        }
        let grain = cell.map(|c| c.div_euclid(GRAIN));
        let roll = hash(self.key, SALT_ORE, grain) % 1000;
        if let Some(&(_, ore)) = ORES.iter().find(|(below, _)| roll < *below) {
            return Some(ore);
        }
        let patch = cell.map(|c| c.div_euclid(PATCH));
        let other = hash(self.key, SALT_PATCH, patch) % 100 < PATCH_CHANCE;
        let dark = (self.kind == Kind::Dark) != other;
        Some(if dark {
            Material::DarkRock
        } else {
            Material::Stone
        })
    }
}

/// The asteroid of the cell `cell` of the Éboulis (in cells of `CELL` blocks) in the world of
/// `seed`, whose Pâle is `pale`, if it has one.
pub fn asteroid_in(seed: u64, pale: &Pale, cell: [i32; 3]) -> Option<Asteroid> {
    let low = cell.map(|c| c * CELL);
    if low[1] < BAND_BOTTOM || low[1] + CELL - 1 > BAND_TOP {
        return None;
    }
    let key = hash(seed, SALT_CELL, cell);
    if key % 100 >= CHANCE {
        return None;
    }
    let draw = |k: i32| unit(hash(key, 0, [k, 0, 0]));
    let t = draw(0);
    let half = SMALLEST + (LARGEST - SMALLEST) * t * t;
    let axes = [1, 2, 3].map(|k| half * (STRETCH.0 + (STRETCH.1 - STRETCH.0) * draw(k)));
    let longest = axes[0].max(axes[1]).max(axes[2]);
    let reach = ((longest * (1.0 + LUMP).sqrt()).ceil() as i32 + 1).min(MOST_REACH);
    let span = (CELL - 2 * MOST_REACH) as u64;
    let centre = [4, 5, 6].map(|k| (hash(key, 0, [k, 0, 0]) % span) as i32 + MOST_REACH);
    let centre = [0, 1, 2].map(|i| low[i] + centre[i]);
    // the nearest point of its box to the Pâle's centre stays out of its field and the margin
    let nearest = [0, 1, 2].map(|i| {
        let d = pale.centre[i] - centre[i];
        (d.abs() - reach).max(0) as f32
    });
    if pale.norm(nearest) < pale.reach() + MARGIN {
        return None;
    }
    let kind = match hash(key, 0, [7, 0, 0]) % 100 {
        0..45 => Kind::Rocky,
        45..80 => Kind::Dark,
        _ => Kind::Icy,
    };
    Some(Asteroid {
        centre,
        axes,
        reach,
        key,
        kind,
    })
}

/// Lays the asteroids that meet the chunk whose lowest cell is `low`, and returns whether any
/// did. Only the cells of the Éboulis the chunk meets are asked (two along an axis at most): a
/// chunk that meets no asteroid is answered at once.
pub(crate) fn fill_chunk(
    space: &Space,
    low: [i32; 3],
    put: &mut dyn FnMut(usize, Material),
) -> bool {
    let high = low.map(|c| c + 15);
    if high[1] < BAND_BOTTOM || low[1] > BAND_TOP {
        return false;
    }
    let first = low.map(|c| c.div_euclid(CELL));
    let last = high.map(|c| c.div_euclid(CELL));
    let mut any = false;
    for cx in first[0]..=last[0] {
        for cy in first[1]..=last[1] {
            for cz in first[2]..=last[2] {
                let Some(asteroid) = space.asteroid([cx, cy, cz]) else {
                    continue;
                };
                let (a, b) = asteroid.cell_box();
                let from = [0, 1, 2].map(|i| a[i].max(low[i]));
                let to = [0, 1, 2].map(|i| b[i].min(high[i]));
                if (0..3).any(|i| from[i] > to[i]) {
                    continue;
                }
                for x in from[0]..=to[0] {
                    for y in from[1]..=to[1] {
                        for z in from[2]..=to[2] {
                            if let Some(material) = asteroid.material_at([x, y, z]) {
                                let local =
                                    [x - low[0], y - low[1], z - low[2]].map(|c| c as usize);
                                put(crate::cell_index(local[0], local[1], local[2]), material);
                                any = true;
                            }
                        }
                    }
                }
            }
        }
    }
    any
}
