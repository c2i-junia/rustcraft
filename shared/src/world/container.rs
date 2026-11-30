//! What a chest holds. The contents live in the `ChunkMap`, at the position of the chest: the
//! server holds those of every chest, a client only those of the chest its player has open.

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

use crate::world::{BlockId, ChunkMap, ItemStack};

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

/// The first chest beside the chest at `pos`, looking along -X, +X, -Z then +Z.
fn chest_beside(world: &ChunkMap, pos: IVec3) -> Option<IVec3> {
    [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z]
        .into_iter()
        .map(|step| pos + step)
        .find(|beside| {
            world
                .get_block(*beside)
                .is_some_and(|b| b.id == BlockId::Chest)
        })
}

/// The two halves of the large chest the chest at `pos` is part of, the first one first: two
/// chests side by side, each the first the other finds beside it (`chest_beside`), open as one
/// of 54 slots. `None` for a chest alone, or anything else. A third chest beside two others
/// stays alone.
pub fn large_chest(world: &ChunkMap, pos: IVec3) -> Option<(IVec3, IVec3)> {
    if !world.get_block(pos).is_some_and(|b| b.id == BlockId::Chest) {
        return None;
    }
    let other = chest_beside(world, pos)?;
    if chest_beside(world, other) != Some(pos) {
        return None;
    }
    let key = |p: IVec3| (p.x, p.z);
    Some(if key(pos) <= key(other) {
        (pos, other)
    } else {
        (other, pos)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockDirection};

    #[test]
    fn two_chests_side_by_side_make_one_large_chest_and_a_third_stays_alone() {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(16, 16, 16));
        let chest = |world: &mut ChunkMap, x: i32| {
            world.set_block(
                IVec3::new(x, 1, 0),
                BlockData::new(BlockId::Chest, BlockDirection::Front),
            );
        };
        chest(&mut world, 0);
        assert_eq!(large_chest(&world, IVec3::new(0, 1, 0)), None);
        chest(&mut world, 1);
        let pair = Some((IVec3::new(0, 1, 0), IVec3::new(1, 1, 0)));
        assert_eq!(large_chest(&world, IVec3::new(0, 1, 0)), pair);
        assert_eq!(large_chest(&world, IVec3::new(1, 1, 0)), pair);
        chest(&mut world, 2);
        assert_eq!(large_chest(&world, IVec3::new(1, 1, 0)), pair);
        assert_eq!(large_chest(&world, IVec3::new(2, 1, 0)), None);
    }
}
