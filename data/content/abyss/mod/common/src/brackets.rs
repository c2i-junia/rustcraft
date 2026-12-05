//! The bracket staircases: six runs of shelves of bracket fungus down the wall, from under the
//! lip to over the Veil, with cliff beard hanging under them.
//!
//! A staircase starts at an angle drawn from the site, 0.5 rad from the others and 0.15 from
//! each river's curtain and from the Vire's start. Its first shelf is at `LIP_REF - 6` (4 under
//! the ground at its point where the ground is lower), its radius `ρ` 3.5; each next one 4 to 8
//! lower, shifted along the wall by 1.5 to 4 blocks, to either side in turn, its `ρ` 2 to 3.5.
//! A shelf is one block thick at its `y`: the air cells within `ρ` of the wall's point `(Rw(θ,
//! y), θ)` horizontally, out of the rivers' gorges and the Vire's headroom, with 4 cells of air
//! over them, which are kept air. It is drawn where one of its cells, at least, is out past the
//! wall a block up, so that a player falling along the wall lands on it, and where a beard has
//! room under it and under the shelves over it: the drop drawn first, then the others nearest it,
//! each with the shift drawn first, then the others; where none is, the shelf over it takes its
//! next, and a staircase that still has none (where the Vire crosses it, mostly) is drawn again
//! at another angle. Under one in three of its outer cells (those at its edge), cliff beard
//! hangs 3 to 9 long, straight down while in the air and a block short of what is under it (the
//! cell under it is kept air); under the first of its outer cells that has room for one where
//! none of the third has.
//!
//! Every cell is planned in `Shape::new` (`Brackets::new`): a column finds the runs of its cells
//! a staircase holds (`hits`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::rc::Rc;

use crate::rivers::in_gorge;
use crate::site::{draw, mix};
use crate::traces::in_headroom;
use crate::wall::{apart, uniform};
use crate::woods::bare_cell;
use crate::{column, rivers, vire, wall_radius, Cell, Column, Material, Shape, LIP_REF, VEIL_TOP};

/// A staircase: the world angle of its first shelf, and its shelves from the top down.
#[derive(Clone, Debug, PartialEq)]
pub struct Staircase {
    pub angle: f32,
    pub shelves: Vec<Shelf>,
}

/// A shelf: the wall's point it juts out of (world x and z), its height, and its radius `ρ`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    pub x: f32,
    pub z: f32,
    pub y: i32,
    pub radius: f32,
}

const COUNT: usize = 6;
/// How far apart the staircases' angles are, and from a curtain and the Vire's start.
const APART: f32 = 0.5;
const CLEAR: f32 = 0.15;
/// The first shelf: how far under `LIP_REF`, or under the ground at its point, and its radius.
const FIRST_UNDER: i32 = 6;
const FIRST_UNDER_GROUND: i32 = 4;
const FIRST_RADIUS: f32 = 3.5;
/// The lowest a shelf may be, each one's drop under the last, shift along the wall and radius.
const LOWEST: i32 = VEIL_TOP + 3;
const DROP: (i32, i32) = (4, 8);
/// How many times a staircase takes back a shelf for the next to hold, at most.
const BACKTRACKS: u32 = 16;
const SHIFT: (f32, f32) = (1.5, 4.0);
const RADIUS: (f32, f32) = (2.0, 3.5);
/// The air kept over a shelf's cells.
const OVER: i32 = 4;
/// How far a cell to land on is out past the wall a block up.
const LANDING: f32 = 0.5;
/// The beard: under one outer cell in `BEARD_ONE_IN`, 3 to 9 long.
const BEARD_ONE_IN: u64 = 3;
const BEARD: (i32, i32) = (3, 9);
/// The numbers drawn for the staircases, clear of the wall's (10 000 to 16 000), the rivers'
/// (from 20 000), the traces' (30 000 to 37 000) and the needles' (from 100 000): the angles
/// first, then a thousand for each staircase's shelves.
const DRAWS: u64 = 40_000;
const ATTEMPTS: u64 = 2_000;
const SHELF_DRAWS: u64 = 50_000;

