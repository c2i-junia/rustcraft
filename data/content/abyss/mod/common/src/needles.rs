//! The needles: eleven leaning spires of the beds' stone, from the floor of the shaft up out of
//! the Veil, crowned with grass and trees; three hold a pool that spills down their side in a
//! chain of falls.
//!
//! Axis `c(y) = c0 + lean (top - y) / 100`. Radius `rb (0.34 + 0.66 f^0.55) + skirt`, `f =
//! clamp((top - y) / (top + 80))`, `skirt = 0.9 rb clamp((VEIL_TOP + 10 - y) / 60)²`, times
//! `1 + 0.16 V + 0.22 V'` (lumps), plus `0.4 o` (the bed's offset) and `1.4 max(0, sin(k α +
//! φ))` (flutes); the top 5 blocks rounded, and never thinner than 2.5 (1.5 on top), so that a
//! thin top still stands on its axis. Every cell is a pure function of the shape and `(x, y,
//! z)`: a column finds the needles whose plan holds it (`needle_hits`) and keeps what it worked
//! out for them (the cap of grass, the trees and lianas near it).
//!
//! A pool's water spills through a channel along its notch, at the row under the top, out of the
//! rock (`outlet`), and falls straight down as real water (`Material::Falls`): a needle widens
//! too fast under its top for a fall to clear it, and water that met its side would spread over
//! it. So each fall lands in a vasque cut in the rock where it meets it, a channel of water a
//! cell wide along the notch's ray, closed by travertine where the rock does not close it, which
//! spills from its end into the next fall, a few cells out, where that one drops `CHAIN_DROP`
//! rows at the least; and so on down to the Lagoon's water, or to a last vasque on its ground
//! (`plan_chains`). The falls, the vasques and their rims are the pool's chain, planned once.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::gardens::TerracePlan;
use crate::nests::{POOL_CLEAR, SEAT};
use crate::noise::plane;
use crate::site::{draw, mix};
use crate::trees::{self, Giant, SmallTree};
use crate::wall::{bed, least_radius, WallAngle, BED_OFFSET};
use crate::woods::bare_cell;
use crate::{
    wall_radius, Cell, Column, Material, Shape, Site, FLOOR_Y, VEIL_BOTTOM, VEIL_TOP, WATER_TOP,
};

/// The top of le Doigt, the great needle, over the lip.
pub const DOIGT_TOP: i32 = 104;

/// A needle, in world coordinates: the centre of its top, its base radius `rb`, the height of
/// its top, its lean (blocks across per 100 down), whether it holds a pool, and its tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Needle {
    pub x: f32,
    pub z: f32,
    pub base: f32,
    pub top: i32,
    pub lean: [f32; 2],
    pub pool: bool,
    pub tree: NeedleTree,
}

/// What grows on a needle's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NeedleTree {
    Giant { trunk_height: i32, crown: f32 },
    Small,
    None,
}

const COUNT: usize = 11;
/// Where a needle's top centre may stand: its distance to the centre, how far from the wall at
/// its top (beyond its base radius), and from another (beyond both).
const NEAREST: f32 = 40.0;
const FARTHEST: f32 = 175.0;
const FROM_WALL: f32 = 14.0;
const APART: f32 = 18.0;
/// The most a needle leans along x and along z, in blocks per 100.
const LEAN: f32 = 9.0;
/// Le Doigt's base radius and tree; the two other pools' tops, base radii and giant; the eight
/// others' tops and base radii.
const DOIGT_BASE: f32 = 26.0;
const DOIGT_GIANT: (i32, f32) = (14, 9.5);
/// How far from the axis of the top a giant tree stands.
const GIANT_OFFSET: (f32, f32) = (4.0, 6.0);
const POOL_TOPS: (i32, i32) = (40, 82);
const POOL_BASES: (f32, f32) = (14.0, 17.0);
const POOL_GIANT: (i32, f32) = (9, 6.0);
const TOPS: (i32, i32) = (-6, 82);
const BASES: (f32, f32) = (7.0, 15.0);
/// The radius's terms: the skirt, the lumps' amplitudes and their spacings, the share of the
/// bed's offset and the flutes' depth.
const SKIRT: f32 = 0.9;
const SKIRT_FROM: i32 = VEIL_TOP + 10;
const SKIRT_OVER: f32 = 60.0;
const LUMP: f32 = 0.16;
const BIG_LUMP: f32 = 0.22;
const BEDS: f32 = 0.4;
const FLUTE: f32 = 1.4;
/// The top rows rounded, and how.
const ROUNDED: i32 = 5;
const ROUND_SPAN: f32 = 6.5;
/// The thinnest a needle is under its top, and on it.
const THINNEST: f32 = 2.5;
const THINNEST_TOP: f32 = 1.5;
/// How near the wall a needle may come (its skirt is clipped), and the woods.
const WALL_GAP: f32 = 6.0;
const WOODS_GAP: f32 = 4.0;
/// A pool: its depth under the top, how far in from the needle's side, its least radius, half
/// the width of its notch and of the channel in it, and how far out of the needle the strip its
/// chain falls in is kept clear while the needles are drawn.
const POOL_DEPTH: i32 = 2;
const POOL_RIM: f32 = 3.0;
const POOL_LEAST: f32 = 2.0;
pub(crate) const NOTCH_HALF: f32 = 2.5;
const CHANNEL_HALF: f32 = 1.5;
const CASCADE_OUT: f32 = 3.0;
/// A pool's chain: the fewest rows a fall drops before its vasque, the longest a vasque is (past
/// it, the first cell out of the rock ends it), and the most falls.
const CHAIN_DROP: i32 = 6;
const VASQUE_LONGEST: usize = 6;
const CHAIN_FALLS: usize = 80;
/// The cap of a column: its top cell within `CAP_DEPTH` of the needle's top, grass, then
/// `DIRT` of dirt; and moss on the needle's skin within `MOSS_DEPTH` of its top, in patches.
pub(crate) const CAP_DEPTH: i32 = 8;
const DIRT: i32 = 3;
const MOSS_DEPTH: i32 = 18;
const MOSS_PATCH: f32 = -0.3;
/// Under the Veil, moss on the skin where the moss's noise is over `DEEP_MOSS_PATCH`.
pub(crate) const DEEP_MOSS_PATCH: f32 = -0.45;
/// How far in from its radius a cell of rock may still be on the skin, for the moss.
const SKIN_DEPTH: f32 = 2.0;
/// A liana under one in `LIANA_ONE_IN` of the undersides of a needle (one in
/// `DEEP_LIANA_ONE_IN` under the Veil), 3 to 12 long.
const LIANA_ONE_IN: u64 = 5;
const DEEP_LIANA_ONE_IN: u64 = 4;
const LIANA_SHORTEST: i32 = 3;
pub(crate) const LIANA_LONGEST: i32 = 12;
/// The candidates drawn for each needle of a layout, at most, and the layouts.
const ATTEMPTS: u64 = 5_000;
const ROUNDS: u64 = 64;
/// The first number drawn for the needles, clear of those of the wall, ledges and galleries.
const DRAWS: u64 = 100_000;
/// The noises of the lumps and of the moss (`plane`), clear of the wall's 1 to 8.
const LUMP_SALT: u64 = 20;
const BIG_LUMP_SALT: u64 = 21;
pub(crate) const MOSS_SALT: u64 = 22;
/// The key of the hashes of the needles' cells, and their salts.
const KEY: u64 = 0x4E45_4544_4C45_5321;
pub(crate) const SMALL_TREE_SALT: u64 = 1;
const LIANA_SALT: u64 = 2;
pub(crate) const LEAF_SALT: u64 = 3;
const PLUME_SALT: u64 = 4;
pub(crate) const POD_SALT: u64 = 5;
/// A plume stands on one in `PLUME_ONE_IN` of the cells of a top's grass.
const PLUME_ONE_IN: u64 = 12;

/// The needles of a shape, the islands under the Veil, and what their cells need: the plans of
/// the needles, then those of the islands (`gardens`).
#[derive(Default)]
pub(crate) struct Needles {
    list: Vec<Needle>,
    pub(crate) islands: Vec<Needle>,
    pub(crate) plans: Vec<NeedlePlan>,
    /// Out to this radius from the centre, no cell is within `WALL_GAP` of the wall.
    pub(crate) safe: f32,
}

/// A needle (or an island) and what its cells need: its flutes, its radius under the lumps at
/// each y, the direction of its pool's notch, its giant tree, the nest its pool keeps clear of
/// (the centre of its floor, and the height of the grass its seat is cut down to), its
/// terraces, the rows they cover, and how far its plan reaches from its axis.
pub(crate) struct NeedlePlan {
    pub(crate) needle: Needle,
    pub(crate) island: bool,
    flutes: f32,
    phase: f32,
    /// `base + skirt` at each y from `FLOOR_Y + 1` to the top.
    core: Vec<f32>,
    notch: (f32, f32),
    pub(crate) giant: Option<Giant>,
    pub(crate) nest: Option<(i32, i32, i32)>,
    pub(crate) terraces: Vec<TerracePlan>,
    pub(crate) terrace_rows: (i32, i32),
    pub(crate) reach: f32,
    /// Its pool's chain (`plan_chains`): the cells of each column, and the columns of each row.
    chain: Chain,
}

