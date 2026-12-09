//! The drowned caves, under the Lagoon down to la Dalle (`SLAB_TOP` < y < `FLOOR_Y`): les Yeux,
//! a blue hole in each of the Lagoon's bodies of water (its pools, its channels, the plunge
//! pool: `bodies`), open on a network of flooded caves lit by light crystals, with air bells;
//! the last bell's dry passage leads down to the Salle du Seuil's door (`crate::hall_door`).
//!
//! The plan (`plan`) is drawn once from the site. Under each eye, a shaft down into a water
//! chamber with domes of air (bells: air over a flat water line); the chambers, all at one water
//! line, are joined in a web (a tree and loops) by naves, wide drowned halls whose air is over
//! that line, with bays, pillars and stalactites, so that between the eyes the way is all along
//! an air's surface. From the web, routes of winding tunnels and bell
//! chambers lead down to the cathedral (the hero: a hall 55 to 65 across, its upper third air
//! over a lake, crystal spires rising out of it, stalactites over it), then down to the last
//! bell, whose beach leads by the dry passage to the door. A bell is never more than about 34
//! blocks of swimming from the next (`plan::MAX_LEG`): the air lasts 15 s. Short side branches
//! end in grottos of violet crystals.
//!
//! Every form is a blob (an ellipsoid with a wobbly outline and a flat, bumpy floor: chambers,
//! domes, the eyes' discs), a bead (a sphere: the tunnels are strings of them) or the dry
//! passage. A column finds the forms whose box holds it through a grid of 16 (`Column::drowned`),
//! and keeps three spans of each: what it carves (water, or air over a bell's water line), its
//! surface layer (crystals, glowmoss) and its skin of gloomrock, 4 thick, between the carved
//! cells and the engine's bedrock.

mod bodies;
mod guide;
mod plan;

use std::f32::consts::TAU;

use crate::noise::plane;
use crate::site::{draw, mix};
use crate::{Cell, Column, Material, Shape, Site, FLOOR_Y, REACH, WATER_TOP};

pub(crate) use plan::plan;

/// The highest cell the caves carve, but les Yeux': under the Lagoon's floor (`FLOOR_Y`) and 3
/// of gloomrock over it at least.
pub(crate) const TOP: i32 = FLOOR_Y - 7;
/// How far from the carved cells their surface layer and their skin of gloomrock reach: 3 cells
/// along the diagonals of the planes too.
const NEAR: f32 = 1.5;
const SHELL: f32 = 4.6;
/// The eyes' rim of travertine round the hole, under a block of the Lagoon's water, and the
/// apron of the Lagoon's floor sloping down to it.
const RIM: f32 = 2.5;
const APRON: f32 = 6.0;
/// How many lattice values a blob's outline wobbles through, round it.
const WOBBLE: usize = 8;
/// The key of the hashes of the caves' cells, and their salts.
const KEY: u64 = 0x4452_4F57_4E45_4421;
const CELL_SALT: u64 = 1;
const PATCH_SALT: u64 = 2;
const MOSS_SALT: u64 = 3;
const CLUSTER_SALT: u64 = 4;
const BUMP_SALT: u64 = 0x4452_0005;
/// One cell of rock in `PATCH_ONE_IN` of a crystal patch's surface is a crystal, a patch being a
/// cube of 4 of which `PATCHES` in 100 are; out of them one in `LONE_ONE_IN`.
const PATCHES: u64 = 22;
const PATCH_ONE_IN: u64 = 3;
const LONE_ONE_IN: u64 = 97;
/// Glowmoss on the floors: patches of 8 by 8 (4 high), `MOSS_PATCHES` in 100.
const MOSS_PATCHES: u64 = 30;
/// A cluster on one cell of dry floor in `CLUSTER_ONE_IN`.
const CLUSTER_ONE_IN: u64 = 5;
/// How far over a bell's water line the crystals are amber (`Hit::amber`).
pub(crate) const AMBER_REACH: i32 = 12;
/// The side of the cells of the grid the forms are found through.
const GRID: i32 = 16;

/// What part of the caves a form is: the way (teal crystals), a dead end (violet), or an eye
/// (travertine at its top, crystals only deeper down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Zone {
    Way,
    DeadEnd,
    Eye,
}

/// A blob: an ellipsoid of horizontal radius `r` (wobbling by `wobble` round it, turned by
/// `turn`), `up` over its centre and `down` under it, its floor cut flat at `floor` (bumped by
/// `bumps`), raised by `raise`, and its ceiling at `cap` at most.
#[derive(Clone, Debug)]
pub(crate) struct Blob {
    pub(crate) c: [f32; 3],
    pub(crate) r: f32,
    pub(crate) wobble: [f32; WOBBLE],
    pub(crate) turn: f32,
    pub(crate) up: f32,
    pub(crate) down: f32,
    pub(crate) floor: f32,
    pub(crate) bumps: f32,
    pub(crate) raise: Option<Raise>,
    pub(crate) cap: f32,
}

/// A rise of a blob's floor: to `top` within `flat` of its radius `r` round `(x, z)`, falling
/// away outside it (an island, a beach).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Raise {
    pub(crate) x: f32,
    pub(crate) z: f32,
    pub(crate) r: f32,
    pub(crate) flat: f32,
    pub(crate) top: f32,
}

/// The dry passage: its line through `points` `(x, z, s)` (`s` its length so far), its floor's
/// cell at `start` up to `s0`, then a step down every `RUN` blocks to `SLAB_TOP`; `half` wide each
/// side; never within `keep_out` of `keep_from` (the hall).
#[derive(Clone, Debug)]
pub(crate) struct Path {
    pub(crate) points: Vec<(f32, f32, f32)>,
    pub(crate) start: i32,
    pub(crate) s0: f32,
    pub(crate) half: f32,
    pub(crate) keep_from: (f32, f32),
    pub(crate) keep_out: f32,
}

/// The passage's height of air over its floor, and a block more along its middle.
pub(crate) const PASSAGE_HIGH: i32 = 4;
/// The passage steps down a block every so many along its line.
pub(crate) const RUN: f32 = 2.0;

impl Path {
    /// The floor's cell at the length `s` along the line.
    pub(crate) fn floor(&self, s: f32) -> i32 {
        let steps = ((s - self.s0).max(0.0) / RUN).floor() as i32;
        (self.start - steps).max(crate::SLAB_TOP)
    }