/// The staircases of a shape, and what their columns hold.
#[derive(Default)]
pub(crate) struct Brackets {
    list: Vec<Staircase>,
    plans: Vec<StaircasePlan>,
}

/// The columns a staircase holds, in order, each with its runs of cells; and their box.
struct StaircasePlan {
    columns: Vec<((i32, i32), Vec<Span>)>,
    min: (i32, i32),
    max: (i32, i32),
}

/// A run of cells of a column a staircase holds, from `lo` to `hi`: a shelf's, its beard, or
/// the air kept over a shelf and under a beard (`None`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    lo: i32,
    hi: i32,
    what: Option<Material>,
}

/// The cells planned so far: the runs of each column.
type Planned = BTreeMap<(i32, i32), Vec<Span>>;

/// Whether a cell of `planned` at `(x, z)` is from `lo` to `hi`.
fn planned_in(planned: &Planned, (x, z): (i32, i32), lo: i32, hi: i32) -> bool {
    planned
        .get(&(x, z))
        .is_some_and(|spans| spans.iter().any(|s| s.lo <= hi && s.hi >= lo))
}

/// The shape a staircase is planned in, over the engine's ground, with the columns and the
/// cells its planning looked at, worked out once: whether each is air, and one a staircase may
/// fill (`free`).
struct Plot<'a> {
    shape: &'a Shape,
    ground: &'a dyn Fn(i32, i32) -> i32,
    columns: RefCell<BTreeMap<(i32, i32), Rc<Column<'a>>>>,
    cells: RefCell<Looked>,
}

/// The cells a planning looked at: whether each is air, and free.
type Looked = BTreeMap<(i32, i32, i32), (bool, bool)>;

impl<'a> Plot<'a> {
    fn new(shape: &'a Shape, ground: &'a dyn Fn(i32, i32) -> i32) -> Self {
        Self {
            shape,
            ground,
            columns: RefCell::default(),
            cells: RefCell::default(),
        }
    }

    fn column(&self, x: i32, z: i32) -> Rc<Column<'a>> {
        let made = self.columns.borrow().get(&(x, z)).cloned();
        made.unwrap_or_else(|| {
            let c = Rc::new(column(self.shape, x, z, (self.ground)(x, z)));
            self.columns.borrow_mut().insert((x, z), c.clone());
            c
        })
    }

    /// Whether the cell is the shaft's air, and whether it is air a staircase may fill: out of
    /// the rivers' gorges and the Vire's headroom, where nothing hangs.
    fn cell(&self, x: i32, y: i32, z: i32) -> (bool, bool) {
        let known = self.cells.borrow().get(&(x, y, z)).copied();
        known.unwrap_or_else(|| {
            let c = self.column(x, z);
            let air = bare_cell(&c, y) == Cell::Air;
            let both = (air, air && !in_gorge(&c, y) && !in_headroom(&c, y));
            self.cells.borrow_mut().insert((x, y, z), both);
            both
        })
    }

    fn air(&self, x: i32, y: i32, z: i32) -> bool {
        self.cell(x, y, z).0
    }

    fn free(&self, x: i32, y: i32, z: i32) -> bool {
        self.cell(x, y, z).1
    }
}

