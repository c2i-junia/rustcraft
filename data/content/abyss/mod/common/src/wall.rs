//! The wall of the shaft: the mouth's irregular outline, and under it a wall of dipping beds of
//! stone that recedes under the lip, grooved by flutes and broken by spurs; its skin of the beds'
//! stone and moss, the dam beyond it, and the lianas and shrubs on it.
//!
//! `Rw(θ, y) = R0(θ) + bell(y) + bed_offset(y') + F(θ) + W(θ) + 1.5 V(200 θ, y; 9) - spurs(θ, y)`,
//! `R0(θ) = 196 + 16 N(θ; 9) + 6 N(θ; 31) + bays`, `y' = y + 5 sin(θ - φ) + 2 N(θ; 7)`.

use std::f32::consts::{PI, TAU};

use crate::brackets::taken;
use crate::leaning::span_at;
use crate::noise::{ring, Circle, RingAt};
use crate::site::{draw, mix};
use crate::woods::bare_cell;
use crate::{
    column, Cell, Column, Material, Shape, Site, FLOOR_Y, LIP_REF, LIQUID_MARGIN, REGION_TOP, SKIN,
    VEIL_BOTTOM, VEIL_TOP,
};

/// The stones of the beds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stone {
    Limestone,
    WhiteTerracotta,
    LightGrayTerracotta,
    OrangeTerracotta,
    BrownTerracotta,
    Slate,
}

/// The stones of the beds and their weights, out of 10.
const STONES: [(Stone, u64); 6] = [
    (Stone::Limestone, 3),
    (Stone::WhiteTerracotta, 2),
    (Stone::LightGrayTerracotta, 2),
    (Stone::OrangeTerracotta, 1),
    (Stone::BrownTerracotta, 1),
    (Stone::Slate, 1),
];

/// The salts of the noises, each `(salt, lattice values around, amplitude)`: of the outline,
/// of the wall's waver `W`, and of the dip of the beds.
const OUTLINE_NOISES: [(u64, usize, f32); 2] = [(1, 9, 16.0), (2, 31, 6.0)];
const WAVER: (u64, usize, f32) = (3, 47, 2.5);
const DIP_NOISE: (u64, usize, f32) = (4, 7, 2.0);
/// The flutes, each `(turns, salt, lattice values around, bend, depth)`: a groove
/// `depth max(0, sin(turns θ + bend N(θ; k)))`.
const FLUTES: [(f32, u64, usize, f32, f32); 2] =
    [(193.0, 5, 23, 3.0, 2.2), (74.0, 6, 13, 2.0, 1.5)];
/// The deepest the flutes cut, together.
const FLUTES_MOST: f32 = 2.2 + 1.5;
/// The roughness `1.5 V(200 θ, y; 9)`: 140 lattice cells around (an arc of 9 at radius 200).
const ROUGH: (u64, i64, f32, f32) = (7, 140, 9.0, 1.5);
/// The moss's noise, on the same lattice as the roughness, and its thresholds: patches over
/// the whole skin, more within `MOSS_LIP` of the ground.
const MOSS: (u64, i64, f32) = (8, 140, 9.0);
const MOSS_PATCH: f32 = 0.55;
const MOSS_NEAR_LIP: f32 = 0.15;
const MOSS_LIP: i32 = 14;
/// Under the Veil, the Green Deep's wall is buried in moss: moss where the noise is over
/// `DEEP_MOSS`, the beds' stone showing through the rest; in the Veil's lowest `DEEP_MOSS_UP`
/// rows, which show under its clouds, less of it the higher, up to the patches over it.
const DEEP_MOSS: f32 = -0.6;
const DEEP_MOSS_UP: i32 = 25;
/// The steepest the noises of `R0` and `W` together change with the angle, in blocks a radian:
/// a noise of `k` values changes by at most `1.5 * 2 / (TAU / k)` a radian times its amplitude,
/// `(16 * 9 + 6 * 31 + 2.5 * 47) * 3 / TAU` = 213.7.
const NOISE_SLOPE: f32 = 214.0;
/// The steepest the dip changes with the angle: `5 + 2 * 7 * 3 / TAU` = 11.7.
const DIP_SLOPE: f32 = 11.7;

const OUTLINE: f32 = 196.0;
const BAYS: usize = 4;
const BAY_APART: f32 = 50.0 * PI / 180.0;
const BAY_WIDTH: (f32, f32) = (0.12, 0.24);
const BAY_DEPTH: (f32, f32) = (14.0, 30.0);
/// How far the wall recedes under the lip, and over how many blocks down.
const BELL: f32 = 11.0;
const BELL_DEPTH: f32 = 45.0;
const BEDS_TOP: i32 = 160;
const BEDS_BOTTOM: i32 = -300;
const BED_THICK: (i32, i32) = (5, 15);
pub(crate) const BED_OFFSET: (f32, f32) = (-3.5, 4.0);
const DIP: f32 = 5.0;
/// The spurs: the Belvédère's depth, then the two others', their widths, how far from the bays
/// and from each other they stand, and their rise: none at y 20 and under, whole 50 higher.
const SPURS: usize = 3;
const BELVEDERE: f32 = 46.0;
const SPUR_DEPTH: (f32, f32) = (18.0, 30.0);
const SPUR_WIDTH: (f32, f32) = (0.05, 0.07);
const SPUR_CLEAR: f32 = 0.3;
const SPUR_FOOT: f32 = 20.0;
const SPUR_RISE: f32 = 50.0;
/// The widest the wall gets: 196 + 22 + 30 of the outline (the bays are 50 degrees apart, too
/// far for two to add up), 3.7 of flutes, 2.5 of waver, 11 of bell, 4 of bed and 1.5 of
/// roughness.
pub(crate) const WALL_MOST: f32 = 272.0;

/// A liana hangs from one underside in `LIANA_ONE_IN`, 3 to 20 long, out of the Veil; under it
/// (the Green Deep), from one in `DEEP_LIANA_ONE_IN`, up to `DEEP_LIANA_LONGEST` long.
const LIANA_ONE_IN: u64 = 10;
const LIANA_SHORTEST: i32 = 3;
const LIANA_LONGEST: i32 = 20;
const DEEP_LIANA_ONE_IN: u64 = 2;
const DEEP_LIANA_LONGEST: i32 = 30;
/// A shrub sits on `SHRUB_PER_MILLE` in 1000 of the moss ledges over the Veil, its radius 1 or 2.
const SHRUB_PER_MILLE: u64 = 12;
const SHRUB_MOST: i32 = 2;
/// A plume stands on one in `PLUME_ONE_IN` of the moss ledges over the Veil, and on one column
/// in `LIP_PLUME_ONE_IN` of the ground within `LIP_PLUME_OUT` of the outline.
const PLUME_ONE_IN: u64 = 10;
const LIP_PLUME_ONE_IN: u64 = 8;
const LIP_PLUME_OUT: f32 = 6.0;
/// The salts of the hashes of the cells that hold a liana, a shrub or a plume.
const LIANA_SALT: u64 = 9;
const SHRUB_SALT: u64 = 10;
const PLUME_SALT: u64 = 11;
const LIP_PLUME_SALT: u64 = 12;
/// The rows of the lip, under the ground, whose air follows the skin's top row.
pub(crate) const LIP_ROWS: i32 = 3;