    /// The nearest point of the line to `(x, z)`: its length along the line and its distance.
    fn nearest(&self, x: f32, z: f32) -> (f32, f32) {
        let mut best = (0.0, f32::MAX);
        for w in self.points.windows(2) {
            let ((ax, az, sa), (bx, bz, sb)) = (w[0], w[1]);
            let (ux, uz) = (bx - ax, bz - az);
            let long = (ux * ux + uz * uz).max(1e-6);
            let t = (((x - ax) * ux + (z - az) * uz) / long).clamp(0.0, 1.0);
            let d = (x - ax - t * ux).hypot(z - az - t * uz);
            if d < best.1 {
                best = (sa + t * (sb - sa), d);
            }
        }
        best
    }
}

/// A form of the caves.
#[derive(Clone, Debug)]
pub(crate) enum Form {
    Blob(Blob),
    Bead { c: [f32; 3], r: f32 },
    Path(Path),
}

/// A form, its water line (air over it; `i32::MAX` none, `i32::MIN` all air), its zone, the
/// water line of the bell it is near (`AMBER_REACH`), and the box of its skin, along x and z.
#[derive(Clone, Debug)]
pub(crate) struct Prim {
    pub(crate) form: Form,
    pub(crate) wl: i32,
    pub(crate) zone: Zone,
    pub(crate) amber: i32,
    pub(crate) min: (i32, i32),
    pub(crate) max: (i32, i32),
    /// Its way on to the door, for the waymarks (`guide`).
    pub(crate) guide: Option<guide::Guide>,
}

/// A cone of one material, from its base (radius `r`) to its tip: a crystal spire, a stalactite.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cone {
    pub(crate) base: [f32; 3],
    pub(crate) tip: [f32; 3],
    pub(crate) r: f32,
    pub(crate) material: Material,
}

/// An eye: its centre, its hole's radius (wobbling round it) at the Lagoon's floor.
#[derive(Clone, Debug)]
pub(crate) struct Eye {
    pub(crate) x: f32,
    pub(crate) z: f32,
    pub(crate) r: f32,
    pub(crate) wobble: [f32; WOBBLE],
}

impl Eye {
    /// The hole's radius toward the world angle `angle`.
    pub(crate) fn radius(&self, angle: f32) -> f32 {
        self.r * (1.0 + wobble(&self.wobble, angle))
    }

    /// How far from its centre the eye changes the Lagoon's floor: its hole, rim and apron.
    pub(crate) fn outer(&self) -> f32 {
        self.lip() + APRON
    }

    /// How far from its centre its hole and rim reach at most.
    pub(crate) fn lip(&self) -> f32 {
        self.r * (1.0 + plan::WOBBLE_MOST) + RIM
    }
}

/// A bell, for the layout (`drowned_layout`): the centre of one of its blobs, its radius, and
/// its water line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bell {
    pub x: f32,
    pub z: f32,
    pub r: f32,
    pub wl: i32,
}

/// The plan of the module, drawn once for the shape (`Shape::drowned`).
#[derive(Debug, Default)]
pub(crate) struct DrownedPlan {
    pub(crate) eyes: Vec<Eye>,
    pub(crate) prims: Vec<Prim>,
    pub(crate) cones: Vec<Cone>,
    pub(crate) layout: DrownedLayout,
    /// The forms (and, past them, the cones) whose box meets each cell of the grid, from
    /// `origin`, `side` cells along x and z.
    grid: Vec<Vec<u32>>,
    origin: (i32, i32),
    side: i32,
}

/// Where the caves' main parts are, for the pictures and the tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrownedLayout {
    /// Les Yeux: centre and radius at the Lagoon's floor.
    pub eyes: Vec<(f32, f32, f32)>,
    /// Every blob of a bell.
    pub bells: Vec<Bell>,
    /// The cathedral's centre and radius, and the last bell's.
    pub cathedral: ([f32; 3], f32),
    pub last_bell: ([f32; 3], f32),
    /// The dead ends' grottos: centre and radius.
    pub dead_ends: Vec<([f32; 3], f32)>,
    /// The dry passage's line, from the last bell's beach to the hall's door.
    pub passage: Vec<(f32, f32)>,
    /// The lowest and highest carved cells, les Yeux' excepted, and the box of every form's skin
    /// along x and z.
    pub rows: (i32, i32),
    pub min: (i32, i32),
    pub max: (i32, i32),
}

/// The caves' layout in the shape.
pub fn drowned_layout(shape: &Shape) -> &DrownedLayout {
    &shape.drowned.layout
}

impl DrownedPlan {
    /// The grid cell of `(x, z)`, its forms.
    fn at(&self, x: i32, z: i32) -> &[u32] {
        let (i, j) = (
            (x - self.origin.0).div_euclid(GRID),
            (z - self.origin.1).div_euclid(GRID),
        );
        if self.side == 0 || !(0..self.side).contains(&i) || !(0..self.side).contains(&j) {
            return &[];
        }
        &self.grid[(i * self.side + j) as usize]
    }

    /// Files the forms and the cones in the grid.
    fn index(&mut self, site: &Site) {
        self.origin = (site.x - REACH - GRID, site.z - REACH - GRID);
        self.side = (2 * REACH + 2 * GRID) / GRID + 1;
        self.grid = vec![Vec::new(); (self.side * self.side) as usize];
        let boxes: Vec<((i32, i32), (i32, i32))> = self
            .prims
            .iter()
            .map(|p| (p.min, p.max))
            .chain(self.cones.iter().map(|c| {
                let (x0, x1) = (c.base[0].min(c.tip[0]), c.base[0].max(c.tip[0]));
                let (z0, z1) = (c.base[2].min(c.tip[2]), c.base[2].max(c.tip[2]));
                (
                    ((x0 - c.r).floor() as i32, (z0 - c.r).floor() as i32),
                    ((x1 + c.r).ceil() as i32, (z1 + c.r).ceil() as i32),
                )
            }))
            .collect();
        for (n, (min, max)) in boxes.into_iter().enumerate() {
            let cell = |v: i32, o: i32| (v - o).div_euclid(GRID).clamp(0, self.side - 1);
            for i in cell(min.0, self.origin.0)..=cell(max.0, self.origin.0) {
                for j in cell(min.1, self.origin.1)..=cell(max.1, self.origin.1) {
                    self.grid[(i * self.side + j) as usize].push(n as u32);
                }
            }
        }
    }
}

