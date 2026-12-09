//! The three great pillars of rock from la Dalle's underside down to the lake, with their
//! terraces.
//!
//! A pillar stands 120 to 205 blocks from the centre column, 120 at least from la Fenêtre's
//! centre, the three about a third of a turn apart. Its radius, 12 to 16, swells and narrows down
//! it (two noises along y, 38 and 13 apart), flares out to 26 more where it meets la Dalle and to
//! 26 more where it meets the lake, and its axis wanders by up to 9. Each has 3 to 5 terraces
//! between -485 and -735, 38 apart at least, standing out of it by 7 to 13, ragged round: over
//! la Ligne de partage their ground is underneath (turf, hanging grass, trees hanging from it),
//! under it on top (grass, plants, trees standing on it). Its face is moss in places down to
//! -600, slate banded with basalt.

use std::f32::consts::TAU;

use super::{hash, unit, Cavern};
use crate::noise::{plane, Circle};
use crate::site::{draw, mix};
use crate::{Cell, Material, Stone, DIVIDE_Y, LAKE_TOP, SLAB_TOP};

/// How many pillars, how far from the centre column, and how far from la Fenêtre's centre.
const COUNT: usize = 3;
const OUT: (f32, f32) = (120.0, 205.0);
const FROM_WINDOW: f32 = 120.0;
/// How far apart two pillars stand at least: their reaches never meet.
const APART: f32 = 175.0;
/// The radius: at least and at most, and its noises along y (spacing, weight).
const RADIUS: (f32, f32) = (12.0, 16.0);
const SWELLS: [(f32, f32); 2] = [(38.0, 0.22), (13.0, 0.08)];
/// The flares at la Dalle and at the lake: how much wider, over how many rows.
const TOP_FLARE: (f32, f32) = (26.0, 55.0);
const FOOT_FLARE: (f32, f32) = (26.0, 50.0);
/// How far the axis wanders, and its noise's spacing along y.
const WANDER: (f32, f32) = (9.0, 85.0);
/// The terraces: how many at least and at most, between which rows, how far apart, and how far
/// out of the pillar.
const TERRACES: (u64, u64) = (3, 5);
const TERRACE_ROWS: (i32, i32) = (-735, -485);
const TERRACES_APART: i32 = 38;
const TERRACE_OUT: (f32, f32) = (7.0, 13.0);
/// How far out each of a terrace's three rows reaches, from its ground's row, in shares.
const TERRACE_SHARES: [f32; 3] = [1.0, 0.9, 0.55];
/// The moss on a pillar's face: down to this row, where its noise is over this.
const MOSS_DOWN: i32 = -600;
const MOSS: (u64, f32, f32) = (0x50_1A55, 11.0, -0.1);
/// The plants on a terrace's ground: one in so many cells.
const PLANT_ONE_IN: u64 = 3;
/// The basalt's bands: every so many rows, so many of basalt.
const BANDS: (i32, i32) = (19, 3);
/// The key of the pillars' hashes, and their salts.
const KEY: u64 = 0x5049_4C4C_4152_2121;
const PILLAR_SALT: u64 = 1;
const TERRACE_SALT: u64 = 2;
const PLANT_SALT: u64 = 3;

/// A great pillar: its base point, its rows from `lo` up to `SLAB_TOP` (its axis and radius at
/// each), its terraces and how far its cells reach from its base point.
pub(crate) struct Pillar {
    pub(crate) x: f32,
    pub(crate) z: f32,
    key: u64,
    pub(crate) lo: i32,
    rows: Vec<[f32; 3]>,
    pub(crate) terraces: Vec<Terrace>,
    pub(crate) reach: f32,
    /// How far its rock reaches from its base point among the forest's trees: at its flare
    /// under la Dalle, and under it down to 170 under la Dalle.
    pub(crate) flare_reach: f32,
    pub(crate) body_reach: f32,
}

/// A terrace of a pillar: its middle row, how far out of the pillar it reaches, its noise
/// round, and whether its ground is on its top (under la Ligne de partage).
pub(crate) struct Terrace {
    pub(crate) y: i32,
    pub(crate) out: f32,
    noise: Circle,
    pub(crate) upright: bool,
}

impl Terrace {
    /// The row of its ground, and the row its plants are on.
    pub(crate) fn ground(&self) -> i32 {
        if self.upright {
            self.y + 1
        } else {
            self.y - 1
        }
    }

    fn plants(&self) -> i32 {
        if self.upright {
            self.y + 2
        } else {
            self.y - 2
        }
    }

