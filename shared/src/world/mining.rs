//! The cracks of the blocks being mined (`docs/rfcs/netcode-v2.md`, §5): an overlay of the
//! chunks (`ChunkMap::cracks`), never a part of their blocks. A hit changes no block, so it
//! sends no block update, meshes nothing but at a new stage, and no update of the server that
//! comes late puts a crack back on a block the client sees broken: a crack is only ever laid
//! on a block that stands (`ChunkMap::set_crack`), and goes with it.
//!
//! The server sends the changes of its cracks on their own (`ServerToClientMessage::BlockCracks`),
//! each tagged with its miner, and mends those left alone (`server::world::cracks`). A client
//! predicts the cracks of its own player and takes the server's for the others'
//! (`client::world::prediction`). Not saved.

use bevy::math::IVec3;
use bevy_platform::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::messages::PlayerId;
use crate::world::{global_block_to_chunk_pos, BlockId, BREAK_PROGRESS_FULL, MAX_BREAKING_LEVEL};

/// The crack of a block being mined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crack {
    /// The part of its break done, out of `BREAK_PROGRESS_FULL`; never 0: a block without a
    /// crack has none in the overlay.
    pub progress: u8,
    /// The player whose hit cracked it last, if any.
    pub miner: Option<PlayerId>,
}

/// The cracks of a world, by cell, and the cells whose crack changed since the last
/// `take_changed`, and since the last `take_unsent`, each with the crack it had before.
#[derive(Clone, Debug, Default)]
pub struct MiningCracks {
    cracks: HashMap<IVec3, Crack>,
    changed: HashMap<IVec3, Option<Crack>>,
    unsent: HashMap<IVec3, Option<Crack>>,
}

impl MiningCracks {
    /// The crack of the block at `pos`, if it has one.
    pub fn get(&self, pos: IVec3) -> Option<Crack> {
        self.cracks.get(&pos).copied()
    }

    /// The progress of the break of the block at `pos`: 0 without a crack.
    pub fn progress(&self, pos: IVec3) -> u8 {
        self.cracks.get(&pos).map_or(0, |crack| crack.progress)
    }

    /// Cracks the block at `pos` to `progress` by `miner`; 0 mends it. A change is recorded
    /// with the crack it had before, unless nothing changed.
    pub(crate) fn set(&mut self, pos: IVec3, progress: u8, miner: Option<PlayerId>) {
        let before = self.cracks.get(&pos).copied();
        let after = (progress > 0).then_some(Crack { progress, miner });
        if before == after {
            return;
        }
        match after {
            Some(crack) => self.cracks.insert(pos, crack),
            None => self.cracks.remove(&pos),
        };
        self.changed.entry(pos).or_insert(before);
        self.unsent.entry(pos).or_insert(before);
    }

    /// The cracks, in no order.
    pub fn iter(&self) -> impl Iterator<Item = (IVec3, Crack)> + '_ {
        self.cracks.iter().map(|(&pos, &crack)| (pos, crack))
    }

    pub fn is_empty(&self) -> bool {
        self.cracks.is_empty()
    }

    /// The cells whose crack changed since the last `take_changed`, in no order, left in the
    /// log.
    pub fn changed(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.changed.keys().copied()
    }

    /// The cells whose crack changed since the previous call, each once with the crack it had
    /// before the first change, sorted by `x`, then `y`, then `z`.
    pub(crate) fn take_changed(&mut self) -> Vec<(IVec3, Option<Crack>)> {
        sorted(self.changed.drain())
    }

    /// `take_changed`, from a log of its own: neither empties the other's.
    pub(crate) fn take_unsent(&mut self) -> Vec<(IVec3, Option<Crack>)> {
        sorted(self.unsent.drain())
    }

    /// Empties the log `take_unsent` reads (`ChunkMap::forget_unsent`).
    pub(crate) fn forget_unsent(&mut self) {
        if !self.unsent.is_empty() {
            self.unsent.clear();
        }
    }

    /// Forgets the cracks of the chunk at `chunk_pos`, and their changes.
    pub(crate) fn remove_chunk(&mut self, chunk_pos: IVec3) {
        let of_chunk = |pos: &IVec3| global_block_to_chunk_pos(pos) == chunk_pos;
        if !self.cracks.is_empty() {
            self.cracks.retain(|pos, _| !of_chunk(pos));
        }
        for log in [&mut self.changed, &mut self.unsent] {
            if !log.is_empty() {
                log.retain(|pos, _| !of_chunk(pos));
            }
        }
    }
}