/// The value of a wobble toward `angle`: its lattice values eased in between.
fn wobble(values: &[f32; WOBBLE], angle: f32) -> f32 {
    let u = (angle / TAU).rem_euclid(1.0) * WOBBLE as f32;
    let i = (u.floor() as usize).min(WOBBLE - 1);
    let f = u - i as f32;
    let (a, b) = (values[i], values[(i + 1) % WOBBLE]);
    a + (b - a) * f * f * (3.0 - 2.0 * f)
}

/// The Lagoon's ground at the column `(x, z)` with les Yeux: in a hole, under `FLOOR_Y` (its
/// water goes on down); on a rim, under the water's top by a block; on aprons, sloping down to
/// their rim from the ground `g`, never higher than it (the lowest of the aprons it is on).
pub(crate) fn eye_ground(shape: &Shape, x: i32, z: i32, g: i32) -> i32 {
    let mut ground = g;
    let mut rim = false;
    for eye in &shape.drowned.eyes {
        let (dx, dz) = (x as f32 - eye.x, z as f32 - eye.z);
        let outer = eye.outer();
        if dx.abs() >= outer || dz.abs() >= outer {
            continue;
        }
        let d = dx.hypot(dz);
        if d >= outer {
            continue;
        }
        let hole = eye.radius(dz.atan2(dx));
        if d < hole {
            return FLOOR_Y - 1;
        }
        if d < hole + RIM {
            rim = true;
            continue;
        }
        let t = ((d - hole - RIM) / APRON).clamp(0.0, 1.0);
        let low = (WATER_TOP - 2) as f32;
        ground = ground.min((low + (g as f32 - low) * t).round() as i32);
    }
    if rim {
        return WATER_TOP - 1;
    }
    // (never at the water's top, as the Lagoon's ground never is: a column is wet or dry)
    if ground == WATER_TOP && ground != g {
        WATER_TOP - 1
    } else {
        ground
    }
}

/// Whether the column `(x, z)` is on an eye's rim of travertine.
pub(crate) fn on_rim(shape: &Shape, x: i32, z: i32) -> bool {
    shape.drowned.eyes.iter().any(|eye| {
        let (dx, dz) = (x as f32 - eye.x, z as f32 - eye.z);
        let d = dx.hypot(dz);
        if d >= eye.outer() {
            return false;
        }
        let hole = eye.radius(dz.atan2(dx));
        (hole..hole + RIM).contains(&d)
    })
}

/// Whether a disc of `margin` round the world point `(x, z)` comes near an eye's apron.
pub(crate) fn near_eye(shape: &Shape, (x, z): (f32, f32), margin: f32) -> bool {
    shape
        .drowned
        .eyes
        .iter()
        .any(|eye| (x - eye.x).hypot(z - eye.z) < eye.outer() + margin)
}

/// A span of rows, both included; empty when `lo > hi`.
type Span = (i32, i32);

const EMPTY: Span = (i32::MAX, i32::MIN);

fn holds((lo, hi): Span, y: i32) -> bool {
    lo <= y && y <= hi
}

/// A form in a column: what it carves, its surface layer and its skin, its water line, zone and
/// amber line (`Prim`).
#[derive(Clone, Copy, Debug)]
struct Hit {
    carved: Span,
    near: Span,
    shell: Span,
    wl: i32,
    zone: Zone,
    amber: i32,
    guide: Option<guide::Guide>,
}

/// What the caves put in a column, worked out once (`Column::drowned`): the forms whose skin
/// holds it, the cones' spans, and the rows between which any of them is.
#[derive(Debug)]
pub(crate) struct DrownedColumn {
    hits: Vec<Hit>,
    solids: Vec<(Span, Material)>,
    rows: Span,
}

impl Default for DrownedColumn {
    fn default() -> Self {
        Self {
            hits: Vec::new(),
            solids: Vec::new(),
            rows: EMPTY,
        }
    }
}

/// The spans of a blob in the column `(x, z)`, for no margin, `NEAR` and `SHELL`.
fn blob_spans(site: &Site, b: &Blob, x: f32, z: f32) -> Option<[Span; 3]> {
    let (dx, dz) = (x - b.c[0], z - b.c[2]);
    let most = b.r * (1.0 + plan::WOBBLE_MOST) + SHELL;
    if dx.abs() >= most || dz.abs() >= most {
        return None;
    }
    let d = dx.hypot(dz);
    if d >= most {
        return None;
    }
    let r = b.r * (1.0 + wobble(&b.wobble, dz.atan2(dx) + b.turn));
    // the skin round the widest of the wobble, and under the lowest of the bumps, so that its
    // neighbours' wobble and bumps never bring a carved cell nearer than `SHELL` to its edge
    let widest = b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
    if d >= widest.max(r) + SHELL {
        return None;
    }
    let mut floor = b.floor;
    if b.bumps > 0.0 {
        floor += b.bumps * plane(site, BUMP_SALT, 7.0, x, z);
    }
    // the skin goes on under a raise (the rock of an island, of a beach)
    if let Some(raise) = &b.raise {
        let t = (x - raise.x).hypot(z - raise.z) / raise.r;
        floor = floor.max(raise.top - 14.0 * (t - raise.flat).max(0.0).powi(2));
    }
    // within `m` of the blob: the larger of the blob with its axes `m` longer, and the blob's
    // height at `d` with `m` more (a ball of `m` round its rim past it), which a flat blob needs
    let span = |m: f32| -> Span {
        let r = if m == SHELL { widest.max(r) } else { r };
        let rm = r + m;
        if d >= rm {
            return EMPTY;
        }
        let s = (1.0 - (d / rm).powi(2)).sqrt();
        let (mut down, mut up) = ((b.down + m) * s, (b.up + m) * s);
        if m > 0.0 {
            let (over, under) = if d < r {
                let s = (1.0 - (d / r).powi(2)).sqrt();
                (b.up * s + m, b.down * s + m)
            } else {
                let rim = (m * m - (d - r).powi(2)).max(0.0).sqrt();
                (rim, rim)
            };
            (down, up) = (down.max(under), up.max(over));
        }
        let floor = if m == SHELL { b.floor - b.bumps } else { floor };
        let lo = (b.c[1] - down).max(floor - m);
        let hi = (b.c[1] + up).min(b.cap + m);
        (lo.ceil() as i32, hi.floor() as i32)
    };
    Some([span(0.0), span(NEAR), span(SHELL)])
}