    /// The share of its reach its row `y` has.
    fn share(&self, y: i32) -> Option<f32> {
        let from_ground = (y - self.ground()).unsigned_abs() as usize;
        let inside = if self.upright {
            y <= self.ground()
        } else {
            y >= self.ground()
        };
        TERRACE_SHARES.get(from_ground).copied().filter(|_| inside)
    }
}

/// Plans the pillars of the cavern.
pub(crate) fn plan(cavern: &Cavern, w: (i32, i32)) -> Vec<Pillar> {
    let key = cavern.key ^ KEY;
    let first = TAU * unit(hash(key, PILLAR_SALT, -1, 0, 0), 0);
    let mut pillars: Vec<Pillar> = Vec::new();
    for k in 0..COUNT {
        let h = hash(key, PILLAR_SALT, k as i32, 0, 0);
        let out = OUT.0 + (OUT.1 - OUT.0) * unit(h, 0);
        let angle = first + k as f32 * TAU / COUNT as f32 + 0.7 * (unit(h, 24) - 0.5);
        // turned either way, a little more each time, until clear of la Fenêtre and the others
        let clear = |(x, z): (f32, f32)| {
            (x - w.0 as f32).hypot(z - w.1 as f32) >= FROM_WINDOW
                && pillars.iter().all(|p| (x - p.x).hypot(z - p.z) >= APART)
        };
        let turns = (0..40).map(|n| (n + 1) / 2 * if n % 2 == 0 { 1 } else { -1 });
        let Some((x, z)) = turns
            .map(|n| cavern.at(out, angle + n as f32 * 0.1))
            .find(|&at| clear(at))
        else {
            continue;
        };
        pillars.push(Pillar::new(cavern, key, k, x, z, mix(h)));
    }
    pillars
}

impl Pillar {
    fn new(cavern: &Cavern, key: u64, k: usize, x: f32, z: f32, h: u64) -> Self {
        let site = cavern.site();
        let radius = RADIUS.0 + (RADIUS.1 - RADIUS.0) * unit(h, 0);
        let (r, angle) = cavern.polar(x, z);
        let (under, _) = cavern.underside(x as i32, z as i32, r, cavern.base(angle));
        let lo = LAKE_TOP - 16;
        let v = k as f32 * 977.0;
        let salt = draw(site, key ^ k as u64);
        let rows: Vec<[f32; 3]> = (lo..=SLAB_TOP)
            .map(|y| {
                let yf = y as f32;
                let swell: f32 = SWELLS
                    .iter()
                    .enumerate()
                    .map(|(n, &(spacing, weight))| {
                        weight * plane(site, salt ^ n as u64, spacing, yf, v)
                    })
                    .sum();
                let (top, over) = TOP_FLARE;
                let t = (yf - (under as f32 - over)) / over;
                let top = if t > 0.0 {
                    top * t.min(1.0).powf(2.2)
                } else {
                    0.0
                };
                let (foot, over) = FOOT_FLARE;
                let t = ((LAKE_TOP as f32 + over) - yf) / over;
                let foot = if t > 0.0 {
                    foot * t.min(1.3).powi(2)
                } else {
                    0.0
                };
                let (wander, spacing) = WANDER;
                [
                    x + wander * plane(site, salt ^ 7, spacing, yf, v),
                    z + wander * plane(site, salt ^ 8, spacing, yf, v),
                    radius * (1.0 + swell) + top + foot,
                ]
            })
            .collect();
        // the terraces, apart, from candidates drawn down the rows
        let count = TERRACES.0 + h % (TERRACES.1 - TERRACES.0 + 1);
        let mut terraces: Vec<Terrace> = Vec::new();
        for n in 0..40 {
            if terraces.len() as u64 == count {
                break;
            }
            let t = hash(key, TERRACE_SALT, k as i32, n, 0);
            let (low, high) = TERRACE_ROWS;
            let y = low + (unit(t, 0) * (high - low) as f32) as i32;
            if terraces.iter().any(|o| (o.y - y).abs() < TERRACES_APART) {
                continue;
            }
            terraces.push(Terrace {
                y,
                out: TERRACE_OUT.0 + (TERRACE_OUT.1 - TERRACE_OUT.0) * unit(t, 24),
                noise: Circle::new(site, salt ^ (100 + n as u64), 7),
                upright: y < DIVIDE_Y,
            });
        }
        let out = terraces.iter().map(|t| t.out).fold(0.0, f32::max);
        let reach = rows
            .iter()
            .map(|&[ax, az, r]| (ax - x).hypot(az - z) + r)
            .fold(0.0, f32::max)
            + out
            + 1.0;
        let reach_over = |from: i32, to: i32| {
            rows[(from - lo) as usize..=(to - lo) as usize]
                .iter()
                .map(|&[ax, az, r]| (ax - x).hypot(az - z) + r)
                .fold(0.0, f32::max)
        };
        let flare_reach = reach_over(under - 40, under);
        let body_reach = reach_over(under - 170, under - 40);
        Self {
            x,
            z,
            key,
            lo,
            rows,
            terraces,
            reach,
            flare_reach,
            body_reach,
        }
    }

