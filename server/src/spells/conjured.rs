//! The blocks the spells raise for a while (`BlockId::ConjuredStone`, `RuneCrown`, `RimeIce`,
//! `FrostSpike`): each remembers what it stood in for, and goes back to it when its time is up,
//! if it is still there. None is saved as itself: a save keeps what it stands in for
//! (`without_conjured`), so a world closed while a bulwark stands opens without it.

use std::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::players::spells::Impact;
use shared::world::{BlockData, BlockId, Chunk};
use shared::CHUNK_SIZE;

use crate::world::data::ServerWorldMap;

/// A block a spell raised: what it is, what it stood in for, and when it goes.
#[derive(Debug, Clone, Copy)]
struct Raised {
    block: BlockId,
    before: Option<BlockData>,
    ends_ms: u64,
}

#[derive(Default)]
pub struct Conjured {
    cells: HashMap<IVec3, Raised>,
}

/// Whether `id` is one of the blocks the spells raise.
pub fn is_conjured(id: BlockId) -> bool {
    matches!(
        id,
        BlockId::ConjuredStone | BlockId::RuneCrown | BlockId::RimeIce | BlockId::FrostSpike
    )
}

impl Conjured {
    /// What `cell` is saved as, if a spell raised its block.
    pub fn saved_as(&self, cell: IVec3) -> Option<Option<BlockData>> {
        self.cells.get(&cell).map(|raised| raised.before)
    }
}

/// Raises `block` at `cell` until `ends_ms`, in the place of what is there: air, a plant, a
/// liquid, or a fire, which it remembers. Returns whether it was raised: a solid block, or one a
/// spell already raised, stays.
pub fn raise(map: &mut ServerWorldMap, cell: IVec3, block: BlockId, ends_ms: u64) -> bool {
    let chunk = shared::world::global_block_to_chunk_pos(&cell);
    if !map.chunks.is_chunk_loaded(chunk) {
        return false;
    }
    let before = map.chunks.get_block(cell).copied();
    if let Some(before) = before {
        let yields = before.id.is_replaceable()
            || shared::world::liquid::Liquid::of(before.id).is_some()
            || before.id == BlockId::Fire;
        if !yields || is_conjured(before.id) {
            return false;
        }
    }
    map.chunks.set_block(
        cell,
        BlockData::new(block, shared::world::BlockDirection::Front),
    );
    map.spells.conjured.cells.insert(
        cell,
        Raised {
            block,
            before: before.filter(|b| b.id != BlockId::Fire),
            ends_ms,
        },
    );
    true
}

/// Freezes the water of `cell`, a source, into rime ice until `ends_ms`.
pub fn freeze(map: &mut ServerWorldMap, cell: IVec3, ends_ms: u64) -> bool {
    let Some(before) = map.chunks.get_block(cell).copied() else {
        return false;
    };
    if before.id != BlockId::Water || !shared::world::liquid::is_source(&before) {
        return false;
    }
    map.chunks.set_block(
        cell,
        BlockData::new(BlockId::RimeIce, shared::world::BlockDirection::Front),
    );
    map.spells.conjured.cells.insert(
        cell,
        Raised {
            block: BlockId::RimeIce,
            before: Some(before),
            ends_ms,
        },
    );
    true
}

/// Lets `cell` go back to what it stood in for now, if a spell raised it and it is still there.
pub fn release(map: &mut ServerWorldMap, cell: IVec3) -> bool {
    let Some(raised) = map.spells.conjured.cells.remove(&cell) else {
        return false;
    };
    if map.chunks.get_block(cell).map(|b| b.id) != Some(raised.block) {
        return false;
    }
    match raised.before {
        Some(before) => map.chunks.set_block(cell, before),
        None => {
            map.chunks.remove_block(cell);
        }
    }
    true
}

/// Lets what the spells raised go when its time is up: the columns of a bulwark crumble from
/// the top, the ice thaws.
pub fn expire(map: &mut ServerWorldMap, rng: &mut impl Rng) {
    let now = map.spells.now_ms;
    let mut due: Vec<(IVec3, BlockId)> = map
        .spells
        .conjured
        .cells
        .iter()
        .filter(|(_, raised)| raised.ends_ms <= now)
        .map(|(cell, raised)| (*cell, raised.block))
        .collect();
    if due.is_empty() {
        return;
    }
    // the highest first, so that a column crumbles from its crown
    due.sort_by_key(|(cell, _)| std::cmp::Reverse(cell.y));
    let mut shown = Vec::new();
    for (cell, block) in due {
        if !release(map, cell) {
            continue;
        }
        // one dust or thaw for a few cells around, not each
        let at = cell.as_vec3() + Vec3::splat(0.5);
        if shown.iter().all(|seen: &Vec3| seen.distance(at) > 2.5) {
            shown.push(at);
            let impact = match block {
                BlockId::ConjuredStone | BlockId::RuneCrown => Impact::Crumble,
                _ => Impact::Thaw,
            };
            map.spells.impact(impact, at, 1.0, rng);
        }
    }
}

/// `chunk` at `chunk_pos` as a save keeps it: each block a spell raised as what it stood in
/// for (`Conjured::saved_as`), or as nothing when the server forgot it.
pub fn without_conjured(chunk: Chunk, chunk_pos: IVec3, map: &ServerWorldMap) -> Chunk {
    if !chunk.may_hold(|block| block.is_some_and(|b| is_conjured(b.id))) {
        return chunk;
    }
    let mut chunk = chunk;
    let raised: Vec<IVec3> = chunk
        .iter()
        .filter(|(_, block)| is_conjured(block.id))
        .map(|(local, _)| local)
        .collect();
    for local in raised {
        let cell = chunk_pos * CHUNK_SIZE + local;
        match map.spells.saved_as(cell).flatten() {
            Some(before) => chunk.set(local, before),
            None => {
                chunk.remove(local);
            }
        }
    }
    chunk
}
