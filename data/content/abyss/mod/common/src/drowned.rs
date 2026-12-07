//! The drowned caves, under the Lagoon down to la Dalle (`SLAB_TOP` < y < `FLOOR_Y`): les Yeux,
//! three blue holes in the Lagoon's floor, open on a network of flooded galleries lit by light
//! crystals, with air bells; the last bell's dry passage leads down to the Salle du Seuil's door
//! (`crate::hall_door`).

use crate::{Cell, Column, Shape};

/// The plan of the module, drawn once for the shape (`Shape::drowned`).
#[derive(Debug, Default)]
pub(crate) struct DrownedPlan;

/// Draws the plan from the shape planned so far (`Shape::planned`).
pub(crate) fn plan(_shape: &Shape) -> DrownedPlan {
    DrownedPlan
}

/// What the caves put in a column, worked out once (`Column::drowned`).
#[derive(Debug, Default)]
pub(crate) struct DrownedColumn;

/// The cell of the drowned caves at `y` (`SLAB_TOP` < y < `FLOOR_Y`), if they put one there.
pub(crate) fn drowned_cell(_column: &Column, _y: i32) -> Option<Cell> {
    None
}
