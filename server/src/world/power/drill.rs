//! The drills on the server (`shared::world::power::drill`): what a drill digs goes into the
//! container above it, else into those north, east, south and west of it, and what none takes
//! falls on top of it; a drill broken takes its pipe away.

use bevy::prelude::*;
use shared::world::logistics::insert;
use shared::world::power::drill::OUTPUTS;
use shared::world::power::Dug;
use shared::world::{BlockId, DroppedItem, ItemStack};

use crate::world::data::ServerWorldMap;

/// Puts what the block `dug` drops into the containers of its drill, in the order of `OUTPUTS`;
/// what none of them takes falls on top of the drill, unless the items do not drop in this world
/// (`WorldRules::item_drops`).
pub fn deliver(map: &mut ServerWorldMap, dug: &Dug) {
    let mut drops: Vec<_> = dug.block.id.get_drops(1).into_iter().collect();
    drops.sort_by_key(|(item, _)| item.index());
    let top = dug.drill.as_vec3() + Vec3::new(0.5, 1.25, 0.5);
    for (item_id, nb) in drops {
        if nb == 0 {
            continue;
        }
        let mut left = Some(ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        });
        for step in OUTPUTS {
            let Some(rest) = left else {
                break;
            };
            let at = dug.drill + step;
            if map
                .chunks
                .get_block(at)
                .is_some_and(|block| block.id.is_container())
            {
                left = insert(&mut map.chunks, at, rest, false);
            }
        }
        if let Some(left) = left.filter(|_| !map.dropped_items.off) {
            map.dropped_items
                .spawn(DroppedItem::new(left, top, Vec3::Y * 2.0));
        }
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
