//! The Lagoon: the floor of the shaft, a forest-lagoon (`docs/design/abyss-depths.md`, 1).
//!
//! Its ground `G(x, z) = -251 + round(4 n) + T`, `n = 0.65 V(x, z; 56) + 0.35 V(x, z; 19)`, the
//! talus `T = round(14 t²)`, `t = clamp((r - (Rw(θ, -245) - 45)) / 45, 0, 1)`; where `n <
//! -0.12`, a channel, `G = min(G, -253 + round(3 n))` (the spec's threshold is 0, under which
//! half the floor is water: one lake with islands; under -0.12, a third, the land joined and
//! the water in channels and pools among it); within `42 + 6 N(θ; 7)` of the centre, the plunge
//! pool, `G = -256`; `G` held within `[-256, -232]`. Its top cell is grass (moss where `V(x, z; 9)
//! > 0.45`) on 3 of dirt on rootstone, under the water up to `WATER_TOP`: the water lies on the
//! ground and against the wall, so that it touches the air only through its top. On its dry
//! grass grow tall grass, ferns, glowcaps near the water and reeds at its edge (`cover`).
//!
//! Its trees, of three kinds, are planned in `Shape::new` (`plan_trees`): one at most in each
//! cell of a grid of 8, jittered (their trunks 4 apart), on dry ground, their crowns out of
//! `VOID_RADIUS` and their trunks 10 in from the wall, clear of the needles, the rivers'
//! curtains, the cradles, the basins and the aerial roots' trunks. Their round crowns meet in a
//! canopy, a jungle tree in four rising over it, a flowering one in ten pink with blossom. Their
//! cells and the cradles' are the garden: a column finds its runs of them (`garden_hits`), put
//! in the shaft's air (`garden_cell`).

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::cradles::Cradle;
use crate::gardens::near_terrace;
use crate::leaning::{span_at, Planter, Span};
use crate::noise::{plane, Circle};
use crate::rivers::SPILL;
use crate::site::{draw, mix};
use crate::wall::{WallAngle, WALL_MOST};
use crate::{
    centre_polar, wall_radius, Cell, Column, Material, Shape, Site, FLOOR_Y, REACH, VOID_RADIUS,
    WATER_TOP,
};

/// The ground's height where it is flat, its relief over the noises `(salt, spacing, weight)`,
/// and the channels' bed under the water's top.
const GROUND: i32 = -251;
const RELIEF: f32 = 4.0;
const NOISES: [(u64, f32, f32); 2] = [(40, 56.0, 0.65), (41, 19.0, 0.35)];
const CHANNEL: i32 = -253;
const CHANNEL_DEPTH: f32 = 3.0;
const CHANNEL_UNDER: f32 = -0.12;
/// The talus: how high it rises at the wall, over how much of the radius, and the y of the
/// wall's radius it rises to.
const TALUS: f32 = 14.0;
const TALUS_WIDTH: f32 = 45.0;
pub(crate) const TALUS_Y: i32 = -245;
/// The plunge pool's radius, how much it wavers, and its noise around (`N(θ; 7)`).
const POOL: f32 = 42.0;
const POOL_WAVER: f32 = 6.0;
const POOL_NOISE: (u64, usize) = (42, 7);
/// The moss on the ground: its noise's salt, spacing, and the value over which it is moss.
const MOSS: (u64, f32, f32) = (43, 9.0, 0.45);
/// The highest the ground rises, and the dirt under its top.
pub(crate) const HIGHEST: i32 = -232;
const DIRT: i32 = 3;
/// The plants on the dry grass: one in so many cells, the glowcaps only within `GLOWCAP_NEAR`
/// of the water, the reeds only beside it.
const REED_ONE_IN: u64 = 3;
const GLOWCAP_ONE_IN: u64 = 90;
const GLOWCAP_NEAR: i32 = 6;
const FERN_ONE_IN: u64 = 7;
const TALL_GRASS_ONE_IN: u64 = 4;
/// The trees: the grid's spacing (their crowns meet: a canopy); how far their trunk keeps in from
/// the wall and from a needle's skin; the longest trunk of one log across (longer ones are 2 by
/// 2); one jungle tree in `EMERGENT_ONE_IN` an emergent, `EMERGENT` taller and its crown
/// `EMERGENT_CROWN` wider.
const SPACING: i32 = 8;
const FROM_WALL: f32 = 10.0;
/// How far apart two trunks' middles stand at least.
const TRUNKS_APART: f32 = 4.0;
const FROM_NEEDLE: f32 = 6.0;
const THIN_MOST: i32 = 16;
const EMERGENT_ONE_IN: u64 = 4;
const EMERGENT: i32 = 10;
const EMERGENT_CROWN: f32 = 2.5;
/// A crown's lumps, at least and at most, how far out of the trunk's top their centres go and
/// their radius, in shares of the crown's (within its radius and a block, together), the first
/// one's, on the trunk, and how much lower the farthest out sit (in shares of the crown's
/// height): a dome; a cell of a lump out of `RIM` of it (`e`, 1 at its edge) missing one in
/// `RAGGED_ONE_IN`.
const LUMPS: (u64, u64) = (9, 14);
const LUMP_OUT: f32 = 0.42;
const LUMP_RADIUS: (f32, f32) = (0.45, 0.58);
const FIRST_LUMP: f32 = 0.7;
const DOME: f32 = 0.35;
const RIM: f32 = 0.55;
const RAGGED_ONE_IN: u64 = 7;
/// One broad oak in `OLIVE_ONE_IN` has the olive leaves of the hanging woods.
const OLIVE_ONE_IN: u64 = 2;
/// A liana under one column of a crown in `LIANA_ONE_IN`, 3 to 12 long, a block over the ground
/// or the water at least.
const LIANA_ONE_IN: u64 = 6;
const LIANA: (u64, u64) = (3, 12);
const LIANA_OFF_WALL: f32 = 2.0;
/// The ranks of the garden's cells, where two meet (`Planter`).
pub(crate) const SOIL: u8 = 4;
pub(crate) const LOG: u8 = 3;
pub(crate) const LEAF: u8 = 2;
pub(crate) const HANGER: u8 = 1;
/// The key of the hashes of the Lagoon's cells and columns, and their salts.
const KEY: u64 = 0x4C41_474F_4F4E_2121;
const COVER_SALT: u64 = 1;
const TREE_SALT: u64 = 2;
const LEAF_SALT: u64 = 3;
const LIANA_SALT: u64 = 4;

