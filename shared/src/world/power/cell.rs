//! The state of an electrical device that keeps one (`PowerKind::holds_cell`): what a battery
//! holds, the work a machine has done on its job, a drill's layer, a countdown. The chunks hold
//! them by position, as the furnaces (`ChunkMap::power_cell`), and the server saves them per
//! chunk in `<world>/power/`. A cell exists only where its block stands: removing the block or
//! its chunk drops it, and so does replacing it by a block of another kind, not lighting it.

use serde::{Deserialize, Serialize};

/// The state of an electrical device.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerCell {
    /// mJ held: a battery's charge, a Tesla coil's buffer.
    pub energy: u64,
    /// mJ spent on the current job: an item smelting, a block being dug, a fuel burning.
    pub work: u64,
    /// The layer a drill digs, under it.
    pub depth: u16,
    /// A countdown, in world ticks.
    pub timer: u16,
}