    /// Whether the column `(x, z)` is within its reach.
    pub(crate) fn holds(&self, x: i32, z: i32) -> bool {
        (x as f32 - self.x).hypot(z as f32 - self.z) < self.reach
    }

    /// Its axis and radius at `y`.
    pub(crate) fn row(&self, y: i32) -> Option<[f32; 3]> {
        let i = usize::try_from(y - self.lo).ok()?;
        self.rows.get(i).copied()
    }

    /// How far its terrace `t` reaches from its axis at `y`, at the angle `angle` from it.
    fn terrace_reach(&self, t: &Terrace, y: i32, angle: f32) -> Option<f32> {
        let share = t.share(y)?;
        let [.., r] = self.row(y)?;
        Some(r + t.out * share * (0.78 + 0.22 * t.noise.at(angle)))
    }

    /// The ground's row of a terrace in the column `(x, z)`, if the terrace's ground holds it
    /// at least a block and a half from the pillar and from its edge: where a tree may stand.
    pub(crate) fn on_terrace(&self, t: &Terrace, x: i32, z: i32) -> bool {
        let y = t.ground();
        let Some([ax, az, r]) = self.row(y) else {
            return false;
        };
        let (dx, dz) = (x as f32 - ax, z as f32 - az);
        let d = dx.hypot(dz);
        self.terrace_reach(t, y, dz.atan2(dx))
            .is_some_and(|reach| d > r + 1.5 && d < reach - 1.5)
    }

    /// Its cell at `(x, y, z)`, if it has one there: its rock, its terraces' rock and ground, and
    /// the plants on them.
    pub(crate) fn cell(&self, cavern: &Cavern, x: i32, y: i32, z: i32) -> Option<Cell> {
        let [ax, az, r] = self.row(y)?;
        let (dx, dz) = (x as f32 - ax, z as f32 - az);
        let d = dx.hypot(dz);
        if d < r {
            let face = d > r - 1.3;
            let site = cavern.site();
            let (salt, spacing, over) = MOSS;
            let mossy = face
                && y > MOSS_DOWN
                && plane(site, salt, spacing, x as f32 + z as f32 * 0.7, y as f32) > over;
            let (every, basalt) = BANDS;
            return Some(Cell::Face(if mossy {
                Material::Moss
            } else if (y + (x + z).rem_euclid(3)).rem_euclid(every) < basalt {
                Material::Basalt
            } else {
                Material::Stone(Stone::Slate)
            }));
        }
        for t in &self.terraces {
            if (y - t.y).abs() > 2 {
                continue;
            }
            let angle = dz.atan2(dx);
            if let Some(reach) = self.terrace_reach(t, y, angle) {
                if d < reach {
                    let ground = y == t.ground();
                    let material = match (ground, t.upright) {
                        (true, true) => Material::Grass,
                        (true, false) => Material::Underturf,
                        (false, true) if y == t.y => Material::Dirt,
                        (false, false) if y == t.y => Material::Dirt,
                        _ => Material::Stone(Stone::Slate),
                    };
                    return Some(Cell::Face(material));
                }
            } else if y == t.plants() {
                let ground = t.ground();
                let reach = self.terrace_reach(t, ground, angle)?;
                let [.., rg] = self.row(ground)?;
                let h = hash(self.key, PLANT_SALT, x, y, z);
                if d < reach - 0.6 && d > rg + 0.3 && h.is_multiple_of(PLANT_ONE_IN) {
                    let material = match (t.upright, (h >> 8) % 4) {
                        (true, 0) => Material::Fern,
                        (true, _) => Material::TallGrass,
                        (false, 0) => Material::HangingFern,
                        (false, _) => Material::HangingGrass,
                    };
                    return Some(Cell::Put(material));
                }
            }
        }
        None
    }
}