/// The lip's band: its rows from the ground down to `LIP_BAND` under it, within the skin of the
/// shaft, are put whatever the engine made there (its caves just under the ground are plugged).
pub(crate) const LIP_BAND: i32 = 8;

/// How near a carved column of the lip (in blocks) the leaves over a kept column are pruned.
const PRUNE: i32 = 3;
/// How many radii a column keeps (`Column::radius`): those of the last y it met, one in each
/// of these rows mod RADII.
pub(crate) const RADII: usize = 64;
/// The lowest y whose bell the wall's plan keeps, under the floor by the dam's reach.
const BELLS_LOWEST: i32 = FLOOR_Y - 16;

/// A bump of the wall around an angle: a bay, out, or a spur, in.
#[derive(Clone, Copy, Debug)]
struct Bump {
    angle: f32,
    width: f32,
    depth: f32,
}

/// How far apart two angles are, in [0, PI].
pub(crate) fn apart(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

impl Bump {
    fn height(&self, apart: f32) -> f32 {
        self.depth * (-(apart / self.width).powi(2)).exp()
    }

    fn at(&self, angle: f32) -> f32 {
        self.height(apart(angle, self.angle))
    }

    /// Its most and its least over the angles within `reach` of `angle`: at the nearest and
    /// the farthest of them from its own.
    fn most(&self, angle: f32, reach: f32) -> f32 {
        self.height((apart(angle, self.angle) - reach).max(0.0))
    }

    fn least(&self, angle: f32, reach: f32) -> f32 {
        self.height((apart(angle, self.angle) + reach).min(PI))
    }
}

/// A bed: its stone and how far it is set back.
struct Bed {
    stone: Stone,
    offset: f32,
}

/// The wall of a site: its bays, spurs and beds, drawn once.
pub(crate) struct WallPlan {
    bays: Vec<Bump>,
    spurs: Vec<Bump>,
    beds: Vec<Bed>,
    /// The bed at each `y'` from `bed_base` up to `BEDS_TOP`; the top bed goes on above it.
    bed_at: Vec<u8>,
    bed_base: i32,
    dip_phase: f32,
    /// The site's key to the hashes of the cells (`cell_hash`).
    key: u64,
    offset_least: f32,
    offset_most: f32,
    /// The noises around the circle: of the outline, the waver, the dip and the flutes.
    circles: Vec<Circle>,
    /// The bell from `BELLS_LOWEST` to `LIP_REF`.
    bells: Vec<f32>,
}

/// A number in `[lo, hi)` drawn from the site and `n`.
pub(crate) fn uniform(site: &Site, n: u64, (lo, hi): (f32, f32)) -> f32 {
    lo + (hi - lo) * ((draw(site, n) >> 40) as f32 / (1u64 << 24) as f32)
}

/// A number drawn from the site's key, a salt and the column `(x, z)`, to draw the cells of the
/// column from (`cell_hash`).
fn column_hash(shape: &Shape, salt: u64, x: i32, z: i32) -> u64 {
    mix(shape.wall.key ^ salt ^ (u64::from(x as u32) << 32 | u64::from(z as u32)))
}

/// A number drawn from a column's hash and the cell's `y`.
fn cell_hash(column: u64, y: i32) -> u64 {
    mix(column ^ u64::from(y as u32))
}

impl WallPlan {
    pub(crate) fn new(site: &Site) -> Self {
        // the bays, by rejection, 50 degrees apart
        let mut bays: Vec<Bump> = Vec::new();
        let mut n = 10_000;
        while bays.len() < BAYS {
            let angle = uniform(site, n, (0.0, TAU));
            n += 1;
            if bays.iter().all(|b| apart(angle, b.angle) >= BAY_APART) {
                let i = bays.len() as u64;
                bays.push(Bump {
                    angle,
                    width: uniform(site, 11_000 + i, BAY_WIDTH),
                    depth: uniform(site, 11_100 + i, BAY_DEPTH),
                });
            }
        }
        // the spurs, the Belvédère first, clear of the bays and of each other
        let mut spurs: Vec<Bump> = Vec::new();
        let mut n = 12_000;
        while spurs.len() < SPURS {
            let angle = uniform(site, n, (0.0, TAU));
            n += 1;
            if bays
                .iter()
                .chain(&spurs)
                .all(|b| apart(angle, b.angle) >= SPUR_CLEAR)
            {
                let i = spurs.len() as u64;
                spurs.push(Bump {
                    angle,
                    width: uniform(site, 13_000 + i, SPUR_WIDTH),
                    depth: if i == 0 {
                        BELVEDERE
                    } else {
                        uniform(site, 13_100 + i, SPUR_DEPTH)
                    },
                });
            }
        }
        // the beds, from the top down
        let (mut beds, mut bed_at) = (Vec::new(), Vec::new());
        let mut top = BEDS_TOP;
        while top > BEDS_BOTTOM {
            let i = beds.len() as u64;
            let h = draw(site, 14_000 + i);
            let thick = BED_THICK.0 + (h % (BED_THICK.1 - BED_THICK.0 + 1) as u64) as i32;
            let mut pick = (h >> 8) % 10;
            let stone = STONES
                .iter()
                .find(|&&(_, weight)| {
                    let here = pick < weight;
                    pick = pick.wrapping_sub(weight);
                    here
                })
                .map(|&(stone, _)| stone)
                .expect("weights of 10");
            beds.push(Bed {
                stone,
                offset: uniform(site, 14_500 + i, BED_OFFSET),
            });
            bed_at.extend(std::iter::repeat_n(i as u8, thick as usize));
            top -= thick;
        }
        bed_at.reverse();
        let offsets = beds.iter().map(|b| b.offset);
        Self {
            offset_least: offsets.clone().fold(f32::INFINITY, f32::min),
            offset_most: offsets.fold(f32::NEG_INFINITY, f32::max),
            bays,
            spurs,
            beds,
            bed_at,
            bed_base: top + 1,
            dip_phase: uniform(site, 15_000, (0.0, TAU)),
            key: draw(site, 16_000),
            circles: OUTLINE_NOISES
                .iter()
                .chain([&WAVER, &DIP_NOISE])
                .map(|&(salt, k, _)| (salt, k))
                .chain(FLUTES.map(|(_, salt, k, _, _)| (salt, k)))
                .map(|(salt, k)| Circle::new(site, salt, k))
                .collect(),
            bells: (BELLS_LOWEST..=LIP_REF).map(bell).collect(),
        }
    }

    /// `bell(y)`, the same, from the table where it is kept: none over the lip's height.
    fn bell(&self, y: i32) -> f32 {
        let kept = usize::try_from(y - BELLS_LOWEST)
            .ok()
            .and_then(|i| self.bells.get(i));
        match kept {
            Some(&bell) => bell,
            None if y > LIP_REF => 0.0,
            None => bell(y),
        }
    }

    /// The noise around the circle of `salt`.
    fn circle(&self, salt: u64) -> &Circle {
        self.circles
            .iter()
            .find(|c| c.salt == salt)
            .expect("a noise of the wall")
    }

    /// The bed at `y'`.
    fn bed(&self, dipped: i32) -> &Bed {
        let i = (dipped.clamp(self.bed_base, BEDS_TOP) - self.bed_base) as usize;
        &self.beds[usize::from(self.bed_at[i])]
    }

    /// The most a bed is set back from `y'` `lo` to `hi`.
    fn offset_most(&self, lo: f32, hi: f32) -> f32 {
        (lo.floor() as i32..=hi.floor() as i32)
            .map(|v| self.bed(v).offset)
            .fold(f32::NEG_INFINITY, f32::max)
    }
}

/// `N(θ; k)` times its amplitude.
fn noise(plan: &WallPlan, (salt, _, amplitude): (u64, usize, f32), angle: f32) -> f32 {
    amplitude * plan.circle(salt).at(angle)
}

/// How far the wall has receded at `y`: none at the lip's height, 11 far under it.
fn bell(y: i32) -> f32 {
    BELL * (1.0 - (-((LIP_REF - y).max(0) as f32) / BELL_DEPTH).exp())
}

/// How much of the spurs stands at `y`: none at y 20 and under, all 50 higher.
fn rise(y: i32) -> f32 {
    ((y as f32 - SPUR_FOOT) / SPUR_RISE)
        .clamp(0.0, 1.0)
        .powf(0.7)
}

/// `y' - y`: how far the beds dip at the angle.
fn dip(shape: &Shape, angle: f32) -> f32 {
    DIP * (angle - shape.wall.dip_phase).sin() + noise(&shape.wall, DIP_NOISE, angle)
}

/// `R0`: the radius of the mouth's outline at the world angle `angle`.
pub fn outline(shape: &Shape, angle: f32) -> f32 {
    OUTLINE
        + OUTLINE_NOISES
            .iter()
            .map(|&n| noise(&shape.wall, n, angle))
            .sum::<f32>()
        + shape.wall.bays.iter().map(|b| b.at(angle)).sum::<f32>()
}

/// `Rw`: the radius of the wall at `y` and the world angle `angle`, the shaft's air within it.
pub fn wall_radius(shape: &Shape, y: i32, angle: f32) -> f32 {
    WallAngle::new(shape, angle).radius(shape, y)
}

/// The stone of the bed at `y` and the world angle `angle`.
pub fn bed_stone(shape: &Shape, y: i32, angle: f32) -> Stone {
    shape
        .wall
        .bed((y as f32 + dip(shape, angle)).floor() as i32)
        .stone
}

/// The stone of the bed at `y` and the world angle `angle`, and how far that bed is set back.
pub(crate) fn bed(shape: &Shape, y: i32, angle: f32) -> (Stone, f32) {
    let bed = shape
        .wall
        .bed((y as f32 + dip(shape, angle)).floor() as i32);
    (bed.stone, bed.offset)
}

/// A radius the wall never comes within, at any angle and y: the least of the bounds
/// `near_least` of angles 0.02 apart, each of which holds within 0.01 of its angle.
pub(crate) fn least_radius(shape: &Shape) -> f32 {
    let reach = 0.01;
    let steps = (TAU / (2.0 * reach)).ceil() as usize;
    (0..steps)
        .map(|i| WallColumn::new(shape, i as f32 * TAU / steps as f32, reach).near_least)
        .fold(f32::INFINITY, f32::min)
}

/// The bays of the mouth's outline, each `(angle, depth)`.
pub(crate) fn bays(shape: &Shape) -> Vec<(f32, f32)> {
    shape.wall.bays.iter().map(|b| (b.angle, b.depth)).collect()
}

/// The angles of the spurs.
pub(crate) fn spurs(shape: &Shape) -> Vec<f32> {
    shape.wall.spurs.iter().map(|b| b.angle).collect()
}

/// The stone of the bed at `y` of the column, as its skin has it.
pub(crate) fn column_stone(column: &Column, y: i32) -> Material {
    let dipped = (y as f32 + column.wall.at.dip).floor() as i32;
    Material::Stone(column.shape.wall.bed(dipped).stone)
}

/// The least `Rw` at the world angle `angle` from y `lo` to `hi`. Going down, past the y where
/// the bell alone lifts the least `Rw` can be (its terms at their least) over the least found,
/// no lower y has a nearer wall.
pub(crate) fn least_wall_radius(shape: &Shape, angle: f32, lo: i32, hi: i32) -> f32 {
    let plan = &shape.wall;
    let at = WallAngle::new(shape, angle);
    let floor = at.face + plan.offset_least - ROUGH.3 - at.spur;
    let mut least = f32::INFINITY;
    for y in (lo..=hi).rev() {
        if floor + plan.bell(y) >= least {
            break;
        }
        least = least.min(at.radius(shape, y));
    }
    least
}

/// The y whose radius the shaft's air at `y` follows over the engine's ground `ground`
/// (`Column::air_y`).
fn air_y(ground: i32, y: i32) -> i32 {
    if y > ground - LIP_ROWS {
        ground - LIP_ROWS
    } else {
        y
    }
}

/// Whether the cell at `y` of the column `(dx, dz)` from the centre, over the engine's ground
/// `ground`, is in the shaft's air: the wall's `Air`, worked out as its column does.
pub(crate) fn in_shaft_air(shape: &Shape, dx: i64, dz: i64, y: i32, ground: i32) -> bool {
    let r = ((dx * dx + dz * dz) as f64).sqrt() as f32;
    let angle = (dz as f32).atan2(dx as f32);
    r < WallAngle::new(shape, angle).radius(shape, air_y(ground, y))
}

/// The terms of the wall at an angle, which do not change with `y`.
pub(crate) struct WallAngle {
    angle: f32,
    /// The noises of `R0` and `W`.
    noises: f32,
    /// `R0 + F + W`.
    face: f32,
    dip: f32,
    /// The spurs at their full rise.
    spur: f32,
}

impl WallAngle {
    pub(crate) fn new(shape: &Shape, angle: f32) -> Self {
        let plan = &shape.wall;
        let noises = OUTLINE_NOISES
            .iter()
            .chain([&WAVER])
            .map(|&n| noise(plan, n, angle))
            .sum::<f32>();
        let flutes = FLUTES
            .iter()
            .map(|&(turns, salt, _, bend, depth)| {
                depth
                    * (turns * angle + bend * plan.circle(salt).at(angle))
                        .sin()
                        .max(0.0)
            })
            .sum::<f32>();
        Self {
            angle,
            noises,
            face: OUTLINE + noises + plan.bays.iter().map(|b| b.at(angle)).sum::<f32>() + flutes,
            dip: dip(shape, angle),
            spur: plan.spurs.iter().map(|b| b.at(angle)).sum(),
        }
    }

    /// How far the bed at `y` is set back.
    fn offset(&self, shape: &Shape, y: i32) -> f32 {
        shape.wall.bed((y as f32 + self.dip).floor() as i32).offset
    }

    /// The spurs at `y`.
    fn spur(&self, y: i32) -> f32 {
        // most columns are far from every spur: no need to raise their nothing
        if self.spur < 1e-3 {
            0.0
        } else {
            self.spur * rise(y)
        }
    }

    /// `Rw` at `y`: a bed's offset, the bell and the roughness over the terms of the angle.
    pub(crate) fn radius(&self, shape: &Shape, y: i32) -> f32 {
        let (salt, cells, spacing, _) = ROUGH;
        let rough = ring(&shape.site, salt, cells, self.angle, spacing, y as f32);
        self.rough_radius(shape, y, rough)
    }

    /// The most of `Rw` over the rows `lo` to `hi` (`radius` at each, the same to the bit).
    pub(crate) fn most(&self, shape: &Shape, (lo, hi): (i32, i32)) -> f32 {
        let (salt, cells, spacing, _) = ROUGH;
        let rough = RingAt::new(salt, cells, self.angle, spacing);
        (lo..=hi)
            .map(|y| self.rough_radius(shape, y, rough.at(&shape.site, y as f32)))
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// `Rw` at `y` with the spurs left out: the wall a spur stands out of.
    pub(crate) fn unspurred(&self, shape: &Shape, y: i32) -> f32 {
        self.radius(shape, y) + self.spur(y)
    }

    /// `Rw` at `y`, the roughness's noise there being `rough`.
    fn rough_radius(&self, shape: &Shape, y: i32, rough: f32) -> f32 {
        self.face + shape.wall.bell(y) + self.offset(shape, y) + ROUGH.3 * rough - self.spur(y)
    }
}

/// The terms of the wall at a column's angle, and their bounds over the angles of the columns
/// within 4 blocks of it.
pub(crate) struct WallColumn {
    pub(crate) at: WallAngle,
    /// The noises of the roughness and of the moss along the angle.
    rough: RingAt,
    moss: RingAt,
    /// Over the angles within reach: the most of `R0 + F + W`, the least and the most of the
    /// dip, and the least of the spurs.
    face_most: f32,
    dip_least: f32,
    dip_most: f32,
    spur_least: f32,
    /// `Rw` is at least `least` and less than `most` at every `y`; `near_least` is less than it
    /// at every column within reach; the dam is within `dam_most`.
    pub(crate) least: f32,
    pub(crate) most: f32,
    near_least: f32,
    pub(crate) dam_most: f32,
}

impl WallColumn {
    /// The terms at `angle`, and their bounds over the angles within `reach` of it.
    pub(crate) fn new(shape: &Shape, angle: f32, reach: f32) -> Self {
        let plan = &shape.wall;
        let at = WallAngle::new(shape, angle);
        let sum = |bumps: &[Bump], f: &dyn Fn(&Bump) -> f32| bumps.iter().map(f).sum::<f32>();
        let drift = NOISE_SLOPE * reach;
        let face_most =
            OUTLINE + at.noises + drift + sum(&plan.bays, &|b| b.most(angle, reach)) + FLUTES_MOST;
        let face_least = OUTLINE + at.noises - drift + sum(&plan.bays, &|b| b.least(angle, reach));
        let rough = ROUGH.3;
        Self {
            face_most,
            dip_least: at.dip - DIP_SLOPE * reach,
            dip_most: at.dip + DIP_SLOPE * reach,
            spur_least: sum(&plan.spurs, &|b| b.least(angle, reach)),
            least: at.face + plan.offset_least - rough - at.spur,
            most: at.face + BELL + plan.offset_most + rough,
            near_least: face_least + plan.offset_least
                - rough
                - sum(&plan.spurs, &|b| b.most(angle, reach)),
            dam_most: face_most + BELL + plan.offset_most + rough + (SKIN + LIQUID_MARGIN) as f32,
            rough: RingAt::new(ROUGH.0, ROUGH.1, angle, ROUGH.2),
            moss: RingAt::new(MOSS.0, MOSS.1, angle, MOSS.2),
            at,
        }
    }

    /// How far out the engine's liquids are dammed at `y` of a column whose ground is `ground`,
    /// so that none is left within `LIQUID_MARGIN` of the air of the wall. A cell within that
    /// margin is at most 4 blocks along x or z from the air's column, at most 4 up or down: the
    /// air at a row `y'` of `y - 4` to `y + 4`. The air of a column follows `Rw` at its own row
    /// up to 3 under its ground `g'`, and at `g' - 3` over it, at any height (`air_y`). Taking
    /// the ground of the columns within reach as this one's give or take 4 (as `beside_air`
    /// takes it give or take 3), the air it is near follows `Rw` at `min(y, ground) - 7` to
    /// `min(y + 4, ground + 1)`: the rows `y - 7` to `y + 4` under the lip's top rows, the lip's
    /// rows over them. At an angle within `asin(4 / r)` of the cell's (`reach`), the most of `Rw`
    /// over these is bounded term by term: of the outline's noises and the waver by their
    /// steepest slope times the reach (`NOISE_SLOPE`), of the bays at their nearest angle, of
    /// the flutes by their depth, of the bell at the lowest row, of the beds by the most set
    /// back of those the dipped window meets (the dip moves by `DIP_SLOPE` times the reach), of
    /// the roughness by 1.5, and the spurs by their least at the lowest row and at their
    /// farthest angle. Then the skin and the margin. The skin, out to `SKIN` beyond the air a
    /// block up, down or aside, is within it.
    fn dam(&self, shape: &Shape, y: i32, ground: i32) -> f32 {
        let (lo, hi) = (
            y.min(ground) - LIP_ROWS - LIQUID_MARGIN,
            (y + LIQUID_MARGIN).min(ground + LIQUID_MARGIN - LIP_ROWS),
        );
        self.face_most
            + shape.wall.bell(lo)
            + shape
                .wall
                .offset_most(lo as f32 + self.dip_least, hi as f32 + self.dip_most)
            + ROUGH.3
            - self.spur_least * rise(lo)
            + (SKIN + LIQUID_MARGIN) as f32
    }
}

/// The angles within 4 blocks, along x or z, of a column at radius `r`.
pub(crate) fn reach(r: f32) -> f32 {
    if r > 4.5 {
        (4.0 / r).asin() + 1e-3
    } else {
        PI
    }
}

impl Column<'_> {
    /// `Rw` at `y` at the column's angle, kept for the next cells that ask.
    pub(crate) fn radius(&self, y: i32) -> f32 {
        let slot = &self.radii[y.rem_euclid(RADII as i32) as usize];
        match slot.get() {
            (at, radius) if at == y => radius,
            _ => {
                let rough = self.wall.rough.at(&self.shape.site, y as f32);
                let radius = self.wall.at.rough_radius(self.shape, y, rough);
                slot.set((y, radius));
                radius
            }
        }
    }

    /// The y whose radius the shaft's air at `y` follows: its own, but for the top rows of the
    /// lip, the engine's grass and dirt, and all over them (the engine's trees, its plants, any
    /// of its blocks over the ground), which follow the skin's top row under them: the lip keeps
    /// them whole, and nothing of the engine's is left hanging over the air carved under it.
    fn air_y(&self, y: i32) -> i32 {
        air_y(self.ground, y)
    }

    /// Whether the cell at `y` is in the shaft's air.
    fn in_air(&self, y: i32) -> bool {
        self.r < self.radius(self.air_y(y))
    }

    /// Whether a column within `PRUNE` blocks of this one is carved at the lip (in the shaft's
    /// air at the row `LIP_ROWS` under the ground), this column's ground taken as theirs. None is
    /// when this one is farther out than any `Rw` within reach can be.
    fn near_carved(&self) -> bool {
        *self.near_carved.get_or_init(|| {
            let most = self.wall.dam_most - (SKIN + LIQUID_MARGIN) as f32;
            if self.r - PRUNE as f32 >= most {
                return false;
            }
            let (site, lip) = (&self.shape.site, self.ground - LIP_ROWS);
            (-PRUNE..=PRUNE).any(|dx| {
                (-PRUNE..=PRUNE).any(|dz| {
                    dx * dx + dz * dz <= PRUNE * PRUNE
                        && in_shaft_air(
                            self.shape,
                            i64::from(self.x + dx - site.x),
                            i64::from(self.z + dz - site.z),
                            lip,
                            self.ground,
                        )
                })
            })
        })
    }

    /// The 4 columns beside this one, along x and z: their distance to the centre, how much the
    /// roughness may differ from this column's there, and the terms of their angle.
    fn sides(&self) -> &[(f32, f32, WallAngle); 4] {
        self.sides.get_or_init(|| {
            let site = &self.shape.site;
            [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dz)| {
                let (x, z) = (
                    f64::from(self.x + dx - site.x),
                    f64::from(self.z + dz - site.z),
                );
                let angle = z.atan2(x) as f32;
                (
                    x.hypot(z) as f32,
                    ROUGH_SLOPE * apart(angle, self.angle),
                    WallAngle::new(self.shape, angle),
                )
            })
        })
    }

    /// Whether a column beside this one is in the shaft's air at `y` (y in the lip's band or
    /// under it). Its `Rw` is this column's with its own angle terms and bed, the same bell, and
    /// the roughness here plus the most it changes between the two angles. Its ground is taken as
    /// this column's give or take 3: near the lip, its air may be that of a lip row, which
    /// follows a row up to 3 under.
    fn beside_air(&self, y: i32) -> bool {
        let rows = if y > self.ground - 2 * LIP_ROWS {
            y - LIP_ROWS..=y
        } else {
            y..=y
        };
        let (shape, at) = (self.shape, &self.wall.at);
        self.sides().iter().any(|(r, drift, side)| {
            rows.clone().any(|y| {
                let radius = self.radius(y) + side.face - at.face + side.offset(shape, y)
                    - at.offset(shape, y)
                    - side.spur(y)
                    + at.spur(y)
                    + drift;
                *r < radius
            })
        })
    }
}

