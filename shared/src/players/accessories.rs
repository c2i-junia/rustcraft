//! The accessories (`docs/rfcs/accessories.md`): items worn in six slots of their own, after
//! the off hand in the numbering of the inventory actions, that grant the moves beyond the base
//! body. One back slot takes the wings, one active slot what the key of the accessory triggers,
//! and four passive slots what changes the existing keys, of which `OPEN_PASSIVES` are open at
//! the start and every one in Creative. An item says which slot it goes in and which moves it
//! grants in the content files (`accessory`, `ItemId::accessory`). The slots are kept at death.
//!
//! A game may lend a player a loadout of its own (`Inventory::lock_accessories`): the player's
//! accessories are set aside, the game's worn in their place, and the six slots locked, nothing
//! taken out nor put in, until the game gives the player's own back
//! (`Inventory::unlock_accessories`), at the latest when it leaves the server.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::armour::ArmourPiece;
use super::inventory::OFFHAND_SLOT;
use super::wings::WingKind;
use super::{Inventory, Player};
use crate::world::{ForbiddenMoves, ItemId, ItemStack};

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
    /// One more jump in the air, on a press of jump (the Gust Anklet).
    AirJump,
    /// The thrust of a held jump in the air (the Rocket Boots).
    Rocket,
    /// A fall held slow while jump is held (the Down Cape, in the back slot).
    SlowFall,
    /// A jump charged by holding sneak on the ground (the Spring Soles).
    ChargedJump,
    /// A drop straight down on a press of sneak in the air, which hurts around where it lands
    /// (the Anvil Heels).
    Slam,
    /// A blow of wind along the look on a press of the key of the accessory, which throws the
    /// player the other way and pushes away what is before it (the Gust Bellows, active).
    Gust,
    /// A short dash across on a press of the key of the accessory (the Dash Bracer, active).
    Dash,
    /// The thrust of the walking keys, jump and sneak, and the dampeners, where the player
    /// weighs little (the jetpack, in the back slot).
    Jetpack,
    /// A hold onto what a drifter meets, its gravity turned there (the magnetic boots).
    Magnetise,
}

impl AccessoryMove {
    /// Every move, in their order.
    pub const ALL: [Self; 19] = [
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
        Self::AirJump,
        Self::Rocket,
        Self::SlowFall,
        Self::ChargedJump,
        Self::Slam,
        Self::Gust,
        Self::Dash,
        Self::Jetpack,
        Self::Magnetise,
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

/// The accessories a game lent a player (`Inventory::lock_accessories`): while they are lent,
/// the accessory slots are locked, and the player's own wait here to be given back
/// (`Inventory::unlock_accessories`). Sent with the inventory, for the client to predict the lock
/// and show it; never saved, a save holds the player's own in their slots.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccessoryLoan {
    /// What the player wore in its accessory slots before the loan, by slot.
    pub own: Vec<(u32, ItemStack)>,
    /// How many passive slots the loan opens at least, those its loadout fills, whatever the
    /// harness buckles the player used.
    pub opens: u32,
}

/// One `item`, as an accessory slot holds it.
fn one(item: ItemId) -> ItemStack {
    ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    }
}

/// Why `Inventory::set_accessory` refused: the slot is no accessory slot, or the item does not
/// fit there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoesNotFit;

/// Why a loadout cannot be lent (`Inventory::lock_accessories`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadoutRefusal {
    /// The item is no accessory.
    NotAnAccessory(ItemId),
    /// Two accessories of the loadout go in the one slot of their kind (back or active), or
    /// more passive ones than there are passive slots.
    NoSlotFor(ItemId),
    /// A passive accessory is twice in the loadout.
    Twice(ItemId),
}

/// The slot of each accessory of `loadout`, as `Inventory::lock_accessories` wears it: the back,
/// the active slot, the passive ones in their order from the first.
pub fn loadout_slots(loadout: &[ItemId]) -> Result<Vec<(u32, ItemId)>, LoadoutRefusal> {
    let mut worn: Vec<(u32, ItemId)> = Vec::with_capacity(loadout.len());
    let mut next_passive = PASSIVE_SLOT_START;
    for &item in loadout {
        let accessory = item
            .accessory()
            .ok_or(LoadoutRefusal::NotAnAccessory(item))?;
        let slot = match accessory.slot {
            AccessorySlot::Back => BACK_SLOT,
            AccessorySlot::Active => ACTIVE_SLOT,
            AccessorySlot::Passive => {
                if worn.iter().any(|&(_, other)| other == item) {
                    return Err(LoadoutRefusal::Twice(item));
                }
                next_passive += 1;
                next_passive - 1
            }
        };
        if !accessory_slots().contains(&slot) || worn.iter().any(|&(taken, _)| taken == slot) {
            return Err(LoadoutRefusal::NoSlotFor(item));
        }
        worn.push((slot, item));
    }
    Ok(worn)
}