impl Brackets {
    /// The staircases of `shape`, whose wall, rivers and traces are planned, over the engine's
    /// ground `ground`: their angles by rejection, each kept where each of its shelves has a cell
    /// to land on.
    pub(crate) fn new(shape: &Shape, ground: &dyn Fn(i32, i32) -> i32) -> Self {
        let site = &shape.site;
        let avoid: Vec<f32> = rivers(shape)
            .iter()
            .map(|r| r.angle)
            .chain([vire(shape).start])
            .collect();
        let (mut list, mut plans) = (Vec::new(), Vec::new());
        for n in 0..ATTEMPTS {
            if list.len() == COUNT {
                break;
            }
            let angle = uniform(site, DRAWS + n, (0.0, TAU));
            if list
                .iter()
                .any(|s: &Staircase| apart(angle, s.angle) < APART)
                || avoid.iter().any(|&a| apart(angle, a) < CLEAR)
            {
                continue;
            }
            let draws = SHELF_DRAWS + 1_000 * list.len() as u64;
            if let Some((staircase, plan)) = staircase(&Plot::new(shape, ground), angle, draws) {
                list.push(staircase);
                plans.push(plan);
            }
        }
        Self { list, plans }
    }
}

/// A shelf of `radius` at `y` on the wall's point at `angle`, unless none of its cells is one to
/// land on: the shelf, and its cells' columns.
fn shelf(
    plot: &Plot,
    planned: &Planned,
    angle: f32,
    y: i32,
    radius: f32,
) -> Option<(Shelf, Vec<(i32, i32)>)> {
    let (shape, site) = (plot.shape, &plot.shape.site);
    let rw = wall_radius(shape, y, angle);
    let (px, pz) = (
        site.x as f32 + rw * angle.cos(),
        site.z as f32 + rw * angle.sin(),
    );
    let (mut cells, mut lands) = (Vec::new(), false);
    for x in (px - radius).floor() as i32..=(px + radius).ceil() as i32 {
        for z in (pz - radius).floor() as i32..=(pz + radius).ceil() as i32 {
            let (dx, dz) = (x as f32 - px, z as f32 - pz);
            if dx * dx + dz * dz > radius * radius || planned_in(planned, (x, z), y, y + OVER) {
                continue;
            }
            if !plot.free(x, y, z) || !(1..=OVER).all(|d| plot.air(x, y + d, z)) {
                continue;
            }
            let c = plot.column(x, z);
            lands |= c.r < wall_radius(shape, y + 1, c.angle) - LANDING;
            cells.push((x, z));
        }
    }
    let shelf = Shelf {
        x: px,
        z: pz,
        y,
        radius,
    };
    lands.then_some((shelf, cells))
}

/// The drops to try for a shelf, the drawn one first, then the others nearest it.
fn drops(drawn: i32) -> impl Iterator<Item = i32> {
    (0..=DROP.1 - DROP.0).flat_map(move |d| {
        [drawn - d, drawn + d]
            .into_iter()
            .take(if d == 0 { 1 } else { 2 })
            .filter(|v| (DROP.0..=DROP.1).contains(v))
    })
}

/// A shelf placed: its cells' columns, the angle of its wall's point, and which of its
/// candidates it is (`staircase`).
struct Placed {
    shelf: Shelf,
    cells: Vec<(i32, i32)>,
    at: f32,
    tried: usize,
}

/// The cells of the shelves placed: each one's, and the air over it.
fn plan_shelves(placed: &[Placed]) -> Planned {
    let mut planned = Planned::new();
    for p in placed {
        add_shelf(&mut planned, &p.shelf, &p.cells);
    }
    planned
}

/// Plans the cells of a shelf, and the air over them.
fn add_shelf(planned: &mut Planned, shelf: &Shelf, cells: &[(i32, i32)]) {
    for &(x, z) in cells {
        let spans = planned.entry((x, z)).or_default();
        spans.push(Span {
            lo: shelf.y,
            hi: shelf.y,
            what: Some(Material::Bracket),
        });
        spans.push(Span {
            lo: shelf.y + 1,
            hi: shelf.y + OVER,
            what: None,
        });
    }
}

/// The outer cells of a shelf: those beside a column out of it.
fn outer(cells: &[(i32, i32)]) -> Vec<(i32, i32)> {
    cells
        .iter()
        .copied()
        .filter(|&(x, z)| {
            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|&(dx, dz)| !cells.contains(&(x + dx, z + dz)))
        })
        .collect()
}