/// How much the roughness changes at most between two angles a radian apart: its amplitude,
/// 1.5, times 1.5 times 2 over the 2 PI / 140 of its lattice.
const ROUGH_SLOPE: f32 = 101.0;

/// The wall's cell at `y` of the column: the shaft's air within `Rw`; under the lip's top rows,
/// the skin, 4 blocks of the bed's stone or of moss beyond the air a block above, below or at
/// `y`, and whatever is beside the air of a column beside; the dam; the engine's beyond. In
/// the lip's band (`LIP_BAND`) the skin and the top rows within it are filled where the engine
/// left air or a liquid, grass on 2 of dirt on the skin, so that no cave of the engine opens
/// there, and keep its solids; over the ground, the leaves of a column near a carved one are
/// pruned.
pub(crate) fn wall_cell(column: &Column, y: i32) -> Cell {
    let wall = &column.wall;
    if !(FLOOR_Y..=REGION_TOP).contains(&y) || column.r >= wall.dam_most {
        return Cell::Keep;
    }
    if column.r < wall.least || column.in_air(y) {
        return Cell::Air;
    }
    let ground = column.ground;
    if y > ground {
        return if column.near_carved() {
            Cell::Pruned
        } else if column.r < wall.dam(column.shape, y, ground) {
            Cell::Dam
        } else {
            Cell::Keep
        };
    }
    // the skin, faced; in the lip's band, filled where the engine left air: grass on 2 of dirt
    // on it (dirt, not grass, under a block of the engine's: `fill_chunk`)
    let skin_cell = || match ground - y {
        d if d > LIP_BAND => Cell::Face(skin(column, y)),
        0 => Cell::Fill(Material::Grass),
        d if d < LIP_ROWS => Cell::Fill(Material::Dirt),
        _ => Cell::Fill(skin(column, y)),
    };
    if near_air(column, y) {
        return skin_cell();
    }
    let dam = wall.dam(column.shape, y, ground);
    if beside(column, y, dam) {
        skin_cell()
    } else if column.r < dam {
        Cell::Dam
    } else {
        Cell::Keep
    }
}