/// A tree of the floor: its kind; its trunk's column, or the lowest corner of its 2 by 2; the y
/// of its trunk's first log (over the highest ground under it) and its trunk's height; and its
/// crown's radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloorTree {
    pub kind: TreeKind,
    pub x: i32,
    pub z: i32,
    pub base: i32,
    pub trunk: i32,
    pub crown: f32,
}

/// The kinds of the floor's trees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    /// Jungle logs and leaves, the tallest: 40 %.
    Jungle,
    /// Oak logs and leaves, a flattened crown: 50 %.
    BroadOak,
    /// Oak logs and pink blossom, the smallest: 10 %.
    Flowering,
}

impl TreeKind {
    /// The kind of a tree drawn at `u` in `[0, 1)`.
    fn drawn(u: f32) -> Self {
        if u < 0.4 {
            Self::Jungle
        } else if u < 0.9 {
            Self::BroadOak
        } else {
            Self::Flowering
        }
    }

    /// Its trunk's height and its crown's radius, at least and at most, and its crown's
    /// height over its width.
    pub(crate) fn sizes(self) -> ((i32, i32), (f32, f32), f32) {
        match self {
            Self::Jungle => ((13, 26), (6.0, 8.5), 0.85),
            Self::BroadOak => ((6, 15), (5.0, 7.0), 0.7),
            Self::Flowering => ((6, 11), (4.0, 6.0), 0.85),
        }
    }

    fn log(self) -> Material {
        match self {
            Self::Jungle => Material::JungleLog,
            Self::BroadOak | Self::Flowering => Material::OakLog,
        }
    }

    /// Its leaves: a broad oak's of one shade or the other (`h`), so that two crowns side by
    /// side part.
    fn leaves(self, h: u64) -> Material {
        match self {
            Self::Jungle => Material::JungleLeaves,
            Self::BroadOak if h.is_multiple_of(OLIVE_ONE_IN) => Material::Leaves,
            Self::BroadOak => Material::OakLeaves,
            Self::Flowering => Material::Blossom,
        }
    }
}

/// What the Lagoon's cells need, worked out once (`Shape::lagoon`): the plunge pool's noise, and
/// the trees.
pub(crate) struct Lagoon {
    pool: Circle,
    pub(crate) trees: Vec<FloorTree>,
}

impl Lagoon {
    pub(crate) fn new(site: &Site) -> Self {
        Self {
            pool: Circle::new(site, POOL_NOISE.0, POOL_NOISE.1),
            trees: Vec::new(),
        }
    }
}

/// A number drawn from the site, a salt and the cell `(x, y, z)`.
fn hash(site: &Site, salt: u64, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    draw(site, mix(KEY ^ salt) ^ mix(column) ^ u64::from(y as u32))
}

/// A number in `[0, 1)` from 24 bits of `h` from `shift`.
fn unit(h: u64, shift: u32) -> f32 {
    (h >> shift & 0xFF_FFFF) as f32 / (1u64 << 24) as f32
}

/// The column `(x, z)` from the centre column.
fn offset(site: &Site, x: i32, z: i32) -> (f32, f32) {
    (
        (i64::from(x) - i64::from(site.x)) as f32,
        (i64::from(z) - i64::from(site.z)) as f32,
    )
}

