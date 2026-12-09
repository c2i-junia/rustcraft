//! The cracks of a block mend once the players stop hitting it: after a short wait, its
//! breaking progress falls back to nothing, a stage at a time. The server alone mends them, in the
//! overlay of the cracks (`ChunkMap::cracks`), never in the blocks; the clients see the cracks
//! recede through the crack updates (`ServerToClientMessage::BlockCracks`), each still tagged
//! with its miner.

use std::collections::HashMap;

use bevy::prelude::*;
use shared::{
    world::{ChunkMap, BREAK_PROGRESS_FULL},
    TICKS_PER_SECOND,
};

use super::data::ServerWorldMap;

/// The ticks a block keeps its cracks after its last hit, before they start to mend: half a
/// second, longer than the gaps between the hits of a held button.
const MEND_DELAY_TICKS: u32 = TICKS_PER_SECOND as u32 / 2;
/// The ticks the cracks of a block about to break take to mend entirely, whatever the block.
const MEND_TICKS: u32 = 2 * TICKS_PER_SECOND as u32;

/// The cracked blocks the server knows, with the progress each had on the last tick and the
/// ticks since it was last hit.
///
/// Not saved, as the cracks: a block cracked keeps nothing of it once its chunk is unloaded.
#[derive(Resource, Default)]
pub struct Cracks {
    cracked: HashMap<IVec3, Crack>,
}

#[derive(Clone, Copy)]
struct Crack {
    progress: u8,
    idle_ticks: u32,
}

/// Mends the cracks of the blocks the players stopped hitting.
pub fn mend_cracks_system(mut cracks: ResMut<Cracks>, mut world_map: ResMut<ServerWorldMap>) {
    cracks.tick(&mut world_map.chunks);
}

impl Cracks {
    /// Learns the blocks cracked since the last tick from the change log of the cracks of
    /// `chunks`, which the broadcast drains after this, then mends those left alone long enough.
    fn tick(&mut self, chunks: &mut ChunkMap) {
        let hit: Vec<IVec3> = chunks.changed_cracks().collect();
        for pos in hit {
            if let Some(crack) = chunks.crack(pos) {
                self.cracked.entry(pos).or_insert(Crack {
                    progress: crack.progress,
                    idle_ticks: 0,
                });
            }
        }

        self.cracked.retain(|&pos, mending| {
            // A block gone, replaced, unloaded or broken has no crack left to mend
            let Some(crack) = chunks.crack(pos) else {
                return false;
            };
            if crack.progress > mending.progress {
                mending.idle_ticks = 0;
            }
            mending.idle_ticks += 1;
            let mut progress = crack.progress;
            if mending.idle_ticks > MEND_DELAY_TICKS {
                let step = u32::from(BREAK_PROGRESS_FULL).div_ceil(MEND_TICKS) as u8;
                progress = progress.saturating_sub(step);
                // still its miner's, whose client lets its own cracks be (`client::world::prediction`)
                chunks.set_crack(pos, progress, crack.miner);
            }
            mending.progress = progress;
            progress > 0
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, BlockId, Crack as Overlay};

    const AT: IVec3 = IVec3::new(3, 4, 5);
    const MINER: u64 = 7;

    /// A map holding a stone at `AT` cracked by `progress` by `MINER`, its change recorded as a
    /// hit's.
    fn cracked(progress: u8) -> ChunkMap {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        chunks.set_block(AT, BlockData::new(BlockId::Stone, BlockDirection::Front));
        chunks.take_changed_blocks();
        chunks.set_crack(AT, progress, Some(MINER));
        chunks
    }

    fn progress(chunks: &ChunkMap) -> u8 {
        chunks.cracks().progress(AT)
    }

    /// Ticks `cracks` once, the broadcast draining the change logs after it as on the server:
    /// the cracks changed, and whether a block changed.
    fn tick(cracks: &mut Cracks, chunks: &mut ChunkMap) -> Vec<IVec3> {
        cracks.tick(chunks);
        assert!(chunks.take_changed_blocks().is_empty(), "no block changes");
        chunks
            .take_changed_cracks()
            .into_iter()
            .map(|(pos, _)| pos)
            .collect()
    }

    #[test]
    fn the_cracks_wait_then_mend_a_little_each_tick_until_none_are_left() {
        let break_time = BREAK_PROGRESS_FULL;
        let mut chunks = cracked(break_time - 1);
        let mut cracks = Cracks::default();

        for _ in 0..MEND_DELAY_TICKS {
            tick(&mut cracks, &mut chunks);
            assert_eq!(progress(&chunks), break_time - 1, "still waiting");
        }

        let mut seen = vec![progress(&chunks)];
        let mut ticks = 0;
        while progress(&chunks) > 0 {
            assert_eq!(
                tick(&mut cracks, &mut chunks),
                vec![AT],
                "sent to the clients"
            );
            seen.push(progress(&chunks));
            if let Some(crack) = chunks.crack(AT) {
                assert_eq!(crack.miner, Some(MINER), "still its miner's");
            }
            ticks += 1;
        }
        assert!(seen.windows(2).all(|w| w[1] < w[0]), "{seen:?}");
        assert!(ticks <= MEND_TICKS, "{ticks} ticks");
        assert!(ticks > 1, "gradual, not at once");
        assert!(cracks.cracked.is_empty());
        assert_eq!(
            chunks.get_block(AT).map(|block| block.id),
            Some(BlockId::Stone),
            "the block is left as it was"
        );
        assert!(
            tick(&mut cracks, &mut chunks).is_empty(),
            "nothing more to send"
        );
    }

    #[test]
    fn a_hit_puts_off_the_mending() {
        let mut chunks = cracked(4);
        let mut cracks = Cracks::default();
        for _ in 0..MEND_DELAY_TICKS {
            tick(&mut cracks, &mut chunks);
        }

        // Hit again just before the cracks would mend
        chunks.set_crack(AT, 6, Some(MINER));
        for _ in 0..MEND_DELAY_TICKS {
            tick(&mut cracks, &mut chunks);
            assert_eq!(progress(&chunks), 6);
        }
        tick(&mut cracks, &mut chunks);
        assert!(progress(&chunks) < 6);
    }

    #[test]
    fn a_block_broken_or_replaced_is_forgotten() {
        let mut chunks = cracked(4);
        let mut cracks = Cracks::default();
        tick(&mut cracks, &mut chunks);

        chunks.remove_block(AT);
        cracks.tick(&mut chunks);
        assert!(cracks.cracked.is_empty());
        assert_eq!(chunks.crack(AT), None);

        chunks.set_block(AT, BlockData::new(BlockId::Stone, BlockDirection::Front));
        chunks.set_crack(AT, 4, Some(MINER));
        cracks.tick(&mut chunks);
        chunks.set_block(AT, BlockData::new(BlockId::Dirt, BlockDirection::Front));
        cracks.tick(&mut chunks);
        assert!(cracks.cracked.is_empty());
        assert_eq!(chunks.crack(AT), None);
    }

    #[test]
    fn a_block_that_was_never_hit_is_left_alone() {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        chunks.set_block(AT, BlockData::new(BlockId::Stone, BlockDirection::Front));
        chunks.take_changed_blocks();
        let mut cracks = Cracks::default();
        tick(&mut cracks, &mut chunks);
        assert!(cracks.cracked.is_empty());
        assert_eq!(
            chunks.crack(AT),
            None::<Overlay>,
            "no crack laid by the mending"
        );
    }
}