/// A pool's chain of falls and vasques: each column's cells (row, what it holds), in order, and
/// the columns of each row.
#[derive(Default)]
pub(crate) struct Chain {
    columns: BTreeMap<(i32, i32), Vec<(i32, Material)>>,
    rows: BTreeMap<i32, Vec<(i32, i32)>>,
}

/// A number in `[0, 1)` drawn from the site and `n`.
fn unit(site: &Site, n: u64) -> f32 {
    (draw(site, n) >> 40) as f32 / (1u64 << 24) as f32
}

/// A number drawn from the site, a salt and the cell `(x, y, z)`.
pub(crate) fn hash(site: &Site, salt: u64, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(KEY ^ salt) ^ mix(column) ^ u64::from(y as u32))
}

impl NeedlePlan {
    fn new(needle: Needle, flutes: f32, phase: f32, notch: (f32, f32)) -> Self {
        let top = needle.top;
        let law = ((top + 80) as f32, SKIRT_FROM, SKIRT_OVER);
        Self::with_law(needle, flutes, phase, notch, law, false)
    }

    /// An island's plan: the needles' radius, its narrowing over `taper` rows under its top, its
    /// skirt from `skirt_from` down over `skirt_over` rows.
    pub(crate) fn island(
        needle: Needle,
        phase: f32,
        (taper, skirt_from, skirt_over): (f32, i32, f32),
    ) -> Self {
        let flutes = (needle.base / 2.0).floor().max(5.0);
        let law = (taper, skirt_from, skirt_over);
        Self::with_law(needle, flutes, phase, (0.0, 0.0), law, true)
    }

    /// The plan, its radius `rb (0.34 + 0.66 f^0.55) + skirt` with `f` over `taper` rows under
    /// the top and the skirt from `skirt_from` down over `skirt_over` rows.
    fn with_law(
        needle: Needle,
        flutes: f32,
        phase: f32,
        notch: (f32, f32),
        (taper, skirt_from, skirt_over): (f32, i32, f32),
        island: bool,
    ) -> Self {
        let (rb, top) = (needle.base, needle.top);
        let core = (FLOOR_Y + 1..=top)
            .map(|y| {
                let f = ((top - y) as f32 / taper).clamp(0.0, 1.0);
                let skirt = (skirt_from - y) as f32 / skirt_over;
                rb * (0.34 + 0.66 * f.powf(0.55)) + SKIRT * rb * skirt.clamp(0.0, 1.0).powi(2)
            })
            .collect();
        let mut plan = Self {
            needle,
            island,
            flutes,
            phase,
            core,
            notch,
            giant: None,
            nest: None,
            terraces: Vec::new(),
            terrace_rows: (i32::MAX, i32::MIN),
            reach: 0.0,
            chain: Chain::default(),
        };
        plan.reach = plan.widest(FLOOR_Y + 1);
        plan
    }

    pub(crate) fn top(&self) -> i32 {
        self.needle.top
    }

    /// The axis at `y`.
    pub(crate) fn axis(&self, y: i32) -> (f32, f32) {
        let h = (self.needle.top - y) as f32 / 100.0;
        let [lx, lz] = self.needle.lean;
        (self.needle.x + lx * h, self.needle.z + lz * h)
    }

    /// How far the cell is from the axis at its `y`, and the offsets.
    fn off_axis(&self, x: i32, y: i32, z: i32) -> (f32, f32, f32) {
        let (ax, az) = self.axis(y);
        let (dx, dz) = (x as f32 - ax, z as f32 - az);
        (dx.hypot(dz), dx, dz)
    }

    /// `base + skirt` at `y`, from `FLOOR_Y + 1` to the top.
    fn core(&self, y: i32) -> f32 {
        self.core[(y - FLOOR_Y - 1) as usize]
    }

    /// How much of the radius the rounding of the top leaves at `y`.
    fn round(&self, y: i32) -> f32 {
        let from = self.needle.top - ROUNDED;
        if y > from {
            (1.0 - ((y - from) as f32 / ROUND_SPAN).powi(2))
                .max(0.0)
                .sqrt()
        } else {
            1.0
        }
    }

    fn thinnest(&self, y: i32) -> f32 {
        if y == self.needle.top {
            THINNEST_TOP
        } else {
            THINNEST
        }
    }

    /// The radius at `y` is less than `most` and at least `least`, at every angle.
    pub(crate) fn most(&self, y: i32) -> f32 {
        let lumps = 1.0 + LUMP + BIG_LUMP;
        let most = self.core(y) * lumps + BEDS * BED_OFFSET.1 + FLUTE;
        (self.round(y) * most).max(self.thinnest(y))
    }

    /// The needle's radius at `y` halfway between its least and its most: its skin, on average.
    pub(crate) fn skin(&self, y: i32) -> f32 {
        (self.least(y) + self.most(y)) / 2.0
    }

    pub(crate) fn least(&self, y: i32) -> f32 {
        let lumps = 1.0 - LUMP - BIG_LUMP;
        let least = self.core(y) * lumps + BEDS * BED_OFFSET.0;
        (self.round(y) * least).max(self.thinnest(y))
    }

    /// The farthest from the axis the needle's cells reach at `y`: its rock, and a pool's
    /// cascade.
    fn widest(&self, y: i32) -> f32 {
        self.most(y) + if self.needle.pool { CASCADE_OUT } else { 0.0 }
    }

    /// The farthest from the axis the needle's rock or a terrace reaches at `y`, and the lianas
    /// under a terrace's edge down to `LIANA_LONGEST` under it.
    pub(crate) fn outer(&self, y: i32) -> f32 {
        let (lo, hi) = self.terrace_rows;
        let rock = self.most(y.min(self.top()));
        if y < lo - LIANA_LONGEST - 1 || y > hi {
            return rock;
        }
        self.terraces
            .iter()
            .filter(|t| (t.lo - LIANA_LONGEST - 1..=t.hi).contains(&y))
            .fold(rock, |most, t| most.max(t.out))
    }

    /// Where the cell is from the axis at its `y`, along the notch and across it.
    pub(crate) fn notch_at(&self, x: i32, y: i32, z: i32) -> (f32, f32) {
        let (_, dx, dz) = self.off_axis(x, y, z);
        let (nx, nz) = self.notch;
        (dx * nx + dz * nz, dz * nx - dx * nz)
    }

    /// How far the world point `(x, z)` is from its pool's chain (`plan_chains`) at `y`: from
    /// the nearest of its cells in the rows `y - 1` to `y + 1`, less half a block; infinite
    /// where it has none there.
    pub(crate) fn off_cascade(&self, x: f32, z: f32, y: i32) -> f32 {
        self.chain
            .rows
            .range(y - 1..=y + 1)
            .flat_map(|(_, columns)| columns)
            .map(|&(cx, cz)| (x - cx as f32).hypot(z - cz as f32) - 0.5)
            .fold(f32::INFINITY, f32::min)
            .max(0.0)
    }

    /// Whether the column is under the giant's trunk or beside it, where no water lies.
    fn by_the_trunk(&self, x: i32, z: i32) -> bool {
        self.giant
            .as_ref()
            .is_some_and(|g| (x - g.x).abs() <= 2 && (z - g.z).abs() <= 2)
    }

    /// Whether the column is within `POOL_CLEAR` of the nest's centre, where no water lies.
    fn by_the_nest(&self, x: i32, z: i32) -> bool {
        self.nest
            .is_some_and(|(nx, nz, _)| (x - nx).pow(2) + (z - nz).pow(2) <= POOL_CLEAR * POOL_CLEAR)
    }

    /// Whether the cell is over the nest's seat: within `SEAT` of its centre, over the height
    /// it is cut down to.
    fn over_the_seat(&self, x: i32, y: i32, z: i32) -> bool {
        self.nest.is_some_and(|(nx, nz, level)| {
            y > level && (x - nx).pow(2) + (z - nz).pow(2) <= SEAT * SEAT
        })
    }