/// `n`, the ground's relief at the column `(x, z)`.
fn relief(site: &Site, x: i32, z: i32) -> f32 {
    let (dx, dz) = offset(site, x, z);
    NOISES
        .iter()
        .map(|&(salt, spacing, weight)| weight * plane(site, salt, spacing, dx, dz))
        .sum()
}

/// `G` at the column `(x, z)`, `r` from the centre at the world angle `angle`, where the wall's
/// radius at `TALUS_Y` is `wall`.
fn ground_of(shape: &Shape, x: i32, z: i32, r: f32, angle: f32, wall: f32) -> i32 {
    if r < POOL + POOL_WAVER * shape.lagoon.pool.at(angle) {
        return crate::drowned::eye_ground(shape, x, z, FLOOR_Y);
    }
    let n = relief(&shape.site, x, z);
    let t = ((r - (wall - TALUS_WIDTH)) / TALUS_WIDTH).clamp(0.0, 1.0);
    let mut g = GROUND + (RELIEF * n).round() as i32 + (TALUS * t * t).round() as i32;
    if n < CHANNEL_UNDER {
        g = g.min(CHANNEL + (CHANNEL_DEPTH * n).round() as i32);
    }
    // les Yeux open the floor down into the drowned caves
    crate::drowned::eye_ground(shape, x, z, g.clamp(FLOOR_Y, HIGHEST))
}

/// The Lagoon's ground at the column `(x, z)` of the shape: the height of its top cell, under
/// the water where it is at `WATER_TOP` or under. A column out of the shaft has one too, which
/// is not the world's.
pub fn floor_ground(shape: &Shape, x: i32, z: i32) -> i32 {
    let (r, angle) = centre_polar(&shape.site, x, z);
    ground_of(shape, x, z, r, angle, wall_radius(shape, TALUS_Y, angle))
}

/// The Lagoon's ground in a column: the height of its top cell, whether that is moss, and
/// whether the column is on an eye's rim of travertine (`drowned`).
#[derive(Clone, Copy)]
pub(crate) struct Floor {
    pub(crate) ground: i32,
    moss: bool,
    rim: bool,
}

impl Column<'_> {
    /// The Lagoon's ground in the column, worked out once.
    pub(crate) fn floor(&self) -> Floor {
        *self.floor.get_or_init(|| {
            let shape = self.shape;
            let wall = self.radius(TALUS_Y);
            let (dx, dz) = offset(&shape.site, self.x, self.z);
            Floor {
                ground: ground_of(shape, self.x, self.z, self.r, self.angle, wall),
                moss: plane(&shape.site, MOSS.0, MOSS.1, dx, dz) > MOSS.2,
                rim: crate::drowned::on_rim(shape, self.x, self.z),
            }
        })
    }
}

/// The Lagoon's cell at `y` of the column, in the shaft's air: its ground under `G`, its water
/// over it up to `WATER_TOP`; none over both.
pub(crate) fn floor_cell(column: &Column, y: i32) -> Option<Cell> {
    if y > HIGHEST {
        return None;
    }
    let Floor { ground, moss, rim } = column.floor();
    let material = if y > ground {
        if y > WATER_TOP {
            return None;
        }
        Material::Water
    } else if rim {
        Material::Travertine
    } else if y == ground {
        if moss {
            Material::Moss
        } else {
            Material::Grass
        }
    } else if y >= ground - DIRT {
        Material::Dirt
    } else {
        Material::Rootstone
    };
    Some(Cell::Put(material))
}

