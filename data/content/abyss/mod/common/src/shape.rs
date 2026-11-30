//! The shape of the abyss in one world: every plan drawn from its site, worked out once.

use crate::ledges::Plan;
use crate::wall::WallPlan;
use crate::Site;

/// The abyss of a world: its site and the plans of its wall, ledges, bridges and galleries.
pub struct Shape {
    pub site: Site,
    pub(crate) wall: WallPlan,
    pub(crate) plan: Plan,
}

impl Shape {
    /// The shape around `site`, over the engine's ground `ground(x, z)` (the height of the top
    /// block of a column).
    pub fn new(site: Site, _ground: &dyn Fn(i32, i32) -> i32) -> Shape {
        let mut shape = Shape {
            site,
            wall: WallPlan::new(&site),
            plan: Plan::default(),
        };
        // the ledges stand on the wall
        shape.plan = Plan::new(&shape);
        shape
    }
}