    /// Whether the widest of `other` keeps clear of this pool's cascade, at every y from under
    /// its top down through the Veil: of the strip of its notch, from its least radius out to
    /// its widest and `NOTCH_HALF` either side, by a block. Under the Veil, where the skirts
    /// of neighbours may meet, the cascade may land on another's.
    fn falls_clear_of(&self, other: &NeedlePlan) -> bool {
        if !self.needle.pool {
            return true;
        }
        let (nx, nz) = self.notch;
        (VEIL_BOTTOM..self.top().min(other.top() + 1)).all(|y| {
            let ((ax, az), (qx, qz)) = (self.axis(y), other.axis(y));
            let t = ((qx - ax) * nx + (qz - az) * nz).clamp(self.least(y), self.widest(y));
            let apart = (qx - ax - t * nx).hypot(qz - az - t * nz);
            apart >= other.widest(y) + NOTCH_HALF + 1.0
        })
    }

    /// Whether the plan of the needle holds the column: within its reach of its axis between
    /// its top and the floor.
    fn holds(&self, x: f32, z: f32) -> bool {
        let (a, b) = (self.axis(self.needle.top), self.axis(FLOOR_Y + 1));
        let (abx, abz) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * abx + (z - a.1) * abz) / (abx * abx + abz * abz)).clamp(0.0, 1.0);
        let t = if t.is_nan() { 0.0 } else { t };
        (x - a.0 - t * abx).hypot(z - a.1 - t * abz) <= self.reach
    }
}

impl Needles {
    /// The needles of `shape`, whose wall and woods are planned: drawn by rejection, le Doigt
    /// first, then the two other pools, then the eight others, each keeping its distances to
    /// the wall, to those drawn before it and, its widest at every y, to the woods; and every
    /// pool's cascade clear of the others through the Veil. When a layout leaves no room for
    /// one within `ATTEMPTS` candidates, another is drawn, `ROUNDS` at most (then the fullest
    /// is kept).
    pub(crate) fn new(shape: &Shape) -> Self {
        let safe = least_radius(shape) - WALL_GAP;
        let mut fullest: Option<Self> = None;
        for round in 0..ROUNDS {
            let mut needles = Self {
                safe,
                ..Self::default()
            };
            let whole = (0..COUNT).all(|i| needles.place(shape, round, i));
            if whole {
                return needles;
            }
            if fullest
                .as_ref()
                .is_none_or(|f| f.list.len() < needles.list.len())
            {
                fullest = Some(needles);
            }
        }
        fullest.expect("a round")
    }

    /// Draws the needle `i` of the layout `round`: whether one was found.
    fn place(&mut self, shape: &Shape, round: u64, i: usize) -> bool {
        let site = &shape.site;
        for attempt in 0..ATTEMPTS {
            let n = DRAWS + ((round * COUNT as u64 + i as u64) * ATTEMPTS + attempt) * 16;
            let u = |k: u64| unit(site, n + k);
            let span = |(lo, hi): (i32, i32)| lo + (u(4) * (hi - lo + 1) as f32) as i32;
            let between = |(lo, hi): (f32, f32)| lo + u(5) * (hi - lo);
            let (top, base, pool, tree) = match i {
                0 => {
                    let (trunk_height, crown) = DOIGT_GIANT;
                    let giant = NeedleTree::Giant {
                        trunk_height,
                        crown,
                    };
                    (DOIGT_TOP, DOIGT_BASE, true, giant)
                }
                1 => {
                    let (trunk_height, crown) = POOL_GIANT;
                    let giant = NeedleTree::Giant {
                        trunk_height,
                        crown,
                    };
                    (span(POOL_TOPS), between(POOL_BASES), true, giant)
                }
                2 => (
                    span(POOL_TOPS),
                    between(POOL_BASES),
                    true,
                    NeedleTree::Small,
                ),
                _ => {
                    let top = span(TOPS);
                    let tree = if top > VEIL_TOP {
                        NeedleTree::Small
                    } else {
                        NeedleTree::None
                    };
                    (top, between(BASES), false, tree)
                }
            };
            let (angle, r) = (u(0) * TAU, NEAREST + u(1) * (FARTHEST - NEAREST));
            let needle = Needle {
                x: site.x as f32 + r * angle.cos(),
                z: site.z as f32 + r * angle.sin(),
                base,
                top,
                lean: [(u(2) * 2.0 - 1.0) * LEAN, (u(3) * 2.0 - 1.0) * LEAN],
                pool,
                tree,
            };
            if wall_radius(shape, top, angle) - r < base + FROM_WALL
                || self
                    .list
                    .iter()
                    .any(|m| (m.x - needle.x).hypot(m.z - needle.z) < m.base + base + APART)
            {
                continue;
            }
            let flutes = (base / 2.0).floor().max(5.0);
            let notch = (-angle.cos(), -angle.sin());
            let mut plan = NeedlePlan::new(needle, flutes, u(6) * TAU, notch);
            let clear = (FLOOR_Y + 1..=top).all(|y| {
                let (x, z) = plan.axis(y);
                shape.plan.clear(site, x, z, plan.widest(y) + WOODS_GAP)
            });
            let falls = self
                .plans
                .iter()
                .all(|q| q.falls_clear_of(&plan) && plan.falls_clear_of(q));
            if !clear || !falls {
                continue;
            }
            if let NeedleTree::Giant {
                trunk_height,
                crown,
            } = tree
            {
                // on the far side of the pool from its notch, which faces the centre
                let away = angle + (u(7) * 2.0 - 1.0) * 0.8;
                let off = GIANT_OFFSET.0 + u(8) * (GIANT_OFFSET.1 - GIANT_OFFSET.0);
                let tree = (away, off, trunk_height, crown);
                if !trees::place_giant(self, shape, &mut plan, tree) {
                    continue;
                }
            }
            if tree == NeedleTree::Small {
                plan.reach = plan.reach.max(trees::small_reach(&plan));
            }
            self.list.push(needle);
            self.plans.push(plan);
            return true;
        }
        false
    }
}

/// The needles of the shape.
pub fn needles(shape: &Shape) -> &[Needle] {
    &shape.needles.list
}

/// A needle whose plan holds a column, and what the column worked out for it.
pub(crate) struct NeedleHit {
    n: usize,
    cap: OnceCell<Option<Cap>>,
    trees: OnceCell<Vec<SmallTree>>,
    /// The y of the lantern fruit under the giant's crown in the column (`trees::pod`).
    pod: OnceCell<Option<i32>>,
    /// The lianas of the 16 blocks of the last window asked (`lianas`): its lowest y, and a
    /// bit a block.
    lianas: std::cell::Cell<Option<(i32, u16)>>,
    /// The rows of each of its terraces in the column (`TerracePlan::rows`).
    terraces: OnceCell<Vec<Option<(i32, i32)>>>,
    /// The cells of its pool's chain in the column.
    chain: Vec<(i32, Material)>,
}

/// The needles whose plan holds the column `(x, z)`.
pub(crate) fn needle_hits(shape: &Shape, x: i32, z: i32) -> Vec<NeedleHit> {
    let plans = &shape.needles.plans;
    (0..plans.len())
        .filter(|&n| plans[n].holds(x as f32, z as f32))
        .map(|n| NeedleHit {
            n,
            cap: OnceCell::new(),
            trees: OnceCell::new(),
            pod: OnceCell::new(),
            lianas: std::cell::Cell::new(None),
            terraces: OnceCell::new(),
            chain: plans[n]
                .chain
                .columns
                .get(&(x, z))
                .cloned()
                .unwrap_or_default(),
        })
        .collect()
}

/// The needle's radius toward the cell `(x, y, z)`, `dx, dz` from its axis: the whole of it,
/// and that under the rounding of the top and the thinnest.
pub(crate) fn radius(
    shape: &Shape,
    p: &NeedlePlan,
    x: i32,
    y: i32,
    z: i32,
    dx: f32,
    dz: f32,
) -> (f32, f32) {
    let site = &shape.site;
    let (rb, cx, cz) = (p.needle.base, p.needle.x, p.needle.z);
    let alpha = dz.atan2(dx);
    let (c, s, h) = (alpha.cos(), alpha.sin(), y as f32);
    let lump = plane(
        site,
        LUMP_SALT,
        5.5,
        c * rb * 1.3 + 0.55 * h + cx,
        s * rb * 1.3 - 0.35 * h + cz,
    );
    let big = plane(
        site,
        BIG_LUMP_SALT,
        1.0,
        c * 3.0 + h / 23.0 + 0.1 * cx,
        s * 3.0 + 0.1 * cz,
    );
    // an island's beds are set back as at its axis, so that every ray from it is of rock out to
    // its radius: no cell of it is left loose where a bed's offset changes across it
    let theta = if p.island {
        let (ax, az) = p.axis(y);
        (az - site.z as f32).atan2(ax - site.x as f32)
    } else {
        ((z - site.z) as f32).atan2((x - site.x) as f32)
    };
    let (_, offset) = bed(shape, y, theta);
    let flute = FLUTE * (p.flutes * alpha + p.phase).sin().max(0.0);
    let raw = p.core(y) * (1.0 + LUMP * lump + BIG_LUMP * big) + BEDS * offset + flute;
    ((raw * p.round(y)).max(p.thinnest(y)), raw)
}