/// Whether the wall's cell at `y` of the column is the shaft's air (`wall_cell` is `Air`), for
/// none of the rest of its work.
pub(crate) fn wall_air(column: &Column, y: i32) -> bool {
    let wall = &column.wall;
    (FLOOR_Y..=REGION_TOP).contains(&y)
        && column.r < wall.dam_most
        && (column.r < wall.least || column.in_air(y))
}

/// Whether the cell at `y` of the column (out of the shaft's air, at or under its ground) is
/// within `SKIN` of the air a block above, below or at `y`: the skin.
fn near_air(column: &Column, y: i32) -> bool {
    [y - 1, y, y + 1]
        .iter()
        .any(|&y| column.r < column.radius(column.air_y(y)) + SKIN as f32)
}

/// Whether the cell at `y` of the column (out of the shaft's air, at or under its ground) is
/// beside the air of a column beside, the dam at `y` being `dam`: the skin too. That air is
/// within the dam's bound of `Rw`, less the skin and margin.
fn beside(column: &Column, y: i32, dam: f32) -> bool {
    column.r < dam - (SKIN + LIQUID_MARGIN - 1) as f32 && column.beside_air(y)
}

/// Whether the cell at `y` of the column, out of the shaft's air and at or under its ground,
/// is the skin's (`near_air` or `beside`): in the lip's band, the cells that are filled.
#[cfg(test)]
pub(crate) fn in_skin(column: &Column, y: i32) -> bool {
    near_air(column, y) || beside(column, y, column.wall.dam(column.shape, y, column.ground))
}

