//! The leaning trees: twelve at the lip, leaning out over the void.
//!
//! The trees stand 0.3 rad apart at least, and 0.1 from each river's ray, each Borne, the Vire's
//! start and each bracket staircase. Those 19 angles kept clear leave too little room for
//! angles drawn at random (by rejection, twelve do not always fit), so a sweep around the lip
//! from an angle drawn from the site puts a tree at the first angle that holds one, then goes
//! on past a gap drawn over 0.3 rad; where twelve do not fit, a sweep from another angle draws
//! smaller gaps.
//!
//! A tree's root is on the engine's ground at `r = R0(θ) + 2`; but the lip's edge follows the
//! wall's radius under the ground, up to some 12 out of the outline, so that on some sites most
//! of `R0 + 2` is carved: there the root is farther out along the ray, at the first column on the
//! ground with the two in from it on the ground too. Its trunk leans toward the centre at 35 to
//! 55 degrees from the vertical, 9 to 15 long, a line of logs (2 by 2 for its first 3 blocks,
//! the second row and column out from the centre, over the ground); its crown, at the tip, is an
//! ellipsoid of leaves of radius 3.5 to 5 across and 2.5 high. Where a tree's crown's centre
//! would not be over the shaft's air, the sweep goes on to the next angle. Its cells are put
//! where the shape leaves air, out of the rivers' gorges and the Vire's headroom, and filled
//! over the lip's ground, never in the wall's skin.
//!
//! Every cell is planned in `Shape::new` (`Leaning::new`): a column finds the runs of its cells
//! a tree holds (`hits`).

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

use crate::rivers::in_gorge;
use crate::site::{draw, mix};
use crate::traces::in_headroom;
use crate::wall::{apart, in_shaft_air, uniform};
use crate::woods::bare_cell;
use crate::{
    bornes, column, outline, rivers, staircases, vire, wall_radius, Cell, Column, Material, Shape,
};

const COUNT: usize = 12;
/// How far apart the trees' angles are, and from a river's ray, a Borne, the Vire's start and a
/// staircase.
const APART: f32 = 0.3;
const CLEAR: f32 = 0.1;
/// The root: how far out of the outline, and how much farther out along the ray it may go to
/// find the ground.
const ROOT_OUT: f32 = 2.0;
const ROOT_FARTHEST: i32 = 16;
/// The trunk: its lean from the vertical, its length, and how far up it is 2 by 2.
const LEAN: (f32, f32) = (35.0, 55.0);
const LENGTH: (i32, i32) = (9, 15);
const THICK: f32 = 3.0;
/// The steps along the trunk its cells are taken at.
const STEP: f32 = 0.25;
/// The crown: its radius across, and high; and how much its edge wavers.
const CROWN: (f32, f32) = (3.5, 5.0);
const CROWN_HIGH: f32 = 2.5;
const JITTER: f32 = 0.2;
/// The sweeps around the lip, each from a drawn angle: the most a gap between two trees is
/// drawn over `APART`, smaller at each sweep until twelve fit; and the step a sweep takes past
/// an angle where no tree stands.
const SLACKS: [f32; 4] = [0.2, 0.1, 0.05, 0.0];
const SWEEP_STEP: f32 = 0.01;
/// The numbers drawn for the trees, clear of the staircases' (40 000 to 56 000) and the
/// needles' (from 100 000): the sweeps' angles, then 4 for each tree's lean, length and crown,
/// and the gaps after them.
const DRAWS: u64 = 60_000;
const TREE_DRAWS: u64 = 70_000;
const GAP_DRAWS: u64 = 10_000;
/// The salt of the hashes of the crowns' cells.
const LEAF_SALT: u64 = 0x4C45_414E_494E_4721;

/// A leaning tree: the world angle it stands at, its root cell (on the engine's ground, the
/// trunk's first log), the tip of its trunk (world x, y and z), its crown's centre, and its
/// crown's radius across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeaningTree {
    pub angle: f32,
    pub root: [i32; 3],
    pub tip: [f32; 3],
    pub crown: f32,
}