/// Whether the cell is of the needle's rock or of one of its terraces, its pool's water
/// included.
pub(crate) fn solid(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let wall = |angle| wall_radius(shape, y, angle);
    let rows = |k: usize| p.terraces[k].rows(shape, x, z);
    solid_by(needles, shape, p, [x, y, z], wall, rows).is_some()
}

/// `solid`, the terms of the wall at the column's angle kept in `at` for the other cells of the
/// column.
pub(crate) fn solid_in(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    [x, y, z]: [i32; 3],
    at: &OnceCell<WallAngle>,
) -> bool {
    let rows = |k: usize| p.terraces[k].rows(shape, x, z);
    solid_by(
        needles,
        shape,
        p,
        [x, y, z],
        column_wall(shape, at, y),
        rows,
    )
    .is_some()
}

/// What of a needle's plan a cell is.
#[derive(Clone, Copy, PartialEq)]
enum Solid {
    /// Its rock; whether deep in it, more than `SKIN_DEPTH` in from its radius.
    Rock { deep: bool },
    /// A terrace's, out of the rock: the lowest and the highest row of the terrace in the column.
    Terrace(i32, i32),
}

/// What of the needle's plan the cell is, the wall's radius at the cell's `y` being
/// `wall(angle)` at the cell's angle (a column keeps its own), and the rows of a terrace in its
/// column `rows(k)` for its terrace `k` (likewise).
fn solid_by(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    [x, y, z]: [i32; 3],
    wall: impl FnOnce(f32) -> f32,
    rows: impl Fn(usize) -> Option<(i32, i32)>,
) -> Option<Solid> {
    if y > p.top() || y <= FLOOR_Y {
        return None;
    }
    let (d, dx, dz) = p.off_axis(x, y, z);
    let rock = d < p.most(y);
    let terraced = (p.terrace_rows.0..=p.terrace_rows.1).contains(&y);
    if !rock && !terraced {
        return None;
    }
    // never within `WALL_GAP` of the wall
    let (rx, rz) = ((x - shape.site.x) as f32, (z - shape.site.z) as f32);
    let r = rx.hypot(rz);
    if r >= needles.safe && r > wall(rz.atan2(rx)) - WALL_GAP {
        return None;
    }
    if rock {
        if d < p.least(y) - SKIN_DEPTH {
            return Some(Solid::Rock { deep: true });
        }
        let radius = radius(shape, p, x, y, z, dx, dz).0;
        if d < radius {
            return Some(Solid::Rock {
                deep: d < radius - SKIN_DEPTH,
            });
        }
    }
    if terraced {
        return p
            .terraces
            .iter()
            .enumerate()
            .filter(|(_, t)| (t.lo..=t.hi).contains(&y))
            .find_map(|(k, _)| rows(k).filter(|&(lo, hi)| (lo..=hi).contains(&y)))
            .map(|(lo, hi)| Solid::Terrace(lo, hi));
    }
    None
}

/// Whether the cell of the needle's rock is carved: a pool's top over its water, the rim
/// lowered by one across its notch, and the rock over a nest's seat.
fn carved(needles: &Needles, shape: &Shape, p: &NeedlePlan, x: i32, y: i32, z: i32) -> bool {
    if p.over_the_seat(x, y, z) {
        return true;
    }
    if !p.needle.pool || y != p.top() {
        return false;
    }
    let (along, across) = p.notch_at(x, y, z);
    along >= 0.0 && across.abs() <= NOTCH_HALF || water(needles, shape, p, x, y - 1, z)
}

/// Whether the cell is a terrace's top cell of the needle's plan, out of its rock, under no
/// cell of the plan: its grass. The rows of its terrace `j` in the column are `known`.
pub(crate) fn terrace_grass(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    [x, y, z]: [i32; 3],
    (j, known): (usize, (i32, i32)),
) -> bool {
    // out of the needle's rows, or deep in its rock (whatever the wall), it is none
    if y > p.top() || y <= FLOOR_Y || p.off_axis(x, y, z).0 < p.least(y) - SKIN_DEPTH {
        return false;
    }
    let at = OnceCell::new();
    let rows = |k: usize| {
        if k == j {
            Some(known)
        } else {
            p.terraces[k].rows(shape, x, z)
        }
    };
    matches!(
        solid_by(needles, shape, p, [x, y, z], column_wall(shape, &at, y), rows),
        Some(Solid::Terrace(_, hi)) if hi == y
    ) && solid_by(
        needles,
        shape,
        p,
        [x, y + 1, z],
        column_wall(shape, &at, y + 1),
        rows,
    )
    .is_none()
}

/// `wall_radius` at `y` of a column, the terms of its angle worked out once in `at`.
fn column_wall<'a>(
    shape: &'a Shape,
    at: &'a OnceCell<WallAngle>,
    y: i32,
) -> impl FnOnce(f32) -> f32 + 'a {
    move |angle| {
        at.get_or_init(|| WallAngle::new(shape, angle))
            .radius(shape, y)
    }
}

