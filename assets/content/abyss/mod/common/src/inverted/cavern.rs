//! The cavern under la Dalle: its underside, its walls with their spires, and the great lake with
//! its islands.
//!
//! La Dalle's underside is `SLAB_BOTTOM` within 42 of la Fenêtre's centre (the bays' flat ring),
//! then drops, by 30 more out to 110 from it, and rolls in hills and dells up to 30 deep (four
//! noises, 46, 17, 7 and 4 blocks apart); within 70 of the wall it curves down into it, 125 at the
//! wall. The wall stands at `base(θ)`, 274 to 292 from the centre column, leaning in 14 toward la
//! Dalle, fluted, and spires hang from its top: ridges 12 to 40 across standing out of it by up
//! to 50 at the top, tapering to their tips, 120 to 300 blocks down, some near the lake. Its face
//! is moss down to about -585 (with glowing moss in it), then slate banded with basalt.
//!
//! The great lake fills the cavern's floor to `LAKE_TOP`, 2 to 4 deep over a bed of lake light
//! that shows through its water, a glow seen from the forest,
//! over 3 of slate; a few islands of rock rise out of it, grassed.

use std::f32::consts::TAU;

use super::{hash, smooth, unit, Pillar, BED_SKIN};
use crate::noise::{plane, Circle};
use crate::site::{draw, mix};
use crate::{Cell, Column, Material, Site, Stone, LAKE_TOP, SLAB_BOTTOM};

/// The wall's radius from the centre column: its mean and how much it wavers (`N(θ; 13)`).
const BASE: f32 = 283.0;
const BASE_WAVER: f32 = 9.0;
const BASE_NOISE: (u64, usize) = (0xDEE9_0001, 13);
/// How far the wall leans in at la Dalle, from the lake up.
const LEAN: f32 = 14.0;
/// The flutes down the wall: how deep, and their noise around (`N(θ; 520)`).
const FLUTE: f32 = 3.0;
const FLUTE_NOISE: (u64, usize) = (0xDEE9_0002, 520);
/// The underside: how far out of la Fenêtre's centre it is flat, then how much it drops out to
/// `DROP_OVER` more; its hills, their noises (salt, spacing, weight) and their depth.
const FLAT: f32 = 42.0;
const DROP: f32 = 30.0;
const DROP_OVER: f32 = 68.0;
const HILLS: [(u64, f32, f32); 4] = [
    (0xDEE9_0003, 46.0, 0.4),
    (0xDEE9_0004, 17.0, 0.28),
    (0xDEE9_000A, 7.0, 0.2),
    (0xDEE9_000B, 4.0, 0.12),
];
const HILL_DEPTH: f32 = 30.0;
const HILLS_OVER: f32 = 48.0;
/// The underside's curve down into the wall: from how far in, and how far down at the wall.
const CURVE: (f32, f32) = (70.0, 125.0);
/// Where the curve is too steep for turf: moss there.
const TURF_STEEP: f32 = 0.35;
/// The glowing moss on the underside: its noise's salt and spacing, and the value over which it
/// is.
const GLOWMOSS: (u64, f32, f32) = (0xDEE9_0005, 21.0, 0.52);
/// What hangs under the turf: one in so many columns.
const HANGING_GRASS_ONE_IN: u64 = 3;
const HANGING_FERN_ONE_IN: u64 = 11;
/// The spires hanging from the wall's top: how many, their half width (blocks along the wall),
/// how far they stand out at their top, the y down to which they stand out whole, and their tips.
const SPIRES: usize = 84;
const SPIRE_HALF: (f32, f32) = (6.0, 20.0);
const SPIRE_DEPTH: (f32, f32) = (14.0, 50.0);
const SPIRE_WHOLE: f32 = -585.0;
const SPIRE_TIP: (f32, f32) = (-775.0, -650.0);
/// The angular buckets the spires are sorted in, for a column to find those near it.
const BUCKETS: usize = 720;
/// The moss line down the wall: its mean y, how much it wavers (`N(θ; 23)`).
const MOSS_LINE: f32 = -585.0;
const MOSS_WAVER: f32 = 30.0;
const MOSS_NOISE: (u64, usize) = (0xDEE9_0006, 23);
const GLOW_IN_MOSS_ONE_IN: u64 = 23;
/// The basalt's bands in the wall: every so many rows, so many of basalt, wavering by a noise.
const BANDS: (i32, i32) = (23, 4);
const BAND_NOISE: (u64, usize) = (0xDEE9_0007, 9);
/// The lake's depth: its mean and how much it wavers (a noise, its salt and spacing).
const LAKE_DEPTH: (f32, f32) = (2.6, 0.9);
const LAKE_NOISE: (u64, f32) = (0xDEE9_0008, 23.0);
/// The islands: how many at most, their radius and height over the lake, how far from the fall,
/// a pillar and each other, and the noise on their ground.
const ISLANDS: usize = 6;
const ISLAND_RADIUS: (f32, f32) = (9.0, 20.0);
const ISLAND_HIGH: (f32, f32) = (3.0, 12.0);
const ISLAND_CLEAR: f32 = 26.0;
const ISLAND_NOISE: (u64, f32, f32) = (0xDEE9_0009, 7.0, 2.5);
/// The highest an island's ground rises over the lake.
pub(crate) const ISLAND_HIGHEST: i32 = 16;
/// The key of the cavern's hashes, and their salts.
const KEY: u64 = 0x4341_5645_524E_2121;
const HANGING_SALT: u64 = 1;
const SPIRE_SALT: u64 = 2;
const ISLAND_SALT: u64 = 3;
const MOSS_SALT: u64 = 4;

