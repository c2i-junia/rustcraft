//! Where the abyss opens, and the bands and regions it fills.

use std::f64::consts::TAU;

use crate::{DEEP_FLOOR_Y, FLOOR_Y, REACH, REGION_TOP, SLAB_TOP, VEIL_BOTTOM, WINDOW_DISTANCE};

/// The candidates drawn from the seed.
pub const ATTEMPTS: u64 = 200;
/// How far from the origin a candidate is, at least and at most.
pub const NEAREST: u32 = 800;
pub const FARTHEST: u32 = 1100;
/// How far around a candidate its wetness is read.
pub const DRY_REACH: i32 = 300;
/// How near a reserved box a candidate may not be, in x and z to its nearest point.
pub const KEEP_OUT: f64 = 350.0;
/// How far from the centre column the bands reach.
pub const BAND_REACH: i32 = 330;
/// The spacing of the grid the wetness is read on, 9 by 9.
const WET_STEP: i32 = 54;

/// The site of the abyss: its centre column, and two phases and a turn, in radians, drawn from
/// the seed: the hashes of the shape (`draw`) start from them, and the ledges turn by `turn`.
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
    /// Under the Lagoon, over la Dalle.
    DrownedCaves,
    /// Under la Dalle.
    InvertedForest,
}

/// SplitMix64's finaliser.
pub(crate) fn mix(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A number drawn from the site's phases and turn and `n`.
pub(crate) fn draw(site: &Site, n: u64) -> u64 {
    let [p0, p1] = site.phases.map(|p| u64::from(p.to_bits()));
    mix(p0 ^ mix(p1 ^ mix(u64::from(site.turn.to_bits()) ^ mix(n))))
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

/// How many points of the grid around `(x, z)` have their surface under the sea level, counted
/// up to `most`: past it, the rest of the grid is not read (each point is a call to the engine).
fn wetness(x: i32, z: i32, surface: &impl Fn(i32, i32) -> i32, sea_level: i32, most: u32) -> u32 {
    let steps = DRY_REACH / WET_STEP;
    let mut wet = 0;
    for i in -steps..=steps {
        for j in -steps..=steps {
            let (dx, dz) = (i * WET_STEP, j * WET_STEP);
            if dx * dx + dz * dz <= DRY_REACH * DRY_REACH && surface(x + dx, z + dz) < sea_level {
                wet += 1;
                if wet >= most {
                    return wet;
                }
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
        // a candidate as wet as the least wet so far cannot be it: it is read no further
        let least = best.map_or(u32::MAX, |(_, least)| least);
        let wet = wetness(x, z, &surface, sea_level, least);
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

/// The box the abyss may change: `REACH` around the centre column, from the floor to the top.
pub fn regions(site: &Site) -> [Box3; 1] {
    [(
        [site.x - REACH, DEEP_FLOOR_Y, site.z - REACH],
        [site.x + REACH, REGION_TOP, site.z + REACH],
    )]
}

/// The centre column of la Fenêtre, `WINDOW_DISTANCE` from the centre column at an angle drawn
/// from the site.
pub fn window_centre(site: &Site) -> (i32, i32) {
    let angle = (draw(site, 0xF0E7_2E17) >> 11) as f64 / (1u64 << 53) as f64 * TAU;
    (
        site.x + (f64::from(WINDOW_DISTANCE) * angle.cos()).round() as i32,
        site.z + (f64::from(WINDOW_DISTANCE) * angle.sin()).round() as i32,
    )
}

/// The column of the Salle du Seuil's door: `HALL_DOOR_DISTANCE` from la Fenêtre's centre,
/// toward the centre column. Its floor is la Dalle's top (`SLAB_TOP`): the door's air is from
/// `SLAB_TOP + 1` to `SLAB_TOP + 4`.
pub fn hall_door(site: &Site) -> (i32, i32) {
    let (wx, wz) = window_centre(site);
    let (dx, dz) = (f64::from(site.x - wx), f64::from(site.z - wz));
    let length = dx.hypot(dz).max(1.0);
    let d = f64::from(crate::HALL_DOOR_DISTANCE);
    (
        wx + (dx / length * d).round() as i32,
        wz + (dz / length * d).round() as i32,
    )
}

/// The band the cell is in, within `BAND_REACH` of the centre column: the Rim from the bottom
/// of the Veil up, the Hanging Woods under it down to the floor, the drowned caves under it
/// down to la Dalle, and the Forêt renversée under la Dalle.
pub fn band(site: &Site, x: i32, y: i32, z: i32) -> Option<Band> {
    let (dx, dz) = (
        i64::from(x) - i64::from(site.x),
        i64::from(z) - i64::from(site.z),
    );
    if dx * dx + dz * dz >= i64::from(BAND_REACH) * i64::from(BAND_REACH) {
        None
    } else if (VEIL_BOTTOM..=REGION_TOP).contains(&y) {
        Some(Band::Rim)
    } else if (FLOOR_Y..VEIL_BOTTOM).contains(&y) {
        Some(Band::HangingWoods)
    } else if (SLAB_TOP + 1..FLOOR_Y).contains(&y) {
        Some(Band::DrownedCaves)
    } else if (DEEP_FLOOR_Y..=SLAB_TOP).contains(&y) {
        Some(Band::InvertedForest)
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
        let b = |x, y| band(&TEST_SITE, x, y, 0);
        assert_eq!(
            [
                b(0, 10),
                b(329, 10),
                b(330, 10),
                b(0, -90),
                b(0, 255),
                b(0, 256)
            ],
            [
                Some(Band::Rim),
                Some(Band::Rim),
                None,
                Some(Band::Rim),
                Some(Band::Rim),
                None
            ]
        );
        assert_eq!(
            [
                b(0, -91),
                b(300, -200),
                b(331, -100),
                b(0, -256),
                b(0, -257),
                b(0, -391),
                b(0, -392),
                b(0, -816),
                b(0, -817)
            ],
            [
                Some(Band::HangingWoods),
                Some(Band::HangingWoods),
                None,
                Some(Band::HangingWoods),
                Some(Band::DrownedCaves),
                Some(Band::DrownedCaves),
                Some(Band::InvertedForest),
                Some(Band::InvertedForest),
                None
            ]
        );
        assert_eq!(regions(&TEST_SITE), [([-340, -816, -340], [340, 255, 340])]);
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
        // a candidate with water within 300 blocks, or a reserved box within 350, is passed over
        let (x0, z0) = candidate(3, 0);
        let wet = |x: i32, z: i32| {
            if (x - x0).abs() <= 300 && (z - z0).abs() <= 300 {
                61
            } else {
                70
            }
        };
        let s = site(3, wet, 62, &[]);
        assert_ne!((s.x, s.z), (x0, z0));
        let lair = ([x0 + 280, -66, z0 - 36], [x0 + 352, -36, z0 + 36]);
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

    #[test]
    fn the_site_reads_less_of_the_ground_but_is_the_least_wet_first_candidate() {
        // a sea with islands, where no candidate is dry: every one is read
        let ground = |x: i32, z: i32| {
            let h = mix((x.div_euclid(40) as u64) << 32 | z.div_euclid(40) as u32 as u64);
            if h % 7 < (x.unsigned_abs() + z.unsigned_abs()) as u64 % 5 {
                70
            } else {
                50
            }
        };
        let calls = std::cell::Cell::new(0);
        let counted = |x, z| {
            calls.set(calls.get() + 1);
            ground(x, z)
        };
        for seed in 0..40 {
            calls.set(0);
            let s = site(seed, counted, 62, &[]);
            let read = calls.replace(0);
            // the least wet, the first of them, every grid read whole
            let mut best: Option<((i32, i32), u32)> = None;
            for i in 0..ATTEMPTS {
                let (x, z) = candidate(seed, i);
                let wet = wetness(x, z, &counted, 62, u32::MAX);
                if best.is_none_or(|(_, least)| wet < least) {
                    best = Some(((x, z), wet));
                }
            }
            let ((x, z), least) = best.expect("a candidate");
            assert!(least > 0, "{seed}: a dry candidate");
            assert_eq!((s.x, s.z), (x, z), "{seed}");
            assert!(read < calls.get(), "{seed}: {read} of {}", calls.get());
        }
    }
}