/// The spans of a bead.
fn bead_spans(c: [f32; 3], r: f32, x: f32, z: f32) -> Option<[Span; 3]> {
    let (dx, dz) = (x - c[0], z - c[2]);
    let d2 = dx * dx + dz * dz;
    let most = r + SHELL;
    if d2 >= most * most {
        return None;
    }
    let span = |m: f32| -> Span {
        let rm = r + m;
        let h2 = rm * rm - d2;
        if h2 <= 0.0 {
            return EMPTY;
        }
        let h = h2.sqrt();
        ((c[1] - h).ceil() as i32, (c[1] + h).floor() as i32)
    };
    Some([span(0.0), span(NEAR), span(SHELL)])
}

/// The spans of the dry passage: its air from over its floor, a block higher along its middle.
fn path_spans(p: &Path, x: f32, z: f32) -> Option<[Span; 3]> {
    let (s, d) = p.nearest(x, z);
    if d >= p.half + SHELL {
        return None;
    }
    // near the hall only its skin, round the hall's door (whose own cells come first)
    let out = (x - p.keep_from.0).hypot(z - p.keep_from.1) >= p.keep_out;
    let floor = p.floor(s);
    let high = floor + PASSAGE_HIGH + i32::from(d < 0.8);
    let carved = if out && d < p.half {
        (floor + 1, high)
    } else {
        EMPTY
    };
    let near = if out && d < p.half + NEAR {
        (floor, high + 1)
    } else {
        EMPTY
    };
    // the skin 2 rows deeper than SHELL across, for the stairs' neighbours are a row or two off
    Some([carved, near, (floor - 6, high + 6)])
}

/// The span of a cone in the column `(x, z)`.
fn cone_span(c: &Cone, x: f32, z: f32) -> Span {
    let (lo, hi) = (
        c.base[1].min(c.tip[1]).floor() as i32,
        c.base[1].max(c.tip[1]).ceil() as i32,
    );
    let long = c.tip[1] - c.base[1];
    let mut span = EMPTY;
    for y in lo..=hi {
        let t = ((y as f32 - c.base[1]) / long).clamp(0.0, 1.0);
        let (ax, az) = (
            c.base[0] + t * (c.tip[0] - c.base[0]),
            c.base[2] + t * (c.tip[2] - c.base[2]),
        );
        let r = c.r * (1.0 - t).powf(0.8) + 0.45;
        if (x - ax).hypot(z - az) <= r {
            span = (span.0.min(y), span.1.max(y));
        }
    }
    span
}

/// What the caves put in the column: the forms and cones whose box holds it.
fn column_hits(column: &Column) -> DrownedColumn {
    let shape = column.shape;
    let plan = &shape.drowned;
    let mut out = DrownedColumn::default();
    let listed = plan.at(column.x, column.z);
    if listed.is_empty() {
        return out;
    }
    let (x, z) = (column.x as f32, column.z as f32);
    for &n in listed {
        let n = n as usize;
        if let Some(prim) = plan.prims.get(n) {
            if column.x < prim.min.0
                || column.x > prim.max.0
                || column.z < prim.min.1
                || column.z > prim.max.1
            {
                continue;
            }
            let spans = match &prim.form {
                Form::Blob(b) => blob_spans(&shape.site, b, x, z),
                Form::Bead { c, r } => bead_spans(*c, *r, x, z),
                Form::Path(p) => path_spans(p, x, z),
            };
            let Some([carved, near, shell]) = spans else {
                continue;
            };
            if shell.0 > shell.1 {
                continue;
            }
            out.rows = (out.rows.0.min(shell.0), out.rows.1.max(shell.1));
            out.hits.push(Hit {
                carved,
                near,
                shell,
                wl: prim.wl,
                zone: prim.zone,
                amber: prim.amber,
                guide: prim.guide,
            });
        } else {
            let cone = &plan.cones[n - plan.prims.len()];
            let span = cone_span(cone, x, z);
            if span.0 <= span.1 {
                out.rows = (out.rows.0.min(span.0), out.rows.1.max(span.1));
                out.solids.push((span, cone.material));
            }
        }
    }
    out
}

/// The cell of the drowned caves at `y` (`SLAB_TOP` < y < `FLOOR_Y`), if they put one there.
pub(crate) fn drowned_cell(column: &Column, y: i32) -> Option<Cell> {
    let here = column.drowned.get_or_init(|| column_hits(column));
    if !holds(here.rows, y) {
        return None;
    }
    here.cell(column, y)
}

/// The three colours of the crystals.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Colour {
    Teal,
    Amber,
    Violet,
}

impl Colour {
    fn crystal(self) -> Material {
        match self {
            Self::Teal => Material::CrystalTeal,
            Self::Amber => Material::CrystalAmber,
            Self::Violet => Material::CrystalViolet,
        }
    }

    fn cluster(self) -> Material {
        match self {
            Self::Teal => Material::ClusterTeal,
            Self::Amber => Material::ClusterAmber,
            Self::Violet => Material::ClusterViolet,
        }
    }
}

/// A number drawn from the site, a salt and the cell `(x, y, z)`.
fn hash(site: &Site, salt: u64, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(KEY ^ salt) ^ mix(column) ^ u64::from(y as u32))
}

impl DrownedColumn {
    fn carved(&self, y: i32) -> bool {
        self.hits.iter().any(|h| holds(h.carved, y))
    }

    fn solid(&self, y: i32) -> Option<Material> {
        self.solids
            .iter()
            .find(|(span, _)| holds(*span, y))
            .map(|&(_, m)| m)
    }

    /// The colour of the crystals of the hits whose span `of` holds `y`: amber within
    /// `AMBER_REACH` over a bell's water line, else violet in a dead end, else teal.
    fn colour(&self, y: i32, of: impl Fn(&Hit) -> Span) -> Colour {
        let mut colour = Colour::Teal;
        for h in self.hits.iter().filter(|h| holds(of(h), y)) {
            if y >= h.amber.saturating_sub(AMBER_REACH) {
                return Colour::Amber;
            }
            if h.zone == Zone::DeadEnd {
                colour = Colour::Violet;
            }
        }
        colour
    }