/// The cavern of a shape.
pub(crate) struct Cavern {
    pub(crate) key: u64,
    site: Site,
    /// La Fenêtre's centre column.
    pub(crate) w: (i32, i32),
    base: Circle,
    flutes: Circle,
    moss: Circle,
    bands: Circle,
    spires: Vec<Spire>,
    /// The spires near each angle (`BUCKETS` around).
    buckets: Vec<Vec<u16>>,
    pub(crate) islands: Vec<Island>,
}

/// A spire hanging from the wall's top: its angle from the centre column, its half width along
/// the wall, how far it stands out at its top, and its tip's y.
struct Spire {
    angle: f32,
    half: f32,
    depth: f32,
    tip: f32,
}

/// An island of the lake: its centre, radius and height over the lake.
pub(crate) struct Island {
    pub(crate) x: f32,
    pub(crate) z: f32,
    pub(crate) radius: f32,
    high: f32,
}

/// What a column near the wall needs of it: its base radius and flute, the spires near it and
/// how far along the wall from each, and its moss line.
#[derive(Debug)]
pub(crate) struct WallColumn {
    base: f32,
    flute: f32,
    spires: Vec<(u16, f32)>,
    moss: f32,
    band: i32,
}

/// The angular gap between two angles, in `[0, PI]`.
fn gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

impl Cavern {
    pub(crate) fn new(site: &Site, w: (i32, i32)) -> Self {
        let key = draw(site, KEY);
        let base = Circle::new(site, BASE_NOISE.0, BASE_NOISE.1);
        let spires: Vec<Spire> = (0..SPIRES as u64)
            .map(|k| {
                let h = hash(key, SPIRE_SALT, k as i32, 0, 0);
                let lerp = |(a, b): (f32, f32), t: f32| a + (b - a) * t;
                // the angles evenly spread, each moved by up to half a gap
                let angle = (k as f32 + unit(h, 0) - 0.5) * TAU / SPIRES as f32;
                Spire {
                    angle: angle.rem_euclid(TAU),
                    half: lerp(SPIRE_HALF, unit(h, 24)),
                    depth: lerp(SPIRE_DEPTH, unit(mix(h), 0)),
                    tip: lerp(SPIRE_TIP, unit(mix(h), 24).powf(0.7)),
                }
            })
            .collect();
        let mut buckets = vec![Vec::new(); BUCKETS];
        for (i, s) in spires.iter().enumerate() {
            let reach = s.half / (BASE - BASE_WAVER - LEAN) + TAU / BUCKETS as f32;
            for (b, bucket) in buckets.iter_mut().enumerate() {
                let angle = (b as f32 + 0.5) * TAU / BUCKETS as f32;
                if gap(angle, s.angle) <= reach + TAU / BUCKETS as f32 {
                    bucket.push(i as u16);
                }
            }
        }
        Self {
            key,
            site: *site,
            w,
            base,
            flutes: Circle::new(site, FLUTE_NOISE.0, FLUTE_NOISE.1),
            moss: Circle::new(site, MOSS_NOISE.0, MOSS_NOISE.1),
            bands: Circle::new(site, BAND_NOISE.0, BAND_NOISE.1),
            spires,
            buckets,
            islands: Vec::new(),
        }
    }

    /// The wall's radius at the lake, at the angle `angle` from the centre column: the cavern's
    /// air never reaches past it.
    pub(crate) fn base(&self, angle: f32) -> f32 {
        BASE + BASE_WAVER * self.base.at(angle)
    }

    /// The site the cavern is drawn from.
    pub(crate) fn site(&self) -> &Site {
        &self.site
    }

    /// The point `out` from the centre column at the angle `angle`.
    pub(crate) fn at(&self, out: f32, angle: f32) -> (f32, f32) {
        (
            self.site.x as f32 + out * angle.cos(),
            self.site.z as f32 + out * angle.sin(),
        )
    }

