//! The shape of the abyss in one world: every plan drawn from its site, worked out once.

use crate::ledges::Plan;
use crate::needles::Needles;
use crate::rivers::Rivers;
use crate::wall::WallPlan;
use crate::Site;

/// The abyss of a world: its site and the plans of its wall, ledges, bridges, galleries,
/// needles and rivers.
pub struct Shape {
    pub site: Site,
    pub(crate) wall: WallPlan,
    pub(crate) plan: Plan,
    pub(crate) needles: Needles,
    pub(crate) rivers: Rivers,
}

impl Shape {
    /// The shape around `site`, over the engine's ground `ground(x, z)` (the height of the top
    /// block of a column).
    pub fn new(site: Site, ground: &dyn Fn(i32, i32) -> i32) -> Shape {
        let mut shape = Shape {
            site,
            wall: WallPlan::new(&site),
            plan: Plan::default(),
            needles: Needles::default(),
            rivers: Rivers::default(),
        };
        // the ledges stand on the wall, and the needles keep clear of both
        shape.plan = Plan::new(&shape);
        shape.needles = Needles::new(&shape);
        // the rivers run out of the bays, at the height of the ground they cross
        shape.rivers = Rivers::new(&shape, ground);
        shape
    }
}
