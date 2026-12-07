//! The Salle du Seuil and la Fenêtre: a dry hall on la Dalle (`SLAB_TOP`) around a hole through
//! it (`crate::window_centre`, `WINDOW_RADIUS`), whose rim the gravity crystals turn a player
//! round, from the hall's floor down the hole's side onto la Dalle's underside; its door, where
//! the drowned caves' dry passage ends (`crate::hall_door`); and the hall's stream, which falls
//! through the window to the lake.

use crate::{Cell, Column, Shape};

/// The plan of the module, drawn once for the shape (`Shape::threshold`).
#[derive(Debug, Default)]
pub(crate) struct ThresholdPlan;

/// Draws the plan from the shape planned so far (`Shape::planned`).
pub(crate) fn plan(_shape: &Shape) -> ThresholdPlan {
    ThresholdPlan
}

/// What the hall and the window put in a column, worked out once (`Column::threshold`).
#[derive(Debug, Default)]
pub(crate) struct ThresholdColumn;

/// The cell of the hall or the window at `y` (any y under `FLOOR_Y`), if they put one there:
/// asked before the caves and the forest.
pub(crate) fn threshold_cell(_column: &Column, _y: i32) -> Option<Cell> {
    None
}