    /// The point `(x, z)`'s distance and angle from the centre column.
    pub(crate) fn polar(&self, x: f32, z: f32) -> (f32, f32) {
        let (dx, dz) = (x - self.site.x as f32, z - self.site.z as f32);
        (dx.hypot(dz), dz.atan2(dx))
    }

    /// La Dalle's lowest cell in the column `(x, z)`, `r` from the centre column whose wall's
    /// base radius is `base`, and how far into the curve down to the wall it is (0 to 1, or
    /// under 0 out of it).
    pub(crate) fn underside(&self, x: i32, z: i32, r: f32, base: f32) -> (i32, f32) {
        let d = ((x - self.w.0) as f32).hypot((z - self.w.1) as f32);
        if d <= FLAT {
            return (SLAB_BOTTOM, -1.0);
        }
        let drop = DROP * smooth((d - FLAT) / DROP_OVER);
        let hills: f32 = HILLS
            .iter()
            .map(|&(salt, spacing, weight)| {
                weight * plane(&self.site, salt, spacing, x as f32, z as f32)
            })
            .sum();
        let depth = HILL_DEPTH * smooth((d - FLAT) / HILLS_OVER) * (0.5 + 0.5 * hills);
        let (inward, down) = CURVE;
        let curve = (r - (base - inward)) / inward;
        let fall = if curve > 0.0 {
            down * curve * curve
        } else {
            0.0
        };
        (
            (SLAB_BOTTOM as f32 - drop - depth - fall).floor() as i32,
            curve,
        )
    }

    /// The block of the underside at `(x, under, z)`, `curve` into the curve down to the wall,
    /// and what hangs under it.
    pub(crate) fn ground(
        &self,
        x: i32,
        z: i32,
        under: i32,
        curve: f32,
    ) -> (Option<Material>, Option<Material>) {
        let (salt, spacing, over) = GLOWMOSS;
        let glow = plane(&self.site, salt, spacing, x as f32, z as f32) > over;
        let h = hash(self.key, HANGING_SALT, x, under, z);
        let turf = if glow {
            Material::Glowmoss
        } else if curve > TURF_STEEP {
            Material::Moss
        } else {
            Material::Underturf
        };
        let hanging = match turf {
            Material::Underturf if h.is_multiple_of(HANGING_FERN_ONE_IN) => {
                Some(Material::HangingFern)
            }
            Material::Underturf | Material::Glowmoss
                if (h >> 8).is_multiple_of(HANGING_GRASS_ONE_IN) =>
            {
                Some(Material::HangingGrass)
            }
            _ => None,
        };
        (Some(turf), hanging)
    }

    /// The wall's terms for a column `r` from the centre column at `angle`, whose base radius is
    /// `base`, if the wall may reach it.
    pub(crate) fn wall_column(&self, r: f32, angle: f32, base: f32) -> Option<WallColumn> {
        let bucket = ((angle.rem_euclid(TAU) / TAU * BUCKETS as f32) as usize).min(BUCKETS - 1);
        let spires: Vec<(u16, f32)> = self.buckets[bucket]
            .iter()
            .filter_map(|&i| {
                let s = &self.spires[i as usize];
                let along = gap(angle, s.angle) * base;
                (along < s.half).then_some((i, along))
            })
            .collect();
        let most = spires
            .iter()
            .map(|&(i, _)| self.spires[i as usize].depth)
            .fold(0.0, f32::max);
        if r < base - LEAN - FLUTE - most - 1.0 {
            return None;
        }
        Some(WallColumn {
            base,
            flute: self.flutes.at(angle),
            spires,
            moss: MOSS_LINE + MOSS_WAVER * self.moss.at(angle),
            band: (BANDS.0 as f32 * self.bands.at(angle)).round() as i32,
        })
    }

    /// The wall's radius at `y` in the column of `wall`.
    pub(crate) fn wall_radius(&self, wall: &WallColumn, y: i32) -> f32 {
        let y = y as f32;
        let up = ((y - LAKE_TOP as f32) / (SLAB_BOTTOM - LAKE_TOP) as f32).clamp(0.0, 1.0);
        let mut radius = wall.base - LEAN * up - FLUTE * (0.5 + 0.5 * wall.flute);
        for &(i, along) in &wall.spires {
            let s = &self.spires[i as usize];
            let whole = ((y - s.tip) / (SPIRE_WHOLE - s.tip)).clamp(0.0, 1.0);
            if whole <= 0.0 {
                continue;
            }
            let half = s.half * whole.sqrt();
            if along >= half {
                continue;
            }
            let out = s.depth * whole * (1.0 - along / half).powf(1.3);
            radius = radius.min(wall.base - LEAN * up - out);
        }
        radius
    }

