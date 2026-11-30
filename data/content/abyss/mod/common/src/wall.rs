//! The wall of the shaft: the mouth's irregular outline, and under it a wall of dipping beds of
//! stone that recedes under the lip, grooved by flutes and broken by spurs; its skin of the beds'
//! stone and moss, the dam beyond it, and the lianas and shrubs on it.
//!
//! `Rw(θ, y) = R0(θ) + bell(y) + bed_offset(y') + F(θ) + W(θ) + 1.5 V(200 θ, y; 9) - spurs(θ, y)`,
//! `R0(θ) = 196 + 16 N(θ; 9) + 6 N(θ; 31) + bays`, `y' = y + 5 sin(θ - φ) + 2 N(θ; 7)`.

use std::f32::consts::{PI, TAU};

use crate::noise::{circle, ring};
use crate::site::{draw, mix};
use crate::woods::bare_cell;
use crate::{
    column, Cell, Column, Material, Shape, Site, FLOOR_Y, LIP_REF, LIQUID_MARGIN, REGION_TOP, SKIN,
    VEIL_TOP,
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
const BED_OFFSET: (f32, f32) = (-3.5, 4.0);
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

/// A liana hangs from one underside in `LIANA_ONE_IN`, 3 to 20 long, from y -50 up.
const LIANA_ONE_IN: u64 = 10;
const LIANA_SHORTEST: i32 = 3;
const LIANA_LONGEST: i32 = 20;
const LIANA_HIGHEST_LEAST: i32 = VEIL_TOP - 10;
/// A shrub sits on `SHRUB_PER_MILLE` in 1000 of the moss ledges over the Veil, its radius 1 or 2.
const SHRUB_PER_MILLE: u64 = 12;
const SHRUB_MOST: i32 = 2;
/// The salts of the hashes of the cells that hold a liana or a shrub.
const LIANA_SALT: u64 = 9;
const SHRUB_SALT: u64 = 10;
/// The rows of the lip, under the ground, whose air follows the skin's top row.
const LIP_ROWS: i32 = 3;
/// How many radii a column keeps, one a block from `FLOOR_Y` to `REGION_TOP` + 1.
const RADII: usize = (REGION_TOP - FLOOR_Y + 2) as usize;

/// A bump of the wall around an angle: a bay, out, or a spur, in.
#[derive(Clone, Copy, Debug)]
struct Bump {
    angle: f32,
    width: f32,
    depth: f32,
}

/// How far apart two angles are, in [0, PI].
fn apart(a: f32, b: f32) -> f32 {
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
}

/// A number in `[lo, hi)` drawn from the site and `n`.
fn uniform(site: &Site, n: u64, (lo, hi): (f32, f32)) -> f32 {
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
        }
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
fn noise(site: &Site, (salt, k, amplitude): (u64, usize, f32), angle: f32) -> f32 {
    amplitude * circle(site, salt, k, angle)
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
    DIP * (angle - shape.wall.dip_phase).sin() + noise(&shape.site, DIP_NOISE, angle)
}

/// `R0`: the radius of the mouth's outline at the world angle `angle`.
pub fn outline(shape: &Shape, angle: f32) -> f32 {
    let site = &shape.site;
    OUTLINE
        + OUTLINE_NOISES
            .iter()
            .map(|&n| noise(site, n, angle))
            .sum::<f32>()
        + shape.wall.bays.iter().map(|b| b.at(angle)).sum::<f32>()
}

/// `Rw`: the radius of the wall at `y` and the world angle `angle`, the shaft's air within it.
pub fn wall_radius(shape: &Shape, y: i32, angle: f32) -> f32 {
    WallColumn::new(shape, angle, 0.0).radius(shape, y)
}

/// The stone of the bed at `y` and the world angle `angle`.
pub fn bed_stone(shape: &Shape, y: i32, angle: f32) -> Stone {
    shape
        .wall
        .bed((y as f32 + dip(shape, angle)).floor() as i32)
        .stone
}

/// The terms of the wall at a column's angle, which do not change with `y`, and their bounds
/// over the angles of the columns within 4 blocks of it.
pub(crate) struct WallColumn {
    angle: f32,
    /// `R0 + F + W`.
    face: f32,
    dip: f32,
    /// The spurs at their full rise.
    spur: f32,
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
        let (site, plan) = (&shape.site, &shape.wall);
        let noises = OUTLINE_NOISES
            .iter()
            .chain([&WAVER])
            .map(|&n| noise(site, n, angle))
            .sum::<f32>();
        let flutes = FLUTES
            .iter()
            .map(|&(turns, salt, k, bend, depth)| {
                depth
                    * (turns * angle + bend * circle(site, salt, k, angle))
                        .sin()
                        .max(0.0)
            })
            .sum::<f32>();
        let sum = |bumps: &[Bump], f: &dyn Fn(&Bump) -> f32| bumps.iter().map(f).sum::<f32>();
        let bays = sum(&plan.bays, &|b| b.at(angle));
        let spur = sum(&plan.spurs, &|b| b.at(angle));
        let spur_most = sum(&plan.spurs, &|b| b.most(angle, reach));
        let face = OUTLINE + noises + bays + flutes;
        let drift = NOISE_SLOPE * reach;
        let face_most =
            OUTLINE + noises + drift + sum(&plan.bays, &|b| b.most(angle, reach)) + FLUTES_MOST;
        let face_least = OUTLINE + noises - drift + sum(&plan.bays, &|b| b.least(angle, reach));
        let dip = dip(shape, angle);
        let rough = ROUGH.3;
        Self {
            angle,
            face,
            dip,
            spur,
            face_most,
            dip_least: dip - DIP_SLOPE * reach,
            dip_most: dip + DIP_SLOPE * reach,
            spur_least: sum(&plan.spurs, &|b| b.least(angle, reach)),
            least: face + plan.offset_least - rough - spur,
            most: face + BELL + plan.offset_most + rough,
            near_least: face_least + plan.offset_least - rough - spur_most,
            dam_most: face_most + BELL + plan.offset_most + rough + (SKIN + LIQUID_MARGIN) as f32,
        }
    }

    /// `Rw` at `y`: a bed's offset, the bell and the roughness over the terms of the angle.
    pub(crate) fn radius(&self, shape: &Shape, y: i32) -> f32 {
        let (salt, cells, spacing, amplitude) = ROUGH;
        self.face
            + bell(y)
            + shape.wall.bed((y as f32 + self.dip).floor() as i32).offset
            + amplitude * ring(&shape.site, salt, cells, self.angle, spacing, y as f32)
            - self.spur * rise(y)
    }

    /// How far out the engine's liquids are dammed at `y`, so that none is left within
    /// `LIQUID_MARGIN` of the air of the wall. A cell within that margin is at most 4 blocks
    /// along x or z from the air's column, at most 4 up or down, and the air of the lip's top
    /// rows follows the row 3 under them, so the air it is near follows `Rw` at y - 7 to y + 4,
    /// at an angle within `asin(4 / r)` of the cell's (`reach`). Over these the most of `Rw` is
    /// bounded term by term: of the outline's noises and the waver by their steepest slope
    /// times the reach (`NOISE_SLOPE`), of the bays at their nearest angle, of the flutes by
    /// their depth, of the bell at y - 7, of the beds by the most set back of those the dipped
    /// window meets (the dip moves by `DIP_SLOPE` times the reach), of the roughness by 1.5, and
    /// the spurs by their least at y - 7 and at their farthest angle. Then the skin and the
    /// margin.
    fn dam(&self, shape: &Shape, y: i32) -> f32 {
        let (lo, hi) = (y - LIP_ROWS - LIQUID_MARGIN, y + LIQUID_MARGIN);
        self.face_most
            + bell(lo)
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
    /// `Rw` at `y` at the column's angle, worked out once.
    pub(crate) fn radius(&self, y: i32) -> f32 {
        let radii = self
            .radii
            .get_or_init(|| vec![std::cell::Cell::new(f32::NAN); RADII].into_boxed_slice());
        let Some(slot) = usize::try_from(y - FLOOR_Y).ok().and_then(|i| radii.get(i)) else {
            return self.wall.radius(self.shape, y);
        };
        if slot.get().is_nan() {
            slot.set(self.wall.radius(self.shape, y));
        }
        slot.get()
    }

    /// The y whose radius the shaft's air at `y` follows: its own, but for the top rows of the
    /// lip, the engine's grass and dirt, which follow the skin's top row under them so that the
    /// lip keeps them whole.
    fn air_y(&self, y: i32) -> i32 {
        if (self.ground - LIP_ROWS + 1..=self.ground).contains(&y) {
            self.ground - LIP_ROWS
        } else {
            y
        }
    }

    /// Whether the cell at `y` is in the shaft's air.
    fn in_air(&self, y: i32) -> bool {
        self.r < self.radius(self.air_y(y))
    }
}

/// The wall's cell at `y` of the column: the shaft's air within `Rw`; the skin, 4 blocks of the
/// bed's stone or of moss, under the lip's top rows; the dam; the engine's beyond.
pub(crate) fn wall_cell(column: &Column, y: i32) -> Cell {
    let wall = &column.wall;
    if !(FLOOR_Y..=REGION_TOP).contains(&y) || column.r >= wall.dam_most {
        Cell::Keep
    } else if column.r < wall.least || column.in_air(y) {
        Cell::Air
    } else if y <= column.ground - LIP_ROWS && column.r < column.radius(y) + SKIN as f32 {
        Cell::Face(skin(column, y))
    } else if column.r < wall.dam(column.shape, y) {
        Cell::Dam
    } else {
        Cell::Keep
    }
}

/// A cell of the skin: moss on top of it under the air (each ledge of the beds), in patches,
/// and in more of them near the ground; else the bed's stone.
fn skin(column: &Column, y: i32) -> Material {
    let (salt, cells, spacing) = MOSS;
    let v = ring(
        &column.shape.site,
        salt,
        cells,
        column.angle,
        spacing,
        y as f32,
    );
    if column.in_air(y + 1) || v > MOSS_PATCH || y >= column.ground - MOSS_LIP && v > MOSS_NEAR_LIP
    {
        Material::Moss
    } else {
        let dipped = (y as f32 + column.wall.dip).floor() as i32;
        Material::Stone(column.shape.wall.bed(dipped).stone)
    }
}

/// Whether the cell is the rock of the wall, which a liana hangs from.
fn rock(cell: Cell) -> bool {
    matches!(
        cell,
        Cell::Face(Material::Stone(_) | Material::Moss) | Cell::Dam | Cell::Keep
    )
}

/// What hangs or sits in the air at `y` of the column, on the wall: a liana or a shrub.
pub(crate) fn hanger(column: &Column, y: i32) -> Option<Material> {
    let wall = &column.wall;
    if y < LIANA_HIGHEST_LEAST - LIANA_LONGEST + 1
        || y > column.ground
        || column.r >= wall.most
        || column.r < wall.near_least - SHRUB_MOST as f32 - 1.0
    {
        return None;
    }
    let lo = y.div_euclid(16) * 16;
    let (lianas, leaves) = match column.hangers.get() {
        Some((at, lianas, leaves)) if at == lo => (lianas, leaves),
        _ => {
            let (lianas, leaves) = (lianas(column, lo), shrubs(column, lo));
            column.hangers.set(Some((lo, lianas, leaves)));
            (lianas, leaves)
        }
    };
    let bit = 1 << (y - lo);
    if lianas & bit != 0 {
        Some(Material::Liana)
    } else if leaves & bit != 0 {
        Some(Material::OakLeaves)
    } else {
        None
    }
}

/// The lianas of the column in the 16 blocks from `lo`, a bit a block: from one in ten of the
/// undersides of its rock over the air (under the ground, from y -50 up), 3 to 20 long, straight
/// down while in the air, and a block short of what is under them.
fn lianas(column: &Column, lo: i32) -> u16 {
    let hi = lo + 15;
    let air = |y| bare_cell(column, y) == Cell::Air;
    let hashes = column_hash(column.shape, LIANA_SALT, column.x, column.z);
    let mut cells = 0;
    let highest = (hi + LIANA_LONGEST - 1).min(column.ground - 1);
    for top in (lo.max(LIANA_HIGHEST_LEAST)..=highest).rev() {
        if !air(top) || !rock(bare_cell(column, top + 1)) {
            continue;
        }
        let h = cell_hash(hashes, top);
        if h % LIANA_ONE_IN != 0 {
            continue;
        }
        let span = (LIANA_LONGEST - LIANA_SHORTEST + 1) as u64;
        let long = LIANA_SHORTEST + ((h >> 8) % span) as i32;
        let free = (0..=long).take_while(|&k| air(top - k)).count() as i32;
        let long = long.min(free - 1);
        if long < LIANA_SHORTEST {
            continue;
        }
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
    for dx in -SHRUB_MOST..=SHRUB_MOST {
        for dz in -SHRUB_MOST..=SHRUB_MOST {
            let (x, z) = (column.x - dx, column.z - dz);
            let hashes = column_hash(shape, SHRUB_SALT, x, z);
            for y in least..=most {
                let h = cell_hash(hashes, y);
                if h % 1000 >= SHRUB_PER_MILLE {
                    continue;
                }
                let radius = 1 + ((h >> 16) % 2) as i32;
                let across = dx * dx + dz * dz;
                if across > radius * radius || !shrub_fits(shape, [x, y, z], radius, column.ground)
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

/// Whether the cell `ledge` is a moss ledge with a mound of `radius` over it all in the air, the
/// columns' ground taken as `ground`.
fn shrub_fits(shape: &Shape, [x, y, z]: [i32; 3], radius: i32, ground: i32) -> bool {
    if bare_cell(&column(shape, x, z, ground), y) != Cell::Face(Material::Moss) {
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
    use std::f32::consts::TAU;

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
        matches!(cell, Face(Stone(_) | Moss) | Dam | Keep)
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
            let (least, most) = radii
                .iter()
                .fold((f32::INFINITY, 0f32), |(l, m), &r| (l.min(r), m.max(r)));
            println!("R0 in [{least:.1}, {most:.1}], {differ} of 3600 differ from 10 degrees on");
            assert!(differ * 10 >= 3600 * 9, "{site:?}: {differ} of 3600 differ");
        }
    }

    #[test]
    fn the_wall_recedes_under_the_lip() {
        let shape = test_shape();
        let mean = (0..360)
            .map(|i| {
                let angle = i as f32 * TAU / 360.0;
                wall_radius(&shape, -60, angle) - wall_radius(&shape, 78, angle)
            })
            .sum::<f32>()
            / 360.0;
        println!("the wall recedes by {mean:.2} on average from y 78 to y -60");
        assert!((8.0..=13.0).contains(&mean), "{mean}");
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
        println!("changes of stone at {here:?}, 1 rad on at {there:?}");
        assert!(here.len() >= 12, "{} changes: {here:?}", here.len());
        assert_ne!(here, there);
    }

    #[test]
    fn the_wall_is_air_then_four_blocks_of_stone() {
        // each column of a ray, by its own radius: air (or a liana, or a shrub, in that air),
        // then 4 of the skin, then the dam out to the engine's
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
                        assert!(matches!(cell, Dam | Keep), "{what}");
                        match cell {
                            Dam => {
                                assert!(keep.is_none(), "{what}: dam beyond the engine's");
                                dam += 1;
                            }
                            _ => keep = keep.or(Some(t)),
                        }
                    }
                }
                assert!(
                    (3..=5).contains(&skin) && dam > 0 && keep.is_some(),
                    "angle {angle}, y {y}: {skin} of skin, {dam} of dam, the engine's from {keep:?}"
                );
            }
        }
    }

    #[test]
    fn the_lip_keeps_the_engines_top() {
        let shape = test_shape();
        for k in 0..72 {
            let angle = k as f32 * TAU / 72.0;
            let (x, z) = (150..300)
                .map(|t| on_ray(angle, t as f32))
                .find(|&(x, z)| column(&shape, x, z, TEST_GROUND).cell(75) != Air)
                .expect("the lip");
            let c = column(&shape, x, z, TEST_GROUND);
            for y in 74..=76 {
                assert!(
                    matches!(c.cell(y), Dam | Keep),
                    "({x}, {y}, {z}): {:?}",
                    c.cell(y)
                );
            }
        }
    }

    #[test]
    fn moss_tops_the_ledges_of_the_beds() {
        let shape = test_shape();
        let mut ledges = 0;
        for k in 0..24 {
            let angle = 0.05 + k as f32 * TAU / 24.0;
            for t in 150..=300 {
                let (x, z) = on_ray(angle, t as f32);
                let c = column(&shape, x, z, TEST_GROUND);
                let cells: Vec<Cell> = (GALLERY_TOP..=TEST_GROUND + 1).map(|y| c.cell(y)).collect();
                for (i, pair) in cells.windows(2).enumerate() {
                    let y = GALLERY_TOP + i as i32;
                    if pair[1] != Air {
                        continue;
                    }
                    assert!(
                        !matches!(pair[0], Face(Stone(_))),
                        "({x}, {y}, {z}): bare stone under the air"
                    );
                    ledges += usize::from(pair[0] == Face(Moss));
                }
            }
        }
        println!("{ledges} moss ledges");
        assert!(ledges >= 100, "{ledges} moss ledges");
    }

    #[test]
    fn lianas_hang_from_overhangs() {
        let shape = test_shape();
        let mut lianas = 0;
        for k in 0..72 {
            let angle = k as f32 * TAU / 72.0;
            for t in 150..=300 {
                let (x, z) = on_ray(angle, t as f32);
                let c = column(&shape, x, z, TEST_GROUND);
                // from y -61 to 99, indexed y + 61
                let cells: Vec<Cell> = (-61..=99).map(|y| c.cell(y)).collect();
                let at = |y: i32| cells[(y + 61) as usize];
                for y in -40..=78 {
                    if at(y) != Put(Liana) {
                        continue;
                    }
                    lianas += 1;
                    let what = format!("a liana at ({x}, {y}, {z})");
                    assert!(y < TEST_GROUND, "{what}: over the ground");
                    // in the air, or on a shrub's leaves
                    assert!(
                        matches!(at(y - 1), Air | Put(Liana | OakLeaves)),
                        "{what}: on {:?}",
                        at(y - 1)
                    );
                    let run = (1..=40).find(|&d| at(y + d) != Put(Liana));
                    let held = run.map(|d| at(y + d));
                    if held == Some(Put(Leaves)) {
                        // the hanging forest's, under a ledge (`flora`)
                        lianas -= 1;
                        continue;
                    }
                    assert!(
                        held.is_some_and(rock) && run.is_some_and(|d| d <= 20),
                        "{what}: hangs from {held:?} at {run:?} above"
                    );
                }
            }
        }
        println!("{lianas} cells of lianas");
        assert!(lianas >= 200, "{lianas} cells of lianas");
    }
}