/// A cell of the skin: moss on top of it under the air (each ledge of the beds), in patches,
/// in more of them near the ground and over most of it under the Veil; else the bed's stone.
fn skin(column: &Column, y: i32) -> Material {
    let v = column.wall.moss.at(&column.shape.site, y as f32);
    if column.in_air(y + 1)
        || v > MOSS_PATCH
        || y >= column.ground - MOSS_LIP && v > MOSS_NEAR_LIP
        || y < VEIL_BOTTOM + DEEP_MOSS_UP && v > deep_moss(y)
    {
        Material::Moss
    } else {
        let dipped = (y as f32 + column.wall.at.dip).floor() as i32;
        Material::Stone(column.shape.wall.bed(dipped).stone)
    }
}

/// The threshold of the moss under the Veil at `y` (`DEEP_MOSS`), rising through the Veil's
/// lowest rows to that of the patches.
fn deep_moss(y: i32) -> f32 {
    let up = ((y - VEIL_BOTTOM + 1) as f32 / DEEP_MOSS_UP as f32).clamp(0.0, 1.0);
    DEEP_MOSS + (MOSS_PATCH - DEEP_MOSS) * up
}

/// Whether the cell is the rock of the wall, which a liana hangs from.
fn rock(cell: Cell) -> bool {
    matches!(
        cell,
        Cell::Face(Material::Stone(_) | Material::Moss)
            | Cell::Fill(Material::Stone(_) | Material::Moss)
            | Cell::Dam
            | Cell::Keep
            | Cell::Pruned
    )
}

