//! The order of the block updates against the copies of their chunks a client is sent
//! (`docs/design/netcode-v2.md`, §2). A block update travels on the gameplay channel and is
//! applied as it comes; a chunk travels on its own channel, behind the chunks before it, and is
//! decoded on a task: either may come first. Each copy of a chunk sent has its generation
//! (`WorldUpdate::generation`), and each update names the copy it was made on
//! (`BlockUpdate::generation`). A client applies an update on that copy: at once when it has it,
//! once it comes when it is still on its way, and never when it has a later copy, which already
//! holds the update.

use bevy::math::IVec3;
use bevy::platform::collections::HashMap;

use crate::messages::BlockUpdate;
use crate::world::global_block_to_chunk_pos;

/// The most updates held back, for every chunk together: past it, the updates of a chunk are
/// dropped to make room. Only updates for a copy that never comes pile up (those of a chunk
/// unloaded before they came), a few at a time.
pub const MOST_HELD_BACK: usize = 16 * 1024;

/// The copies of the chunks a client has, and the block updates waiting for theirs.
#[derive(Debug, Default)]
pub struct BlockOrder {
    /// The generation of the copy of each chunk the client has.
    installed: HashMap<IVec3, u64>,
    /// The updates waiting for the copy of their chunk they were made on, by chunk, each in
    /// the order it came.
    held: HashMap<IVec3, Vec<BlockUpdate>>,
    held_count: usize,
}

impl BlockOrder {
    /// Takes `update`, which just came: gives it back when it is to be applied now, on the copy
    /// of its chunk the client has, or when it names no copy. Holds it back while the copy it
    /// was made on has not come yet, and drops it when the client has a later copy.
    pub fn arrive(&mut self, update: BlockUpdate) -> Option<BlockUpdate> {
        let Some(generation) = update.generation else {
            return Some(update);
        };
        let chunk = global_block_to_chunk_pos(&update.position);
        match self.installed.get(&chunk) {
            Some(&installed) if installed == generation => Some(update),
            // that copy is gone, and the later one holds the update
            Some(&installed) if installed > generation => None,
            // the copy it was made on is on its way
            _ => {
                self.hold(chunk, update);
                None
            }
        }
    }

    /// The copy of `chunk` of `generation` came: gives the updates held back that were made on
    /// it, in their order, to apply on top of it. Those made on an earlier copy are dropped, and
    /// those made on a later one kept.
    pub fn install(&mut self, chunk: IVec3, generation: u64) -> Vec<BlockUpdate> {
        self.installed.insert(chunk, generation);
        let Some(held) = self.held.remove(&chunk) else {
            return Vec::new();
        };
        self.held_count -= held.len();
        let mut due = Vec::new();
        for update in held {
            match update.generation {
                Some(made_on) if made_on == generation => due.push(update),
                Some(made_on) if made_on > generation => self.hold(chunk, update),
                _ => {}
            }
        }
        due
    }

    /// `chunk` was unloaded: the updates held back for its copy, or an earlier one, are
    /// dropped; those for a later copy on its way wait for it.
    pub fn unload(&mut self, chunk: IVec3) {
        let Some(generation) = self.installed.remove(&chunk) else {
            return;
        };
        let Some(held) = self.held.get_mut(&chunk) else {
            return;
        };
        let before = held.len();
        held.retain(|update| {
            update
                .generation
                .is_some_and(|made_on| made_on > generation)
        });
        self.held_count -= before - held.len();
        if held.is_empty() {
            self.held.remove(&chunk);
        }
    }

    /// How many updates wait for their copy.
    pub fn held_back(&self) -> usize {
        self.held_count
    }

    fn hold(&mut self, chunk: IVec3, update: BlockUpdate) {
        while self.held_count >= MOST_HELD_BACK {
            let Some(&dropped) = self.held.keys().next() else {
                break;
            };
            let updates = self.held.remove(&dropped).unwrap_or_default();
            self.held_count -= updates.len();
        }
        self.held.entry(chunk).or_default().push(update);
        self.held_count += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockDirection, BlockId};