/// The leaning trees of a shape, and the cells of each.
#[derive(Default)]
pub(crate) struct Leaning {
    list: Vec<LeaningTree>,
    planted: Vec<Planted>,
}

/// Cells planned in `Shape::new`: the columns, in order, each with its runs of cells; and their
/// box.
pub(crate) struct Planted {
    columns: Vec<((i32, i32), Vec<Span>)>,
    min: (i32, i32),
    max: (i32, i32),
}

/// A run of cells of a column, from `lo` to `hi`: of a material, or air kept (`None`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub(crate) lo: i32,
    pub(crate) hi: i32,
    pub(crate) what: Option<Material>,
}

impl Planted {
    /// The planted cells of `columns`, in order; none where there is no column.
    pub(crate) fn new(columns: impl IntoIterator<Item = ((i32, i32), Vec<Span>)>) -> Option<Self> {
        let columns: Vec<((i32, i32), Vec<Span>)> = columns.into_iter().collect();
        let xs = columns.iter().map(|c| c.0 .0);
        let zs = columns.iter().map(|c| c.0 .1);
        Some(Self {
            min: (xs.clone().min()?, zs.clone().min()?),
            max: (xs.max()?, zs.max()?),
            columns,
        })
    }

    /// The columns, in order, each with its runs.
    #[cfg(test)]
    pub(crate) fn columns(&self) -> &[((i32, i32), Vec<Span>)] {
        &self.columns
    }

    /// The runs of the column `(x, z)`, if it has any.
    pub(crate) fn hits(&self, x: i32, z: i32) -> Option<&[Span]> {
        if x < self.min.0 || x > self.max.0 || z < self.min.1 || z > self.max.1 {
            return None;
        }
        let i = self.columns.binary_search_by_key(&(x, z), |c| c.0).ok()?;
        Some(&self.columns[i].1)
    }
}

/// Cells planned by several plans, each of a rank: where two meet, the higher rank's is kept.
#[derive(Default)]
pub(crate) struct Planter {
    runs: Vec<PlantedRun>,
}

/// A planted run of cells: its column, its rank (the highest first), its lowest and highest y
/// and its material.
type PlantedRun = ((i32, i32), std::cmp::Reverse<u8>, i32, i32, Material);

impl Planter {
    /// Plants `material` at `(x, y, z)`, of `rank`.
    pub(crate) fn put(&mut self, x: i32, y: i32, z: i32, rank: u8, material: Material) {
        self.put_run(x, z, (y, y), rank, material);
    }

    /// Plants `material` in the column `(x, z)` from `lo` to `hi`, of `rank`.
    pub(crate) fn put_run(
        &mut self,
        x: i32,
        z: i32,
        (lo, hi): (i32, i32),
        rank: u8,
        material: Material,
    ) {
        self.runs
            .push(((x, z), std::cmp::Reverse(rank), lo, hi, material));
    }

    /// The cells planted, each column's merged into runs from the bottom up, the higher rank's
    /// kept where runs meet; none where none is.
    pub(crate) fn planted(mut self) -> Option<Planted> {
        self.runs
            .sort_unstable_by_key(|&(at, rank, lo, ..)| (at, rank, lo));
        let mut columns: Vec<((i32, i32), Vec<Span>)> = Vec::new();
        let mut runs = self.runs.into_iter().peekable();
        while let Some(&(at, ..)) = runs.peek() {
            // the runs of a rank and a material that meet are joined, then laid where the
            // higher ranks left room
            let mut placed: Vec<Span> = Vec::new();
            let mut pending: Option<(std::cmp::Reverse<u8>, Span)> = None;
            while let Some((_, rank, lo, hi, material)) = runs.next_if(|r| r.0 == at) {
                match &mut pending {
                    Some((r, s)) if *r == rank && s.what == Some(material) && lo <= s.hi + 1 => {
                        s.hi = s.hi.max(hi);
                    }
                    _ => {
                        if let Some((_, s)) = pending.take() {
                            paint(&mut placed, s);
                        }
                        let what = Some(material);
                        pending = Some((rank, Span { lo, hi, what }));
                    }
                }
            }
            if let Some((_, s)) = pending {
                paint(&mut placed, s);
            }
            let mut spans: Vec<Span> = Vec::with_capacity(placed.len());
            for s in placed {
                match spans.last_mut() {
                    Some(last) if last.what == s.what && last.hi + 1 == s.lo => last.hi = s.hi,
                    _ => spans.push(s),
                }
            }
            columns.push((at, spans));
        }
        Planted::new(columns)
    }
}