/// Whether the cell is of a pool's water: 2 deep under the top, within `rad - 3` of the axis
/// (2 at least), and along the channel of its notch, out of the giant's trunk and its nest; only
/// where every cell beside it is the needle's rock or of its chain, and the cell under it the
/// rock.
pub(crate) fn water(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    if !p.needle.pool
        || !(p.top() - POOL_DEPTH..p.top()).contains(&y)
        || p.by_the_trunk(x, z)
        || p.by_the_nest(x, z)
    {
        return false;
    }
    let (along, across) = p.notch_at(x, y, z);
    if !(along >= 0.0 && across.abs() <= CHANNEL_HALF) {
        let (d, dx, dz) = p.off_axis(x, y, z);
        if d >= POOL_LEAST && d >= radius(shape, p, x, y, z, dx, dz).1 - POOL_RIM {
            return false;
        }
    }
    let solid = |x, y, z| solid(needles, shape, p, x, y, z);
    solid(x, y, z)
        && solid(x, y - 1, z)
        && [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .all(|&(dx, dz)| solid(x + dx, y, z + dz) || p.chained(x + dx, y, z + dz))
}

/// Whether the cell is of the rock of a needle: `p`, or one of those of `needles` (which may
/// not hold `p` yet, while they are drawn). Low down, the skirts of neighbours meet.
fn any_solid(needles: &Needles, shape: &Shape, p: &NeedlePlan, x: i32, y: i32, z: i32) -> bool {
    solid(needles, shape, p, x, y, z)
        || needles
            .plans
            .iter()
            .any(|q| !std::ptr::eq(p, q) && solid(needles, shape, q, x, y, z))
}

impl NeedlePlan {
    /// Whether the cell is of its pool's chain.
    fn chained(&self, x: i32, y: i32, z: i32) -> bool {
        self.chain
            .columns
            .get(&(x, z))
            .is_some_and(|cells| cells.iter().any(|&(cy, _)| cy == y))
    }
}

/// The cells of a walk out from `from` along the ray of the pool's notch through the axis at
/// `y`: each beside the one before along x or z, the nearer to the ray of the two that go out.
fn walk(p: &NeedlePlan, y: i32, from: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    let (ax, az) = p.axis(y);
    let (nx, nz) = p.notch;
    let (sx, sz) = (nx.signum() as i32, nz.signum() as i32);
    let off = move |(x, z): (i32, i32)| ((x as f32 - ax) * nz - (z as f32 - az) * nx).abs();
    std::iter::successors(Some(from), move |&(x, z)| {
        let (a, b) = ((x + sx, z), (x, z + sz));
        Some(if nx.abs() < 1e-3 {
            b
        } else if nz.abs() < 1e-3 || off(a) <= off(b) {
            a
        } else {
            b
        })
    })
}

/// Where a pool spills, at the row under its top: the cells of the walk from its axis out along
/// its notch (`walk`) to the first out of the needles' rock, that one last, where the first fall
/// drops from. `None` for no pool, or no way out.
pub(crate) fn outlet(needles: &Needles, shape: &Shape, p: &NeedlePlan) -> Option<Vec<(i32, i32)>> {
    if !p.needle.pool {
        return None;
    }
    let y = p.top() - 1;
    let (ax, az) = p.axis(y);
    let mut cells = Vec::new();
    for (x, z) in walk(p, y, (ax.round() as i32, az.round() as i32)).take(64) {
        cells.push((x, z));
        if !any_solid(needles, shape, p, x, y, z) {
            return Some(cells);
        }
    }
    None
}

/// Plans the chain of each pool (see the module's notes), once the needles and their nests are:
/// and the reach of its needle's plan grown to hold it.
pub(crate) fn plan_chains(shape: &mut Shape) {
    let chains: Vec<Option<Chain>> = shape
        .needles
        .plans
        .iter()
        .map(|p| p.needle.pool.then(|| chain(shape, p)))
        .collect();
    for (p, chain) in shape.needles.plans.iter_mut().zip(chains) {
        let Some(chain) = chain else {
            continue;
        };
        let (a, b) = (p.axis(p.top()), p.axis(FLOOR_Y + 1));
        for &(x, z) in chain.columns.keys() {
            let (abx, abz) = (b.0 - a.0, b.1 - a.1);
            let (x, z) = (x as f32, z as f32);
            let t = (((x - a.0) * abx + (z - a.1) * abz) / (abx * abx + abz * abz)).clamp(0.0, 1.0);
            let t = if t.is_nan() { 0.0 } else { t };
            p.reach = p
                .reach
                .max((x - a.0 - t * abx).hypot(z - a.1 - t * abz) + 1.0);
        }
        p.chain = chain;
    }
}

/// The chain of the pool of `p`.
fn chain(shape: &Shape, p: &NeedlePlan) -> Chain {
    use Material::{Falls, Travertine, Water};
    let needles = &shape.needles;
    let Some(outlet) = outlet(needles, shape, p) else {
        return Chain::default();
    };
    let mut cells: BTreeMap<(i32, i32, i32), Material> = BTreeMap::new();
    let rock = |x: i32, y: i32, z: i32| any_solid(needles, shape, p, x, y, z);
    // the Lagoon's top under a column: its water's, or its ground's
    let floor = |x: i32, z: i32| {
        let ground = crate::lagoon::floor_ground(shape, x, z);
        (ground.max(WATER_TOP), ground < WATER_TOP)
    };
    // a cell neither rock nor of the chain: one the chain may take
    let free = |cells: &BTreeMap<_, _>, (x, z): (i32, i32), y: i32| {
        !rock(x, y, z) && !cells.contains_key(&(x, y, z)) && y > floor(x, z).0
    };
    // what closes a vasque with no travertine: rock, or the Lagoon's ground
    let closed =
        |x: i32, y: i32, z: i32| rock(x, y, z) || y <= crate::lagoon::floor_ground(shape, x, z);
    // a vasque: water along `path` at `y`, travertine about it and under it where nothing
    // else closes it but `exit`, where it spills
    let vasque =
        |cells: &mut BTreeMap<_, _>, path: &[(i32, i32)], y: i32, exit: Option<(i32, i32)>| {
            for &(x, z) in path {
                cells.insert((x, y, z), Water);
            }
            for &(x, z) in path {
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let n = (x + dx, z + dz);
                    if !path.contains(&n) && Some(n) != exit && !closed(n.0, y, n.1) {
                        cells.entry((n.0, y, n.1)).or_insert(Travertine);
                    }
                }
                if !closed(x, y - 1, z) {
                    cells.entry((x, y - 1, z)).or_insert(Travertine);
                }
            }
        };
    let y_top = p.top() - 1;
    let (mut at, rest) = outlet
        .split_last()
        .map(|(&at, rest)| (at, rest))
        .expect("a cell");
    vasque(&mut cells, rest, y_top, Some(at));
    let mut from = y_top;
    for _ in 0..CHAIN_FALLS {
        // the fall, down to what it lands on
        let mut y = from;
        while free(&cells, at, y - 1) {
            y -= 1;
        }
        for k in y..=from {
            cells.insert((at.0, k, at.1), Falls);
        }
        let (lagoon, wet) = floor(at.0, at.1);
        if y - 1 <= lagoon {
            if !wet || lagoon != WATER_TOP {
                // on the Lagoon's ground: a last vasque on it, the fall's foot its first cell
                let path: Vec<(i32, i32)> = walk(p, y, at).take(3).collect();
                vasque(&mut cells, &path, y, None);
            }
            break;
        }
        // a vasque in what it lands on, out along the notch to where the next falls far enough
        let land = y - 1;
        let mut path = Vec::new();
        let mut exit = None;
        for c in walk(p, land, at).take(4 * VASQUE_LONGEST) {
            if !path.is_empty() && free(&cells, c, land) {
                let mut drop = 0;
                while drop < CHAIN_DROP && free(&cells, c, land - 1 - drop) {
                    drop += 1;
                }
                if drop >= CHAIN_DROP || path.len() >= VASQUE_LONGEST {
                    exit = Some(c);
                    break;
                }
            }
            path.push(c);
        }
        vasque(&mut cells, &path, land, exit);
        let Some(next) = exit else {
            break;
        };
        at = next;
        from = land;
    }
    let mut chain = Chain::default();
    for ((x, y, z), material) in cells {
        chain.columns.entry((x, z)).or_default().push((y, material));
        chain.rows.entry(y).or_default().push((x, z));
    }
    chain
}

/// Whether a cell of the needle's rock has a face to what is not.
fn skin(needles: &Needles, shape: &Shape, p: &NeedlePlan, x: i32, y: i32, z: i32) -> bool {
    [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 0, 1),
        (0, 0, -1),
        (0, 1, 0),
        (0, -1, 0),
    ]
    .iter()
    .any(|&(dx, dy, dz)| !solid(needles, shape, p, x + dx, y + dy, z + dz))
}

/// A column's cap on a needle: its highest cell of standing rock within `CAP_DEPTH` of the
/// top, whether that is a pool's water, and the lowest cell of the water under it, or itself.
#[derive(Clone, Copy)]
pub(crate) struct Cap {
    pub(crate) surface: i32,
    pub(crate) wet: bool,
    floor: i32,
}

/// The cap of the column `(x, z)` on the needle, if it has one.
pub(crate) fn cap(needles: &Needles, shape: &Shape, p: &NeedlePlan, x: i32, z: i32) -> Option<Cap> {
    let top = p.top();
    let at = OnceCell::new();
    let rows = |k: usize| p.terraces[k].rows(shape, x, z);
    let surface = (top - CAP_DEPTH..=top).rev().find(|&y| {
        solid_by(
            needles,
            shape,
            p,
            [x, y, z],
            column_wall(shape, &at, y),
            rows,
        )
        .is_some()
            && !carved(needles, shape, p, x, y, z)
    })?;
    let wet = |y| water(needles, shape, p, x, y, z);
    let floor = (surface - POOL_DEPTH + 1..=surface)
        .find(|&y| (y..=surface).all(wet))
        .unwrap_or(surface);
    Some(Cap {
        surface,
        wet: wet(surface),
        floor,
    })
}

/// The surface the cap of the column `(x, z)` on the needle has where its pool keeps clear of
/// it: its highest cell of rock within `CAP_DEPTH` of the top, but the rim lowered across the
/// notch.
pub(crate) fn dry_surface(
    needles: &Needles,
    shape: &Shape,
    p: &NeedlePlan,
    x: i32,
    z: i32,
) -> Option<i32> {
    let top = p.top();
    (top - CAP_DEPTH..=top).rev().find(|&y| {
        let (along, across) = p.notch_at(x, y, z);
        let notch = p.needle.pool && y == top && along >= 0.0 && across.abs() <= NOTCH_HALF;
        !notch && solid(needles, shape, p, x, y, z)
    })
}

/// Whether the column is on the way out of the pool (`outlet`), where it spills.
pub(crate) fn spills(needles: &Needles, shape: &Shape, p: &NeedlePlan, x: i32, z: i32) -> bool {
    outlet(needles, shape, p).is_some_and(|cells| cells.contains(&(x, z)))
}

/// The material of a cell of the needle's standing rock, `deep` in it or not.
fn material(column: &Column, hit: &NeedleHit, p: &NeedlePlan, y: i32, deep: bool) -> Material {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let needles = &shape.needles;
    if water(needles, shape, p, x, y, z) {
        return Material::Water;
    }
    if y >= p.top() - CAP_DEPTH - POOL_DEPTH - DIRT {
        if let Some(cap) = *hit.cap.get_or_init(|| cap(needles, shape, p, x, z)) {
            if y == cap.surface {
                return Material::Grass;
            }
            // under the grass, or under the water of a pool
            if (cap.floor - DIRT..cap.surface).contains(&y) {
                return Material::Dirt;
            }
        }
    }
    // moss in patches near the top, and more of it under the Veil, where the many cells deep in
    // the rock are not looked at
    let patch = if y >= p.top() - MOSS_DEPTH {
        Some(MOSS_PATCH)
    } else if y < VEIL_BOTTOM && !deep {
        Some(DEEP_MOSS_PATCH)
    } else {
        None
    };
    if let Some(patch) = patch {
        if moss(&shape.site, x, y, z) > patch && skin(needles, shape, p, x, y, z) {
            return Material::Moss;
        }
    }
    Material::Stone(bed(shape, y, column.angle).0)
}

/// The noise of the moss on the needles' skin at the cell.
pub(crate) fn moss(site: &Site, x: i32, y: i32, z: i32) -> f32 {
    plane(
        site,
        MOSS_SALT,
        5.0,
        (x as f32) + 0.7 * y as f32,
        (z as f32) - 0.5 * y as f32,
    )
}

