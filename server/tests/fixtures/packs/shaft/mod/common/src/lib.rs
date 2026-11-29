//! The shaft of the Abyss, which the pack's worldgen carves and its gameplay finds: where it
//! is (`site`), and what each cell of it holds (`cell`). A plain library, without the SDK, so
//! that its tests run natively.
//!
//! The shaft is a column of air of radius `AIR_RADIUS` in a wall of rock `WALL` thick, under the
//! surface block `top` of its centre. Depths are counted down from `top`: a seal at
//! `MOUTH_SEAL`, the Drizzle (slate) over `DRIZZLE`, a seal at `SECOND_SEAL`, the Glass
//! (glassrock) over `GLASS`, with lamps on its wall, and a floor at `FLOOR`, with moth nests.
//! A stair of one step per sixteenth of a turn winds down along the wall; at a seal's level its
//! step is a landing cut into the wall, so that the seal stays whole.

use std::f64::consts::TAU;
use std::ops::RangeInclusive;

/// The radius of the air of the shaft, in blocks: the cells nearer its centre than this.
pub const AIR_RADIUS: i32 = 6;
/// The thickness of the wall of rock around the air.
pub const WALL: i32 = 2;
/// The depth of the seal of the mouth, below `top`.
pub const MOUTH_SEAL: i32 = 1;
/// The depths of the Drizzle, the stratum of slate.
pub const DRIZZLE: RangeInclusive<i32> = 2..=25;
/// The depth of the second seal, between the two strata.
pub const SECOND_SEAL: i32 = 26;
/// The depths of the Glass, the stratum of glassrock.
pub const GLASS: RangeInclusive<i32> = 27..=50;
/// The depth of the floor.
pub const FLOOR: i32 = 51;

/// The radius of the shaft, wall included.
const OUTER: i32 = AIR_RADIUS + WALL;
/// The inner radius of the ring of the stair, along the wall.
const STAIR_INNER: i32 = 4;
/// The steps of one turn of the stair.
const SECTORS: i32 = 16;
/// The candidates for the site, tried in turn.
const CANDIDATES: u64 = 16;
/// The distances of the candidates from the origin, in blocks: within 160 to 320 once
/// rounded to whole blocks.
const NEAREST: u64 = 161;
const FARTHEST: u64 = 319;
/// The heights of the surface a site may have: above the seas, below the peaks.
const SURFACE: RangeInclusive<i32> = 64..=110;
/// The levels of the Glass between two rings of lamps, and the level of a ring among them.
const LAMP_SPACING: i32 = 8;
const LAMP_LEVEL: i32 = 3;
/// Where the lamps of a ring are, from the centre: in the wall, facing the air.
const LAMPS: [(i32, i32); 4] = [
    (AIR_RADIUS, 0),
    (-AIR_RADIUS, 0),
    (0, AIR_RADIUS),
    (0, -AIR_RADIUS),
];
/// Where the nests are in the floor, from the centre.
const NESTS: [(i32, i32); 2] = [(3, 0), (-3, 0)];

/// Where the shaft is: the column `(x, z)` of its centre and the height `top` of the surface
/// block there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub x: i32,
    pub z: i32,
    pub top: i32,
}

/// A stratum of the shaft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stratum {
    /// The upper one, of slate, between the two seals.
    Drizzle,
    /// The lower one, of glassrock, with its lamps and its nests.
    Glass,
}

/// What a cell of the world holds once the shaft is carved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// What the world generated: the cell is out of the shaft.
    Keep,
    Air,
    /// The rock of a stratum: the wall, the steps and the floor.
    Rock(Stratum),
    Seal,
    Lamp,
    Nest,
}

/// The site of the shaft in the world of `seed`, whose surface block of the column `(x, z)` is
/// at `surface(x, z)`: the first of 16 candidates, 160 to 320 blocks from the origin, whose
/// surface is between 64 and 110. When none is, the first one.
pub fn site(seed: u64, surface: impl Fn(i32, i32) -> i32) -> Site {
    let (x, z) = (0..CANDIDATES)
        .map(|i| candidate(seed, i))
        .find(|&(x, z)| SURFACE.contains(&surface(x, z)))
        .unwrap_or_else(|| candidate(seed, 0));
    Site {
        x,
        z,
        top: surface(x, z),
    }
}