/// Lays the parts of `run` that no run of `placed` (in order of their `lo`, none meeting) holds.
fn paint(placed: &mut Vec<Span>, run: Span) {
    let mut from = run.lo;
    let mut pieces = Vec::new();
    for s in placed.iter() {
        if s.hi < from {
            continue;
        }
        if s.lo > run.hi {
            break;
        }
        if s.lo > from {
            pieces.push(Span {
                lo: from,
                hi: s.lo - 1,
                ..run
            });
        }
        from = s.hi + 1;
        if from > run.hi {
            break;
        }
    }
    if from <= run.hi {
        pieces.push(Span { lo: from, ..run });
    }
    if !pieces.is_empty() {
        placed.extend(pieces);
        placed.sort_unstable_by_key(|s| s.lo);
    }
}

/// The first run of `spans` that holds `y`.
pub(crate) fn span_at(spans: &[Span], y: i32) -> Option<&Span> {
    spans.iter().find(|s| (s.lo..=s.hi).contains(&y))
}

impl Leaning {
    /// The leaning trees of `shape`, whose rivers, traces and staircases are planned, over the
    /// engine's ground `ground`: their angles by rejection.
    pub(crate) fn new(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32) -> Self {
        let site = &shape.site;
        let centre = |x: i32, z: i32| ((z - site.z) as f32 + 0.5).atan2((x - site.x) as f32 + 0.5);
        let avoid: Vec<f32> = rivers(shape)
            .iter()
            .map(|r| r.angle)
            .chain(bornes(shape).iter().map(|b| centre(b.x, b.z)))
            .chain([vire(shape).start])
            .chain(staircases(shape).iter().map(|s| s.angle))
            .collect();
        let admits = |list: &[LeaningTree], angle: f32| {
            list.iter().all(|t| apart(angle, t.angle) >= APART)
                && avoid.iter().all(|&a| apart(angle, a) >= CLEAR)
        };
        let mut fullest = Self::default();
        for (round, &slack) in SLACKS.iter().enumerate() {
            let round = round as u64;
            let phase = uniform(site, DRAWS + round, (0.0, TAU));
            let mut leaning = Self::default();
            let mut angle = phase;
            while angle < phase + TAU && leaning.list.len() < COUNT {
                let k = leaning.list.len() as u64;
                let n = TREE_DRAWS + 4 * (round * COUNT as u64 + k);
                let at = angle.rem_euclid(TAU);
                match admits(&leaning.list, at).then(|| tree(shape, ground, at, n)) {
                    Some(Some((tree, planted))) => {
                        leaning.list.push(tree);
                        leaning.planted.push(planted);
                        angle += APART + uniform(site, GAP_DRAWS + n, (0.0, slack));
                    }
                    _ => angle += SWEEP_STEP,
                }
            }
            if leaning.list.len() == COUNT {
                return leaning;
            }
            if leaning.list.len() > fullest.list.len() {
                fullest = leaning;
            }
        }
        fullest
    }
}

