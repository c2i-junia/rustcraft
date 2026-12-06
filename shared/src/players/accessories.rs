//! The accessories (`docs/design/accessories.md`): items worn in six slots of their own, after
//! the off hand in the numbering of the inventory actions, that grant the moves beyond the base
//! body. One back slot takes the wings, one active slot what the key of the accessory triggers,
//! and four passive slots what changes the existing keys, of which `OPEN_PASSIVES` are open at
//! the start and every one in Creative. An item says which slot it goes in and which moves it
//! grants in the content files (`accessory`, `ItemId::accessory`). The slots are kept at death.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::armour::ArmourPiece;
use super::inventory::OFFHAND_SLOT;
use super::wings::WingKind;
use super::{Inventory, Player};
use crate::world::{ForbiddenMoves, ItemId};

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
/// The harness buckles: used, each opens one more passive slot for good, once per kind
/// (`Inventory::use_buckle`), in any order.
pub const BUCKLES: [ItemId; 2] = [ItemId::IronBuckle, ItemId::EmberBuckle];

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

impl AccessoryMove {
    /// Every move, in their order.
    pub const ALL: [Self; 10] = [
        Self::Roll,
        Self::Slide,
        Self::Mantle,
        Self::WallKick,
        Self::Climb,
        Self::Glide,
        Self::Grapple,
        Self::Blink,
        Self::RisingColumn,
        Self::EtherBridge,
    ];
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

    /// Whether the item is a harness buckle (`BUCKLES`).
    pub fn is_buckle(self) -> bool {
        BUCKLES.contains(&self)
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

    /// Uses the harness buckle `buckle`: it opens one more passive slot for good, kept in
    /// `buckles`. False, and nothing changes, for what is no buckle or a kind already used.
    /// Taking it from the hand is the caller's.
    pub fn use_buckle(&mut self, buckle: ItemId) -> bool {
        if !buckle.is_buckle() || self.buckles.contains(&buckle) {
            return false;
        }
        self.buckles.push(buckle);
        true
    }

    /// The harness buckles not used yet, which would open the closed passive slots.
    pub fn unused_buckles(&self) -> impl Iterator<Item = ItemId> + '_ {
        BUCKLES
            .into_iter()
            .filter(|buckle| !self.buckles.contains(buckle))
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

    /// The accessory worn in the active slot, which the key of the accessory uses: a grapple
    /// (`grapple::GrappleTier`) or a rune (`ether::Rune`).
    pub fn active(&self) -> Option<ItemId> {
        self.inner.get(&ACTIVE_SLOT).map(|stack| stack.item_id)
    }

    /// The first accessory slot that takes `item` and is empty, where a shift-click puts it.
    pub fn free_accessory_slot(&self, item: ItemId) -> Option<u32> {
        accessory_slots()
            .find(|&slot| !self.inner.contains_key(&slot) && self.accessory_slot_takes(slot, item))
    }

    /// Whether an accessory worn in an open slot of its kind grants `granted`: a passive one
    /// in a closed slot grants nothing. `creative` opens every passive slot. The moves ask it
    /// through `Player::may`.
    pub fn grants(&self, granted: AccessoryMove, creative: bool) -> bool {
        // The back and the active slots come first, always open
        let open = BACK_SLOT..PASSIVE_SLOT_START + self.open_passives(creative);
        open.into_iter().any(|slot| {
            self.inner.get(&slot).is_some_and(|stack| {
                stack.item_id.accessory().is_some_and(|accessory| {
                    AccessorySlot::of(slot) == Some(accessory.slot)
                        && accessory.grants.contains(&granted)
                })
            })
        })
    }

    /// Moves the wings a save wore in the chest slot, before they went on the back, to the back
    /// slot; if it already holds wings, into the inventory; with no room there, they stay where
    /// they are, never lost, for the player to take out. Called on each player loaded.
    pub fn wings_to_the_back(&mut self) {
        let chest = ArmourPiece::Chestplate.slot();
        let Some(&wings) = self
            .inner
            .get(&chest)
            .filter(|stack| WingKind::of(stack.item_id).is_some())
        else {
            return;
        };
        if self.inner.contains_key(&BACK_SLOT) {
            if self.add_item_to_inventory(wings) > 0 {
                // No room: the inventory is as it was, the wings stay in the chest slot
                return;
            }
        } else {
            self.inner.insert(BACK_SLOT, wings);
        }
        self.inner.remove(&chest);
    }

    /// The items worn in the open passive slots, in their order, as the others see them on the
    /// model.
    pub fn worn_passives(&self, creative: bool) -> WornPassives {
        let open = PASSIVE_SLOT_START + self.open_passives(creative);
        WornPassives(std::array::from_fn(|place| {
            let slot = PASSIVE_SLOT_START + place as u32;
            (slot < open)
                .then(|| self.inner.get(&slot).map(|stack| stack.item_id))
                .flatten()
        }))
    }
}

/// The accessories worn in the open passive slots, in their order: the others see them on the
/// model of the player (`PlayerUpdateEvent::passives`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WornPassives(pub [Option<ItemId>; PASSIVE_SLOTS as usize]);

impl ForbiddenMoves {
    /// Whether the rule of the family of `granted` forbids it: the roll, the slide and the long
    /// jump are `sliding`, the three runes `blinking`.
    pub fn forbids(&self, granted: AccessoryMove) -> bool {
        match granted {
            AccessoryMove::Roll | AccessoryMove::Slide => self.sliding,
            AccessoryMove::Mantle => self.mantling,
            AccessoryMove::WallKick => self.wall_kicking,
            AccessoryMove::Climb => self.climbing,
            AccessoryMove::Glide => self.gliding,
            AccessoryMove::Grapple => self.grappling,
            AccessoryMove::Blink | AccessoryMove::RisingColumn | AccessoryMove::EtherBridge => {
                self.blinking
            }
        }
    }
}

impl Player {
    /// Whether the player may make `granted`: an accessory it wears grants it
    /// (`Inventory::grants`) and no rule forbids it (`forbidden_moves`). The shared simulation
    /// asks it, so the client's prediction and the server agree.
    pub fn may(&self, granted: AccessoryMove) -> bool {
        !self.forbidden_moves.forbids(granted)
            && self.inventory.grants(granted, self.game_mode.is_creative())
    }
}

/// The four accessories of the body, worn by `wear_the_body`.
#[cfg(test)]
pub(crate) const BODY: [ItemId; 4] = [
    ItemId::KneePads,
    ItemId::GripGloves,
    ItemId::SlideGreaves,
    ItemId::CramponSoles,
];

/// Wears the four accessories of the body in the passive slots of `player`, which grant the
/// roll, the mantle, the slide and the wall-kick; the two buckles open the last two slots. For
/// the tests of the moves.
#[cfg(test)]
pub(crate) fn wear_the_body(player: &mut Player) {
    let inventory = &mut player.inventory;
    inventory.buckles = BUCKLES.to_vec();
    for (slot, item) in passive_slots().zip(BODY) {
        inventory.inner.insert(
            slot,
            crate::world::ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
        );
    }
}

#[cfg(test)]
mod tests;