/// The plant at `y` of the column, a cell of the shaft's air over its dry grass: by a hash of
/// the column, reeds beside the water, a glowcap near it, a fern, tall grass; or none.
pub(crate) fn cover(column: &Column, y: i32) -> Option<Material> {
    if !(WATER_TOP + 2..=HIGHEST + 1).contains(&y) {
        return None;
    }
    let Floor { ground, moss, .. } = column.floor();
    if y != ground + 1 || moss || column.r >= column.radius(ground) {
        return None;
    }
    let (shape, x, z) = (column.shape, column.x, column.z);
    let h = hash(&shape.site, COVER_SALT, x, 0, z);
    let one_in = |k: u64, n: u64| mix(h ^ k).is_multiple_of(n);
    let wet = |x: i32, z: i32| floor_ground(shape, x, z) <= WATER_TOP;
    if one_in(1, REED_ONE_IN)
        && [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .any(|&(dx, dz)| wet(x + dx, z + dz))
    {
        return Some(Material::Reed);
    }
    let near = GLOWCAP_NEAR;
    if one_in(2, GLOWCAP_ONE_IN)
        && (-near..=near).any(|dx| {
            (-near..=near).any(|dz| dx * dx + dz * dz <= near * near && wet(x + dx, z + dz))
        })
    {
        return Some(Material::Glowcap);
    }
    if one_in(3, FERN_ONE_IN) {
        Some(Material::Fern)
    } else if one_in(4, TALL_GRASS_ONE_IN) {
        Some(Material::TallGrass)
    } else {
        None
    }
}

/// The floor's trees of the shape.
pub fn floor_trees(shape: &Shape) -> &[FloorTree] {
    &shape.lagoon.trees
}

/// What the floor's trees, the cradles and the gardens put in the column `(x, z)`: its runs of
/// cells.
pub(crate) fn garden_hits(shape: &Shape, x: i32, z: i32) -> &[Span] {
    shape
        .garden
        .as_ref()
        .and_then(|p| p.hits(x, z))
        .unwrap_or(&[])
}

/// The garden's cell at `y` of the column, whose bare cell is `bare`: put in the shaft's air
/// and over the Lagoon's plants (a trunk on the grass); the cradles' soil also over the wall's
/// skin, where it holds, and over the curtains, which go on under it; none elsewhere.
pub(crate) fn garden_cell(column: &Column, y: i32, bare: Cell) -> Option<Cell> {
    use Material::*;
    let material = span_at(column.garden, y)?.what?;
    match bare {
        Cell::Air | Cell::Put(TallGrass | Fern | Glowcap | Reed) => Some(Cell::Put(material)),
        Cell::Face(_) | Cell::Put(Falls) if matches!(material, Root | Dirt | Grass) => {
            Some(Cell::Put(material))
        }
        _ => None,
    }
}

/// The floor's trees of `shape`, whose needles, rivers and cradles are planned, their cells
/// planted in `planter`.
pub(crate) fn plan_trees(
    shape: &Shape,
    cradles: &[Cradle],
    planter: &mut Planter,
) -> Vec<FloorTree> {
    let site = &shape.site;
    let cells = REACH / SPACING;
    let mut trees = Vec::new();
    for i in -cells..cells {
        for j in -cells..cells {
            let h = hash(site, TREE_SALT, i, 0, j);
            let kind = TreeKind::drawn(unit(mix(h ^ 1), 0));
            let ((short, tall), (small, big), flat) = kind.sizes();
            let mut trunk = short + (unit(mix(h ^ 2), 0) * (tall - short + 1) as f32) as i32;
            let mut crown = small + unit(mix(h ^ 3), 0) * (big - small);
            if kind == TreeKind::Jungle && mix(h ^ 5).is_multiple_of(EMERGENT_ONE_IN) {
                trunk += EMERGENT;
                crown += EMERGENT_CROWN;
            }
            let x = site.x + i * SPACING + (unit(h, 0) * SPACING as f32) as i32;
            let z = site.z + j * SPACING + (unit(h, 24) * SPACING as f32) as i32;
            let side = if trunk > THIN_MOST { 2 } else { 1 };
            // the middle of the trunk, from the centre column
            let (dx, dz) = offset(site, x, z);
            let (cx, cz) = (dx + side as f32 / 2.0, dz + side as f32 / 2.0);
            let (r, angle) = (cx.hypot(cz), cz.atan2(cx));
            // the lumps of a crown stay within its radius and a block
            let reach = crown + 1.0;
            if r - reach < VOID_RADIUS as f32
                || r >= WALL_MOST
                || r >= wall_radius(shape, TALUS_Y, angle) - FROM_WALL
            {
                continue;
            }
            let columns: Vec<(i32, i32, i32)> = (0..side)
                .flat_map(|a| (0..side).map(move |b| (x + a, z + b)))
                .map(|(x, z)| (x, z, floor_ground(shape, x, z)))
                .collect();
            if columns.iter().any(|&(.., g)| g <= WATER_TOP) {
                continue;
            }
            let lowest = columns.iter().map(|c| c.2).min().expect("a column");
            let base = columns.iter().map(|c| c.2).max().expect("a column") + 1;
            let top = base + trunk - 1;
            let highest = top + (crown * flat).ceil() as i32 + 2;
            let (wx, wz) = (site.x as f32 + cx, site.z as f32 + cz);
            let near_needle = shape.needles.plans.iter().any(|p| {
                (lowest + 1..=top.min(p.top())).any(|y| {
                    let (ax, az) = p.axis(y);
                    (wx - ax).hypot(wz - az) < p.most(y) + FROM_NEEDLE + side as f32 / 2.0
                }) || near_terrace(p, (wx, wz), (lowest + 1, highest), reach + 2.0)
            });
            let near_curtain = shape.rivers.plans.iter().any(|p| {
                let (curtain, a) = (p.river.curtain, p.river.angle);
                (cx - curtain * a.cos()).hypot(cz - curtain * a.sin())
                    < reach + p.half + SPILL + 3.0
            });
            let near_cradle = cradles.iter().any(|c| {
                highest >= c.lowest() - 2
                    && (wx - c.x as f32).hypot(wz - c.z as f32) < reach + c.along + 3.0
            });
            let near_basin = crate::basins::near(shape, (wx, wz), (lowest, highest), reach + 2.0);
            // (its crown may meet an aerial root's props, which go on through its leaves)
            let near_root = crate::roots::near_aerial(shape, (wx, wz), side as f32 + 2.0);
            // (and its crown over the Lagoon's floor, not over an eye's water)
            let near_eye = crate::drowned::near_eye(shape, (wx, wz), reach + 1.0);
            let near_trunk = trees.iter().any(|t: &FloorTree| {
                let half = if t.trunk > THIN_MOST { 1.0 } else { 0.5 };
                (t.x as f32 + half - wx).hypot(t.z as f32 + half - wz) < TRUNKS_APART
            });
            if near_needle
                || near_curtain
                || near_cradle
                || near_basin
                || near_root
                || near_trunk
                || near_eye
            {
                continue;
            }
            let tree = FloorTree {
                kind,
                x,
                z,
                base,
                trunk,
                crown,
            };
            let under = |x: i32, z: i32, _| floor_ground(shape, x, z).max(WATER_TOP);
            plant(shape, &tree, &columns, mix(h ^ 4), &under, planter);
            trees.push(tree);
        }
    }
    trees
}

/// Plants the cells of `tree`, its trunk's columns and their ground being `columns`, its lumps
/// drawn from `h`: its trunk from the ground of each column, its crown of lumps around its top,
/// ragged at their rims, and the lianas under it, a block over `under(x, z, y)`, the highest
/// cell taken under `y` of the column `(x, z)`.
pub(crate) fn plant(
    shape: &Shape,
    tree: &FloorTree,
    columns: &[(i32, i32, i32)],
    h: u64,
    under: &dyn Fn(i32, i32, i32) -> i32,
    planter: &mut Planter,
) {
    let site = &shape.site;
    let (kind, crown) = (tree.kind, tree.crown);
    let flat = kind.sizes().2;
    let top = tree.base + tree.trunk - 1;
    for &(x, z, g) in columns {
        for y in g + 1..=top {
            planter.put(x, y, z, LOG, kind.log());
        }
    }
    let side = if columns.len() == 4 { 2.0 } else { 1.0 };
    let (fx, fz, fy) = (
        tree.x as f32 + side / 2.0,
        tree.z as f32 + side / 2.0,
        top as f32 + 0.5,
    );
    // the lumps: the first on the trunk's top, the others around it, each `(x, y, z, radius,
    // half height)`
    let count = LUMPS.0 + h % (LUMPS.1 - LUMPS.0 + 1);
    let foliage = kind.leaves(mix(h ^ 0x01E5));
    let lumps: Vec<(f32, f32, f32, f32, f32)> = (0..count)
        .map(|l| {
            let k = mix(h ^ (0x100 + l));
            let (out, around, radius) = if l == 0 {
                (0.0, 0.0, FIRST_LUMP * crown)
            } else {
                let (least, most) = LUMP_RADIUS;
                (
                    LUMP_OUT * crown * unit(k, 0).sqrt(),
                    TAU * unit(k, 24),
                    crown * (least + (most - least) * unit(mix(k), 0)),
                )
            };
            let high = (radius * flat).max(1.5);
            let ly = fy
                + crown * flat * (unit(mix(k), 24) * 0.4 - 0.1 - DOME * out / (LUMP_OUT * crown));
            (
                fx + out * around.cos(),
                ly,
                fz + out * around.sin(),
                radius,
                high,
            )
        })
        .collect();
    // their cells in a box around them, then the runs of each column of it
    let (mut x0, mut x1, mut y0, mut y1, mut z0, mut z1) =
        (i32::MAX, i32::MIN, i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for &(lx, ly, lz, radius, high) in &lumps {
        x0 = x0.min((lx - radius).floor() as i32);
        x1 = x1.max((lx + radius).ceil() as i32);
        y0 = y0.min((ly - high).floor() as i32);
        y1 = y1.max((ly + high).ceil() as i32);
        z0 = z0.min((lz - radius).floor() as i32);
        z1 = z1.max((lz + radius).ceil() as i32);
    }
    let (wide, deep, tall) = (
        (x1 - x0 + 1) as usize,
        (z1 - z0 + 1) as usize,
        (y1 - y0 + 1) as usize,
    );
    let mut leaves = vec![false; wide * deep * tall];
    let at = |x: i32, y: i32, z: i32| {
        ((x - x0) as usize * deep + (z - z0) as usize) * tall + (y - y0) as usize
    };
    for &(lx, ly, lz, radius, high) in &lumps {
        for x in (lx - radius).floor() as i32..=(lx + radius).ceil() as i32 {
            let ex = x as f32 + 0.5 - lx;
            for z in (lz - radius).floor() as i32..=(lz + radius).ceil() as i32 {
                let ez = z as f32 + 0.5 - lz;
                let across = (ex * ex + ez * ez) / (radius * radius);
                if across > 1.0 {
                    continue;
                }
                for y in (ly - high).floor() as i32..=(ly + high).ceil() as i32 {
                    let ey = y as f32 + 0.5 - ly;
                    let e = across + (ey / high).powi(2);
                    let cell = at(x, y, z);
                    if leaves[cell]
                        || e > 1.0
                        || e > RIM && hash(site, LEAF_SALT, x, y, z).is_multiple_of(RAGGED_ONE_IN)
                    {
                        continue;
                    }
                    leaves[cell] = true;
                }
            }
        }
    }
    let mut lowest: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    for x in x0..=x1 {
        for z in z0..=z1 {
            let mut run: Option<(i32, i32)> = None;
            for y in y0..=y1 + 1 {
                let leaf = y <= y1 && leaves[at(x, y, z)];
                match (&mut run, leaf) {
                    (Some(r), true) => r.1 = y,
                    (None, true) => run = Some((y, y)),
                    (Some(r), false) => {
                        planter.put_run(x, z, *r, LEAF, foliage);
                        lowest.entry((x, z)).or_insert(r.0);
                        run = None;
                    }
                    (None, false) => {}
                }
            }
        }
    }
    // the lianas, from the lowest leaf of some columns, in the shaft's air
    for (&(x, z), &low) in &lowest {
        let l = hash(site, LIANA_SALT, x, 0, z);
        if !l.is_multiple_of(LIANA_ONE_IN) || columns.iter().any(|c| (c.0, c.1) == (x, z)) {
            continue;
        }
        let long = (LIANA.0 + (l >> 8) % (LIANA.1 - LIANA.0 + 1)) as i32;
        let under = under(x, z, low);
        let (r, angle) = centre_polar(site, x, z);
        let wall = WallAngle::new(shape, angle);
        if r >= wall.radius(shape, low) {
            continue;
        }
        for y in (low - long..low).rev() {
            // (off the wall's rough skin by a margin)
            if y <= under + 1 || r >= wall.radius(shape, y) - LIANA_OFF_WALL {
                break;
            }
            planter.put(x, y, z, HANGER, Material::Liana);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::needles::tests::of_a_needle;
    use crate::*;
    use {Cell::*, Material::*};

    /// Whether water beside the cell, or over it, would flow into it: air, or what holds no
    /// water (plants, leaves, lianas, cascade).
    fn open(cell: Cell) -> bool {
        match cell {
            Air => true,
            Put(m) | Face(m) | Fill(m) => matches!(
                m,
                Falls
                    | Liana
                    | HangingRoots
                    | Leaves
                    | OakLeaves
                    | JungleLeaves
                    | Blossom
                    | LeaningLeaves
                    | TallGrass
                    | Fern
                    | Glowcap
                    | Reed
                    | Plume
                    | Chain
                    | CliffBeard
                    | LanternFruit
                    | WyvernEgg
            ),
            Keep | Dam | Pruned => false,
        }
    }

    /// The cells from `lo` to `hi` of every column within `scan` of the centre along x and z,
    /// indexed `[(x + scan) * side + z + scan][y - lo]`, worked out on 16 threads.
    fn scanned(
        shape: &Shape,
        ground: fn(i32, i32) -> i32,
        scan: i32,
        (lo, hi): (i32, i32),
    ) -> Vec<Vec<Cell>> {
        let xs: Vec<i32> = (-scan..=scan).collect();
        std::thread::scope(|scope| {
            let workers: Vec<_> = xs
                .chunks(xs.len().div_ceil(16))
                .map(|xs| {
                    scope.spawn(move || {
                        let mut out = Vec::new();
                        for &x in xs {
                            for z in -scan..=scan {
                                let c = column(shape, x, z, ground(x, z));
                                out.push((lo..=hi).map(|y| c.cell(y)).collect());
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
        })
    }

    #[test]
    fn a_column_s_floor_is_the_plan_s() {
        let shape = tested();
        for x in (-280..=280).step_by(7) {
            for z in (-280..=280).step_by(7) {
                let c = column(shape, x, z, TEST_GROUND);
                assert_eq!(c.floor().ground, floor_ground(shape, x, z), "({x}, {z})");
            }
        }
    }

    #[test]
    fn the_water_touches_the_air_only_through_its_top() {
        // over the whole floor of both shapes: each water cell's four neighbours and the cell
        // under it are water or hold it, and its top is the water's
        const SCAN: i32 = 280;
        let side = (2 * SCAN + 1) as usize;
        type Grounded = (Shape, fn(i32, i32) -> i32);
        let shapes: [Grounded; 2] = [
            (test_shape(), |_, _| TEST_GROUND),
            (sloped_shape(), sloped_ground),
        ];
        for (n, (shape, ground)) in shapes.iter().enumerate() {
            let cells = scanned(shape, *ground, SCAN, (FLOOR_Y, WATER_TOP + 1));
            let at = |x: i32, y: i32, z: i32| -> Cell {
                if x.abs() > SCAN || z.abs() > SCAN || y < FLOOR_Y {
                    return Keep;
                }
                cells[(x + SCAN) as usize * side + (z + SCAN) as usize][(y - FLOOR_Y) as usize]
            };
            let (mut water, mut top) = (0, 0);
            for x in -SCAN..=SCAN {
                for z in -SCAN..=SCAN {
                    for y in FLOOR_Y..=WATER_TOP + 1 {
                        if at(x, y, z) != Put(Water) {
                            continue;
                        }
                        assert!(y <= WATER_TOP, "shape {n}: water at ({x}, {y}, {z})");
                        water += 1;
                        top += usize::from(y == WATER_TOP);
                        for (dx, dy, dz) in
                            [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)]
                        {
                            let next = at(x + dx, y + dy, z + dz);
                            assert!(
                                next == Put(Water) || !open(next),
                                "shape {n}: the water at ({x}, {y}, {z}) is open to {next:?} at \
                                 ({}, {}, {})",
                                x + dx,
                                y + dy,
                                z + dz
                            );
                        }
                    }
                }
            }
            println!("shape {n}: {water} cells of water, {top} at its top");
            assert!(
                water >= 100_000 && top >= 40_000,
                "shape {n}: {water}, {top}"
            );
        }
    }

    #[test]
    fn the_plunge_pool_is_open_from_the_veil_and_four_deep() {
        // within 36 of the centre, out of the needles' feet: the air from the Veil's bottom to
        // over the water, 4 of water, grass under it
        for shape in site_shapes() {
            let site = shape.site;
            let (mut open, mut feet) = (0, 0);
            for x in -36..=36 {
                for z in -36..=36 {
                    let c = column(shape, x, z, TEST_GROUND);
                    // (its eye, down into the caves, is theirs)
                    if c.r >= 36.0 || drowned::near_eye(shape, (x as f32, z as f32), 1.0) {
                        continue;
                    }
                    let air = (WATER_TOP + 1..VEIL_BOTTOM).all(|y| c.cell(y) == Air);
                    if !air {
                        let y = (WATER_TOP + 1..VEIL_BOTTOM)
                            .find(|&y| c.cell(y) != Air)
                            .expect("a cell");
                        assert!(of_a_needle(&c, y), "{site:?}: ({x}, {y}, {z})");
                        continue;
                    }
                    // a needle's foot may stand in the water
                    open += 1;
                    let water = (WATER_TOP - 3..=WATER_TOP)
                        .rev()
                        .take_while(|&y| c.cell(y) == Put(Water))
                        .count();
                    let under = c.cell(WATER_TOP - water as i32);
                    if water < 4 {
                        assert!(
                            of_a_needle(&c, WATER_TOP - water as i32),
                            "{site:?}: ({x}, {z}): {under:?}"
                        );
                        feet += 1;
                        continue;
                    }
                    assert!(
                        matches!(under, Put(Grass | Moss)),
                        "{site:?}: ({x}, {z}): {under:?}"
                    );
                }
            }
            println!("{site:?}: {open} columns of the plunge pool open from the Veil, {feet} over a needle's foot");
            assert!(
                open >= 200 && feet * 10 < open,
                "{site:?}: {open} open, {feet} feet"
            );
        }
    }

    #[test]
    fn nothing_new_stands_within_the_void_radius() {
        // from the Lagoon's ground up to the Veil, within 90 of the centre: air, a plant on the
        // grass, or a needle's
        let shape = tested();
        for x in (-89..=89).step_by(2) {
            for z in (-89..=89).step_by(2) {
                if x * x + z * z >= VOID_RADIUS * VOID_RADIUS {
                    continue;
                }
                let c = column(shape, x, z, TEST_GROUND);
                assert!(c.garden.is_empty(), "({x}, {z}) holds the garden's cells");
                let floor = c.floor().ground.max(WATER_TOP);
                for y in floor + 1..VEIL_BOTTOM {
                    let here = c.cell(y);
                    let plant = y == c.floor().ground + 1
                        && matches!(here, Put(TallGrass | Fern | Glowcap | Reed));
                    assert!(
                        here == Air || plant || of_a_needle(&c, y),
                        "({x}, {y}, {z}) is {here:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_floor_is_a_forest_lagoon() {
        // the floor's cells where the shaft is open (and no basin stands), on a grid of 2: about
        // a third water; the dry grass grown with plants, reeds beside the water, glowcaps near
        // it
        let shape = tested();
        let (mut wet, mut dry) = (0, 0);
        let mut plants: HashMap<&str, usize> = HashMap::new();
        for x in (-270..=270).step_by(2) {
            for z in (-270..=270).step_by(2) {
                let c = column(shape, x, z, TEST_GROUND);
                let g = c.floor().ground;
                let shaft = c.r < c.radius(g) && c.r < c.radius(g.max(WATER_TOP) + 1);
                let basin = crate::basins::basin_cell(&c, g).is_some();
                if !shaft || c.r < 50.0 || !c.needles.is_empty() || basin {
                    continue;
                }
                if g <= WATER_TOP {
                    wet += 1;
                    assert_eq!(c.cell(WATER_TOP), Put(Water), "({x}, {z})");
                    continue;
                }
                dry += 1;
                assert!(matches!(c.cell(g), Put(Grass | Moss)), "({x}, {g}, {z})");
                let wet_at = |dx: i32, dz: i32| floor_ground(shape, x + dx, z + dz) <= WATER_TOP;
                let name = match c.cell(g + 1) {
                    Put(Reed) => {
                        assert!(
                            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .iter()
                                .any(|&(dx, dz)| wet_at(dx, dz)),
                            "a reed at ({x}, {}, {z}) away from the water",
                            g + 1
                        );
                        "reed"
                    }
                    Put(Glowcap) => {
                        assert!(
                            (-6..=6)
                                .any(|dx| (-6..=6)
                                    .any(|dz| dx * dx + dz * dz <= 36 && wet_at(dx, dz))),
                            "a glowcap at ({x}, {}, {z}) away from the water",
                            g + 1
                        );
                        "glowcap"
                    }
                    Put(Fern) => "fern",
                    Put(TallGrass) => "tall grass",
                    _ => continue,
                };
                *plants.entry(name).or_default() += 1;
            }
        }
        let share = wet as f32 / (wet + dry) as f32;
        println!("water on {share:.2} of the floor, plants {plants:?}");
        assert!((0.2..=0.5).contains(&share), "{share}");
        for (name, least) in [
            ("reed", 60),
            ("glowcap", 5),
            ("fern", 800),
            ("tall grass", 1200),
        ] {
            assert!(
                plants.get(name).copied().unwrap_or(0) >= least,
                "{plants:?}"
            );
        }
    }

    #[test]
    fn trees_stand_on_the_dry_floor_clear_of_the_needles() {
        for shape in site_shapes() {
            let site = shape.site;
            let trees = floor_trees(shape);
            let count = |k: TreeKind| trees.iter().filter(|t| t.kind == k).count();
            println!(
                "{site:?}: {} trees, {} jungle, {} broad oaks, {} flowering",
                trees.len(),
                count(TreeKind::Jungle),
                count(TreeKind::BroadOak),
                count(TreeKind::Flowering)
            );
            // a canopy (fewer where the basins' stairs take the floor under the wall)
            assert!(
                (150..=600).contains(&trees.len()),
                "{site:?}: {}",
                trees.len()
            );
            assert!(Shape::for_life(site, &|_, _| TEST_GROUND)
                .lagoon
                .trees
                .is_empty());
            for t in trees {
                let what = format!("{site:?}: {t:?}");
                let side = if t.trunk > 16 { 2 } else { 1 };
                for (x, z) in (0..side).flat_map(|a| (0..side).map(move |b| (t.x + a, t.z + b))) {
                    let c = column(shape, x, z, TEST_GROUND);
                    let g = c.floor().ground;
                    assert!(g > WATER_TOP && g < t.base, "{what}");
                    assert!(matches!(c.cell(g), Put(Grass | Moss)), "{what}");
                    for y in g + 1..t.base + t.trunk {
                        assert_eq!(c.cell(y), Put(t.kind.log()), "{what}: ({x}, {y}, {z})");
                    }
                }
                // its crown over the shaft's air: leaves over the trunk's top, its own or those
                // of a crown it meets
                let c = column(shape, t.x, t.z, TEST_GROUND);
                assert!(
                    matches!(
                        c.cell(t.base + t.trunk),
                        Put(JungleLeaves | OakLeaves | Leaves | Blossom)
                    ),
                    "{what}"
                );
                // its trunk 6 from every needle's skin
                for p in &shape.needles.plans {
                    for y in (t.base..t.base + t.trunk).filter(|&y| y <= p.top()) {
                        let (ax, az) = p.axis(y);
                        let half = side as f32 / 2.0;
                        let d = (t.x as f32 + half - ax).hypot(t.z as f32 + half - az);
                        assert!(d >= p.most(y) + 6.0 + half, "{what}: {d} from a needle");
                    }
                }
            }
        }
    }
}
