//! The trees of the needles' tops: small oaks on their grass, and a giant jungle tree on two,
//! with lantern fruits hanging under its crown.
//! A tree reaches over the columns around its trunk: a column finds the few whose cells may be
//! in it (`small_trees`), so that each cell stays a pure function of the shape and `(x, y, z)`.

use crate::needles::{
    cap, hash, Cap, NeedlePlan, Needles, CAP_DEPTH, LEAF_SALT, POD_SALT, SMALL_TREE_SALT,
};
use crate::nests::clears;
use crate::woods::bare_cell;
use crate::{Cell, Column, Material, Shape};

/// A small tree on one grass cell of a needle's top in `SMALL_ONE_IN`: a trunk of 3 to 5 oak
/// logs, under leaves of radius 2 or 3.
const SMALL_ONE_IN: u64 = 40;
const SMALL_TRUNK: (i32, i32) = (3, 5);
const SMALL_LEAVES: (i32, i32) = (2, 3);
/// How flat a giant's crown is: its height over its width.
const CROWN_FLAT: f32 = 0.55;
/// The least a giant stands from the axis, when its drawn offset leaves its trunk off the top.
const GIANT_NEAREST: f32 = 2.0;
/// A lantern fruit hangs under one column of a giant's crown in `POD_ONE_IN`, its cell and the
/// one under it more than `POD_OVER` over its column's cap (over a nest's ring or a plume).
const POD_ONE_IN: u64 = 9;
const POD_OVER: i32 = 2;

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
        self.leaf(shape, x, y, z).then_some(Material::JungleLeaves)
    }

    /// Whether the cell, out of the trunk, is a leaf of the crown.
    fn leaf(&self, shape: &Shape, x: i32, y: i32, z: i32) -> bool {
        let (dx, dy, dz) = (x - self.x, y - self.base - self.height, z - self.z);
        let across = (dx * dx + dz * dz) as f32 / (self.crown * self.crown);
        let up = (dy as f32 / (CROWN_FLAT * self.crown)).powi(2);
        let jitter = 0.25 * unit(hash(&shape.site, LEAF_SALT, x, y, z)) - 0.1;
        across + up < 1.0 + jitter
    }
}

/// The lantern fruit of the column under the giant's crown, its cap on the needle being `own`:
/// in one column of the crown in `POD_ONE_IN` (by a hash of the column), out of the trunk's, the
/// y of the air cell under its lowest leaf, where that cell and the one under it are the shaft's
/// air, over the nest or the plume its cap may hold.
pub(crate) fn pod(column: &Column, giant: &Giant, own: Option<Cap>) -> Option<i32> {
    let (shape, x, z) = (column.shape, column.x, column.z);
    let (dx, dz) = (x - giant.x, z - giant.z);
    let wide = giant.crown.ceil() as i32 + 1;
    if dx.abs() > wide
        || dz.abs() > wide
        || dx.abs() <= 1 && dz.abs() <= 1
        || !hash(&shape.site, POD_SALT, x, 0, z).is_multiple_of(POD_ONE_IN)
    {
        return None;
    }
    let crown_y = giant.base + giant.height;
    let tall = (CROWN_FLAT * giant.crown).ceil() as i32 + 1;
    let lowest = (crown_y - tall..=crown_y + tall).find(|&y| giant.leaf(shape, x, y, z))?;
    let y = lowest - 1;
    let clear = own.is_none_or(|c| y - 1 > c.surface + POD_OVER);
    let air = |y| bare_cell(column, y) == Cell::Air;
    (clear && air(y) && air(y - 1)).then_some(y)
}

/// The lowest and the highest row the trees on the needle's top may put a cell in: its giant's
/// (`Giant::cell`) and its small trees' (`near_top`).
pub(crate) fn rows(plan: &NeedlePlan) -> (i32, i32) {
    let top = plan.top();
    let small = (
        top - CAP_DEPTH + 1,
        top + SMALL_TRUNK.1 + SMALL_LEAVES.1 + 1,
    );
    plan.giant.as_ref().map_or(small, |giant| {
        let tall = (CROWN_FLAT * giant.crown).ceil() as i32 + 1;
        (
            small.0.min(giant.base - CAP_DEPTH),
            small.1.max(giant.base + giant.height + tall),
        )
    })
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
/// stands on the grass of a cap within 3 columns, by a hash of their column, but near a nest.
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
            if !h.is_multiple_of(SMALL_ONE_IN) || clears(shape, tx, tz) {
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

#[cfg(test)]
mod tests {
    use crate::*;
    use {Cell::*, Material::*};

    #[test]
    fn the_doigt_has_lantern_fruits() {
        // under each giant's crown, a pod hangs under the lowest leaf of a column, over the air
        let shape = tested();
        let giants = needles(shape)
            .iter()
            .filter(|n| matches!(n.tree, NeedleTree::Giant { .. }));
        for n in giants {
            let (cx, cz) = (n.x.round() as i32, n.z.round() as i32);
            let mut pods = 0;
            for x in cx - 20..=cx + 20 {
                for z in cz - 20..=cz + 20 {
                    let c = column(shape, x, z, TEST_GROUND);
                    for y in n.top - 4..=n.top + 30 {
                        if c.cell(y) != Put(LanternFruit) {
                            continue;
                        }
                        let what = format!("({x}, {y}, {z})");
                        assert_eq!(c.cell(y + 1), Put(JungleLeaves), "{what}");
                        assert_eq!(c.cell(y - 1), Air, "{what}");
                        // the lowest leaf of its column
                        assert!(
                            (n.top - 4..y).all(|y| c.cell(y) != Put(JungleLeaves)),
                            "{what}"
                        );
                        pods += 1;
                    }
                }
            }
            let least = if n.top == DOIGT_TOP { 8 } else { 2 };
            assert!(pods >= least, "{n:?}: {pods} pods");
        }
    }
}