fn sorted(changes: impl Iterator<Item = (IVec3, Option<Crack>)>) -> Vec<(IVec3, Option<Crack>)> {
    let mut changes: Vec<(IVec3, Option<Crack>)> = changes.collect();
    changes.sort_by_key(|(pos, _)| (pos.x, pos.y, pos.z));
    changes
}

/// The stage of the cracks drawn on a block `id` broken by `progress`, from 0 to
/// `MAX_BREAKING_LEVEL` (the last crack texture): a stage every tenth of `BREAK_PROGRESS_FULL`,
/// none for an unbreakable block. A progress at or beyond `BREAK_PROGRESS_FULL` gives the last
/// stage.
pub fn breaking_level(id: BlockId, progress: u8) -> u8 {
    match id.get_hardness() {
        Some(_) => {
            (((progress as u16 * 10) / BREAK_PROGRESS_FULL as u16) as u8).min(MAX_BREAKING_LEVEL)
        }
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: IVec3 = IVec3::new(3, 4, 5);

    #[test]
    fn a_crack_records_its_change_once_with_the_progress_it_had_before() {
        let mut cracks = MiningCracks::default();
        cracks.set(AT, 10, Some(1));
        cracks.set(AT, 20, Some(1));
        assert_eq!(
            cracks.get(AT),
            Some(Crack {
                progress: 20,
                miner: Some(1)
            })
        );
        assert_eq!(cracks.take_changed(), vec![(AT, None)]);
        // the same crack again is no change
        cracks.set(AT, 20, Some(1));
        assert!(cracks.take_changed().is_empty());
        // another miner is one
        cracks.set(AT, 20, Some(2));
        let first = Crack {
            progress: 20,
            miner: Some(1),
        };
        assert_eq!(cracks.take_changed(), vec![(AT, Some(first))]);
        // mended: gone, the miner it had told by the change
        cracks.set(AT, 0, Some(2));
        assert_eq!(cracks.get(AT), None);
        assert_eq!(cracks.progress(AT), 0);
        let second = Crack {
            progress: 20,
            miner: Some(2),
        };
        assert_eq!(cracks.take_changed(), vec![(AT, Some(second))]);
        assert!(cracks.is_empty());
    }

    #[test]
    fn the_cracks_of_a_chunk_removed_are_forgotten_with_their_changes() {
        let mut cracks = MiningCracks::default();
        let far = IVec3::new(40, 4, 5);
        cracks.set(AT, 10, None);
        cracks.set(far, 10, None);
        cracks.remove_chunk(global_block_to_chunk_pos(&AT));
        assert_eq!(cracks.get(AT), None);
        assert_eq!(cracks.take_changed(), vec![(far, None)]);
    }

    #[test]
    fn a_stage_every_tenth_of_the_break_and_none_on_an_unbreakable_block() {
        assert_eq!(breaking_level(BlockId::Stone, 0), 0);
        assert_eq!(breaking_level(BlockId::Stone, 25), 1);
        assert_eq!(breaking_level(BlockId::Stone, 249), MAX_BREAKING_LEVEL);
        assert_eq!(breaking_level(BlockId::Stone, u8::MAX), MAX_BREAKING_LEVEL);
        assert_eq!(breaking_level(BlockId::Bedrock, 200), 0);
    }
}
