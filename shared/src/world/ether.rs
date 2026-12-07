//! What the ether runes leave in the world (`players::ether`): the rising columns, the
//! temporary thermals the Rune of the Rising Column raises at a caster's feet, and the slabs of
//! light the Rune of the Ether Bridge lays under its caster's feet.
//!
//! Both are short-lived and counted down in simulated ms: by the server's ticks, and by a
//! client's frames between the server's word.
//!
//! - The **columns** live in `ChunkMap::ether_columns`. The server raises one when an input of
//!   its caster casts the rune (`MovementOutcome::raised`), tells every client all of them when
//!   they change (`ServerToClientMessage::EtherColumns`), and lets each go after `COLUMN_MS`. A
//!   client raises the one its own player casts at once, the same, so that its prediction of
//!   the next inputs lifts it as the server does.
//! - The **slabs** are blocks (`BlockId::EtherSlab`), laid before each input of a caster whose
//!   bridge is open (`players::ether::lay_bridge`), on the server and in the client's
//!   prediction alike, so that the caster never waits for the server to stand on one. The map
//!   keeps the cells it laid (`ChunkMap::ether_slabs`) and takes each away `BRIDGE_SLAB_MS`
//!   after it was last laid or stood on (`fade_ether_slabs`). The server's are sent as any
//!   other block; a client takes away its own as the server does, so that one the server did
//!   not lay never stays. No save keeps one (`server::world::save`).

use bevy::math::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::messages::PlayerId;
use crate::players::constants::{COLUMN_FADE, COLUMN_RADIUS};
use crate::world::{BlockId, ChunkMap};

/// A rising column: a thermal `COLUMN_RADIUS` wide and `COLUMN_HEIGHT` high over `base`, the
/// feet of its caster when it cast it, for `left_ms` more.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct EtherColumn {
    pub base: Vec3,
    pub left_ms: u32,
    /// How high it carries, in blocks over its base: `COLUMN_HEIGHT` for a rune's, less or more
    /// for a wizard's updraft (`players::spells`).
    pub height: f32,
    /// The player who cast it, and the time of the input that did (`PlayerFrameInput::time_ms`):
    /// the caster's inputs before it, which its client replays, are not lifted by it.
    pub caster: PlayerId,
    pub cast_ms: u64,
}

impl EtherColumn {
    /// How strongly the column lifts a body whose feet are at `feet`, centred above them: 1
    /// inside, fading over the top `COLUMN_FADE` blocks, 0 outside.
    pub fn strength_at(&self, feet: Vec3) -> f32 {
        let across = (feet.x - self.base.x).powi(2) + (feet.z - self.base.z).powi(2);
        let up = feet.y - self.base.y;
        if self.left_ms == 0 || across > COLUMN_RADIUS * COLUMN_RADIUS || up < -0.5 {
            return 0.0;
        }
        ((self.height - up) / COLUMN_FADE).clamp(0.0, 1.0)
    }
}

/// The rising columns of the world, in the order they were raised.
#[derive(Debug, Clone, Default)]
pub struct EtherColumns {
    columns: Vec<EtherColumn>,
    changed: bool,
}

impl EtherColumns {
    pub fn iter(&self) -> impl Iterator<Item = &EtherColumn> {
        self.columns.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    pub fn raise(&mut self, column: EtherColumn) {
        self.columns.push(column);
        self.changed = true;
    }

    /// Counts the columns down by `delta_ms`, and lets those run out go.
    pub fn fade(&mut self, delta_ms: u32) {
        for column in &mut self.columns {
            column.left_ms = column.left_ms.saturating_sub(delta_ms);
        }
        let before = self.columns.len();
        self.columns.retain(|column| column.left_ms > 0);
        self.changed |= self.columns.len() != before;
    }

    /// The columns become `columns`, the server's.
    pub fn replace(&mut self, columns: Vec<EtherColumn>) {
        self.columns = columns;
    }

    /// Whether a column was raised or ran out since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The strongest lift of the columns on a body whose feet are at `feet`, for the input of
    /// `player` at `time_ms`: a column it cast in a later input does not lift it yet.
    pub fn strength_at(&self, feet: Vec3, player: PlayerId, time_ms: u64) -> f32 {
        self.columns
            .iter()
            .filter(|column| column.caster != player || column.cast_ms < time_ms)
            .map(|column| column.strength_at(feet))
            .fold(0.0, f32::max)
    }
}

/// A slab of an ether bridge: its cell, and how long it has left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EtherSlab {
    pub cell: IVec3,
    pub left_ms: u32,
}

impl ChunkMap {
    /// Lays an ether slab at `cell` for `left_ms`, if the cell is empty and loaded, or gives an
    /// ether slab already there `left_ms` again. Returns whether a slab was laid.
    pub fn lay_ether_slab(&mut self, cell: IVec3, left_ms: u32) -> bool {
        let chunk = crate::world::global_block_to_chunk_pos(&cell);
        if !self.is_chunk_loaded(chunk) {
            return false;
        }
        let laid = match self.get_block(cell).map(|block| block.id) {
            None => {
                self.set_block(
                    cell,
                    crate::world::BlockData::new(
                        BlockId::EtherSlab,
                        crate::world::BlockDirection::Front,
                    ),
                );
                true
            }
            Some(BlockId::EtherSlab) => false,
            Some(_) => return false,
        };
        match self.ether_slabs.iter_mut().find(|slab| slab.cell == cell) {
            Some(slab) => slab.left_ms = slab.left_ms.max(left_ms),
            None => self.ether_slabs.push(EtherSlab { cell, left_ms }),
        }
        laid
    }

