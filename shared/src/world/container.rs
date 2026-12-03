//! What a chest holds. The contents live in the `ChunkMap`, at the position of the chest: the
//! server holds those of every chest, a client only those of the chest its player has open.

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

use crate::world::{BlockData, BlockId, ChunkMap, ItemStack};

/// Number of slots of a chest: three rows of nine.
pub const CHEST_SLOTS: u32 = 27;

/// The stacks of a chest, slot after slot. A fixed array, so that a message or a file can never
/// announce more slots than a chest has.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Container {
    pub slots: [Option<ItemStack>; CHEST_SLOTS as usize],
}

impl Container {
    /// Whether every slot is empty.
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    /// The stacks the chest holds, in slot order.
    pub fn stacks(&self) -> impl Iterator<Item = ItemStack> + '_ {
        self.slots.iter().flatten().copied()
    }
}

/// The sides a chest may be joined to another on, in the order a chest placed looks for one: the
/// `BlockData::level` of a chest joined to the one toward `JOINED_SIDES[i]` is `i + 1`, 0 for a
/// chest alone.
const JOINED_SIDES: [IVec3; 4] = [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z];

/// The side toward the chest `block` is joined to, as a step to its cell: `None` for a chest
/// alone, or anything else.
pub fn joined_side(block: &BlockData) -> Option<IVec3> {
    if block.id != BlockId::Chest || block.level == 0 {
        return None;
    }
    JOINED_SIDES.get(usize::from(block.level) - 1).copied()
}

/// The `level` of a chest joined to the one a `step` away.
fn joined_level(step: IVec3) -> u8 {
    let side = JOINED_SIDES.iter().position(|side| *side == step);
    side.map_or(0, |side| side as u8 + 1)
}

/// Joins the chest just placed at `pos` to the first chest alone beside it, looking along -X,
/// +X, -Z then +Z, as in Minecraft: the two make a large chest (`large_chest`), drawn as one. A
/// chest beside a large chest stays alone.
pub fn join_placed_chest(world: &mut ChunkMap, pos: IVec3) {
    let Some(placed) = world.get_block(pos).copied() else {
        return;
    };
    if placed.id != BlockId::Chest || placed.level != 0 {
        return;
    }
    let alone = |block: &&BlockData| block.id == BlockId::Chest && block.level == 0;
    let Some((step, beside)) = JOINED_SIDES.into_iter().find_map(|step| {
        let beside = world.get_block(pos + step).filter(alone)?;
        Some((step, *beside))
    }) else {
        return;
    };
    let join = |block: BlockData, step| BlockData {
        level: joined_level(step),
        ..block
    };
    world.set_block(pos, join(placed, step));
    world.set_block(pos + step, join(beside, -step));
}

/// The two halves of the large chest the chest at `pos` is part of, the first one first: two
/// chests side by side joined when the second was placed (`join_placed_chest`), each to the
/// other, open as one of 54 slots. `None` for a chest alone, or anything else.
pub fn large_chest(world: &ChunkMap, pos: IVec3) -> Option<(IVec3, IVec3)> {
    let step = joined_side(world.get_block(pos)?)?;
    let other = pos + step;
    if joined_side(world.get_block(other)?) != Some(-step) {
        return None;
    }
    let key = |p: IVec3| (p.x, p.z);
    Some(if key(pos) <= key(other) {
        (pos, other)
    } else {
        (other, pos)
    })
}

/// The chest whose lid the chest at `pos` opens: the first half of a large chest, whose two
/// halves share one lid, or `pos` itself. The server counts the players who have each lid open
/// (`ServerToClientMessage::ChestLids`).
pub fn chest_lid(world: &ChunkMap, pos: IVec3) -> IVec3 {
    large_chest(world, pos).map_or(pos, |(first, _)| first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockDirection};

    #[test]
    fn a_chest_placed_beside_one_alone_joins_it_and_a_third_stays_alone() {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(16, 16, 16));
        let at = |x: i32| IVec3::new(x, 1, 0);
        let place = |world: &mut ChunkMap, x: i32| {
            world.set_block(at(x), BlockData::new(BlockId::Chest, BlockDirection::Front));
            join_placed_chest(world, at(x));
        };
        place(&mut world, 0);
        assert_eq!(large_chest(&world, at(0)), None);
        place(&mut world, 1);
        let pair = Some((at(0), at(1)));
        assert_eq!(large_chest(&world, at(0)), pair);
        assert_eq!(large_chest(&world, at(1)), pair);
        assert_eq!(joined_side(world.get_block(at(0)).unwrap()), Some(IVec3::X));
        assert_eq!(
            joined_side(world.get_block(at(1)).unwrap()),
            Some(IVec3::NEG_X)
        );
        // beside a large chest, on either end
        place(&mut world, 2);
        place(&mut world, -1);
        assert_eq!(large_chest(&world, at(0)), pair);
        assert_eq!(large_chest(&world, at(1)), pair);
        assert_eq!(large_chest(&world, at(2)), None);
        assert_eq!(large_chest(&world, at(-1)), None);
        // the two halves open one lid, the first's; a chest alone its own
        assert_eq!(chest_lid(&world, at(1)), at(0));
        assert_eq!(chest_lid(&world, at(0)), at(0));
        assert_eq!(chest_lid(&world, at(2)), at(2));
        // a half gone, the other is a chest alone again, joined to nothing
        world.remove_block(at(1));
        assert_eq!(world.get_block(at(0)).unwrap().level, 0);
        assert_eq!(large_chest(&world, at(0)), None);
        // and a half replaced by another block likewise
        world.set_block(at(5), BlockData::new(BlockId::Chest, BlockDirection::Front));
        place(&mut world, 6);
        assert!(large_chest(&world, at(6)).is_some());
        world.set_block(at(5), BlockData::new(BlockId::Stone, BlockDirection::Front));
        assert_eq!(world.get_block(at(6)).unwrap().level, 0);
    }
}
