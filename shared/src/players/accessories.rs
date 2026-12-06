//! The accessories (`docs/design/accessories.md`): items worn in six slots of their own, after
//! the off hand in the numbering of the inventory actions, that grant the moves beyond the base
//! body. One back slot takes the wings, one active slot what the key of the accessory triggers,
//! and four passive slots what changes the existing keys, of which `OPEN_PASSIVES` are open at
//! the start and every one in Creative. An item says which slot it goes in and which moves it
//! grants in the content files (`accessory`, `ItemId::accessory`). The slots are kept at death.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::inventory::OFFHAND_SLOT;
use super::Inventory;
use crate::world::ItemId;

/// The slot of the wings, after the off hand.
pub const BACK_SLOT: u32 = OFFHAND_SLOT + 1;
/// The slot of what the key of the accessory triggers (`GameAction::UseAccessory` on the client).
pub const ACTIVE_SLOT: u32 = BACK_SLOT + 1;
/// The first of the passive slots.
pub const PASSIVE_SLOT_START: u32 = ACTIVE_SLOT + 1;
/// How many passive slots there are, open or closed.
pub const PASSIVE_SLOTS: u32 = 4;
/// How many passive slots are open before any harness buckle.
pub const OPEN_PASSIVES: u32 = 2;

// A drag names its slots in the bits of a u128
const _: () = assert!(PASSIVE_SLOT_START + PASSIVE_SLOTS <= u128::BITS);

/// The six accessory slots, in the numbering of the inventory actions: the back, the active,
/// then the passives.
pub fn accessory_slots() -> Range<u32> {
    BACK_SLOT..PASSIVE_SLOT_START + PASSIVE_SLOTS
}

/// The passive slots, in the numbering of the inventory actions.
pub fn passive_slots() -> Range<u32> {
    PASSIVE_SLOT_START..PASSIVE_SLOT_START + PASSIVE_SLOTS
}

/// The kinds of accessory slots: an accessory goes in the slots of its kind only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccessorySlot {
    /// The wings.
    Back,
    /// What the key of the accessory triggers: the grapples and the runes.
    Active,
    /// What changes the existing keys.
    Passive,
}

impl AccessorySlot {
    /// The kind of the accessory slot `slot`, `None` for any other slot.
    pub fn of(slot: u32) -> Option<Self> {
        match slot {
            BACK_SLOT => Some(Self::Back),
            ACTIVE_SLOT => Some(Self::Active),
            _ if passive_slots().contains(&slot) => Some(Self::Passive),
            _ => None,
        }
    }
}

/// The moves of the engine an accessory may grant. The species of the wings, and the reach of a
/// grapple, come from the item itself. Append only: the content is sent to the clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccessoryMove {
    /// Sneak just before a hard landing.
    Roll,
    /// The slide, and the long jump out of it.
    Slide,
    Mantle,
    WallKick,
    /// The wall climbing of the ice axes.
    Climb,
    /// The glide of the wings, and the moves of their species.
    Glide,
    Grapple,
    /// The ether step rune.
    Blink,
    RisingColumn,
    EtherBridge,
}

/// What an item is as an accessory, as the content files write it: `accessory: (slot: Passive,
/// grants: [Climb])`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accessory {
    pub slot: AccessorySlot,
    /// The moves the accessory grants while it is worn in an open slot of its kind.
    pub grants: Vec<AccessoryMove>,
}

impl ItemId {
    /// What the item is as an accessory, if it is one.
    pub fn accessory(self) -> Option<&'static Accessory> {
        self.props().accessory.as_ref()
    }
}

impl Inventory {
    /// How many passive slots are open, the first ones: `OPEN_PASSIVES`, one more per harness
    /// buckle used, all of them in Creative.
    pub fn open_passives(&self, creative: bool) -> u32 {
        if creative {
            return PASSIVE_SLOTS;
        }
        (OPEN_PASSIVES + self.buckles.len() as u32).min(PASSIVE_SLOTS)
    }

    /// Whether the accessory slot `slot` takes `item`: an accessory of its kind, in an open slot,
    /// that no other passive slot holds. Any other slot takes nothing here.
    pub fn accessory_slot_takes(&self, slot: u32, item: ItemId) -> bool {
        let (Some(kind), Some(accessory)) = (AccessorySlot::of(slot), item.accessory()) else {
            return false;
        };
        if kind != accessory.slot {
            return false;
        }
        if kind != AccessorySlot::Passive {
            return true;
        }
        let open = slot < PASSIVE_SLOT_START + self.open_passives(self.in_creative);
        let worn_elsewhere = passive_slots()
            .filter(|&other| other != slot)
            .any(|other| self.inner.get(&other).is_some_and(|s| s.item_id == item));
        open && !worn_elsewhere
    }

    /// The first accessory slot that takes `item` and is empty, where a shift-click puts it.
    pub fn free_accessory_slot(&self, item: ItemId) -> Option<u32> {
        accessory_slots()
            .find(|&slot| !self.inner.contains_key(&slot) && self.accessory_slot_takes(slot, item))
    }
}

#[cfg(test)]
mod tests;
