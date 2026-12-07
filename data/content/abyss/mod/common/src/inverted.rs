//! The Forêt renversée, under la Dalle (y <= `SLAB_TOP`): la Dalle's underside, the forest
//! hanging from it under a gravity that pulls up, its rock pillars and the cavern's walls, down
//! past la Ligne de partage (`DIVIDE_Y`) to the great lake (`LAKE_TOP`).

use crate::{Cell, Column, Shape};

/// The plan of the module, drawn once for the shape (`Shape::inverted`).
#[derive(Debug, Default)]
pub(crate) struct InvertedPlan;

/// Draws the plan from the shape planned so far (`Shape::planned`).
pub(crate) fn plan(_shape: &Shape) -> InvertedPlan {
    InvertedPlan
}

/// What the forest puts in a column, worked out once (`Column::inverted`).
#[derive(Debug, Default)]
pub(crate) struct InvertedColumn;

/// The cell of the forest's cavern at `y` (`DEEP_FLOOR_Y` <= y <= `SLAB_TOP`), if it puts one.
pub(crate) fn inverted_cell(_column: &Column, _y: i32) -> Option<Cell> {
    None
}