    /// The ether slabs this map laid, which it will take away.
    pub fn ether_slabs(&self) -> &[EtherSlab] {
        &self.ether_slabs
    }

    /// Counts the slabs this map laid down by `delta_ms`, and takes away those run out, and
    /// returns their cells. A slab gone already, or replaced, is forgotten.
    pub fn fade_ether_slabs(&mut self, delta_ms: u32) -> Vec<IVec3> {
        if self.ether_slabs.is_empty() {
            return Vec::new();
        }
        let mut gone = Vec::new();
        let mut slabs = std::mem::take(&mut self.ether_slabs);
        slabs.retain_mut(|slab| {
            slab.left_ms = slab.left_ms.saturating_sub(delta_ms);
            let there = self.get_block(slab.cell).map(|block| block.id) == Some(BlockId::EtherSlab);
            if there && slab.left_ms == 0 {
                self.remove_block(slab.cell);
                gone.push(slab.cell);
            }
            there && slab.left_ms > 0
        });
        self.ether_slabs = slabs;
        gone
    }

    pub fn ether_columns(&self) -> &EtherColumns {
        &self.ether_columns
    }

    pub fn ether_columns_mut(&mut self) -> &mut EtherColumns {
        &mut self.ether_columns
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::constants::COLUMN_HEIGHT;

    fn column(base: Vec3) -> EtherColumn {
        EtherColumn {
            base,
            left_ms: 1000,
            height: COLUMN_HEIGHT,
            caster: 1,
            cast_ms: 500,
        }
    }

    #[test]
    fn a_column_lifts_within_its_radius_and_fades_at_its_top() {
        let column = column(Vec3::new(0.5, 64.0, 0.5));
        assert_eq!(column.strength_at(Vec3::new(0.5, 64.0, 0.5)), 1.0);
        assert_eq!(column.strength_at(Vec3::new(2.4, 70.0, 0.5)), 1.0);
        assert_eq!(column.strength_at(Vec3::new(2.6, 70.0, 0.5)), 0.0);
        // A little under the base, a body standing on a slab still rides it
        assert_eq!(column.strength_at(Vec3::new(0.5, 63.6, 0.5)), 1.0);
        assert_eq!(column.strength_at(Vec3::new(0.5, 63.0, 0.5)), 0.0);
        let top = 64.0 + COLUMN_HEIGHT;
        assert_eq!(
            column.strength_at(Vec3::new(0.5, top - COLUMN_FADE, 0.5)),
            1.0
        );
        assert_eq!(
            column.strength_at(Vec3::new(0.5, top - COLUMN_FADE / 2.0, 0.5)),
            0.5
        );
        assert_eq!(column.strength_at(Vec3::new(0.5, top + 0.1, 0.5)), 0.0);
    }

    #[test]
    fn columns_run_out_and_the_caster_is_not_lifted_by_a_later_one() {
        let mut columns = EtherColumns::default();
        columns.raise(column(Vec3::new(0.5, 64.0, 0.5)));
        assert!(columns.take_changed());
        let feet = Vec3::new(0.5, 65.0, 0.5);
        assert_eq!(columns.strength_at(feet, 2, 0), 1.0);
        assert_eq!(columns.strength_at(feet, 1, 500), 0.0);
        assert_eq!(columns.strength_at(feet, 1, 516), 1.0);
        columns.fade(999);
        assert!(!columns.take_changed());
        columns.fade(1);
        assert!(columns.take_changed() && columns.is_empty());
    }

    #[test]
    fn slabs_are_laid_in_empty_cells_only_and_taken_away_when_they_run_out() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        let stone = IVec3::new(1, 0, 0);
        world.fill_box(stone, stone, BlockId::Stone);
        assert!(world.lay_ether_slab(IVec3::ZERO, 3000));
        assert!(!world.lay_ether_slab(stone, 3000));
        // Unloaded: nothing
        assert!(!world.lay_ether_slab(IVec3::new(100, 0, 0), 3000));
        assert_eq!(world.ether_slabs().len(), 1);
        assert!(world.fade_ether_slabs(2000).is_empty());
        // Laid again, it lasts anew
        assert!(!world.lay_ether_slab(IVec3::ZERO, 3000));
        assert!(world.fade_ether_slabs(2000).is_empty());
        assert_eq!(world.fade_ether_slabs(1000), [IVec3::ZERO]);
        assert_eq!(world.get_block(IVec3::ZERO), None);
        assert!(world.ether_slabs().is_empty());
        // One broken or replaced is forgotten, and what took its place stays
        world.lay_ether_slab(IVec3::ZERO, 100);
        world.fill_box(IVec3::ZERO, IVec3::ZERO, BlockId::Dirt);
        assert!(world.fade_ether_slabs(100).is_empty());
        assert_eq!(
            world.get_block(IVec3::ZERO).map(|b| b.id),
            Some(BlockId::Dirt)
        );
        assert!(world.ether_slabs().is_empty());
    }
}