/// What hangs or sits in the air at `y` of the column, on the wall: a liana, a shrub or a
/// plume, never in the Veil.
pub(crate) fn hanger(column: &Column, y: i32) -> Option<Material> {
    let wall = &column.wall;
    if (VEIL_BOTTOM..=VEIL_TOP).contains(&y)
        || y > column.ground
        || column.r >= wall.most
        || column.r < wall.near_least - SHRUB_MOST as f32 - 1.0
    {
        return None;
    }
    let lo = y.div_euclid(16) * 16;
    let (lianas, leaves, plumes) = match column.hangers.get() {
        Some((at, lianas, leaves, plumes)) if at == lo => (lianas, leaves, plumes),
        _ => {
            let (lianas, leaves, plumes) =
                (lianas(column, lo), shrubs(column, lo), plumes(column, lo));
            column.hangers.set(Some((lo, lianas, leaves, plumes)));
            (lianas, leaves, plumes)
        }
    };
    let bit = 1 << (y - lo);
    if lianas & bit != 0 {
        Some(Material::Liana)
    } else if leaves & bit != 0 {
        Some(Material::OakLeaves)
    } else if plumes & bit != 0 {
        Some(Material::Plume)
    } else {
        None
    }
}

/// The plumes of the column in the 16 blocks from `lo`, a bit a block: on one in ten of the
/// moss ledges over the Veil (by a hash of the cell), in the air a staircase leaves.
fn plumes(column: &Column, lo: i32) -> u16 {
    let hashes = column_hash(column.shape, PLUME_SALT, column.x, column.z);
    let mut cells = 0;
    for y in lo.max(VEIL_TOP + 1)..=lo + 15 {
        // the hash first: it rules out most cells for less than a look at them
        if cell_hash(hashes, y).is_multiple_of(PLUME_ONE_IN)
            && bare_cell(column, y) == Cell::Air
            && !taken(column, y)
            && bare_cell(column, y - 1) == Cell::Face(Material::Moss)
        {
            cells |= 1 << (y - lo);
        }
    }
    cells
}

/// The plume over the engine's ground of the column, at `y` its ground + 1 where the shape is
/// `bare`: on one column in eight within 6 of the outline out, where the lip keeps the ground
/// (the engine's, or the lip's grass) and the cell over it.
pub(crate) fn lip_plume(column: &Column, y: i32, bare: Cell) -> Option<Cell> {
    if !matches!(bare, Cell::Keep | Cell::Dam | Cell::Pruned)
        || !column_hash(column.shape, LIP_PLUME_SALT, column.x, column.z)
            .is_multiple_of(LIP_PLUME_ONE_IN)
    {
        return None;
    }
    let r0 = outline(column.shape, column.angle);
    if !(r0..=r0 + LIP_PLUME_OUT).contains(&column.r)
        || !matches!(
            bare_cell(column, y - 1),
            Cell::Keep | Cell::Dam | Cell::Fill(Material::Grass)
        )
    {
        return None;
    }
    Some(Cell::Fill(Material::Plume))
}

/// The lianas of the column in the 16 blocks from `lo`, a bit a block: from one in ten of the
/// undersides of its rock over the air (under the ground, out of the Veil), 3 to 20 long (one in
/// two under the Veil, up to 30 long),
/// straight down while in the air, and a block short of what is under them (a staircase's cells
/// too); one from over the Veil stops over it.
fn lianas(column: &Column, lo: i32) -> u16 {
    let hi = lo + 15;
    // (the cells the garden and the roots put in the air too: a cradle's soil, a tree)
    let air = |y| {
        bare_cell(column, y) == Cell::Air
            && !taken(column, y)
            && span_at(column.garden, y).is_none()
            && span_at(column.roots, y).is_none()
    };
    let hashes = column_hash(column.shape, LIANA_SALT, column.x, column.z);
    let mut cells = 0;
    let longest = |top: i32| {
        if top < VEIL_BOTTOM {
            DEEP_LIANA_LONGEST
        } else {
            LIANA_LONGEST
        }
    };
    let highest = (hi + longest(hi) - 1).min(column.ground - 1);
    for top in (lo..=highest).rev() {
        // the hash first: it rules out most tops for less than a look at the cells
        let h = cell_hash(hashes, top);
        let one_in = if top < VEIL_BOTTOM {
            DEEP_LIANA_ONE_IN
        } else {
            LIANA_ONE_IN
        };
        if !h.is_multiple_of(one_in)
            || (VEIL_BOTTOM..=VEIL_TOP).contains(&top)
            || !air(top)
            || !rock(bare_cell(column, top + 1))
        {
            continue;
        }
        let span = (longest(top) - LIANA_SHORTEST + 1) as u64;
        let long = LIANA_SHORTEST + ((h >> 8) % span) as i32;
        let free = (0..=long).take_while(|&k| air(top - k)).count() as i32;
        let long = long.min(free - 1);
        if long < LIANA_SHORTEST {
            continue;
        }
        let long = if top > VEIL_TOP {
            long.min(top - VEIL_TOP)
        } else {
            long
        };
        for y in (top - long + 1).max(lo)..=top.min(hi) {
            cells |= 1 << (y - lo);
        }
    }
    cells
}

/// The leaves of the shrubs in the column in the 16 blocks from `lo`, a bit a block. A shrub
/// sits on 12 in 1000 of the moss ledges over the Veil (by a hash of the ledge's cell): a mound
/// of radius 1 or 2 over it, where all of it is in the air. The columns of a mound read the
/// ground of the one asking, so that it is the same mound from each.
fn shrubs(column: &Column, lo: i32) -> u16 {
    let (shape, hi) = (column.shape, lo + 15);
    let mut cells = 0;
    // the ledge under a mound's cell is 1 to 3 under it, and under the lip's top rows
    let (least, most) = (
        (lo - SHRUB_MOST - 1).max(VEIL_TOP),
        (hi - 1).min(column.ground - LIP_ROWS),
    );
    if least > most {
        return 0;
    }
    for dx in -SHRUB_MOST..=SHRUB_MOST {
        for dz in -SHRUB_MOST..=SHRUB_MOST {
            let across = dx * dx + dz * dz;
            if across > SHRUB_MOST * SHRUB_MOST {
                continue;
            }
            let (x, z) = (column.x - dx, column.z - dz);
            let hashes = column_hash(shape, SHRUB_SALT, x, z);
            for y in least..=most {
                let h = cell_hash(hashes, y);
                if h % 1000 >= SHRUB_PER_MILLE {
                    continue;
                }
                let radius = 1 + ((h >> 16) % 2) as i32;
                if across > radius * radius
                    || !under_air(shape, [x, y, z], column.ground)
                    || !shrub_fits(shape, [x, y, z], radius, column.ground)
                {
                    continue;
                }
                for up in (y + 1).max(lo)..=(y + 1 + radius).min(hi) {
                    if across + (up - y - 1).pow(2) <= radius * radius {
                        cells |= 1 << (up - lo);
                    }
                }
            }
        }
    }
    cells
}

/// Whether the cell is out of the shaft's air with the air over it, by the wall alone: what a
/// moss ledge needs, worked out from the terms of its angle without the rest of its column.
fn under_air(shape: &Shape, [x, y, z]: [i32; 3], ground: i32) -> bool {
    let (dx, dz) = (f64::from(x - shape.site.x), f64::from(z - shape.site.z));
    let (r, at) = (
        dx.hypot(dz) as f32,
        WallAngle::new(shape, dz.atan2(dx) as f32),
    );
    r >= at.radius(shape, y) && r < at.radius(shape, air_y(ground, y + 1))
}