    /// The way on of a cell of a ceiling or a floor at `y`: of the forms whose surface layer
    /// holds it, the one whose way on is the shortest.
    fn guide(&self, y: i32) -> Option<&guide::Guide> {
        if !self.carved(y - 1) && !self.carved(y + 1) {
            return None;
        }
        self.hits
            .iter()
            .filter(|h| holds(h.near, y))
            .filter_map(|h| h.guide.as_ref())
            .min_by(|a, b| a.base().total_cmp(&b.base()))
    }

    fn cell(&self, column: &Column, y: i32) -> Option<Cell> {
        if let Some(material) = self.solid(y) {
            return Some(Cell::Put(material));
        }
        let site = &column.shape.site;
        let (x, z) = (column.x, column.z);
        let (mut carved, mut air) = (false, false);
        for h in self.hits.iter().filter(|h| holds(h.carved, y)) {
            carved = true;
            air |= y > h.wl;
        }
        if carved {
            if !air {
                return Some(Cell::Put(Material::Water));
            }
            // a cluster on the dry floor
            // (none on la Dalle's top, the hall's door's floor)
            let floor = !self.carved(y - 1) || self.solid(y - 1).is_some();
            if floor
                && y > crate::SLAB_TOP + 1
                && hash(site, CLUSTER_SALT, x, y, z).is_multiple_of(CLUSTER_ONE_IN)
            {
                return Some(Cell::Put(self.colour(y, |h| h.carved).cluster()));
            }
            return Some(Cell::Air);
        }
        let mut shell = false;
        let mut near: Option<Zone> = None;
        for h in &self.hits {
            shell |= holds(h.shell, y);
            if holds(h.near, y) && near != Some(Zone::Eye) {
                near = Some(h.zone);
            }
        }
        if !shell {
            return None;
        }
        let eye = self
            .hits
            .iter()
            .any(|h| h.zone == Zone::Eye && holds(h.shell, y));
        if eye && y >= FLOOR_Y - 3 {
            return Some(Cell::Face(Material::Travertine));
        }
        let Some(zone) = near else {
            return Some(Cell::Face(Material::Gloomrock));
        };
        // the waymarks on the ceilings and the floors, pointing the way on to the door
        if zone != Zone::Eye && self.guide(y).is_some_and(|g| g.marks(x, z)) {
            return Some(Cell::Put(Material::Waymark));
        }
        // the surface layer: patches of crystals, a few alone, glowmoss on the floors
        let h = hash(site, CELL_SALT, x, y, z);
        let patches = if zone == Zone::Eye {
            ((FLOOR_Y - 8 - y) * 3).clamp(0, 40) as u64
        } else {
            PATCHES
        };
        let patch = hash(site, PATCH_SALT, x >> 2, y >> 2, z >> 2) % 100 < patches;
        let lone = zone != Zone::Eye || y < FLOOR_Y - 10;
        if patch && h.is_multiple_of(PATCH_ONE_IN) || lone && h.is_multiple_of(LONE_ONE_IN) {
            return Some(Cell::Put(self.colour(y, |h| h.near).crystal()));
        }
        if self.carved(y + 1)
            && hash(site, MOSS_SALT, x >> 3, y >> 2, z >> 3) % 100 < MOSS_PATCHES
            && h % 3 != 1
        {
            return Some(Cell::Put(Material::Glowmoss));
        }
        Some(Cell::Face(Material::Gloomrock))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::{BinaryHeap, HashMap};

    use super::*;
    use crate::*;

    /// The cells of the caves of `shape`: every column of the box of the forms' skins, from
    /// la Dalle's top to over the Lagoon's water, by `(x, z)` then y from `SLAB_TOP`.
    pub(super) struct Scan {
        cells: HashMap<(i32, i32), Vec<Cell>>,
    }

    const SCAN_LO: i32 = SLAB_TOP;
    const SCAN_HI: i32 = WATER_TOP + 1;

    impl Scan {
        pub(super) fn new(shape: &Shape) -> Self {
            let layout = drowned_layout(shape);
            let (min, max) = (layout.min, layout.max);
            let xs: Vec<i32> = (min.0..=max.0).collect();
            let cells = std::thread::scope(|scope| {
                let workers: Vec<_> = xs
                    .chunks(xs.len().div_ceil(8))
                    .map(|xs| {
                        scope.spawn(move || {
                            let mut out = Vec::new();
                            for &x in xs {
                                for z in min.1..=max.1 {
                                    let c = column(shape, x, z, TEST_GROUND);
                                    let here = c.drowned.get_or_init(|| column_hits(&c));
                                    if here.hits.is_empty() && here.solids.is_empty() {
                                        continue;
                                    }
                                    let cells = (SCAN_LO..=SCAN_HI).map(|y| c.cell(y)).collect();
                                    out.push(((x, z), cells));
                                }
                            }
                            out
                        })
                    })
                    .collect();
                workers
                    .into_iter()
                    .flat_map(|w| w.join().expect("a scan"))
                    .collect()
            });
            Self { cells }
        }

        /// The cell at `(x, y, z)`; `Keep` out of the columns scanned (none of the caves').
        pub(super) fn at(&self, x: i32, y: i32, z: i32) -> Cell {
            if !(SCAN_LO..=SCAN_HI).contains(&y) {
                return Cell::Keep;
            }
            self.cells
                .get(&(x, z))
                .map_or(Cell::Keep, |c| c[(y - SCAN_LO) as usize])
        }
    }

    pub(super) fn open(cell: Cell) -> bool {
        matches!(cell, Cell::Air | Cell::Put(Material::Water))
            || matches!(
                cell,
                Cell::Put(Material::ClusterTeal | Material::ClusterAmber | Material::ClusterViolet)
            )
    }

    /// The shapes of the six test sites, with their scans, made once.
    fn scans() -> &'static Vec<(Shape, Scan)> {
        static SCANS: std::sync::OnceLock<Vec<(Shape, Scan)>> = std::sync::OnceLock::new();
        SCANS.get_or_init(|| {
            SITES
                .iter()
                .map(|&site| {
                    let shape = Shape::new(site, &|_, _| TEST_GROUND);
                    let scan = Scan::new(&shape);
                    (shape, scan)
                })
                .collect()
        })
    }

