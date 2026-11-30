//! The trees of the needles' tops: small oaks on their grass, and a giant jungle tree on two.
//! A tree reaches over the columns around its trunk: a column finds the few whose cells may be
//! in it (`small_trees`), so that each cell stays a pure function of the shape and `(x, y, z)`.

use crate::needles::{cap, hash, Cap, NeedlePlan, Needles, CAP_DEPTH, LEAF_SALT, SMALL_TREE_SALT};
use crate::{Material, Shape};

/// A small tree on one grass cell of a needle's top in `SMALL_ONE_IN`: a trunk of 3 to 5 oak
/// logs, under leaves of radius 2 or 3.
const SMALL_ONE_IN: u64 = 40;
const SMALL_TRUNK: (i32, i32) = (3, 5);
const SMALL_LEAVES: (i32, i32) = (2, 3);
/// How flat a giant's crown is: its height over its width.
const CROWN_FLAT: f32 = 0.55;
/// The least a giant stands from the axis, when its drawn offset leaves its trunk off the top.
const GIANT_NEAREST: f32 = 2.0;

/// A giant tree: the centre column of its 3 by 3 trunk of jungle logs, the y of its trunk's
/// first log on the centre column, its trunk's height, and the radius of its crown of jungle
/// leaves, an ellipsoid over the trunk.
pub(crate) struct Giant {
    pub(crate) x: i32,
    pub(crate) z: i32,
    pub(crate) base: i32,
    pub(crate) height: i32,
    pub(crate) crown: f32,
}

/// A small tree: its trunk's column, the y of its first log, its trunk's height and its leaves'
/// radius.
pub(crate) struct SmallTree {
    x: i32,
    z: i32,
    base: i32,
    trunk: i32,
    leaves: i32,
}

/// A number in `[0, 1)` from a hash.
fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Places the giant of `plan` on its top: toward `away` from its axis, `offset` out, or nearer
/// until each column of its trunk has a cap of grass (the pool keeps clear of the trunk);
/// whether it found one.
pub(crate) fn place_giant(
    needles: &Needles,
    shape: &Shape,
    plan: &mut NeedlePlan,
    (away, offset, height, crown): (f32, f32, i32, f32),
) -> bool {
    let (ax, az) = plan.axis(plan.top());
    let mut off = offset;
    while off >= GIANT_NEAREST {
        let (x, z) = (
            (ax + off * away.cos()).round() as i32,
            (az + off * away.sin()).round() as i32,
        );
        plan.giant = Some(Giant {
            x,
            z,
            base: 0,
            height,
            crown,
        });
        let caps: Vec<Option<Cap>> = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dz| (x + dx, z + dz)))
            .map(|(x, z)| cap(needles, shape, plan, x, z))
            .collect();
        if caps.iter().all(|c| c.is_some_and(|c| !c.wet)) {
            let base = caps[4].expect("the centre's cap").surface + 1;
            let giant = plan.giant.as_mut().expect("the giant");
            giant.base = base;
            let reach = (x as f32 - ax).hypot(z as f32 - az) + crown + 2.0;
            plan.reach = plan.reach.max(reach);
            return true;
        }
        off -= 0.5;
    }
    plan.giant = None;
    false
}

impl Giant {
    /// The giant's cell at `(x, y, z)`, in the air: a log of its trunk, from the cap of its
    /// column (`own`) up, or a leaf of its crown.
    pub(crate) fn cell(
        &self,
        shape: &Shape,
        x: i32,
        y: i32,
        z: i32,
        own: impl FnOnce() -> Option<Cap>,
    ) -> Option<Material> {
        let wide = self.crown.ceil() as i32 + 1;
        let crown_y = self.base + self.height;
        let tall = (CROWN_FLAT * self.crown).ceil() as i32 + 1;
        let (dx, dy, dz) = (x - self.x, y - crown_y, z - self.z);
        if dx.abs() > wide || dz.abs() > wide || y < self.base - CAP_DEPTH || dy > tall {
            return None;
        }
        if dx.abs() <= 1 && dz.abs() <= 1 && y < crown_y {
            let surface = own().map_or(self.base - 1, |c| c.surface);
            return (y > surface).then_some(Material::JungleLog);
        }
        let across = (dx * dx + dz * dz) as f32 / (self.crown * self.crown);
        let up = (dy as f32 / (CROWN_FLAT * self.crown)).powi(2);
        let jitter = 0.25 * unit(hash(&shape.site, LEAF_SALT, x, y, z)) - 0.1;
        (across + up < 1.0 + jitter).then_some(Material::JungleLeaves)
    }
}

/// How far from the axis of the top the small trees of a needle reach.
pub(crate) fn small_reach(plan: &NeedlePlan) -> f32 {
    plan.most(plan.top() - CAP_DEPTH) + SMALL_LEAVES.1 as f32 + 1.0
}

/// Whether the cell may be of a small tree of the needle: over its cap, near its top.
pub(crate) fn near_top(plan: &NeedlePlan, x: i32, y: i32, z: i32) -> bool {
    let top = plan.top();
    let (ax, az) = plan.axis(top);
    (top - CAP_DEPTH + 1..=top + SMALL_TRUNK.1 + SMALL_LEAVES.1 + 1).contains(&y)
        && (x as f32 - ax).hypot(z as f32 - az) <= small_reach(plan)
}

/// The small trees of the needle whose cells may be in the column `(x, z)`: those whose trunk
/// stands on the grass of a cap within 3 columns, by a hash of their column.
pub(crate) fn small_trees(
    needles: &Needles,
    shape: &Shape,
    plan: &NeedlePlan,
    x: i32,
    z: i32,
) -> Vec<SmallTree> {
    let most = SMALL_LEAVES.1;
    let mut trees = Vec::new();
    for tx in x - most..=x + most {
        for tz in z - most..=z + most {
            let h = hash(&shape.site, SMALL_TREE_SALT, tx, 0, tz);
            if !h.is_multiple_of(SMALL_ONE_IN) {
                continue;
            }
            let leaves = SMALL_LEAVES.0 + ((h >> 16) % 2) as i32;
            let across = (tx - x).pow(2) + (tz - z).pow(2);
            if across > leaves * leaves + 1 {
                continue;
            }
            if let Some(c) = cap(needles, shape, plan, tx, tz).filter(|c| !c.wet) {
                let span = (SMALL_TRUNK.1 - SMALL_TRUNK.0 + 1) as u64;
                trees.push(SmallTree {
                    x: tx,
                    z: tz,
                    base: c.surface + 1,
                    trunk: SMALL_TRUNK.0 + ((h >> 8) % span) as i32,
                    leaves,
                });
            }
        }
    }
    trees
}

/// The small trees' cell at `(x, y, z)`, in the air: a log, else a leaf.
pub(crate) fn small_cell(trees: &[SmallTree], x: i32, y: i32, z: i32) -> Option<Material> {
    if trees
        .iter()
        .any(|t| (t.x, t.z) == (x, z) && (t.base..t.base + t.trunk).contains(&y))
    {
        return Some(Material::OakLog);
    }
    trees
        .iter()
        .any(|t| {
            let crown = t.base + t.trunk - 1;
            let d = (x - t.x).pow(2) + (z - t.z).pow(2) + (y - crown).pow(2);
            y >= crown - 1 && d <= t.leaves * t.leaves + 1
        })
        .then_some(Material::OakLeaves)
}