impl Inventory {
    /// How many passive slots are open, the first ones: `OPEN_PASSIVES`, one more per harness
    /// buckle used, all of them in Creative, and at least those a loan opens.
    pub fn open_passives(&self, creative: bool) -> u32 {
        if creative {
            return PASSIVE_SLOTS;
        }
        let own = OPEN_PASSIVES + self.buckles.len() as u32;
        let lent = self.loan.as_ref().map_or(0, |loan| loan.opens);
        own.max(lent).min(PASSIVE_SLOTS)
    }

    /// Whether a game lent the player its accessories, which locks the accessory slots: the
    /// player can neither take one out nor put one in (`accessory_slot_takes`, and the
    /// inventory actions on those slots).
    pub fn accessories_locked(&self) -> bool {
        self.loan.is_some()
    }

    /// Lends the player `loadout`, worn as `loadout_slots` says, and locks its accessory slots:
    /// its own accessories are set aside, unless a loan already did, whose loadout this one
    /// replaces. The loan opens as many passive slots as the loadout fills, the harness buckles
    /// untouched. An empty loadout leaves the slots empty, locked. Nothing changes on a refusal.
    pub fn lock_accessories(&mut self, loadout: &[ItemId]) -> Result<(), LoadoutRefusal> {
        let worn = loadout_slots(loadout)?;
        let taken: Vec<(u32, ItemStack)> = accessory_slots()
            .filter_map(|slot| Some((slot, self.inner.remove(&slot)?)))
            .collect();
        // A loan already there keeps the player's own; the game's go
        let loan = self.loan.get_or_insert(AccessoryLoan {
            own: taken,
            opens: 0,
        });
        loan.opens = worn
            .iter()
            .filter(|&&(slot, _)| passive_slots().contains(&slot))
            .count() as u32;
        for (slot, item) in worn {
            self.inner.insert(slot, one(item));
        }
        Ok(())
    }

    /// Ends the loan of a game: the lent accessories go, the player's own come back in their
    /// slots, and the slots are unlocked. False, and nothing changes, without a loan.
    pub fn unlock_accessories(&mut self) -> bool {
        let Some(loan) = self.loan.take() else {
            return false;
        };
        for slot in accessory_slots() {
            self.inner.remove(&slot);
        }
        self.inner.extend(loan.own);
        true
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

    /// Whether the player may put `item` in the accessory slot `slot`: it fits there
    /// (`accessory_slot_fits`) and the slots are not locked by a loan. Any other slot takes
    /// nothing here.
    pub fn accessory_slot_takes(&self, slot: u32, item: ItemId) -> bool {
        !self.accessories_locked() && self.accessory_slot_fits(slot, item)
    }

    /// Whether `item` fits in the accessory slot `slot`, locked or not: an accessory of its kind,
    /// in an open slot, that no other passive slot holds. What a mod may put there
    /// (`set_accessory`).
    pub fn accessory_slot_fits(&self, slot: u32, item: ItemId) -> bool {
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

    /// Whether the accessory worn on the back is a cape, one that holds a fall
    /// (`AccessoryMove::SlowFall`, the Down Cape) rather than wings (`wings`): the others see it
    /// on the model.
    pub fn cape(&self) -> bool {
        self.inner.get(&BACK_SLOT).is_some_and(|stack| {
            stack
                .item_id
                .accessory()
                .is_some_and(|accessory| accessory.grants.contains(&AccessoryMove::SlowFall))
        })
    }

    /// The first accessory slot that takes `item` and is empty, where a shift-click puts it:
    /// none while the slots are locked.
    pub fn free_accessory_slot(&self, item: ItemId) -> Option<u32> {
        accessory_slots()
            .find(|&slot| !self.inner.contains_key(&slot) && self.accessory_slot_takes(slot, item))
    }

    /// Puts `item` in the accessory slot `slot`, or empties it with none, locked or not, and
    /// returns what it held: what a mod does (`players::set-accessory`). Refused, nothing
    /// changed, for a slot that is no accessory slot or an item that does not fit there
    /// (`accessory_slot_fits`).
    pub fn set_accessory(
        &mut self,
        slot: u32,
        item: Option<ItemId>,
    ) -> Result<Option<ItemStack>, DoesNotFit> {
        if AccessorySlot::of(slot).is_none() {
            return Err(DoesNotFit);
        }
        match item {
            Some(item) if !self.accessory_slot_fits(slot, item) => Err(DoesNotFit),
            Some(item) => Ok(self.inner.insert(slot, one(item))),
            None => Ok(self.inner.remove(&slot)),
        }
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
/// model of the player (`PlayerStateView::passives`).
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
            AccessoryMove::AirJump => self.air_jumping,
            AccessoryMove::Rocket => self.rocketing,
            AccessoryMove::SlowFall => self.slow_falling,
            AccessoryMove::ChargedJump => self.charged_jumping,
            AccessoryMove::Slam => self.slamming,
            AccessoryMove::Gust => self.gusting,
            AccessoryMove::Dash => self.dashing,
            AccessoryMove::Jetpack => self.jetpacking,
            AccessoryMove::Magnetise => self.magnetising,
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
