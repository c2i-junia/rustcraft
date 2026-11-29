//! Where the abyss opens, and the bands and regions it fills.

use std::f64::consts::TAU;

use crate::{column, FLOOR_Y, GALLERY_TOP, LIQUID_MARGIN, MOUTH_MAX, REACH, REGION_TOP};

/// The candidates drawn from the seed.
pub const ATTEMPTS: u64 = 200;
/// How far from the origin a candidate is, at least and at most.
pub const NEAREST: u32 = 800;
pub const FARTHEST: u32 = 1100;
/// How far around a candidate its wetness is read.
pub const DRY_REACH: i32 = 216;
/// How near a reserved box a candidate may not be, in x and z to its nearest point.
pub const KEEP_OUT: f64 = 264.0;
/// The spacing of the grid the wetness is read on, 9 by 9.
const WET_STEP: i32 = 54;

/// The site of the abyss: its centre column, the phases of its wall's waver and the turn of its
/// ramps, waterfalls and ledges, in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub x: i32,
    pub z: i32,
    pub phases: [f32; 2],
    pub turn: f32,
}

/// A box of cells: its min and max, both included.
pub type Box3 = ([i32; 3], [i32; 3]);

/// The bands of the abyss, from the top down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Band {
    Rim,
    HangingWoods,
}

/// SplitMix64's finaliser.
pub(crate) fn mix(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The candidate `i` of `seed`, `NEAREST` to `FARTHEST` blocks from the origin.
fn candidate(seed: u64, i: u64) -> (i32, i32) {
    let hash = mix(seed ^ mix(i));
    let angle = (hash & 0xFFFF) as f64 / 65536.0 * TAU;
    let distance = f64::from(NEAREST) + ((hash >> 16) % u64::from(FARTHEST - NEAREST + 1)) as f64;
    (
        (distance * angle.cos()).round() as i32,
        (distance * angle.sin()).round() as i32,
    )
}

/// How many points of the grid around `(x, z)` have their surface under the sea level.
fn wetness(x: i32, z: i32, surface: &impl Fn(i32, i32) -> i32, sea_level: i32) -> u32 {
    let steps = DRY_REACH / WET_STEP;
    let mut wet = 0;
    for i in -steps..=steps {
        for j in -steps..=steps {
            let (dx, dz) = (i * WET_STEP, j * WET_STEP);
            if dx * dx + dz * dz <= DRY_REACH * DRY_REACH && surface(x + dx, z + dz) < sea_level {
                wet += 1;
            }
        }
    }
    wet
}

/// Whether `(x, z)` is nearer than `KEEP_OUT` to the box, in x and z.
fn near(x: i32, z: i32, (min, max): &Box3) -> bool {
    let gap = |p: i32, lo: i32, hi: i32| {
        let (centre, half) = (
            (f64::from(lo) + f64::from(hi)) / 2.0,
            (f64::from(hi) - f64::from(lo)) / 2.0,
        );
        ((f64::from(p) - centre).abs() - half).max(0.0)
    };
    gap(x, min[0], max[0]).hypot(gap(z, min[2], max[2])) < KEEP_OUT
}

/// An angle in `[0, TAU)` drawn from the seed.
fn phase(seed: u64, n: u64) -> f32 {
    let value = ((mix(seed ^ mix(ATTEMPTS + n)) >> 11) as f64 / (1u64 << 53) as f64 * TAU) as f32;
    if value < TAU as f32 {
        value
    } else {
        0.0
    }
}

/// The site of the abyss in the world of `seed`, whose surface height is `surface`: the first
/// candidate with no water around it and far enough from every `reserved` box, else the least
/// wet of those far enough (the first candidate when none is).
pub fn site(
    seed: u64,
    surface: impl Fn(i32, i32) -> i32,
    sea_level: i32,
    reserved: &[Box3],
) -> Site {
    let mut best: Option<((i32, i32), u32)> = None;
    for i in 0..ATTEMPTS {
        let (x, z) = candidate(seed, i);
        if reserved.iter().any(|b| near(x, z, b)) {
            continue;
        }
        let wet = wetness(x, z, &surface, sea_level);
        if best.is_none_or(|(_, least)| wet < least) {
            best = Some(((x, z), wet));
        }
        if wet == 0 {
            break;
        }
    }
    let (x, z) = best.map_or_else(|| candidate(seed, 0), |(at, _)| at);
    Site {
        x,
        z,
        phases: [phase(seed, 0), phase(seed, 1)],
        turn: phase(seed, 2),
    }
}

/// The boxes the abyss may change: the shaft, which holds the liquid margin of the highest tiers,
/// and the galleries.
pub fn regions(site: &Site) -> [Box3; 2] {
    let around = |reach: i32, bottom: i32, top: i32| {
        (
            [site.x - reach, bottom, site.z - reach],
            [site.x + reach, top, site.z + reach],
        )
    };
    [
        around(MOUTH_MAX + LIQUID_MARGIN, FLOOR_Y, REGION_TOP),
        around(REACH, FLOOR_Y, GALLERY_TOP),
    ]
}

/// The band the cell is in: the Rim within the mouth's widest reach over y 0, the Hanging Woods
/// within `REACH` down to the floor.
pub fn band(site: &Site, x: i32, y: i32, z: i32) -> Option<Band> {
    let column = column(site, x, z);
    if (0..=REGION_TOP).contains(&y) && column.within(MOUTH_MAX) {
        Some(Band::Rim)
    } else if (FLOOR_Y..0).contains(&y) && column.within(REACH) {
        Some(Band::HangingWoods)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn the_bands_and_the_regions() {
        let b = |x, y| band(&TEST, x, y, 0);
        assert_eq!(
            [b(0, 10), b(231, 10), b(233, 10), b(300, 10)],
            [Some(Band::Rim), Some(Band::Rim), None, None]
        );
        assert_eq!(
            [b(0, -1), b(300, -100), b(321, -100), b(0, -257)],
            [
                Some(Band::HangingWoods),
                Some(Band::HangingWoods),
                None,
                None
            ]
        );
        assert_eq!(
            regions(&TEST),
            [
                ([-236, -256, -236], [236, 255, 236]),
                ([-320, -256, -320], [320, -72, 320])
            ]
        );
    }

    #[test]
    fn the_site_is_800_to_1100_blocks_out_dry_and_away_from_what_is_reserved() {
        let flat = |_: i32, _: i32| 70;
        for seed in 0..200 {
            let s = site(seed, flat, 62, &[]);
            assert_eq!((s.x, s.z), candidate(seed, 0));
            let d = f64::from(s.x * s.x + s.z * s.z).sqrt();
            assert!((799.0..=1101.0).contains(&d), "{seed}: {d}");
        }
        assert_eq!(site(7, flat, 62, &[]), site(7, flat, 62, &[]));
        // a candidate with water within 216 blocks, or a reserved box within 264, is passed over
        let (x0, z0) = candidate(3, 0);
        let wet = |x: i32, z: i32| {
            if (x - x0).abs() <= 216 && (z - z0).abs() <= 216 {
                61
            } else {
                70
            }
        };
        let s = site(3, wet, 62, &[]);
        assert_ne!((s.x, s.z), (x0, z0));
        let lair = ([x0 + 200, -66, z0 - 36], [x0 + 272, -36, z0 + 36]);
        let s = site(3, flat, 62, &[lair]);
        assert_ne!((s.x, s.z), (x0, z0));
        // a surface at the sea level holds no water
        assert_eq!(
            {
                let s = site(3, |_, _| 62, 62, &[]);
                (s.x, s.z)
            },
            (x0, z0)
        );
    }
}