    /// A block of `id` set at `x, 0, 0` (chunk 0 for 0 to 15) on the copy `generation`.
    fn update(x: i32, id: Option<BlockId>, generation: Option<u64>) -> BlockUpdate {
        BlockUpdate {
            position: IVec3::new(x, 0, 0),
            block: id.map(|id| BlockData::new(id, BlockDirection::Front)),
            generation,
        }
    }

    #[test]
    fn an_update_on_the_copy_the_client_has_is_applied_at_once() {
        let mut order = BlockOrder::default();
        assert!(order.install(IVec3::ZERO, 7).is_empty());
        let stone = update(3, Some(BlockId::Stone), Some(7));
        assert_eq!(order.arrive(stone.clone()), Some(stone));
        assert_eq!(order.held_back(), 0);
    }

    /// The chunk was still on its channel, or being decoded, when its update came: the update
    /// waits, and goes on top of the chunk as it is installed.
    #[test]
    fn an_update_that_comes_before_its_chunk_waits_for_it() {
        let mut order = BlockOrder::default();
        let stone = update(3, Some(BlockId::Stone), Some(7));
        let air = update(3, None, Some(7));
        assert_eq!(order.arrive(stone.clone()), None);
        assert_eq!(order.arrive(air.clone()), None);
        assert_eq!(order.held_back(), 2);
        // in the order they came
        assert_eq!(order.install(IVec3::ZERO, 7), [stone, air]);
        assert_eq!(order.held_back(), 0);
    }

    /// An update late on its channel, made on a copy since replaced: the later copy holds it,
    /// and applying it would undo what came after it.
    #[test]
    fn an_update_made_on_an_earlier_copy_is_dropped() {
        let mut order = BlockOrder::default();
        order.install(IVec3::ZERO, 7);
        order.unload(IVec3::ZERO);
        order.install(IVec3::ZERO, 12);
        assert_eq!(order.arrive(update(3, Some(BlockId::Stone), Some(7))), None);
        assert_eq!(order.held_back(), 0);
    }

    /// The chunk left and came back while the updates of both its copies were on their way:
    /// those of the first are dropped with it, those of the second wait for it.
    #[test]
    fn the_updates_of_a_copy_sent_again_wait_for_it_and_those_of_the_first_go() {
        let mut order = BlockOrder::default();
        // copy 7 on its way, its update first; then the update of copy 12, also on its way
        assert_eq!(order.arrive(update(1, Some(BlockId::Dirt), Some(7))), None);
        assert_eq!(
            order.arrive(update(2, Some(BlockId::Stone), Some(12))),
            None
        );
        // copy 7 comes, gets its update, and leaves
        assert_eq!(
            order.install(IVec3::ZERO, 7),
            [update(1, Some(BlockId::Dirt), Some(7))]
        );
        order.unload(IVec3::ZERO);
        assert_eq!(order.held_back(), 1);
        // a late update of copy 7, after it left: copy 12 will hold it
        assert_eq!(order.arrive(update(1, None, Some(7))), None);
        assert_eq!(
            order.install(IVec3::ZERO, 12),
            [update(2, Some(BlockId::Stone), Some(12))]
        );
        assert_eq!(order.held_back(), 0);
    }

    /// The chunks a client keeps, told unchanged, are copy 0: always the first a client has.
    #[test]
    fn an_update_on_a_chunk_kept_by_the_client_is_applied_on_it() {
        let mut order = BlockOrder::default();
        assert_eq!(order.arrive(update(1, Some(BlockId::Dirt), Some(0))), None);
        assert_eq!(
            order.install(IVec3::ZERO, 0),
            [update(1, Some(BlockId::Dirt), Some(0))]
        );
    }

    #[test]
    fn an_update_tied_to_no_copy_is_applied_at_once() {
        let mut order = BlockOrder::default();
        let scene = update(1, Some(BlockId::Glass), None);
        assert_eq!(order.arrive(scene.clone()), Some(scene));
    }

    #[test]
    fn the_updates_held_back_are_bounded() {
        let mut order = BlockOrder::default();
        for x in 0..(MOST_HELD_BACK as i32 + 100) {
            // a chunk each 16 blocks, none of them ever installed
            assert_eq!(order.arrive(update(x, None, Some(1))), None);
        }
        assert!(order.held_back() <= MOST_HELD_BACK);
        assert!(order.held_back() > MOST_HELD_BACK / 2);
    }
}