/// Whether the cell `ledge` is a moss ledge with a mound of `radius` over it all in the air, the
/// columns' ground taken as `ground`.
fn shrub_fits(shape: &Shape, [x, y, z]: [i32; 3], radius: i32, ground: i32) -> bool {
    if !matches!(
        bare_cell(&column(shape, x, z, ground), y),
        Cell::Face(Material::Moss) | Cell::Fill(Material::Moss)
    ) {
        return false;
    }
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let across = dx * dx + dz * dz;
            if across > radius * radius {
                continue;
            }
            let c = column(shape, x + dx, z + dz, ground);
            for up in 0..=radius {
                if across + up * up <= radius * radius && bare_cell(&c, y + 1 + up) != Cell::Air {
                    return false;
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::f32::consts::TAU;

    use super::{wall_cell, LIP_ROWS};
    use crate::*;
    use {Cell::*, Material::*};

    /// The column `t` blocks out on the ray of `angle`.
    fn on_ray(angle: f32, t: f32) -> (i32, i32) {
        (
            (t * angle.cos()).round() as i32,
            (t * angle.sin()).round() as i32,
        )
    }

    /// Whether the cell is the rock of the wall, as a liana hangs from it.
    fn rock(cell: Cell) -> bool {
        matches!(
            cell,
            Face(Stone(_) | Moss) | Fill(Stone(_) | Moss) | Dam | Keep | Pruned
        )
    }

    #[test]
    fn the_outline_is_irregular_and_bounded() {
        for site in &SITES[..5] {
            let shape = Shape::new(*site, &|_, _| TEST_GROUND);
            let angle = |i: usize| i as f32 * TAU / 3600.0;
            let radii: Vec<f32> = (0..3600).map(|i| outline(&shape, angle(i))).collect();
            for (i, &r) in radii.iter().enumerate() {
                assert!((170.0..=252.0).contains(&r), "{site:?}: R0 {r} at {i}");
                let turned = outline(&shape, angle(i) + TAU);
                assert!((turned - r).abs() < 1e-3, "{site:?}: {r} then {turned}");
            }
            // not a circle: most angles are 0.3 or more from the angle 10 degrees on
            let differ = (0..3600)
                .filter(|&i| (radii[(i + 100) % 3600] - radii[i]).abs() >= 0.3)
                .count();
            assert!(differ * 10 >= 3600 * 9, "{site:?}: {differ} of 3600 differ");
        }
    }

    #[test]
    fn the_wall_recedes_under_the_lip() {
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let mean = (0..360)
                .map(|i| {
                    let angle = i as f32 * TAU / 360.0;
                    wall_radius(&shape, -60, angle) - wall_radius(&shape, 78, angle)
                })
                .sum::<f32>()
                / 360.0;
            assert!((8.0..=17.0).contains(&mean), "{site:?}: {mean}");
        }
    }

    #[test]
    fn the_beds_dip_and_change_stone() {
        let shape = test_shape();
        let changes = |angle: f32| -> Vec<i32> {
            (-90..78)
                .filter(|&y| bed_stone(&shape, y, angle) != bed_stone(&shape, y + 1, angle))
                .collect()
        };
        let (here, there) = (changes(0.5), changes(1.5));
        assert!(here.len() >= 12, "{} changes: {here:?}", here.len());
        assert_ne!(here, there);
    }

    #[test]
    fn the_wall_is_air_then_four_blocks_of_stone() {
        // each column of a ray, by its own radius: air (or a liana, or a shrub, in that air),
        // then at least 4 of the skin (more where a bed or a column beside steps out), then
        // the dam out to the engine's
        let shape = test_shape();
        for k in 0..8 {
            let angle = 0.1 + k as f32 * TAU / 8.0;
            for y in [40, -60] {
                let start = wall_radius(&shape, y, angle).floor() - 1.0;
                let (mut skin, mut dam, mut keep) = (0, 0, None);
                for t in 0..80 {
                    let (x, z) = on_ray(angle, start + t as f32);
                    let c = column(&shape, x, z, TEST_GROUND);
                    let rw = wall_radius(&shape, y, c.angle);
                    let cell = c.cell(y);
                    let what = format!("({x}, {y}, {z}), {:.2} from the wall: {cell:?}", c.r - rw);
                    if c.r < rw {
                        assert!(matches!(cell, Air | Put(Liana | OakLeaves)), "{what}");
                    } else if c.r < rw + SKIN as f32 {
                        assert!(matches!(cell, Face(Stone(_) | Moss)), "{what}");
                        skin += 1;
                    } else {
                        match cell {
                            Face(Stone(_) | Moss) => {
                                assert!(dam == 0 && keep.is_none(), "{what}: skin past the dam");
                                skin += 1;
                            }
                            Dam => {
                                assert!(keep.is_none(), "{what}: dam beyond the engine's");
                                dam += 1;
                            }
                            Keep => keep = keep.or(Some(t)),
                            _ => panic!("{what}"),
                        }
                    }
                }
                assert!(
                    skin >= 3 && dam > 0 && keep.is_some(),
                    "angle {angle}, y {y}: {skin} of skin, {dam} of dam, the engine's from {keep:?}"
                );
            }
        }
    }

    #[test]
    fn the_lips_top_is_filled_with_grass_on_dirt() {
        // filled where the engine left air, but where a river or a trace cuts it
        let shape = test_shape();
        for k in 0..72 {
            let angle = k as f32 * TAU / 72.0;
            let (x, z) = (150..300)
                .map(|t| on_ray(angle, t as f32))
                .find(|&(x, z)| wall_cell(&column(&shape, x, z, TEST_GROUND), 75) != Air)
                .expect("the lip");
            let c = column(&shape, x, z, TEST_GROUND);
            if crate::rivers::tests::in_band(&c) || crate::traces::tests::in_a_trace(&c) {
                continue;
            }
            let what = |y: i32| format!("({x}, {y}, {z}): {:?}", c.cell(y));
            assert_eq!(c.cell(76), Fill(Grass), "{}", what(76));
            for y in 74..=75 {
                assert_eq!(c.cell(y), Fill(Dirt), "{}", what(y));
            }
        }
    }

    #[test]
    fn the_leaves_near_a_carved_column_of_the_lip_are_pruned() {
        // over the ground of a kept column: pruned within 3 blocks of a carved one, as the
        // engine made it farther
        let shape = test_shape();
        let g = TEST_GROUND;
        let carved = |x: i32, z: i32| wall_cell(&column(&shape, x, z, g), g - LIP_ROWS) == Air;
        let (mut pruned, mut left) = (0, 0);
        for k in 0..180 {
            let angle = k as f32 * TAU / 180.0;
            for t in 150..260 {
                let (x, z) = on_ray(angle, t as f32);
                if carved(x, z) {
                    continue;
                }
                let near = (-3..=3_i32).any(|dx| {
                    (-3..=3_i32).any(|dz| dx * dx + dz * dz <= 9 && carved(x + dx, z + dz))
                });
                let c = column(&shape, x, z, g);
                for y in [g + 1, g + 6] {
                    let cell = wall_cell(&c, y);
                    assert_eq!(cell == Pruned, near, "({x}, {y}, {z}): {cell:?}");
                }
                if near {
                    pruned += 1;
                } else {
                    left += 1;
                }
            }
        }
        assert!(pruned > 500 && left > 500, "{pruned} pruned, {left} left");
    }

    #[test]
    fn nothing_over_the_lip_hangs_over_the_air() {
        // a column of the lip is carved whole, from under its top rows up to the sky, or kept
        // whole: the engine's trees and plants over it never float over the air under them
        let shape = sloped_shape();
        let (mut carved, mut kept) = (0, 0);
        for k in 0..720 {
            let angle = k as f32 * TAU / 720.0;
            for t in 170..260 {
                let (x, z) = on_ray(angle, t as f32);
                let ground = sloped_ground(x, z);
                let c = column(&shape, x, z, ground);
                let air = wall_cell(&c, ground - LIP_ROWS) == Air;
                for y in ground - LIP_ROWS + 1..=ground + 30 {
                    assert_eq!(
                        wall_cell(&c, y) == Air,
                        air,
                        "({x}, {y}, {z}), ground {ground}: {:?}",
                        wall_cell(&c, y)
                    );
                }
                if air {
                    carved += 1;
                } else {
                    kept += 1;
                }
            }
        }
        assert!(carved > 1000 && kept > 1000, "{carved} carved, {kept} kept");
    }

    #[test]
    fn moss_tops_the_ledges_of_the_beds() {
        // no cell left to the engine or dammed beside, over or under the shaft's air, from
        // the galleries' top to 3 under its column's ground: the skin covers ledge tops, overhangs and spur
        // flanks, and moss tops the ledges
        let shaft_air = |cell: Cell| matches!(cell, Air | Put(Liana | OakLeaves));
        for (n, shape) in [test_shape(), sloped_shape()].iter().enumerate() {
            let ground = |x, z| {
                if n == 0 {
                    TEST_GROUND
                } else {
                    sloped_ground(x, z)
                }
            };
            let mut columns: HashMap<(i32, i32), Vec<Cell>> = HashMap::new();
            let mut cells = |x: i32, z: i32| -> Vec<Cell> {
                columns
                    .entry((x, z))
                    .or_insert_with(|| {
                        let c = column(shape, x, z, ground(x, z));
                        (GALLERY_TOP - 1..=ground(x, z) + 1)
                            .map(|y| c.cell(y))
                            .collect()
                    })
                    .clone()
            };
            let at = |cells: &[Cell], y: i32| cells[(y - GALLERY_TOP + 1) as usize];
            let mut ledges = 0;
            // all around, and closely over the flanks of the spurs and of the bays
            let flanks = shape
                .wall
                .spurs
                .iter()
                .chain(&shape.wall.bays)
                .flat_map(|b| {
                    (0..=32).map(move |i| b.angle + b.width * (i as f32 / 16.0 - 1.0) * 1.3)
                });
            let angles: Vec<f32> = (0..48)
                .map(|k| 0.05 + k as f32 * TAU / 48.0)
                .chain(flanks)
                .collect();
            for angle in angles {
                for t in 150..=300 {
                    let (x, z) = on_ray(angle, t as f32);
                    let g = ground(x, z);
                    let c = column(shape, x, z, g);
                    let here = cells(x, z);
                    for y in GALLERY_TOP..=g - 3 {
                        // the shaft's, not a gallery's
                        if !shaft_air(at(&here, y)) || c.r >= wall_radius(shape, y, c.angle) + 1.0 {
                            continue;
                        }
                        let what = |side: &str, cell: Cell| {
                            format!("shape {n}: ({x}, {y}, {z}) in the air, {side}: {cell:?}")
                        };
                        // each neighbour under its own column's lip rows (the lip keeps the
                        // engine's top)
                        let mut near = vec![("under", at(&here, y - 1))];
                        if y < g - 3 {
                            near.push(("over", at(&here, y + 1)));
                        }
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            if y <= ground(x + dx, z + dz) - 3 {
                                near.push(("beside", at(&cells(x + dx, z + dz), y)));
                            }
                        }
                        for (side, cell) in near {
                            assert!(!matches!(cell, Dam | Keep), "{}", what(side, cell));
                        }
                        let under = at(&here, y - 1);
                        assert!(
                            !matches!(under, Face(Stone(_))),
                            "{}",
                            what("bare stone under", under)
                        );
                        ledges += usize::from(under == Face(Moss));
                    }
                }
            }
            assert!(ledges >= 100, "shape {n}: {ledges} moss ledges");
        }
    }

    #[test]
    fn lianas_hang_from_overhangs() {
        // the wall's lianas hang from every overhang but none in the Veil: one held over it
        // stops short of it
        let shape = test_shape();
        let (mut over, mut under) = (0, 0);
        for k in 0..72 {
            let angle = k as f32 * TAU / 72.0;
            for t in 150..=300 {
                let (x, z) = on_ray(angle, t as f32);
                let c = column(&shape, x, z, TEST_GROUND);
                // from y -251 to 99, indexed y + 251
                let cells: Vec<Cell> = (-251..=99).map(|y| c.cell(y)).collect();
                let at = |y: i32| cells[(y + 251) as usize];
                for y in -250..=78 {
                    if at(y) != Put(Liana) {
                        continue;
                    }
                    let what = format!("a liana at ({x}, {y}, {z})");
                    let run = (1..=40).find(|&d| at(y + d) != Put(Liana));
                    let held = run.map(|d| at(y + d));
                    let garden = |y| crate::leaning::span_at(c.garden, y).is_some();
                    if garden(y) || run.is_some_and(|d| garden(y + d)) {
                        // the floor's trees' or a cradle's (`lagoon`, `cradles`), or the wall's
                        // from under a cradle's soil, which faces its rock there
                        continue;
                    }
                    if !c.needles.is_empty() && held.is_some_and(|h| matches!(h, Put(_))) {
                        // a needle's, an island's or a terrace's (`needles::lianas`)
                        continue;
                    }
                    if held == Some(Put(Travertine)) {
                        // a basin's, under its lip (`basins`)
                        continue;
                    }
                    assert!(
                        !(VEIL_BOTTOM..=VEIL_TOP).contains(&y),
                        "{what}: in the Veil, held by {held:?} at {run:?} above"
                    );
                    assert!(y < TEST_GROUND, "{what}: over the ground");
                    // in the air, or on a shrub's leaves or a plume, or reaching down to a
                    // cradle or a floor's tree, planted over the air it hangs in
                    assert!(
                        matches!(at(y - 1), Air | Put(Liana | OakLeaves | Plume)) || garden(y - 1),
                        "{what}: on {:?}",
                        at(y - 1)
                    );
                    assert!(
                        held.is_some_and(rock)
                            && run.is_some_and(|d| d <= if y < VEIL_BOTTOM { 30 } else { 20 }),
                        "{what}: hangs from {held:?} at {run:?} above"
                    );
                    if y > VEIL_TOP {
                        over += 1;
                    } else {
                        under += 1;
                    }
                }
            }
        }
        assert!(
            over >= 200 && under >= 50,
            "{over} over the Veil, {under} under it"
        );
    }
}