/// The stratum the cell `(x, y, z)` is in, if it is in the shaft (its wall included) and in
/// one.
pub fn stratum(site: &Site, x: i32, y: i32, z: i32) -> Option<Stratum> {
    let (dx, dz, depth) = (x - site.x, z - site.z, site.top - y);
    if dx * dx + dz * dz >= OUTER * OUTER {
        None
    } else if DRIZZLE.contains(&depth) {
        Some(Stratum::Drizzle)
    } else if GLASS.contains(&depth) {
        Some(Stratum::Glass)
    } else {
        None
    }
}

/// What the cell `(x, y, z)` holds once the shaft of `site` is carved.
pub fn cell(site: &Site, x: i32, y: i32, z: i32) -> Cell {
    let (dx, dz, depth) = (x - site.x, z - site.z, site.top - y);
    let r2 = dx * dx + dz * dz;
    if !(MOUTH_SEAL..=FLOOR).contains(&depth) || r2 >= OUTER * OUTER {
        return Cell::Keep;
    }
    let rock = Cell::Rock(rock(depth));
    if r2 >= AIR_RADIUS * AIR_RADIUS {
        return if is_lamp(dx, dz, depth) {
            Cell::Lamp
        } else if is_landing_headroom(dx, dz, depth) {
            Cell::Air
        } else {
            rock
        };
    }
    if depth == FLOOR {
        return if NESTS.contains(&(dx, dz)) {
            Cell::Nest
        } else {
            rock
        };
    }
    // a seal is a whole disc, so that only its keys open it: at its level, the step is a
    // landing cut into the wall (`is_landing_headroom`)
    if depth == MOUTH_SEAL || depth == SECOND_SEAL {
        return Cell::Seal;
    }
    // the step of this level
    if r2 >= STAIR_INNER * STAIR_INNER && sector(dx, dz) == depth % SECTORS {
        rock
    } else {
        Cell::Air
    }
}

/// The cells of the shaft, as a box from its lowest corner to its highest, both included.
pub fn region(site: &Site) -> ([i32; 3], [i32; 3]) {
    (
        [site.x - OUTER + 1, site.top - FLOOR, site.z - OUTER + 1],
        [
            site.x + OUTER - 1,
            site.top - MOUTH_SEAL,
            site.z + OUTER - 1,
        ],
    )
}

/// The column of the candidate `i` of the world of `seed`.
fn candidate(seed: u64, i: u64) -> (i32, i32) {
    let hash = mix(seed ^ mix(i));
    let angle = (hash & 0xFFFF) as f64 / 65536.0 * TAU;
    let distance = (NEAREST + (hash >> 16) % (FARTHEST - NEAREST + 1)) as f64;
    (
        (distance * angle.cos()).round() as i32,
        (distance * angle.sin()).round() as i32,
    )
}