/// The column at `r` out along the ray of `angle`.
fn on_ray(shape: &Shape, angle: f32, r: f32) -> (i32, i32) {
    (
        shape.site.x + (r * angle.cos()).round() as i32,
        shape.site.z + (r * angle.sin()).round() as i32,
    )
}

/// The tree at `angle`, its numbers drawn from `draws`, and its cells: none where no root is
/// found on the ground, or where its crown's centre is not over the shaft's air.
fn tree(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    angle: f32,
    draws: u64,
) -> Option<(LeaningTree, Planted)> {
    let site = &shape.site;
    let on_ground = |r: f32| {
        let (x, z) = on_ray(shape, angle, r);
        let c = column(shape, x, z, ground(x, z));
        bare_cell(&c, c.ground) != Cell::Air
    };
    let from = outline(shape, angle) + ROOT_OUT;
    let r = (0..=ROOT_FARTHEST)
        .map(|k| from + k as f32)
        .find(|&r| (0..3).all(|d| on_ground(r - d as f32)))?;
    let (x, z) = on_ray(shape, angle, r);
    let y = ground(x, z) + 1;
    let lean = uniform(site, draws, LEAN).to_radians();
    let span = (LENGTH.1 - LENGTH.0 + 1) as u64;
    let length = (LENGTH.0 + (draw(site, draws + 1) % span) as i32) as f32;
    let crown = uniform(site, draws + 2, CROWN);
    // from the middle of the root's floor, toward the centre
    let (bx, by, bz) = (x as f32 + 0.5, y as f32, z as f32 + 0.5);
    let (ix, iz) = (site.x as f32 - bx, site.z as f32 - bz);
    let inward = ix.hypot(iz);
    let (ux, uz) = (ix / inward, iz / inward);
    let (dx, dy, dz) = (ux * lean.sin(), lean.cos(), uz * lean.sin());
    let tip = [bx + length * dx, by + length * dy, bz + length * dz];
    let [tx, ty, tz] = tip;
    let (cx, cy, cz) = (tx.floor() as i32, ty.floor() as i32, tz.floor() as i32);
    let (rx, rz) = (tx - site.x as f32, tz - site.z as f32);
    if rx.hypot(rz) >= wall_radius(shape, cy, rz.atan2(rx))
        || !in_shaft_air(
            shape,
            i64::from(cx - site.x),
            i64::from(cz - site.z),
            cy,
            ground(cx, cz),
        )
    {
        return None;
    }
    // the trunk, its first blocks 2 by 2 out from the centre
    let (sx, sz) = (-ux.signum() as i32, -uz.signum() as i32);
    let mut logs = BTreeSet::new();
    for k in 0..(length / STEP) as i32 {
        let t = k as f32 * STEP;
        let cell = [bx + t * dx, by + t * dy, bz + t * dz].map(|v| v.floor() as i32);
        logs.insert((cell[0], cell[2], cell[1]));
        if t < THICK {
            for (ox, oz) in [(sx, 0), (0, sz), (sx, sz)] {
                logs.insert((cell[0] + ox, cell[2] + oz, cell[1]));
            }
        }
    }
    // the crown, its edge wavering by a hash of each cell
    let key = draw(site, draws + 3);
    let mut leaves = BTreeSet::new();
    let (wide, high) = (crown.ceil() as i32 + 1, CROWN_HIGH.ceil() as i32 + 1);
    for x in cx - wide..=cx + wide {
        for z in cz - wide..=cz + wide {
            for y in cy - high..=cy + high {
                let (ex, ey, ez) = (
                    x as f32 + 0.5 - tx,
                    y as f32 + 0.5 - ty,
                    z as f32 + 0.5 - tz,
                );
                let at = (ex * ex + ez * ez) / (crown * crown) + (ey / CROWN_HIGH).powi(2);
                let h = mix(key ^ LEAF_SALT ^ mix(u64::from(x as u32) << 32 | u64::from(z as u32)))
                    ^ u64::from(y as u32);
                let jitter = JITTER * ((mix(h) >> 40) as f32 / (1u64 << 24) as f32) - JITTER / 2.0;
                if at < 1.0 + jitter && !logs.contains(&(x, z, y)) {
                    leaves.insert((x, z, y));
                }
            }
        }
    }
    // the runs of each column: its logs first, then its leaves
    let mut columns: BTreeMap<(i32, i32), Vec<Span>> = BTreeMap::new();
    for (cells, what) in [
        (logs, Material::LeaningLog),
        (leaves, Material::LeaningLeaves),
    ] {
        for (x, z, y) in cells {
            let spans = columns.entry((x, z)).or_default();
            match spans.last_mut() {
                Some(s) if s.what == Some(what) && s.hi + 1 == y => s.hi = y,
                _ => spans.push(Span {
                    lo: y,
                    hi: y,
                    what: Some(what),
                }),
            }
        }
    }
    let tree = LeaningTree {
        angle,
        root: [x, y, z],
        tip,
        crown,
    };
    Some((tree, Planted::new(columns)?))
}