    /// Which of les Yeux `(x, z, radius)` the hall's door reaches with never more than `most` of
    /// swim between two airs (a way swims the same either way).
    fn eyes_from_door(
        scan: &Scan,
        eyes: &[(f32, f32, f32)],
        door: (i32, i32),
        most: f32,
    ) -> Vec<bool> {
        let starts: Vec<_> = (SLAB_TOP + 1..=SLAB_TOP + 2)
            .map(|y| (door.0, y, door.1))
            .filter(|&(x, y, z)| scan.at(x, y, z) == Cell::Air)
            .collect();
        let reached = swim_reach(scan, starts, most);
        eyes.iter()
            .map(|&(ex, ez, er)| {
                let r = er as i32 + 1;
                (ex as i32 - r..=ex as i32 + r).any(|x| {
                    (ez as i32 - r..=ez as i32 + r).any(|z| {
                        (x as f32 + 0.5 - ex).hypot(z as f32 + 0.5 - ez) < er
                            && reached.contains_key(&(x, WATER_TOP, z))
                    })
                })
            })
            .collect()
    }

    /// The cells reached from the cells of air `starts` with never more than `most` of swim
    /// between two airs, with the swim since the last air at each: a search over the open cells
    /// where a cell's cost is the swim since the last air (26 neighbours, a step its length), air
    /// setting it back to 0.
    pub(super) fn swim_reach(
        scan: &Scan,
        starts: Vec<(i32, i32, i32)>,
        most: f32,
    ) -> HashMap<(i32, i32, i32), f32> {
        #[derive(PartialEq)]
        struct State(f32, (i32, i32, i32));
        impl Eq for State {}
        impl PartialOrd for State {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for State {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                other.0.total_cmp(&self.0)
            }
        }
        let mut best: HashMap<(i32, i32, i32), f32> = HashMap::new();
        let mut heap = BinaryHeap::new();
        for at in starts {
            best.insert(at, 0.0);
            heap.push(State(0.0, at));
        }
        while let Some(State(cost, (x, y, z))) = heap.pop() {
            if best.get(&(x, y, z)).is_some_and(|&b| b < cost) {
                continue;
            }
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if (dx, dy, dz) == (0, 0, 0) {
                            continue;
                        }
                        let next = (x + dx, y + dy, z + dz);
                        // over the Lagoon's water, only the air over the eye's water
                        if next.1 > WATER_TOP + 1 || next.1 <= SLAB_TOP {
                            continue;
                        }
                        let cell = scan.at(next.0, next.1, next.2);
                        if !open(cell) {
                            continue;
                        }
                        let step = ((dx * dx + dy * dy + dz * dz) as f32).sqrt();
                        let swim = if cell == Cell::Put(Material::Water) {
                            cost + step
                        } else {
                            0.0
                        };
                        // the Lagoon's air is no way on
                        if next.1 == WATER_TOP + 1 && cell == Cell::Air && swim == 0.0 {
                            continue;
                        }
                        if swim > most || best.get(&next).is_some_and(|&b| b <= swim) {
                            continue;
                        }
                        best.insert(next, swim);
                        heap.push(State(swim, next));
                    }
                }
            }
        }
        best
    }

    #[test]
    fn from_each_eye_the_way_swims_to_the_door_never_40_from_air() {
        for (shape, scan) in scans() {
            let site = shape.site;
            let eyes = &drowned_layout(shape).eyes;
            let door = hall_door(&site);
            // the least swim between two airs the way from each eye needs, of a few
            let mut needs: Vec<Option<f32>> = vec![None; eyes.len()];
            // (each search goes through the whole network: the naves are wide)
            for most in [30.0, 40.0, 70.0] {
                let reached = eyes_from_door(scan, eyes, door, most);
                for (need, reached) in needs.iter_mut().zip(reached) {
                    if need.is_none() && reached {
                        *need = Some(most);
                    }
                }
            }
            for (eye, need) in eyes.iter().zip(&needs) {
                println!("{site:?}: from the eye {eye:?}, a swim of {need:?} at most");
            }
            for (eye, need) in eyes.iter().zip(needs) {
                assert!(
                    need.is_some_and(|n| n <= 40.0),
                    "{site:?}: from {eye:?} to the door {door:?}: {need:?}"
                );
            }
        }
    }

    #[test]
    fn the_waymarks_point_toward_the_door() {
        // from the open cell under or over each waymark, a few blocks on the way it points, the
        // door is nearer (counted in steps through the open cells), at nearly every waymark
        const AHEAD: f32 = 6.0;
        for (shape, scan) in scans() {
            let site = shape.site;
            let door = hall_door(&site);
            let mut steps: HashMap<(i32, i32, i32), u32> = HashMap::new();
            let mut queue = std::collections::VecDeque::new();
            for y in SLAB_TOP + 1..=SLAB_TOP + 2 {
                steps.insert((door.0, y, door.1), 0);
                queue.push_back((door.0, y, door.1));
            }
            while let Some((x, y, z)) = queue.pop_front() {
                let here = steps[&(x, y, z)];
                for (dx, dy, dz) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    let next = (x + dx, y + dy, z + dz);
                    if next.1 > FLOOR_Y
                        || steps.contains_key(&next)
                        || !open(scan.at(next.0, next.1, next.2))
                    {
                        continue;
                    }
                    steps.insert(next, here + 1);
                    queue.push_back(next);
                }
            }
            let (mut marks, mut right, mut wrong) = (0, 0, Vec::new());
            for (&(x, z), cells) in &scan.cells {
                let c = column(shape, x, z, TEST_GROUND);
                let here = c.drowned.get_or_init(|| column_hits(&c));
                for (k, cell) in cells.iter().enumerate() {
                    if *cell != Cell::Put(Material::Waymark) {
                        continue;
                    }
                    marks += 1;
                    let y = SCAN_LO + k as i32;
                    let on = here.guide(y).expect("a waymark's guide").on();
                    let by = if open(scan.at(x, y - 1, z)) {
                        y - 1
                    } else {
                        y + 1
                    };
                    let Some(&from) = steps.get(&(x, by, z)) else {
                        continue;
                    };
                    let (ax, az) = (
                        (x as f32 + 0.5 + on[0] * AHEAD).floor() as i32,
                        (z as f32 + 0.5 + on[1] * AHEAD).floor() as i32,
                    );
                    // the nearest to the door of the open cells round the point ahead
                    let ahead = (-2..=2)
                        .flat_map(|dx| {
                            (-2..=2).flat_map(move |dz| (-4..=4).map(move |dy| (dx, dy, dz)))
                        })
                        .filter_map(|(dx, dy, dz)| steps.get(&(ax + dx, by + dy, az + dz)))
                        .min();
                    match ahead {
                        Some(&to) if to < from => right += 1,
                        _ => wrong.push((x, y, z, from, ahead.copied())),
                    }
                }
            }
            println!(
                "{site:?}: {marks} waymarks, {right} pointing toward the door, {} not",
                wrong.len()
            );
            for w in wrong.iter().take(12) {
                println!("  {w:?}");
            }
            assert!(marks > 0, "{site:?}: no waymark");
            assert!(
                wrong.len() * 20 <= right,
                "{site:?}: {} waymarks of {marks} point away from the door",
                wrong.len()
            );
        }
    }

    #[test]
    fn no_carved_cell_is_within_three_of_the_bedrock() {
        // every water or air cell of the caves under the floor has no `Keep` within 3 along
        // x, y and z, nor along the diagonals of the planes; la Dalle's top and under it are
        // the hall's (`threshold`)
        let steps: Vec<(i32, i32, i32)> = (1..=3)
            .flat_map(|d| {
                [
                    (d, 0, 0),
                    (0, d, 0),
                    (0, 0, d),
                    (d, d, 0),
                    (d, -d, 0),
                    (0, d, d),
                    (0, d, -d),
                    (d, 0, d),
                    (d, 0, -d),
                ]
            })
            .flat_map(|(a, b, c)| [(a, b, c), (-a, -b, -c)])
            .collect();
        for (shape, scan) in scans() {
            let mut carved = 0;
            for (&(x, z), cells) in &scan.cells {
                for (i, &cell) in cells.iter().enumerate() {
                    let y = SCAN_LO + i as i32;
                    if y >= FLOOR_Y || !open(cell) {
                        continue;
                    }
                    carved += 1;
                    for &(dx, dy, dz) in &steps {
                        let ny = y + dy;
                        if ny <= SLAB_TOP {
                            continue;
                        }
                        // over the floor, the Lagoon's (rootstone, dirt, water; Keep is out of
                        // the shaft, far from the eyes)
                        let next = if ny >= FLOOR_Y {
                            column(shape, x + dx, z + dz, TEST_GROUND).cell(ny)
                        } else {
                            scan.at(x + dx, ny, z + dz)
                        };
                        // (but the hall's own cells, round its door)
                        if next == Cell::Keep
                            && crate::threshold::threshold_cell(
                                &column(shape, x, z, TEST_GROUND),
                                y,
                            )
                            .is_some()
                        {
                            continue;
                        }
                        assert_ne!(
                            next,
                            Cell::Keep,
                            "{:?}: ({x}, {y}, {z}) is {cell:?}, ({}, {ny}, {}) is kept",
                            shape.site,
                            x + dx,
                            z + dz
                        );
                    }
                }
            }
            println!("{:?}: {carved} carved cells", shape.site);
            assert!(carved > 100_000, "{:?}: {carved}", shape.site);
        }
    }

    #[test]
    fn the_caves_water_touches_the_air_only_through_its_top() {
        for (shape, scan) in scans() {
            let mut tops = 0;
            for (&(x, z), cells) in &scan.cells {
                for (i, &cell) in cells.iter().enumerate() {
                    let y = SCAN_LO + i as i32;
                    // (la Dalle's top row is the hall's and la Fenêtre's, `threshold`)
                    if y >= FLOOR_Y || y <= SLAB_TOP || cell != Cell::Put(Material::Water) {
                        continue;
                    }
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)] {
                        let next = scan.at(x + dx, y + dy, z + dz);
                        assert!(
                            next == Cell::Put(Material::Water) || !open(next),
                            "{:?}: the water at ({x}, {y}, {z}) is open to {next:?} at ({}, {}, \
                             {})",
                            shape.site,
                            x + dx,
                            y + dy,
                            z + dz
                        );
                    }
                    tops += usize::from(scan.at(x, y + 1, z) == Cell::Air);
                }
            }
            // the bells' water lines
            println!("{:?}: {tops} cells of water under air", shape.site);
            assert!(tops > 2000, "{:?}: {tops}", shape.site);
        }
    }

    #[test]
    fn the_bells_water_lines_are_flat_and_the_network_keeps_its_rows() {
        for (shape, scan) in scans() {
            let layout = drowned_layout(shape);
            assert!(
                layout.bells.len() >= 8,
                "{:?}: {} bells",
                shape.site,
                layout.bells.len()
            );
            assert!(
                layout.rows.1 <= TOP && layout.rows.0 >= SLAB_TOP + 4,
                "{layout:?}"
            );
            for bell in &layout.bells {
                // over its centre, air over the line and water under it (the hall, below, is
                // not looked at); else, a spire standing there, a little aside, or farther
                let line = [(0.0, 0.0), (2.0, 0.0), (-2.0, 0.0), (0.0, 2.0), (0.0, -2.0)]
                    .into_iter()
                    .chain([(5.0, 0.0), (-5.0, 0.0), (0.0, 5.0), (0.0, -5.0)])
                    .find_map(|(dx, dz)| {
                        let (x, z) = ((bell.x + dx).round() as i32, (bell.z + dz).round() as i32);
                        // (not as far as another bell's line over it)
                        (bell.wl - 16..(bell.wl + 8).min(FLOOR_Y)).find(|&y| {
                            scan.at(x, y, z) == Cell::Put(Material::Water)
                                && scan.at(x, y + 1, z) == Cell::Air
                        })
                    })
                    .unwrap_or_else(|| panic!("{:?}: no water line in {bell:?}", shape.site));
                assert_eq!(line, bell.wl, "{:?}: {bell:?}", shape.site);
            }
        }
    }

    #[test]
    fn the_passages_are_three_wide_and_three_high() {
        // along every tunnel, out of the chambers, a cross of open cells 3 by 3 round the centre
        // line of each bead: sampled through the plan
        for (shape, scan) in scans() {
            let mut checked = 0;
            for p in shape.drowned.prims.iter().step_by(2) {
                let Form::Bead { c, r } = p.form else {
                    continue;
                };
                assert!(r >= 2.2, "{r}");
                let (x, y, z) = (
                    c[0].round() as i32,
                    c[1].round() as i32,
                    c[2].round() as i32,
                );
                // the cube of 3 round it but its corners
                let cube = (-1..=1)
                    .flat_map(|a| (-1..=1).flat_map(move |b| (-1..=1).map(move |c| (a, b, c))))
                    .filter(|&(a, b, c): &(i32, i32, i32)| a.abs() + b.abs() + c.abs() < 3);
                for (dx, dy, dz) in cube {
                    let cell = scan.at(x + dx, y + dy, z + dz);
                    assert!(
                        open(cell)
                            || matches!(
                                cell,
                                Cell::Put(
                                    Material::CrystalTeal
                                        | Material::CrystalAmber
                                        | Material::CrystalViolet
                                )
                            ),
                        "{:?}: ({}, {}, {}) in a tunnel is {cell:?}",
                        shape.site,
                        x + dx,
                        y + dy,
                        z + dz
                    );
                }
                checked += 1;
            }
            assert!(checked > 100, "{checked}");
            // the dry passage: 3 wide and 4 high of air at every step of its line
            let layout = drowned_layout(shape);
            let line = &layout.passage;
            let Some(Form::Path(path)) = shape
                .drowned
                .prims
                .iter()
                .find(|p| matches!(p.form, Form::Path(_)))
                .map(|p| &p.form)
            else {
                panic!("no passage");
            };
            for w in line.windows(2) {
                let ((ax, az), (bx, bz)) = (w[0], w[1]);
                let n = (bx - ax).hypot(bz - az).ceil() as i32;
                for k in 0..=n {
                    let t = k as f32 / n.max(1) as f32;
                    let (x, z) = (ax + t * (bx - ax), az + t * (bz - az));
                    if (x - path.keep_from.0).hypot(z - path.keep_from.1) < path.keep_out + 1.0 {
                        continue;
                    }
                    let (x, z) = (x.round() as i32, z.round() as i32);
                    let (s, _) = path.nearest(x as f32, z as f32);
                    let floor = path.floor(s);
                    for y in floor + 1..=floor + PASSAGE_HIGH {
                        let cell = scan.at(x, y, z);
                        assert!(
                            matches!(cell, Cell::Air) || y == floor + 1 && open(cell),
                            "{:?}: ({x}, {y}, {z}) in the passage is {cell:?}",
                            shape.site
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_passage_reaches_the_door_dry_and_keeps_out_of_the_hall() {
        for (shape, scan) in scans() {
            let site = shape.site;
            let (dx, dz) = hall_door(&site);
            for y in SLAB_TOP + 1..=SLAB_TOP + 4 {
                assert_eq!(scan.at(dx, y, dz), Cell::Air, "{site:?}: the door at {y}");
            }
            // the caves' own cells (the hall's are asked first, `threshold`)
            let (wx, wz) = window_centre(&site);
            for &(x, z) in scan.cells.keys() {
                let d = ((x - wx) as f32).hypot((z - wz) as f32);
                if d >= (HALL_RADIUS + 1) as f32 {
                    continue;
                }
                // under the hall's dome (40 high) and its skin, with a margin
                let c = column(shape, x, z, TEST_GROUND);
                for y in SLAB_TOP + 1..SLAB_TOP + 57 {
                    let cell = drowned_cell(&c, y);
                    assert!(
                        !cell.is_some_and(open),
                        "{site:?}: ({x}, {y}, {z}) in the hall is {cell:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_body_of_the_lagoons_water_has_an_eye_clear_of_the_needles_and_the_others() {
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let eyes = &shape.drowned.eyes;
            for body in bodies::bodies(&shape).iter().filter(|b| b.cells >= 100) {
                let has = body.inner.iter().any(|&(x, z, _)| {
                    eyes.iter()
                        .any(|e| (x as f32 + 0.5 - e.x).hypot(z as f32 + 0.5 - e.z) < 1.0)
                });
                let at = (body.inner[0].0, body.inner[0].1);
                assert!(has, "{site:?}: the body of {} at {at:?}", body.cells);
            }
            for (i, eye) in eyes.iter().enumerate() {
                let what = format!("{site:?}: {eye:?}");
                assert!((2.0..=14.0).contains(&eye.r), "{what}");
                for p in &shape.needles.plans {
                    assert!(
                        !plan::near_needle(&shape, p, (eye.x, eye.z), eye.lip() + 2.0),
                        "{what}: near a needle"
                    );
                }
                for other in &eyes[i + 1..] {
                    let d = (eye.x - other.x).hypot(eye.z - other.z);
                    assert!(
                        d > eye.lip() + other.lip() + 3.0,
                        "{what}: {d} from {other:?}"
                    );
                }
                // a hole, its rim of travertine under a block of water, its water down into
                // the caves
                let (x, z) = (eye.x.floor() as i32, eye.z.floor() as i32);
                let c = column(&shape, x, z, TEST_GROUND);
                for y in FLOOR_Y - 6..=WATER_TOP {
                    assert_eq!(c.cell(y), Cell::Put(Material::Water), "{what}: at {y}");
                }
                let rim = (x..x + 30)
                    .map(|x| column(&shape, x, z, TEST_GROUND))
                    .find(|c| c.cell(WATER_TOP - 1) != Cell::Put(Material::Water))
                    .expect("a rim");
                assert_eq!(
                    rim.cell(WATER_TOP - 1),
                    Cell::Put(Material::Travertine),
                    "{what}"
                );
                assert_eq!(rim.cell(WATER_TOP), Cell::Put(Material::Water), "{what}");
            }
            for t in floor_trees(&shape) {
                for eye in eyes {
                    let d = (t.x as f32 - eye.x).hypot(t.z as f32 - eye.z);
                    assert!(d > eye.outer() + t.crown, "{site:?}: {t:?} near {eye:?}");
                }
            }
        }
    }

    #[test]
    fn the_surface_of_an_eye_is_its_bottom() {
        let shape = tested();
        for eye in &shape.drowned.eyes {
            let (x, z) = (eye.x.floor() as i32, eye.z.floor() as i32);
            let c = column(shape, x, z, TEST_GROUND);
            let surface = c.surface(TEST_GROUND);
            // (or what stands over the Lagoon's water there: a basin, the wall bellying out)
            assert!(
                surface.is_none_or(|s| !(FLOOR_Y - 10..=WATER_TOP).contains(&s)),
                "{eye:?}: {surface:?}"
            );
            assert_eq!(surface, c.scanned_surface(TEST_GROUND));
        }
    }
}
