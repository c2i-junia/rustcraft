//! The shape of the abyss in one world: every plan drawn from its site, worked out once.

use crate::brackets::Brackets;
use crate::ledges::Plan;
use crate::needles::Needles;
use crate::rivers::Rivers;
use crate::traces::Traces;
use crate::wall::WallPlan;
use crate::Site;

/// The abyss of a world: its site and the plans of its wall, ledges, bridges, galleries,
/// needles and rivers, the traces, and the bracket staircases.
pub struct Shape {
    pub site: Site,
    pub(crate) wall: WallPlan,
    pub(crate) plan: Plan,
    pub(crate) needles: Needles,
    pub(crate) rivers: Rivers,
    pub(crate) traces: Traces,
    pub(crate) brackets: Brackets,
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
            traces: Traces::default(),
            brackets: Brackets::default(),
        };
        // the ledges stand on the wall, and the needles keep clear of both
        shape.plan = Plan::new(&shape);
        shape.needles = Needles::new(&shape);
        // the rivers run out of the bays, at the height of the ground they cross
        shape.rivers = Rivers::new(&shape, ground);
        // the arch to le Doigt, the Vire clear of it and under the rivers, the Bornes on the lip
        shape.traces = Traces::new(&shape, ground);
        // the staircases down the wall, clear of the curtains and the Vire's start
        shape.brackets = Brackets::new(&shape, ground);
        shape
    }
}
