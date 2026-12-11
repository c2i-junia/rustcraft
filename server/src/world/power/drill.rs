//! The drills on the server (`shared::world::power::drill`): what a drill digs goes into the
//! container above it, else into those north, east, south and west of it, and what none takes
//! falls on top of it; a drill broken takes its pipe away, in the chunks not loaded once they
//! are.

use bevy::prelude::*;
use shared::world::power::Dug;
use shared::world::{global_block_to_chunk_pos, BlockId, DroppedItem};

use crate::world::data::ServerWorldMap;

/// Drops on top of its drill what of the block `dug` none of the drill's containers took
/// (`shared::world::power::drill::deliver`), unless the items do not drop in this world
/// (`WorldRules::item_drops`).
pub fn deliver(map: &mut ServerWorldMap, dug: &Dug) {
    if map.dropped_items.off {
        return;
    }
    let top = dug.drill.as_vec3() + Vec3::new(0.5, 1.25, 0.5);
    for &left in &dug.left {
        map.dropped_items
            .spawn(DroppedItem::new(left, top, Vec3::Y * 2.0));
    }
}

/// Takes away the drill pipe straight under the drill that stood above `from`, from there down:
/// over the gaps a player broke in it, to the first block that is neither pipe nor air. Returns
/// where it stopped at a chunk not loaded, to go on from there once it is.
pub fn pull_pipe(map: &mut ServerWorldMap, from: IVec3) -> Option<IVec3> {
    let floor = map.chunks.floor();
    let mut at = from;
    while at.y >= floor {
        if !map.chunks.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
            return Some(at);
        }
        match map.chunks.get_block(at).map(|block| block.id) {
            Some(BlockId::DrillPipe) => {
                map.chunks.remove_block(at);
            }
            Some(_) => break,
            None => {}
        }
        at.y -= 1;
    }
    None
}