/// A fixed mix of the bits of `value` (SplitMix64's).
fn mix(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The rock at `depth`: slate above the second seal, glassrock from it down.
fn rock(depth: i32) -> Stratum {
    if depth < SECOND_SEAL {
        Stratum::Drizzle
    } else {
        Stratum::Glass
    }
}

/// The sixteenth of a turn around the centre that the column `(dx, dz)` from it is in.
fn sector(dx: i32, dz: i32) -> i32 {
    let turn = f64::from(dz).atan2(f64::from(dx)) / TAU + 0.5;
    (turn * f64::from(SECTORS)).floor() as i32 % SECTORS
}

/// Whether the wall cell `(dx, dz)` from the centre at `depth` is cut out over the landing of
/// a seal's level. At a seal's level the step is not in the disc of the seal but in the inner
/// layer of the wall, over the sector of the step above and that of the level, which reach the
/// steps above and below it; the two cells over the landing are air. The stair so goes one
/// block lower at each step whether the seal is closed or opened, and the landing is rock of
/// the wall, whose mining opens nothing but the wall.
fn is_landing_headroom(dx: i32, dz: i32, depth: i32) -> bool {
    let inner = dx * dx + dz * dz < (AIR_RADIUS + 1) * (AIR_RADIUS + 1);
    let sector = sector(dx, dz);
    inner
        && [MOUTH_SEAL, SECOND_SEAL].into_iter().any(|seal| {
            let level = seal % SECTORS;
            (seal - 2..seal).contains(&depth)
                && (sector == level || sector == (level + SECTORS - 1) % SECTORS)
        })
}

/// Whether the wall cell `(dx, dz)` from the centre at `depth` holds a lamp: four on each
/// eighth level of the Glass.
fn is_lamp(dx: i32, dz: i32, depth: i32) -> bool {
    GLASS.contains(&depth)
        && (depth - GLASS.start()) % LAMP_SPACING == LAMP_LEVEL
        && LAMPS.contains(&(dx, dz))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A site on flat ground of height 70.
    fn flat_site() -> Site {
        site(1, |_, _| 70)
    }

    /// The cells of the shaft at `depth`, as `(dx, dz)` from the centre and what they hold.
    fn level(site: &Site, depth: i32) -> Vec<((i32, i32), Cell)> {
        let mut cells = Vec::new();
        for dx in -OUTER..=OUTER {
            for dz in -OUTER..=OUTER {
                let cell = cell(site, site.x + dx, site.top - depth, site.z + dz);
                cells.push(((dx, dz), cell));
            }
        }
        cells
    }

    /// What the cell `(dx, depth, dz)` from the centre holds once the seals at the depths
    /// `opened` are opened: all their cells mined to air.
    fn cell_with(site: &Site, dx: i32, depth: i32, dz: i32, opened: &[i32]) -> Cell {
        match cell(site, site.x + dx, site.top - depth, site.z + dz) {
            Cell::Seal if opened.contains(&depth) => Cell::Air,
            cell => cell,
        }
    }

    /// Whether a player can stand on the cell `(dx, depth, dz)`: it is solid, with two cells of
    /// air over it. Over the mouth (depth 0 and above) is the surface, which the player dug
    /// through to reach the seal.
    fn standable(site: &Site, dx: i32, depth: i32, dz: i32, opened: &[i32]) -> bool {
        let solid = !matches!(
            cell_with(site, dx, depth, dz, opened),
            Cell::Air | Cell::Keep
        );
        let clear =
            |over: i32| over < MOUTH_SEAL || cell_with(site, dx, over, dz, opened) == Cell::Air;
        solid && clear(depth - 1) && clear(depth - 2)
    }

    /// Whether `(dx, dz)` is beside one of `cells`, or one of them.
    fn beside(cells: &[(i32, i32)], dx: i32, dz: i32) -> bool {
        cells
            .iter()
            .any(|&(x, z)| (x - dx).abs() <= 1 && (z - dz).abs() <= 1)
    }

    /// The cells a player standing at `depth` on one of `from` reaches by stepping down one
    /// level onto a cell beside it, then walking on that level: the stair, one block lower at
    /// each step.
    fn step_down(site: &Site, from: &[(i32, i32)], depth: i32, opened: &[i32]) -> Vec<(i32, i32)> {
        let below = depth + 1;
        let mut reached: Vec<(i32, i32)> = Vec::new();
        loop {
            let mut grown = false;
            for dx in -OUTER..=OUTER {
                for dz in -OUTER..=OUTER {
                    if !reached.contains(&(dx, dz))
                        && (beside(from, dx, dz) || beside(&reached, dx, dz))
                        && standable(site, dx, below, dz, opened)
                    {
                        reached.push((dx, dz));
                        grown = true;
                    }
                }
            }
            if !grown {
                return reached;
            }
        }
    }

    #[test]
    fn the_site_is_a_function_of_the_seed_160_to_320_blocks_from_the_origin() {
        let flat = |_, _| 70;
        let a = site(1, flat);
        assert_eq!(a, site(1, flat));
        assert_ne!((a.x, a.z), {
            let b = site(2, flat);
            (b.x, b.z)
        });
        let d = ((a.x * a.x + a.z * a.z) as f64).sqrt();
        assert!((160.0..=320.0).contains(&d), "{d}");
        assert_eq!(a.top, 70);
        for seed in 0..200 {
            for i in 0..CANDIDATES {
                let (x, z) = candidate(seed, i);
                let d = ((x * x + z * z) as f64).sqrt();
                assert!(
                    (160.0..=320.0).contains(&d),
                    "seed {seed}, candidate {i}: {d}"
                );
            }
        }
    }

    #[test]
    fn a_candidate_under_the_sea_or_on_a_peak_is_passed_over() {
        for (seed, height) in [(3, 50), (4, 120)] {
            let first = candidate(seed, 0);
            let found = site(seed, |x, z| if (x, z) == first { height } else { 70 });
            assert_ne!((found.x, found.z), first);
            assert_eq!((found.x, found.z), candidate(seed, 1));
            assert_eq!(found.top, 70);
        }
    }

    #[test]
    fn the_shaft_is_air_inside_rock_around_and_sealed_twice() {
        let s = flat_site();
        let at = |dx: i32, depth: i32| cell(&s, s.x + dx, s.top - depth, s.z);
        assert_eq!(at(0, 0), Cell::Keep, "the surface block");
        assert_eq!(at(0, 1), Cell::Seal);
        assert_eq!(at(0, 26), Cell::Seal);
        assert_eq!(at(0, 10), Cell::Air);
        assert_eq!(at(0, 40), Cell::Air);
        assert_eq!(at(0, 51), Cell::Rock(Stratum::Glass));
        assert_eq!(at(0, 52), Cell::Keep);
        assert_eq!(at(7, 10), Cell::Rock(Stratum::Drizzle));
        assert_eq!(at(7, 40), Cell::Rock(Stratum::Glass));
        assert_eq!(at(9, 10), Cell::Keep);
        assert_eq!(at(9, 40), Cell::Keep);
        // the seals are whole discs over the air, the stair's ring included: no cell of them
        // can be mined past
        for depth in [MOUTH_SEAL, SECOND_SEAL] {
            let disc: Vec<_> = level(&s, depth)
                .into_iter()
                .filter(|&((dx, dz), _)| dx * dx + dz * dz < AIR_RADIUS * AIR_RADIUS)
                .collect();
            assert_eq!(disc.len(), 109, "depth {depth}: the cells of r < 6");
            for (at, cell) in disc {
                assert_eq!(cell, Cell::Seal, "depth {depth}, at {at:?}");
            }
        }
        assert_eq!(stratum(&s, s.x, s.top - 10, s.z), Some(Stratum::Drizzle));
        assert_eq!(stratum(&s, s.x, s.top - 40, s.z), Some(Stratum::Glass));
        assert_eq!(stratum(&s, s.x, s.top - 26, s.z), None);
        assert_eq!(stratum(&s, s.x + 9, s.top - 10, s.z), None);
        let (min, max) = region(&s);
        assert_eq!(min, [s.x - 7, s.top - 51, s.z - 7]);
        assert_eq!(max, [s.x + 7, s.top - 1, s.z + 7]);
    }

    /// Walks the stair down from the mouth's level to `last`, the seals at the depths `opened`
    /// opened: each step one lower than the last, beside it, with its headroom. Returns where
    /// a player stands at `last`.
    fn walk_down(site: &Site, opened: &[i32], last: i32) -> Vec<(i32, i32)> {
        let mut at: Vec<(i32, i32)> = level(site, MOUTH_SEAL)
            .into_iter()
            .map(|(at, _)| at)
            .filter(|&(dx, dz)| standable(site, dx, MOUTH_SEAL, dz, opened))
            .collect();
        assert!(!at.is_empty(), "no step at the mouth's level");
        for depth in MOUTH_SEAL..last {
            at = step_down(site, &at, depth, opened);
            assert!(
                !at.is_empty(),
                "seals {opened:?} open: no step of depth {} is reached",
                depth + 1
            );
        }
        at
    }

    #[test]
    fn every_level_has_a_step_one_lower_than_the_last() {
        let s = flat_site();
        // both seals open: down to the floor
        walk_down(&s, &[MOUTH_SEAL, SECOND_SEAL], FLOOR);
        // the second seal closed: down onto its level, and not past it
        let landing = walk_down(&s, &[MOUTH_SEAL], SECOND_SEAL);
        assert!(step_down(&s, &landing, SECOND_SEAL, &[MOUTH_SEAL]).is_empty());
    }

    #[test]
    fn the_glass_has_lamps_and_its_floor_has_nests() {
        let s = flat_site();
        let mut lamps = Vec::new();
        let mut nests = Vec::new();
        for depth in MOUTH_SEAL..=FLOOR {
            for ((dx, dz), cell) in level(&s, depth) {
                match cell {
                    Cell::Lamp => lamps.push((dx, depth, dz)),
                    Cell::Nest => nests.push((dx, depth, dz)),
                    _ => {}
                }
            }
        }
        // 4 per 8 levels of the Glass
        assert_eq!(lamps.len(), 12, "{lamps:?}");
        for &(dx, depth, dz) in &lamps {
            assert!(GLASS.contains(&depth));
            let r2 = dx * dx + dz * dz;
            assert!((36..64).contains(&r2), "in the wall");
            let inward = (dx - dx.signum(), dz - dz.signum());
            assert_eq!(
                cell(&s, s.x + inward.0, s.top - depth, s.z + inward.1),
                Cell::Air,
                "facing the air"
            );
        }
        assert_eq!(nests.len(), 2, "{nests:?}");
        assert!(nests.iter().all(|&(_, depth, _)| depth == FLOOR));
    }
}