/// The needles' cell at `y` of the column, over the shaft's air or its lake: a pool's chain,
/// else a needle's rock and its pool's water.
pub(crate) fn needle_cell(column: &Column, y: i32) -> Option<Cell> {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let needles = &shape.needles;
    // the pools' chains first, out of the rock or cut in it
    for hit in &column.needles {
        if let Some(&(_, material)) = hit.chain.iter().find(|&&(cy, _)| cy == y) {
            return Some(Cell::Put(material));
        }
    }
    for hit in &column.needles {
        let p = &needles.plans[hit.n];
        if y > p.top() || y <= FLOOR_Y {
            continue;
        }
        let rows = |k: usize| {
            hit.terraces
                .get_or_init(|| p.terraces.iter().map(|t| t.rows(shape, x, z)).collect())[k]
        };
        match solid_by(needles, shape, p, [x, y, z], |_| column.radius(y), rows) {
            Some(Solid::Rock { deep }) => {
                if !carved(needles, shape, p, x, y, z) {
                    return Some(Cell::Put(material(column, hit, p, y, deep)));
                }
            }
            Some(Solid::Terrace(lo, hi)) => {
                let over = |y| solid(needles, shape, p, x, y, z);
                let m = crate::gardens::terrace_material(column, y, (lo, hi), over);
                return Some(Cell::Put(m));
            }
            None => {}
        }
    }
    None
}

/// The rows of the column where the needles may put a cell that hides the sky, out of their rock
/// (`may_be_solid`): their terraces' in the column (`needle_cell`), the travertine of their
/// pools' vasques, and the rows of the trees on their tops (`needle_tree`).
pub(crate) fn hiding_rows<'a>(column: &'a Column) -> impl Iterator<Item = (i32, i32)> + 'a {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let plans = &shape.needles.plans;
    column.needles.iter().flat_map(move |hit| {
        let p = &plans[hit.n];
        let terraces = hit
            .terraces
            .get_or_init(|| p.terraces.iter().map(|t| t.rows(shape, x, z)).collect());
        let vasques = hit
            .chain
            .iter()
            .filter(|&&(_, m)| m == Material::Travertine)
            .map(|&(y, _)| (y, y));
        terraces
            .iter()
            .flatten()
            .copied()
            .chain([trees::rows(p)])
            .chain(vasques)
    })
}

/// Whether a needle's rock may be at `y` of the column: within its most from its axis there, as
/// `solid_by` first rules out.
pub(crate) fn may_be_solid(column: &Column, y: i32) -> bool {
    let (x, z) = (column.x, column.z);
    let plans = &column.shape.needles.plans;
    column.needles.iter().any(|hit| {
        let p = &plans[hit.n];
        y <= p.top() && y > FLOOR_Y && p.off_axis(x, y, z).0 < p.most(y)
    })
}

/// What grows on the needles at `y` of the column, in the air: their trees and the lantern
/// fruits under the giants' crowns.
pub(crate) fn needle_tree(column: &Column, y: i32) -> Option<Material> {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let needles = &shape.needles;
    for hit in &column.needles {
        let p = &needles.plans[hit.n];
        let own = || *hit.cap.get_or_init(|| cap(needles, shape, p, x, z));
        if let Some(giant) = &p.giant {
            if let Some(m) = giant.cell(shape, x, y, z, own) {
                return Some(m);
            }
            if *hit.pod.get_or_init(|| trees::pod(column, giant, own())) == Some(y) {
                return Some(Material::LanternFruit);
            }
        }
        if p.needle.tree == NeedleTree::Small && trees::near_top(p, x, y, z) {
            let small = hit
                .trees
                .get_or_init(|| trees::small_trees(needles, shape, p, x, z));
            if let Some(m) = trees::small_cell(small, x, y, z) {
                return Some(m);
            }
        }
    }
    None
}

/// What hangs on the needles at `y` of the column, in the air, out of their trees
/// (`needle_tree`): the plumes on their tops' grass, and the lianas under their lumps.
pub(crate) fn needle_hanger(column: &Column, y: i32) -> Option<Material> {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let needles = &shape.needles;
    for hit in &column.needles {
        let p = &needles.plans[hit.n];
        if p.island
            || !(p.top() - CAP_DEPTH + 1..=p.top() + 1).contains(&y)
            || !hash(&shape.site, PLUME_SALT, x, y, z).is_multiple_of(PLUME_ONE_IN)
        {
            continue;
        }
        let own = *hit.cap.get_or_init(|| cap(needles, shape, p, x, z));
        if own.is_some_and(|cap| !cap.wet && cap.surface == y - 1) {
            return Some(Material::Plume);
        }
    }
    for hit in &column.needles {
        let p = &needles.plans[hit.n];
        if y >= p.top() || y <= FLOOR_Y {
            continue;
        }
        let (d, _, _) = p.off_axis(x, y, z);
        if d >= p.outer(y) + 2.0 {
            continue;
        }
        let lo = y.div_euclid(16) * 16;
        let bits = match hit.lianas.get() {
            Some((at, bits)) if at == lo => bits,
            _ => {
                let bits = lianas(column, p, lo);
                hit.lianas.set(Some((lo, bits)));
                bits
            }
        };
        if bits & 1 << (y - lo) != 0 {
            return Some(Material::Liana);
        }
    }
    None
}