/// How many cells under a shelf at `y`, in its column `(x, z)`, a beard may fill, up to `most`:
/// the shaft's air a staircase may fill, out of what is planned.
fn open_under(plot: &Plot, planned: &Planned, y: i32, (x, z): (i32, i32), most: i32) -> i32 {
    (1..=most)
        .take_while(|&d| plot.free(x, y - d, z) && !planned_in(planned, (x, z), y - d, y - d))
        .count() as i32
}

/// Whether a beard may hang under one of the outer cells of a shelf: its shortest, and a block
/// under it.
fn beard_room(plot: &Plot, planned: &Planned, shelf: &Shelf, cells: &[(i32, i32)]) -> bool {
    outer(cells)
        .into_iter()
        .any(|cell| open_under(plot, planned, shelf.y, cell, BEARD.0 + 1) > BEARD.0)
}

/// The staircase from the wall's point at `angle`, its numbers drawn from `draws`: none where a
/// shelf has no cell to land on (where the Vire crosses it, mostly), the shelves over it taking
/// back their candidates `BACKTRACKS` times at most.
fn staircase(plot: &Plot, angle: f32, draws: u64) -> Option<(Staircase, StaircasePlan)> {
    let (shape, site) = (plot.shape, &plot.shape.site);
    let top = {
        let rw = wall_radius(shape, LIP_REF - FIRST_UNDER, angle);
        let (x, z) = (
            site.x + (rw * angle.cos()).round() as i32,
            site.z + (rw * angle.sin()).round() as i32,
        );
        (LIP_REF - FIRST_UNDER).min((plot.ground)(x, z) - FIRST_UNDER_GROUND)
    };
    let first = shelf(plot, &Planned::new(), angle, top, FIRST_RADIUS)?;
    // the first side, then each the other way
    let first_side = if draw(site, draws).is_multiple_of(2) {
        1.0
    } else {
        -1.0
    };
    // the shelves placed, each with its angle and the candidate it took
    let mut placed: Vec<Placed> = vec![Placed {
        shelf: first.0,
        cells: first.1,
        at: angle,
        tried: 0,
    }];
    let (mut from, mut backtracks) = (0, 0);
    loop {
        let k = placed.len() as u64;
        let last = &placed[placed.len() - 1];
        let (at, y) = (last.at, last.shelf.y);
        let side = if k % 2 == 1 { first_side } else { -first_side };
        let n = draws + 4 * k;
        let drawn = DROP.0 + (draw(site, n) % (DROP.1 - DROP.0 + 1) as u64) as i32;
        if y - drawn < LOWEST {
            break;
        }
        let shift = uniform(site, n + 1, SHIFT);
        let radius = uniform(site, n + 2, RADIUS);
        // the drawn drop and shift, or the nearest drop and then shift that hold a shelf, kept
        // over the lowest; where none does, the last shelf takes its next candidate
        let place = |drop: i32, shift: f32| {
            let lower = y - drop;
            let turned = at + side * shift / wall_radius(shape, lower, at);
            (turned, lower)
        };
        let shifts = [shift, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0];
        let planned = plan_shelves(&placed);
        let found = drops(drawn)
            .filter(|d| y - d >= LOWEST)
            .flat_map(|d| shifts.map(|shift| (d, shift)))
            .enumerate()
            .skip(from)
            .find_map(|(i, (d, shift))| {
                let (turned, lower) = place(d, shift);
                let (s, cells) = shelf(plot, &planned, turned, lower, radius)?;
                // room for a beard under it and under those over it whose room it may take
                let mut with = planned.clone();
                add_shelf(&mut with, &s, &cells);
                let near = placed
                    .iter()
                    .filter(|p| p.shelf.y <= lower + OVER + BEARD.0 + 1)
                    .map(|p| (&p.shelf, &p.cells[..]));
                let room = [(&s, &cells[..])]
                    .into_iter()
                    .chain(near)
                    .all(|(s, cells)| beard_room(plot, &with, s, cells));
                room.then_some((i, turned, (s, cells)))
            });
        if let Some((tried, at, (shelf, cells))) = found {
            placed.push(Placed {
                shelf,
                cells,
                at,
                tried,
            });
            from = 0;
        } else if backtracks < BACKTRACKS && placed.len() > 1 {
            let last = placed.pop().expect("a shelf after the first");
            (from, backtracks) = (last.tried + 1, backtracks + 1);
        } else {
            return None;
        }
    }
    let mut planned = plan_shelves(&placed);
    let shelves: Vec<(Shelf, Vec<(i32, i32)>)> =
        placed.into_iter().map(|p| (p.shelf, p.cells)).collect();
    // the beards, under the shelves from the top down
    let key = draw(site, draws + 999);
    for (s, cells) in &shelves {
        let outer = outer(cells);
        let long = |(x, z): (i32, i32)| {
            let h = mix(key ^ (u64::from(x as u32) << 32 | u64::from(z as u32)));
            let drawn = BEARD.0 + ((h >> 8) % (BEARD.1 - BEARD.0 + 1) as u64) as i32;
            let open = open_under(plot, &planned, s.y, (x, z), drawn + 1);
            (h.is_multiple_of(BEARD_ONE_IN), drawn.min(open - 1))
        };
        let mut beards: Vec<((i32, i32), i32)> = outer
            .iter()
            .map(|&cell| (cell, long(cell)))
            .filter(|&(_, (picked, long))| picked && long >= BEARD.0)
            .map(|(cell, (_, long))| (cell, long))
            .collect();
        if beards.is_empty() {
            beards.extend(
                outer
                    .iter()
                    .map(|&cell| (cell, long(cell).1))
                    .find(|&(_, long)| long >= BEARD.0),
            );
        }
        for ((x, z), long) in beards {
            let spans = planned.entry((x, z)).or_default();
            spans.push(Span {
                lo: s.y - long,
                hi: s.y - 1,
                what: Some(Material::CliffBeard),
            });
            spans.push(Span {
                lo: s.y - long - 1,
                hi: s.y - long - 1,
                what: None,
            });
        }
    }
    let columns: Vec<((i32, i32), Vec<Span>)> = planned.into_iter().collect();
    let xs = columns.iter().map(|c| c.0 .0);
    let zs = columns.iter().map(|c| c.0 .1);
    let plan = StaircasePlan {
        min: (xs.clone().min()?, zs.clone().min()?),
        max: (xs.max()?, zs.max()?),
        columns,
    };
    let staircase = Staircase {
        angle,
        shelves: shelves.into_iter().map(|(s, _)| s).collect(),
    };
    Some((staircase, plan))
}