/// The leaning trees of the shape.
pub fn leaning_trees(shape: &Shape) -> &[LeaningTree] {
    &shape.leaning.list
}

/// What the leaning trees put in the column `(x, z)`: its runs of cells.
pub(crate) fn hits(shape: &Shape, x: i32, z: i32) -> &[Span] {
    shape
        .leaning
        .planted
        .iter()
        .find_map(|p| p.hits(x, z))
        .unwrap_or(&[])
}

/// The leaning trees' cell at `y` of the column, whose bare cell is `bare`: put in the shaft's
/// air, out of the rivers' gorges and the Vire's headroom; filled over the engine's ground where
/// the shape leaves what the engine made; none elsewhere (the wall's skin).
pub(crate) fn leaning_cell(column: &Column, y: i32, bare: Cell) -> Option<Cell> {
    let material = span_at(column.leaning, y)?.what?;
    match bare {
        Cell::Air if !in_gorge(column, y) && !in_headroom(column, y) => Some(Cell::Put(material)),
        Cell::Keep | Cell::Dam | Cell::Pruned if y > column.ground => Some(Cell::Fill(material)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::wall::apart;
    use crate::*;
    use {Cell::*, Material::*};

    fn shapes() -> Vec<Shape> {
        SITES
            .iter()
            .map(|&site| Shape::new(site, &|_, _| TEST_GROUND))
            .collect()
    }

    /// The world angle of a point of `shape`.
    fn angle_of(shape: &Shape, x: f32, z: f32) -> f32 {
        (z - shape.site.z as f32).atan2(x - shape.site.x as f32)
    }

    #[test]
    fn twelve_leaning_trees_lean_over_the_void() {
        for shape in shapes() {
            let site = shape.site;
            let trees = leaning_trees(&shape);
            assert_eq!(trees.len(), 12, "{site:?}");
            let bornes: Vec<f32> = bornes(&shape)
                .iter()
                .map(|b| angle_of(&shape, b.x as f32 + 1.0, b.z as f32 + 1.0))
                .collect();
            let avoid: Vec<(&str, f32)> = rivers(&shape)
                .iter()
                .map(|r| ("a river", r.angle))
                .chain(bornes.iter().map(|&a| ("a Borne", a)))
                .chain([("the Vire's start", vire(&shape).start)])
                .chain(staircases(&shape).iter().map(|s| ("a staircase", s.angle)))
                .collect();
            for (i, t) in trees.iter().enumerate() {
                for u in &trees[i + 1..] {
                    assert!(apart(t.angle, u.angle) >= 0.3, "{site:?}: {t:?} and {u:?}");
                }
                for &(what, a) in &avoid {
                    let off = apart(t.angle, a);
                    assert!(off >= 0.1, "{site:?}: {t:?} {off} from {what}");
                }
                let [x, y, z] = t.root;
                let root = angle_of(&shape, x as f32 + 0.5, z as f32 + 0.5);
                assert!(apart(root, t.angle) < 0.01, "{site:?}: {t:?} off its angle");
                // on the ground, a log
                let c = column(&shape, x, z, TEST_GROUND);
                assert_eq!(y, TEST_GROUND + 1, "{site:?}: {t:?}");
                assert_ne!(c.cell(y - 1), Air, "{site:?}: {t:?} over the air");
                assert!(
                    matches!(c.cell(y), Fill(LeaningLog) | Put(LeaningLog)),
                    "{site:?}: {t:?}: {:?} at its root",
                    c.cell(y)
                );
                // 2 by 2 for its first blocks: a square of 4 logs about its root
                let log = |x: i32, z: i32| {
                    let cell = column(&shape, x, z, TEST_GROUND).cell(y);
                    matches!(cell, Fill(LeaningLog) | Put(LeaningLog))
                };
                let square = [(-1, -1), (-1, 1), (1, -1), (1, 1)]
                    .iter()
                    .any(|&(sx, sz)| log(x + sx, z) && log(x, z + sz) && log(x + sx, z + sz));
                assert!(square, "{site:?}: {t:?}: no square of logs at its root");
                // toward the centre, 35 to 55 degrees from the vertical, 9 to 15 long
                let [tx, ty, tz] = t.tip;
                let (rx, rz) = (x as f32 + 0.5, z as f32 + 0.5);
                let from = |x: f32, z: f32| (x - site.x as f32).hypot(z - site.z as f32);
                assert!(from(tx, tz) < from(rx, rz), "{site:?}: {t:?} leans out");
                let (across, up) = ((tx - rx).hypot(tz - rz), ty - y as f32);
                let lean = across.atan2(up).to_degrees();
                assert!(
                    (35.0 - 1e-3..=55.0 + 1e-3).contains(&lean),
                    "{site:?}: {lean}"
                );
                let long = across.hypot(up);
                assert!(
                    (9.0 - 1e-3..=15.0 + 1e-3).contains(&long),
                    "{site:?}: {long}"
                );
                assert!((3.5..=5.0).contains(&t.crown), "{site:?}: {t:?}");
                // its crown over the shaft's air, leaves at its centre
                let wall = wall_radius(&shape, ty.floor() as i32, angle_of(&shape, tx, tz));
                assert!(from(tx, tz) < wall, "{site:?}: {t:?}, the wall at {wall}");
                let centre = column(&shape, tx.floor() as i32, tz.floor() as i32, TEST_GROUND)
                    .cell(ty.floor() as i32);
                assert!(
                    matches!(centre, Put(LeaningLeaves | LeaningLog)),
                    "{site:?}: {t:?}: {centre:?} at its tip"
                );
            }
        }
    }

    #[test]
    fn a_leaning_tree_never_replaces_the_wall() {
        // its logs and leaves only in the shaft's air or over the lip's ground
        for shape in shapes() {
            let site = shape.site;
            let (mut put, mut filled) = (0, 0);
            for t in leaning_trees(&shape) {
                let [x, y, z] = t.root;
                for x in x - 20..=x + 20 {
                    for z in z - 20..=z + 20 {
                        let c = column(&shape, x, z, TEST_GROUND);
                        for y in y - 2..=y + 22 {
                            match c.cell(y) {
                                Put(LeaningLog | LeaningLeaves) => {
                                    assert_eq!(
                                        crate::woods::bare_cell(&c, y),
                                        Air,
                                        "{site:?}: ({x}, {y}, {z})"
                                    );
                                    put += 1;
                                }
                                Fill(LeaningLog | LeaningLeaves) => {
                                    assert!(y > TEST_GROUND, "{site:?}: ({x}, {y}, {z})");
                                    filled += 1;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            assert!(
                put > 12 * 40 && filled > 12,
                "{site:?}: {put} put, {filled} filled"
            );
        }
    }
}