/// The lianas of the column under the needle's undersides (its terraces' included) in the 16
/// blocks from `lo`, a bit a block: from one underside in five (one in four under the Veil), 3
/// to 12 long, straight down while in the air and a block short of what is under them; none in
/// the Veil, one from over it stopping over it.
fn lianas(column: &Column, p: &NeedlePlan, lo: i32) -> u16 {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let needles = &shape.needles;
    let air = |y| bare_cell(column, y) == Cell::Air;
    let hi = lo + 15;
    let mut cells = 0;
    let highest = (hi + LIANA_LONGEST - 1).min(p.top() - 1);
    for top in (lo.max(FLOOR_Y + 1)..=highest).rev() {
        // the hash first: it rules out most tops for less than a look at the cells
        let h = hash(&shape.site, LIANA_SALT, x, top, z);
        let one_in = if top < VEIL_BOTTOM {
            DEEP_LIANA_ONE_IN
        } else {
            LIANA_ONE_IN
        };
        if !h.is_multiple_of(one_in) || (VEIL_BOTTOM..=VEIL_TOP).contains(&top) {
            continue;
        }
        let (d, _, _) = p.off_axis(x, top + 1, z);
        if d >= p.outer(top + 1) || !solid(needles, shape, p, x, top + 1, z) || !air(top) {
            continue;
        }
        let span = (LIANA_LONGEST - LIANA_SHORTEST + 1) as u64;
        let long = LIANA_SHORTEST + ((h >> 8) % span) as i32;
        let free = (0..=long).take_while(|&k| air(top - k)).count() as i32;
        let mut long = long.min(free - 1);
        if top > VEIL_TOP {
            long = long.min(top - VEIL_TOP);
        }
        if long < LIANA_SHORTEST {
            continue;
        }
        for y in (top - long + 1).max(lo)..=top.min(hi) {
            cells |= 1 << (y - lo);
        }
    }
    cells
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::TAU;

    use crate::ledges::tests::{hashed_shape, in_plan};
    use crate::rivers::tests::footprint;
    use crate::*;
    use {Cell::*, Material::*};

    /// Whether the cell is of a needle's rock or pool.
    pub(crate) fn rock(cell: Cell) -> bool {
        matches!(cell, Put(Stone(_) | Moss | Grass | Dirt | Water))
    }

    /// Whether the cell of the column is a needle's, one standing there: its rock, its pool's
    /// water and chain of falls, its trees, or a liana hanging from its rock.
    pub(crate) fn of_a_needle(c: &Column, y: i32) -> bool {
        if c.needles.is_empty() {
            return false;
        }
        if chained(c, y) {
            return true;
        }
        match c.cell(y) {
            Put(Liana) => {
                let above = (y..).find(|&y| c.cell(y) != Put(Liana)).expect("its top");
                rock(c.cell(above))
            }
            cell => {
                rock(cell)
                    || matches!(
                        cell,
                        Put(Falls | OakLog | OakLeaves | JungleLog | JungleLeaves)
                    )
            }
        }
    }

    /// Whether the cell at `y` of the column is of a pool's chain of falls.
    pub(crate) fn chained(c: &Column, y: i32) -> bool {
        c.needles
            .iter()
            .any(|h| h.chain.iter().any(|&(cy, _)| cy == y))
    }

    /// The axis of the needle at `y`.
    fn axis(n: &Needle, y: i32) -> (f32, f32) {
        let h = (n.top - y) as f32 / 100.0;
        (n.x + n.lean[0] * h, n.z + n.lean[1] * h)
    }

    /// The columns about the strip a pool's cascade falls in: out to its widest and 4 more,
    /// 5 either side of the notch's ray, at each row from the Lagoon to the top.
    pub(crate) fn strip_columns(p: &super::NeedlePlan) -> Vec<(i32, i32)> {
        let (nx, nz) = p.notch;
        let mut columns = Vec::new();
        for y in (WATER_TOP..=p.top()).step_by(2) {
            let (ax, az) = p.axis(y);
            let mut t = 0.0;
            while t <= p.widest(y) + 4.0 {
                for side in -5..=5 {
                    let side = side as f32;
                    columns.push(at(ax + t * nx - side * nz, az + t * nz + side * nx));
                }
                t += 0.5;
            }
        }
        columns.sort_unstable();
        columns.dedup();
        columns
    }

    /// The column holding the point.
    fn at(x: f32, z: f32) -> (i32, i32) {
        (x.round() as i32, z.round() as i32)
    }

    /// The widest a needle's solid reaches from its axis at `y`, by the spec's formula with the
    /// most of its lumps, beds and flutes; and a pool's cascade, up to 3 out of it.
    fn widest(n: &Needle, y: i32) -> f32 {
        let (rb, top) = (n.base, n.top);
        let f = ((top - y) as f32 / (top + 80) as f32).clamp(0.0, 1.0);
        let skirt = 0.9 * rb * ((VEIL_TOP + 10 - y) as f32 / 60.0).clamp(0.0, 1.0).powi(2);
        let core = rb * (0.34 + 0.66 * f.powf(0.55)) + skirt;
        let round = if y > top - 5 {
            (1.0 - ((y - (top - 5)) as f32 / 6.5).powi(2))
                .max(0.0)
                .sqrt()
        } else {
            1.0
        };
        let cascade = if n.pool { 3.0 } else { 0.0 };
        (round * (core * 1.38 + 0.4 * 4.0 + 1.4)).max(2.5) + cascade
    }

    #[test]
    fn eleven_needles_apart_and_clear_of_the_wall() {
        for s in 0..20 {
            let shape = hashed_shape(s);
            let all = needles(&shape);
            assert_eq!(all.len(), 11, "site {s}");
            let doigts = all.iter().filter(|n| n.top == DOIGT_TOP && n.base == 26.0);
            assert_eq!(doigts.count(), 1, "site {s}");
            assert_eq!(all.iter().filter(|n| n.pool).count(), 3, "site {s}");
            let giants = all
                .iter()
                .filter(|n| matches!(n.tree, NeedleTree::Giant { .. }));
            assert_eq!(giants.count(), 2, "site {s}");
            for (i, n) in all.iter().enumerate() {
                let what = format!("site {s}, needle {i}: {n:?}");
                let (dx, dz) = (n.x - shape.site.x as f32, n.z - shape.site.z as f32);
                let r = dx.hypot(dz);
                assert!((39.99..=175.01).contains(&r), "{what}: r {r}");
                let wall = wall_radius(&shape, n.top, dz.atan2(dx));
                assert!(
                    wall - r >= n.base + 14.0 - 0.01,
                    "{what}: the wall at {wall}"
                );
                for m in &all[i + 1..] {
                    let apart = (n.x - m.x).hypot(n.z - m.z);
                    assert!(
                        apart >= n.base + m.base + 18.0,
                        "{what}: {apart} from {m:?}"
                    );
                }
                // its widest disc, at every y, 4 or more from the plans of the woods
                for y in (FLOOR_Y + 1..=n.top).rev() {
                    let (ax, az) = axis(n, y);
                    let out = widest(n, y) + 4.0 - 0.01;
                    let points = (0..128).map(|k| {
                        let a = k as f32 * TAU / 128.0;
                        (ax + out * a.cos(), az + out * a.sin())
                    });
                    for (px, pz) in points.chain([(ax, az)]) {
                        assert!(
                            !in_plan(&shape, px, pz),
                            "{what}: at y {y}, ({px}, {pz}) is in the woods"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_needle_is_stone_of_its_bed_under_grass() {
        // the axis column of a needle: grass on top, 3 of dirt, then the bed's stone; a pool's,
        // its water open to the sky, 3 of dirt under it, then the bed's stone, and grass on
        // its rim
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            assert_eq!(needles(&shape).len(), 11, "{site:?}");
            for (i, n) in needles(&shape).iter().enumerate() {
                let (x, z) = at(n.x, n.z);
                let c = column(&shape, x, z, TEST_GROUND);
                let cells: Vec<Cell> = (n.top - 8..=n.top + 1).map(|y| c.cell(y)).collect();
                let of = |y: i32| cells[(y - n.top + 8) as usize];
                let what = format!("{site:?}, needle {i} at ({x}, {z}): {cells:?}");
                let ground = if n.pool {
                    // open: a tree's leaves may lean over it
                    assert!(!rock(of(n.top)), "{what}");
                    assert_eq!([of(n.top - 1), of(n.top - 2)], [Put(Water); 2], "{what}");
                    let rim = (0..64).any(|k| {
                        let a = k as f32 * TAU / 64.0;
                        (2..12).any(|t| {
                            let (x, z) = at(n.x + t as f32 * a.cos(), n.z + t as f32 * a.sin());
                            let c = column(&shape, x, z, TEST_GROUND);
                            [n.top, n.top - 1].iter().any(|&y| c.cell(y) == Put(Grass))
                        })
                    });
                    assert!(rim, "{what}: no grass on the rim");
                    n.top - 2
                } else {
                    assert_eq!(of(n.top), Put(Grass), "{what}");
                    assert!(!rock(of(n.top + 1)), "{what}");
                    n.top
                };
                for y in ground - 3..ground {
                    assert_eq!(of(y), Put(Dirt), "{what}: y {y}");
                }
                let stone = bed_stone(&shape, ground - 4, c.angle);
                assert_eq!(of(ground - 4), Put(Stone(stone)), "{what}");
            }
        }
    }

    /// How far out the needle's rock reaches from its axis at `y`, on average over 32 rays,
    /// each at most as far as the spec's widest: low down, the skirts of neighbours meet.
    fn solid_radius(shape: &Shape, n: &Needle, y: i32) -> f32 {
        let (ax, az) = axis(n, y);
        let most = widest(n, y);
        (0..32)
            .map(|k| {
                let a = k as f32 * TAU / 32.0;
                (0..(2.0 * most) as i32)
                    .map(|t| t as f32 * 0.5)
                    .find(|t| {
                        let (x, z) = at(ax + t * a.cos(), az + t * a.sin());
                        !rock(column(shape, x, z, TEST_GROUND).cell(y))
                    })
                    .unwrap_or(most)
            })
            .sum::<f32>()
            / 32.0
    }

    #[test]
    fn a_needle_widens_into_the_veil() {
        for site in &SITES[..3] {
            let shape = Shape::new(*site, &|_, _| TEST_GROUND);
            assert_eq!(needles(&shape).len(), 11, "{site:?}");
            for (i, n) in needles(&shape).iter().enumerate() {
                let (low, high) = (
                    solid_radius(&shape, n, -100),
                    solid_radius(&shape, n, VEIL_TOP + 10),
                );
                assert!(
                    low - high >= 0.5 * n.base,
                    "{site:?}, needle {i}: {high} at y -30, {low} at y -100"
                );
            }
        }
    }

    #[test]
    fn a_pool_spills_into_a_chain_of_falls_to_the_lagoon() {
        // a pool's water, at its top under the notch, meets the first fall of its chain; each
        // cell of the chain is laid as planned, and its lowest fall lands in the Lagoon's water
        // or on its ground, in the last vasque
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let plans: Vec<&super::NeedlePlan> = shape
                .needles
                .plans
                .iter()
                .filter(|p| p.needle.pool)
                .collect();
            assert_eq!(plans.len(), 3, "{site:?}");
            for p in plans {
                let n = &p.needle;
                let what = format!("{site:?}, the pool of {n:?}");
                let (x, z) = at(n.x, n.z);
                let c = column(&shape, x, z, TEST_GROUND);
                assert_eq!(
                    [c.cell(n.top - 2), c.cell(n.top - 1)],
                    [Put(Water); 2],
                    "{what}"
                );
                let y = n.top - 1;
                let spills = (x - 30..=x + 30).any(|x| {
                    (z - 30..=z + 30).any(|z| {
                        let meets = |(dx, dz): &(i32, i32)| {
                            column(&shape, x + dx, z + dz, TEST_GROUND).cell(y) == Put(Falls)
                        };
                        column(&shape, x, z, TEST_GROUND).cell(y) == Put(Water)
                            && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(meets)
                    })
                });
                assert!(spills, "{what}: no water meets the chain");
                let mut lowest: Option<(i32, i32, i32)> = None;
                for (&(x, z), cells) in &p.chain.columns {
                    let c = column(&shape, x, z, TEST_GROUND);
                    for &(y, material) in cells {
                        assert_eq!(c.cell(y), Put(material), "{what}: ({x}, {y}, {z})");
                        if material == Falls && lowest.is_none_or(|l| y < l.1) {
                            lowest = Some((x, y, z));
                        }
                    }
                }
                let (x, y, z) = lowest.expect("a fall");
                let under = column(&shape, x, z, TEST_GROUND).cell(y - 1);
                let ground = floor_ground(&shape, x, z);
                assert!(
                    y - 1 <= ground.max(WATER_TOP) + 1
                        && matches!(under, Put(Water | Travertine | Grass | Moss | Dirt)),
                    "{what}: the chain ends at ({x}, {y}, {z}) over {under:?}, the Lagoon at \
                     {ground}"
                );
            }
        }
    }

    #[test]
    fn no_water_of_the_pack_touches_air() {
        // none of a pool's water, nor of a river's on the flat ground and on the slope, has
        // air (the Vire's included), a liana or leaves beside it or under it; at the lip, a
        // river's meets the cascade
        let near = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)];
        let open = |cell: Cell| {
            matches!(
                cell,
                Air | Put(Liana | OakLeaves | JungleLeaves | Leaves | HangingRoots)
            )
        };
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let pools: Vec<&Needle> = needles(&shape).iter().filter(|n| n.pool).collect();
            assert_eq!(pools.len(), 3, "{site:?}");
            for n in pools {
                let mut water = 0;
                let (x0, z0) = at(n.x, n.z);
                for x in x0 - 24..=x0 + 24 {
                    for z in z0 - 24..=z0 + 24 {
                        let c = column(&shape, x, z, TEST_GROUND);
                        for y in n.top - 4..=n.top + 1 {
                            if c.cell(y) != Put(Water) {
                                continue;
                            }
                            water += 1;
                            for (dx, dy, dz) in near {
                                let cell = column(&shape, x + dx, z + dz, TEST_GROUND).cell(y + dy);
                                assert!(
                                    !open(cell),
                                    "{site:?}: the water at ({x}, {y}, {z}) meets {cell:?} at \
                                     ({}, {}, {})",
                                    x + dx,
                                    y + dy,
                                    z + dz
                                );
                            }
                        }
                    }
                }
                assert!(water >= 10, "{site:?}: {water} cells of water in {n:?}");
            }
        }
        type Ground = fn(i32, i32) -> i32;
        let shapes: [(Shape, Ground); 2] = [
            (test_shape(), |_, _| TEST_GROUND),
            (sloped_shape(), sloped_ground),
        ];
        // and none rests over the Vire's air: where the path passes under a river, its
        // headroom is 3 or more under the river's bed
        let mut over_the_vire = 0;
        for (s, (shape, ground)) in shapes.iter().enumerate() {
            assert_eq!(rivers(shape).len(), 3, "shape {s}");
            for (n, river) in rivers(shape).iter().enumerate() {
                let (mut water, mut spills) = (0, 0);
                for (x, z) in footprint(shape, n, 1.0, 0.0) {
                    let c = column(shape, x, z, ground(x, z));
                    for y in river.level - 3..=river.level + 1 {
                        if c.cell(y) != Put(Water) {
                            continue;
                        }
                        water += 1;
                        if let Some(floor) = crate::traces::tests::on_the_vire(&c) {
                            over_the_vire += 1;
                            assert!(
                                floor + 4 <= river.level - 3 - 3,
                                "shape {s}, river {n}: the water at ({x}, {y}, {z}) is over the \
                                 Vire's floor at {floor}"
                            );
                        }
                        for (dx, dy, dz) in near {
                            let (nx, nz) = (x + dx, z + dz);
                            let cell = column(shape, nx, nz, ground(nx, nz)).cell(y + dy);
                            assert!(
                                !open(cell),
                                "shape {s}, river {n}: the water at ({x}, {y}, {z}) meets \
                                 {cell:?} at ({nx}, {}, {nz})",
                                y + dy
                            );
                            spills += usize::from(cell == Put(Falls));
                        }
                    }
                }
                assert!(
                    water >= 1000 && spills >= 4,
                    "shape {s}, river {n}: {water} cells of water, {spills} meet the cascade"
                );
            }
        }
        assert!(over_the_vire > 0, "the Vire passes under no river's water");
    }

    #[test]
    fn the_veil_holds_only_what_crosses_it() {
        // in the Veil, only the needles' stone and their pools' chains of falls are put: no
        // moss, grass, liana, tree or water but a vasque's
        for site in &SITES[..3] {
            let shape = Shape::new(*site, &|_, _| TEST_GROUND);
            let (mut stone, mut falls) = (0, 0);
            for x in (-200..=200).step_by(2) {
                for z in (-200..=200).step_by(2) {
                    let c = column(&shape, x, z, TEST_GROUND);
                    if c.needles.is_empty() {
                        continue;
                    }
                    for y in VEIL_BOTTOM..=VEIL_TOP {
                        match c.cell(y) {
                            Put(Stone(_)) => stone += 1,
                            Put(Falls) => falls += 1,
                            Put(Water | Travertine) if chained(&c, y) => {}
                            Put(m) => panic!("{site:?}: ({x}, {y}, {z}) is {m:?} in the Veil"),
                            _ => {}
                        }
                    }
                }
            }
            // (the falls of the first site land on its needles' skirts, higher with the Veil's
            // top since it rose to -30: 9 cells of them in the sample, 51 before)
            assert!(
                stone > 1000 && falls > 5,
                "{stone} of stone, {falls} of cascade"
            );
        }
    }

    #[test]
    fn a_needles_cell_is_the_same_from_any_column() {
        // the cells of a needle's top, its trees and its pool, read down a column then each
        // from a column of its own, from the far side first: the same
        let shape = tested();
        for n in needles(shape).iter().filter(|n| n.pool) {
            let (x0, z0) = at(n.x, n.z);
            for x in (x0 - 14..=x0 + 14).rev() {
                for z in (z0 - 14..=z0 + 14).rev() {
                    let c = column(shape, x, z, TEST_GROUND);
                    let down: Vec<Cell> =
                        (n.top - 30..=n.top + 25).rev().map(|y| c.cell(y)).collect();
                    for (k, y) in (n.top - 30..n.top + 26).rev().enumerate().rev() {
                        let alone = column(shape, x, z, TEST_GROUND).cell(y);
                        assert_eq!(down[k], alone, "({x}, {y}, {z})");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "a timing, for a quiet machine: $NATIVE -- --ignored fill"]
    fn filling_the_needles_chunks_takes_under_a_second() {
        // the chunks across each needle at its top, its flank, in the Veil and in the woods,
        // and the chunk through le Doigt's canopy
        use std::time::{Duration, Instant};
        let shape = tested();
        let mut chunks: Vec<[i32; 3]> = Vec::new();
        for n in needles(shape) {
            for y in [n.top, n.top - 16, n.top - 40, -60, -150] {
                let (ax, az) = axis(n, y);
                let reach = widest(n, y).ceil() as i32;
                for x in
                    ((ax as i32 - reach).div_euclid(16)..=(ax as i32 + reach).div_euclid(16)).rev()
                {
                    for z in (az as i32 - reach).div_euclid(16)..=(az as i32 + reach).div_euclid(16)
                    {
                        let chunk = [x, y.div_euclid(16), z];
                        if !chunks.contains(&chunk) {
                            chunks.push(chunk);
                        }
                    }
                }
            }
        }
        let fill = |chunk: [i32; 3]| {
            let mut cells = [42; 4096];
            let one = Instant::now();
            fill_chunk(
                shape,
                chunk,
                std::hint::black_box(&mut cells),
                &PALETTE,
                &|_, _| TEST_GROUND,
            );
            one.elapsed()
        };
        let (mut worst, start) = (Duration::ZERO, Instant::now());
        for &chunk in &chunks {
            worst = worst.max(fill(chunk));
        }
        let took = start.elapsed();
        let doigt = needles(shape)
            .iter()
            .find(|n| n.top == DOIGT_TOP)
            .expect("le Doigt");
        let giant = shape.needles.plans[0].giant.as_ref().expect("its giant");
        let canopy = [giant.x, giant.base + giant.height, giant.z].map(|v| v.div_euclid(16));
        let crown = fill(canopy);
        println!(
            "{} needle chunks in {took:?} ({:?} a chunk, the slowest {worst:?}); le Doigt's \
             canopy chunk {canopy:?} (top {}) in {crown:?}",
            chunks.len(),
            took / chunks.len() as u32,
            doigt.top
        );
        assert!(took < Duration::from_secs(1) && worst < Duration::from_millis(100));
        assert!(crown < Duration::from_millis(100));
    }
}