    /// The wall's rock at `y` of `column`, if it is there: moss on its face down to the moss
    /// line, with glowing moss in it; slate under it, banded with basalt.
    pub(crate) fn wall_cell(&self, wall: &WallColumn, column: &Column, y: i32) -> Option<Material> {
        let radius = self.wall_radius(wall, y);
        if column.r < radius {
            return None;
        }
        let face = column.r < radius + 1.2;
        if face && (y as f32) > wall.moss {
            let h = hash(self.key, MOSS_SALT, column.x, y, column.z);
            return Some(if h.is_multiple_of(GLOW_IN_MOSS_ONE_IN) {
                Material::Glowmoss
            } else {
                Material::Moss
            });
        }
        let (every, basalt) = BANDS;
        Some(if (y + wall.band).rem_euclid(every) < basalt {
            Material::Basalt
        } else {
            Material::Stone(Stone::Slate)
        })
    }

    /// The lake's bed (its lake light) in the column `(x, z)`.
    pub(crate) fn bed(&self, x: i32, z: i32) -> i32 {
        let (mean, waver) = LAKE_DEPTH;
        let n = plane(&self.site, LAKE_NOISE.0, LAKE_NOISE.1, x as f32, z as f32);
        LAKE_TOP - (mean + waver * n).round() as i32
    }

    /// Plans the islands: in the lake, clear of the fall, the pillars and each other.
    pub(crate) fn plan_islands(&mut self, pillars: &[Pillar], fall: (i32, i32)) {
        let mut islands: Vec<Island> = Vec::new();
        for k in 0..ISLANDS as i32 * 8 {
            if islands.len() == ISLANDS {
                break;
            }
            let h = hash(self.key, ISLAND_SALT, k, 0, 0);
            let lerp = |(a, b): (f32, f32), t: f32| a + (b - a) * t;
            let radius = lerp(ISLAND_RADIUS, unit(h, 0));
            let high = lerp(ISLAND_HIGH, unit(h, 24));
            let angle = TAU * unit(mix(h), 0);
            let out = 40.0 + 190.0 * unit(mix(h), 24).sqrt();
            let (x, z) = (
                self.site.x as f32 + out * angle.cos(),
                self.site.z as f32 + out * angle.sin(),
            );
            let reach = radius * 1.3;
            let clear = (x - fall.0 as f32).hypot(z - fall.1 as f32) > reach + ISLAND_CLEAR
                && out + reach < self.base(angle) - LEAN - 30.0
                && pillars
                    .iter()
                    .all(|p| (x - p.x).hypot(z - p.z) > reach + p.reach + 10.0)
                && islands
                    .iter()
                    .all(|i| (x - i.x).hypot(z - i.z) > reach + i.radius * 1.3 + 12.0);
            if clear {
                islands.push(Island { x, z, radius, high });
            }
        }
        self.islands = islands;
    }

    /// The ground's top of the island in the column `(x, z)`, if one rises over its bed there.
    pub(crate) fn island(&self, x: i32, z: i32) -> Option<i32> {
        let (salt, spacing, waver) = ISLAND_NOISE;
        self.islands.iter().find_map(|i| {
            let d = (x as f32 - i.x).hypot(z as f32 - i.z);
            if d > i.radius * 1.3 {
                return None;
            }
            let shape = 1.0 - (d / i.radius).powi(2);
            let n = plane(&self.site, salt, spacing, x as f32, z as f32);
            let g = LAKE_TOP as f32 - 3.0 + (i.high + 3.0) * shape + waver * n;
            let g = (g.floor() as i32).min(LAKE_TOP + ISLAND_HIGHEST);
            (g > self.bed(x, z)).then_some(g)
        })
    }

    /// The lake's cell at `y` (at most `ISLAND_HIGHEST` over `LAKE_TOP`) of a column whose bed is
    /// `bed` and island's ground `island`: the island's rock, grassed over the water; the water;
    /// the bed's lake light and the slate under it. None under that, nor in the air.
    pub(crate) fn lake_cell(
        &self,
        bed: i32,
        island: Option<i32>,
        _column: &Column,
        y: i32,
    ) -> Option<Cell> {
        if y < bed - BED_SKIN {
            return None;
        }
        if let Some(g) = island {
            if y <= g {
                let material = if g > LAKE_TOP && y == g {
                    Material::Grass
                } else if g > LAKE_TOP && y >= g - 2 {
                    Material::Dirt
                } else {
                    Material::Stone(Stone::Slate)
                };
                return Some(Cell::Face(material));
            }
        }
        if y > LAKE_TOP {
            return None;
        }
        Some(if y > bed {
            Cell::Put(Material::Water)
        } else if y == bed {
            Cell::Face(Material::LakeLight)
        } else {
            Cell::Face(Material::Stone(Stone::Slate))
        })
    }
}
