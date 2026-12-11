//! The drills on the server (`shared::world::power::drill`): what a drill digs goes into the
//! container above it, else into those north, east, south and west of it, and what none takes
//! falls on top of it; a drill broken takes its pipe away.

use bevy::prelude::*;
use shared::world::power::Dug;
use shared::world::{BlockId, DroppedItem};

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

/// Takes away the drill pipe straight under the drill that stood at `drill`, down to its end.
pub fn pull_pipe(map: &mut ServerWorldMap, drill: IVec3) {
    let floor = map.chunks.floor();
    let mut at = drill - IVec3::Y;
    while at.y >= floor
        && map
            .chunks
            .get_block(at)
            .is_some_and(|block| block.id == BlockId::DrillPipe)
    {
        map.chunks.remove_block(at);
        at.y -= 1;
    }
}
