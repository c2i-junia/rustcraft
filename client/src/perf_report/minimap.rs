//! Work done by the minimap on the main schedule, with the input size for each phase.

use bevy::prelude::*;
use serde::Serialize;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub(crate) struct MinimapWork {
    pub frames: u32,
    pub loads: u32,
    pub unloads: u32,
    pub block_changes: u32,
    pub cells_rescanned: u32,
    pub columns_scanned: u32,
    /// Largest dirty set presented to the selector.
    pub dirty_before: u32,
    /// Largest dirty set left after scanning.
    pub dirty_after: u32,
    pub chunk_events_ms: f32,
    pub block_changes_ms: f32,
    pub select_columns_ms: f32,
    pub scan_columns_ms: f32,
}

impl MinimapWork {
    pub fn add(&mut self, work: Self) {
        self.frames += work.frames;
        self.loads += work.loads;
        self.unloads += work.unloads;
        self.block_changes += work.block_changes;
        self.cells_rescanned += work.cells_rescanned;
        self.columns_scanned += work.columns_scanned;
        self.dirty_before = self.dirty_before.max(work.dirty_before);
        self.dirty_after = self.dirty_after.max(work.dirty_after);
        self.chunk_events_ms += work.chunk_events_ms;
        self.block_changes_ms += work.block_changes_ms;
        self.select_columns_ms += work.select_columns_ms;
        self.scan_columns_ms += work.scan_columns_ms;
    }
}