/// The staircases of the shape.
pub fn staircases(shape: &Shape) -> &[Staircase] {
    &shape.brackets.list
}

/// What the staircases put in the column `(x, z)`: its runs of cells.
pub(crate) fn hits(shape: &Shape, x: i32, z: i32) -> &[Span] {
    for p in &shape.brackets.plans {
        if x < p.min.0 || x > p.max.0 || z < p.min.1 || z > p.max.1 {
            continue;
        }
        if let Ok(i) = p.columns.binary_search_by_key(&(x, z), |c| c.0) {
            return &p.columns[i].1;
        }
    }
    &[]
}

/// The rows of the column the staircases put cells in.
pub(crate) fn rows<'a>(column: &'a Column) -> impl Iterator<Item = (i32, i32)> + 'a {
    column.brackets.iter().map(|s| (s.lo, s.hi))
}

/// Whether the cell at `y` of the column is a staircase's.
pub(crate) fn taken(column: &Column, y: i32) -> bool {
    column.brackets.iter().any(|s| (s.lo..=s.hi).contains(&y))
}

/// The staircases' cell at `y` of the column, in the shaft's air: a shelf's, a beard's, or the
/// air kept over a shelf and under a beard.
pub(crate) fn bracket_cell(column: &Column, y: i32) -> Option<Cell> {
    column
        .brackets
        .iter()
        .find(|s| (s.lo..=s.hi).contains(&y))
        .map(|s| s.what.map_or(Cell::Air, Cell::Put))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{PI, TAU};

    use crate::wall::apart;
    use crate::*;
    use {Cell::*, Material::*};

    fn shapes() -> Vec<Shape> {
        SITES
            .iter()
            .map(|&site| Shape::new(site, &|_, _| TEST_GROUND))
            .collect()
    }

    /// The angle of a world point of `shape`.
    fn angle_of(shape: &Shape, x: f32, z: f32) -> f32 {
        (z - shape.site.z as f32).atan2(x - shape.site.x as f32)
    }

    /// The columns of the shelf's bracket cells.
    fn shelf_cells(shape: &Shape, s: &Shelf) -> Vec<(i32, i32)> {
        let reach = s.radius.ceil() as i32 + 1;
        let (cx, cz) = (s.x.round() as i32, s.z.round() as i32);
        let mut cells = Vec::new();
        for x in cx - reach..=cx + reach {
            for z in cz - reach..=cz + reach {
                if column(shape, x, z, TEST_GROUND).cell(s.y) == Put(Bracket) {
                    cells.push((x, z));
                }
            }
        }
        cells
    }

    #[test]
    fn six_staircases_apart_from_each_other_and_the_curtains() {
        for shape in shapes() {
            let site = shape.site;
            let list = staircases(&shape);
            assert_eq!(list.len(), 6, "{site:?}");
            for (i, a) in list.iter().enumerate() {
                for b in &list[i + 1..] {
                    assert!(apart(a.angle, b.angle) >= 0.5, "{site:?}: {a:?} and {b:?}");
                }
                for river in rivers(&shape) {
                    let off = apart(a.angle, river.angle);
                    assert!(off >= 0.15, "{site:?}: {} from a curtain", off);
                }
                let off = apart(a.angle, vire(&shape).start);
                assert!(off >= 0.15, "{site:?}: {off} from the Vire's start");
            }
        }
    }

    #[test]
    fn each_staircase_reaches_the_veil() {
        for shape in shapes() {
            let site = shape.site;
            for s in staircases(&shape) {
                let (first, last) = (s.shelves[0], s.shelves[s.shelves.len() - 1]);
                assert_eq!(first.y, LIP_REF - 6, "{site:?}");
                assert_eq!(first.radius, 3.5, "{site:?}");
                assert!(
                    (VEIL_TOP + 3..=VEIL_TOP + 3 + 8).contains(&last.y),
                    "{site:?}: the last shelf at {}",
                    last.y
                );
                let mut side = 0.0;
                for w in s.shelves.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    assert!((4..=8).contains(&(a.y - b.y)), "{site:?}: {a:?} then {b:?}");
                    assert!((2.0..=3.5).contains(&b.radius), "{site:?}: {b:?}");
                    let (ta, tb) = (angle_of(&shape, a.x, a.z), angle_of(&shape, b.x, b.z));
                    let turn = (tb - ta + PI).rem_euclid(TAU) - PI;
                    let along = turn * wall_radius(&shape, b.y, ta);
                    assert!(
                        (1.5 - 1e-3..=4.0 + 1e-3).contains(&along.abs()),
                        "{site:?}: {along} along from {a:?} to {b:?}"
                    );
                    assert!(
                        turn * side <= 0.0,
                        "{site:?}: two steps to one side at {b:?}"
                    );
                    side = turn;
                    // on the wall's point
                    let rw = wall_radius(&shape, b.y, tb);
                    let r = (b.x - site.x as f32).hypot(b.z - site.z as f32);
                    assert!(
                        (r - rw).abs() < 1e-2,
                        "{site:?}: {b:?} {rw} from the centre"
                    );
                }
            }
        }
    }

    #[test]
    fn each_shelf_has_four_air_cells_over_it() {
        // and one of its cells, at least, out past the wall a block up: a player falling along
        // the wall lands on it
        for shape in shapes() {
            let site = shape.site;
            for s in staircases(&shape) {
                for shelf in &s.shelves {
                    let cells = shelf_cells(&shape, shelf);
                    let mut lands = false;
                    for &(x, z) in &cells {
                        let c = column(&shape, x, z, TEST_GROUND);
                        for y in shelf.y + 1..=shelf.y + 4 {
                            assert_eq!(c.cell(y), Air, "{site:?}: ({x}, {y}, {z}) over {shelf:?}");
                        }
                        lands |= c.r < wall_radius(&shape, shelf.y + 1, c.angle) - 0.5;
                    }
                    assert!(
                        lands,
                        "{site:?}: nothing to land on at {shelf:?}: {cells:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_beard_hangs_under_the_shelves() {
        for shape in shapes() {
            let site = shape.site;
            for s in staircases(&shape) {
                for shelf in &s.shelves {
                    let mut beards = 0;
                    for (x, z) in shelf_cells(&shape, shelf) {
                        let c = column(&shape, x, z, TEST_GROUND);
                        let long = (1..=12)
                            .take_while(|&d| c.cell(shelf.y - d) == Put(CliffBeard))
                            .count() as i32;
                        if long == 0 {
                            continue;
                        }
                        assert!((3..=9).contains(&long), "{site:?}: {long} at ({x}, {z})");
                        let under = c.cell(shelf.y - long - 1);
                        assert_eq!(under, Air, "{site:?}: under the beard at ({x}, {z})");
                        beards += 1;
                    }
                    assert!(beards > 0, "{site:?}: no beard under {shelf:?}");
                }
            }
        }
    }

    #[test]
    fn plumes_stand_on_moss_or_grass() {
        // over the wall all around, the lip and the needles' tops: a plume stands on the wall's
        // moss, a needle's grass or the engine's ground, never under the Veil's top
        let shape = tested();
        let (mut moss, mut grass, mut ground) = (0, 0, 0);
        let mut look = |x: i32, z: i32, ys: std::ops::RangeInclusive<i32>| {
            let c = column(shape, x, z, TEST_GROUND);
            for y in ys {
                if !matches!(c.cell(y), Put(Plume) | Fill(Plume)) {
                    continue;
                }
                let under = c.cell(y - 1);
                assert!(y > VEIL_TOP, "({x}, {y}, {z}): a plume in the Veil");
                match under {
                    Face(Moss) => moss += 1,
                    Put(Grass) => grass += 1,
                    Keep | Dam | Fill(Grass) if y - 1 == TEST_GROUND => ground += 1,
                    _ => panic!("({x}, {y}, {z}): a plume on {under:?}"),
                }
            }
        };
        for k in 0..90 {
            let angle = k as f32 * TAU / 90.0;
            for t in 160..280 {
                let (x, z) = (
                    (t as f32 * angle.cos()).round() as i32,
                    (t as f32 * angle.sin()).round() as i32,
                );
                look(x, z, VEIL_BOTTOM..=TEST_GROUND + 2);
            }
        }
        for n in needles(shape) {
            let (cx, cz) = (n.x.round() as i32, n.z.round() as i32);
            let reach = n.base.ceil() as i32 + 4;
            for x in cx - reach..=cx + reach {
                for z in cz - reach..=cz + reach {
                    look(x, z, n.top - 10..=n.top + 2);
                }
            }
        }
        assert!(
            moss >= 50 && grass >= 10 && ground >= 50,
            "{moss} on moss, {grass} on grass, {ground} on the ground"
        );
    }
}
