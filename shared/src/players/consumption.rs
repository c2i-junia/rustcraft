//! What the prediction of an input used up of the inventory (a block placed, an arrow shot, a
//! food eaten, a bucket poured), kept with the input (`PlayerFrameInput::consumed`) and replayed
//! on each inventory of the server until the server acknowledges the input
//! (`docs/design/netcode-v2.md`, §5): a client that places the blocks of a stack faster than a
//! round trip never sees the count it placed come back, and never predicts a block past an
//! empty stack. The inventory actions (the clicks on the slots) are replayed on their own, from
//! the input (`inventory::simulate_inventory_actions`).

use bevy_platform::collections::HashMap;

use crate::players::Inventory;
use crate::world::{ItemId, ItemStack};

/// Items of one slot the prediction of an input used up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Consumption {
    pub slot: u32,
    pub item: ItemId,
    /// How many of them.
    pub count: u32,
    /// What took their place once they were all used up, when they turned into another item
    /// (a bucket poured gives the empty bucket back); none when the slot was left empty.
    pub left: Option<ItemStack>,
}

/// The slots of an inventory, as they were before a prediction (`consumed_since`).
pub type Slots = HashMap<u32, ItemStack>;

/// What `inventory` used up since it held `before`: each stack that shrank, or that went or
/// turned into another item. What grew or came is left out: only the server gives (a pick-up,
/// a craft), and its inventory brings it.
pub fn consumed_since(before: &Slots, inventory: &Inventory) -> Vec<Consumption> {
    let mut consumed: Vec<Consumption> = before
        .iter()
        .filter_map(|(&slot, &was)| {
            let now = inventory.inner.get(&slot).copied();
            let (count, left) = match now {
                Some(now) if now.item_id == was.item_id => (was.nb.checked_sub(now.nb)?, None),
                now => (was.nb, now),
            };
            (count > 0).then_some(Consumption {
                slot,
                item: was.item_id,
                count,
                left,
            })
        })
        .collect();
    consumed.sort_by_key(|consumption| consumption.slot);
    consumed
}

impl Consumption {
    /// Uses the items up again on `inventory`, the server's, which has not done it yet: as many
    /// of them as its slot holds, the item left put there once they are all gone. A slot that
    /// holds another item now is left alone.
    pub fn replay(&self, inventory: &mut Inventory) {
        let Some(stack) = inventory.inner.get(&self.slot).copied() else {
            return;
        };
        if stack.item_id != self.item {
            return;
        }
        if stack.nb > self.count {
            inventory.remove_item_from_stack(self.slot, self.count);
            return;
        }
        inventory.inner.remove(&self.slot);
        if let Some(left) = self.left {
            inventory.inner.insert(self.slot, left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    fn inventory(slots: &[(u32, ItemStack)]) -> Inventory {
        let mut inventory = Inventory::new();
        inventory.inner.extend(slots.iter().copied());
        inventory
    }

    #[test]
    fn a_stack_that_shrank_or_went_is_used_up_and_one_that_grew_is_not() {
        let before = inventory(&[
            (0, stack(ItemId::Dirt, 5)),
            (1, stack(ItemId::Arrow, 1)),
            (2, stack(ItemId::WaterBucket, 1)),
            (3, stack(ItemId::Stone, 2)),
        ]);
        let after = inventory(&[
            (0, stack(ItemId::Dirt, 4)),
            (2, stack(ItemId::Bucket, 1)),
            (3, stack(ItemId::Stone, 3)),
            (4, stack(ItemId::Torch, 1)),
        ]);
        assert_eq!(
            consumed_since(&before.inner, &after),
            vec![
                Consumption {
                    slot: 0,
                    item: ItemId::Dirt,
                    count: 1,
                    left: None
                },
                Consumption {
                    slot: 1,
                    item: ItemId::Arrow,
                    count: 1,
                    left: None
                },
                Consumption {
                    slot: 2,
                    item: ItemId::WaterBucket,
                    count: 1,
                    left: Some(stack(ItemId::Bucket, 1)),
                },
            ]
        );
        assert!(consumed_since(&after.inner, &after).is_empty());
    }

    #[test]
    fn a_replay_uses_up_what_the_slot_still_holds_of_the_item() {
        let placed = Consumption {
            slot: 0,
            item: ItemId::Dirt,
            count: 1,
            left: None,
        };
        let mut server = inventory(&[(0, stack(ItemId::Dirt, 2))]);
        placed.replay(&mut server);
        assert_eq!(server.inner[&0].nb, 1);
        placed.replay(&mut server);
        assert!(!server.inner.contains_key(&0), "the last one placed");
        // nothing more to take, and another item is left alone
        placed.replay(&mut server);
        let mut other = inventory(&[(0, stack(ItemId::Stone, 2))]);
        placed.replay(&mut other);
        assert_eq!(other.inner[&0].nb, 2);
        // a bucket poured is empty again
        let poured = Consumption {
            slot: 2,
            item: ItemId::WaterBucket,
            count: 1,
            left: Some(stack(ItemId::Bucket, 1)),
        };
        let mut server = inventory(&[(2, stack(ItemId::WaterBucket, 1))]);
        poured.replay(&mut server);
        assert_eq!(server.inner[&2].item_id, ItemId::Bucket);
    }
}
