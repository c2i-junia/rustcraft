//! What the villagers trade, against coins or for them. The offers of a profession are fixed
//! and known to both sides; the server counts what each villager has left, restocked every
//! dawn, and applies the trades.

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

use crate::players::Inventory;
use crate::world::{BlockId, ItemId, ItemStack, MobId, MobKind};
use crate::{DAY_DURATION_IN_TICKS, MAX_INVENTORY_SLOTS};

/// A trade ends once the player is farther than this from the villager, in blocks, between
/// their middles.
pub const TRADE_DISTANCE: f32 = 5.0;

/// What a villager gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goods {
    Items(ItemId, u32),
    /// Where the nearest dungeon is, told in the chat.
    Directions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// What the player pays.
    pub cost: (ItemId, u32),
    pub goods: Goods,
    /// How many times a day a villager makes it.
    pub stock: u8,
    /// The level a villager makes it from (`Villager::level`).
    pub level: u8,
}

/// Why a trade is not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeRefusal {
    SoldOut,
    CannotPay,
    NoRoom,
    /// The villager has not reached the level of the offer.
    Locked,
}

const fn buys(item: ItemId, nb: u32, coins: u32, stock: u8, level: u8) -> Offer {
    Offer {
        cost: (item, nb),
        goods: Goods::Items(ItemId::Coin, coins),
        stock,
        level,
    }
}

const fn sells(item: ItemId, nb: u32, coins: u32, stock: u8, level: u8) -> Offer {
    Offer {
        cost: (ItemId::Coin, coins),
        goods: Goods::Items(item, nb),
        stock,
        level,
    }
}

// The offers of each profession, by the level they come at
const FARMER: [Offer; 6] = [
    buys(ItemId::Rye, 12, 1, 8, 1),
    sells(ItemId::RyeBread, 3, 1, 8, 1),
    buys(ItemId::Carrot, 10, 1, 8, 2),
    buys(ItemId::Potato, 10, 1, 8, 3),
    sells(ItemId::RoastBeef, 3, 2, 4, 4),
    sells(ItemId::ApplePie, 2, 3, 4, 5),
];
const SMITH: [Offer; 6] = [
    buys(ItemId::Coal, 8, 1, 8, 1),
    sells(ItemId::IronSword, 1, 5, 2, 1),
    buys(ItemId::IronIngot, 3, 2, 6, 2),
    sells(ItemId::IronPickaxe, 1, 6, 2, 3),
    sells(ItemId::IronChestplate, 1, 14, 1, 4),
    sells(ItemId::DiamondPickaxe, 1, 30, 1, 5),
];
const CARTOGRAPHER: [Offer; 6] = [
    buys(ItemId::Fiber, 12, 1, 6, 1),
    sells(ItemId::Torch, 8, 1, 6, 1),
    Offer {
        cost: (ItemId::Coin, 5),
        goods: Goods::Directions,
        stock: 2,
        level: 2,
    },
    buys(ItemId::Feather, 4, 1, 6, 3),
    sells(ItemId::EmptyMap, 1, 3, 2, 4),
    sells(ItemId::Compass, 1, 6, 1, 5),
];
const FISHER: [Offer; 6] = [
    buys(ItemId::RawRoach, 6, 1, 8, 1),
    sells(ItemId::FishingRod, 1, 3, 2, 1),
    buys(ItemId::RawPerch, 5, 1, 8, 2),
    sells(ItemId::FishChowder, 1, 2, 4, 3),
    buys(ItemId::RawEel, 3, 1, 6, 4),
    sells(ItemId::Boat, 1, 4, 1, 5),
];
const SHEPHERD: [Offer; 6] = [
    buys(ItemId::Wool, 8, 1, 8, 1),
    sells(ItemId::Bedroll, 1, 2, 4, 1),
    buys(ItemId::Leather, 3, 1, 6, 2),
    sells(ItemId::BlueWool, 2, 1, 6, 3),
    sells(ItemId::WhiteBanner, 1, 3, 2, 4),
    sells(ItemId::Saddle, 1, 8, 1, 5),
];
const LIBRARIAN: [Offer; 6] = [
    buys(ItemId::Paper, 12, 1, 8, 1),
    sells(ItemId::Book, 1, 2, 4, 1),
    buys(ItemId::Leather, 4, 1, 6, 2),
    sells(ItemId::Bookshelf, 1, 4, 2, 3),
    sells(ItemId::Lantern, 2, 1, 4, 4),
    sells(ItemId::Glowcrystal, 4, 6, 2, 5),
];
const HEALER: [Offer; 6] = [
    buys(ItemId::Berries, 16, 1, 8, 1),
    sells(ItemId::HealingPotion, 1, 3, 2, 1),
    buys(ItemId::Mushroom, 8, 1, 8, 2),
    sells(ItemId::RegenerationPotion, 1, 6, 2, 3),
    buys(ItemId::GnawerFang, 2, 1, 6, 4),
    sells(ItemId::FireResistancePotion, 1, 8, 1, 5),
];
const MASON: [Offer; 6] = [
    buys(ItemId::Clay, 10, 1, 8, 1),
    sells(ItemId::BrickWall, 8, 1, 6, 1),
    buys(ItemId::Cobblestone, 32, 1, 8, 2),
    sells(ItemId::PolishedStone, 8, 1, 6, 3),
    sells(ItemId::WhiteConcrete, 8, 2, 4, 4),
    sells(ItemId::Obsidian, 2, 6, 2, 5),
];

/// The most offers a profession has.
pub const MAX_OFFERS: usize = 6;

/// The offers of a villager of `kind`; none of any other mob.
pub fn offers(kind: MobKind) -> &'static [Offer] {
    match kind {
        MobKind::Farmer => &FARMER,
        MobKind::Smith => &SMITH,
        MobKind::Cartographer => &CARTOGRAPHER,
        MobKind::Fisher => &FISHER,
        MobKind::Shepherd => &SHEPHERD,
        MobKind::Librarian => &LIBRARIAN,
        MobKind::Healer => &HEALER,
        MobKind::Mason => &MASON,
        _ => &[],
    }
}

/// The professions, each with the name of its workstation in the content files: a villager
/// born in a village takes the profession of a workstation no villager of it works at, and the
/// houses of a new village are built with the workstation of their villager.
pub const PROFESSIONS: [(MobKind, &str); 8] = [
    (MobKind::Farmer, "compost_bin"),
    (MobKind::Smith, "smithing_bench"),
    (MobKind::Cartographer, "chart_table"),
    (MobKind::Fisher, "fish_smoker"),
    (MobKind::Shepherd, "weaving_loom"),
    (MobKind::Librarian, "reading_desk"),
    (MobKind::Healer, "remedy_table"),
    (MobKind::Mason, "stone_saw"),
];

/// The workstation of the villagers of `kind`, if the content defines it.
pub fn workstation(kind: MobKind) -> Option<BlockId> {
    let (_, name) = PROFESSIONS.iter().find(|(k, _)| *k == kind)?;
    BlockId::from_name(name)
}

/// The profession whose workstation is `block`.
pub fn profession_at(block: BlockId) -> Option<MobKind> {
    PROFESSIONS
        .iter()
        .find(|(_, name)| BlockId::from_name(name) == Some(block))
        .map(|(kind, _)| *kind)
}

/// The highest level of a villager.
pub const MAX_LEVEL: u8 = 5;

/// The experience a villager has at each level, from the first.
pub const LEVEL_EXPERIENCE: [u32; MAX_LEVEL as usize] = [0, 10, 35, 80, 150];

/// The level of a villager of `experience`, from 1 to `MAX_LEVEL`.
pub fn level_of(experience: u32) -> u8 {
    LEVEL_EXPERIENCE
        .iter()
        .filter(|&&needed| experience >= needed)
        .count() as u8
}

/// The experience a villager gains by making `offer`: more for the offers of its higher levels.
pub fn trade_experience(offer: &Offer) -> u32 {
    1 + 2 * u32::from(offer.level)
}

/// How many of `item` the slots of `inventory` hold.
pub fn held_count(inventory: &Inventory, item: ItemId) -> u32 {
    (0..MAX_INVENTORY_SLOTS)
        .filter_map(|slot| inventory.inner.get(&slot))
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

impl Offer {
    /// `inventory` once the cost is paid and the goods received.
    pub fn applied_to(&self, inventory: &Inventory) -> Result<Inventory, TradeRefusal> {
        let (item, mut left) = self.cost;
        if held_count(inventory, item) < left {
            return Err(TradeRefusal::CannotPay);
        }
        let mut after = inventory.clone();
        // The last slots first: the hotbar is kept as long as it can be
        for slot in (0..MAX_INVENTORY_SLOTS).rev() {
            let Some(stack) = after.inner.get_mut(&slot).filter(|s| s.item_id == item) else {
                continue;
            };
            let taken = stack.nb.min(left);
            stack.nb -= taken;
            left -= taken;
            if stack.nb == 0 {
                after.inner.remove(&slot);
            }
            if left == 0 {
                break;
            }
        }
        if let Goods::Items(item_id, nb) = self.goods {
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb,
            };
            if after.add_item_to_inventory(stack) > 0 {
                return Err(TradeRefusal::NoRoom);
            }
        }
        Ok(after)
    }
}

/// What a villager remembers.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Villager {
    /// The cell of its feet when it is at home; where it first stood, for one with no house.
    pub home: Option<IVec3>,
    /// How many times it made each offer since `day`.
    #[serde(default)]
    sold: Vec<u8>,
    /// The day it last restocked (`market_day`).
    #[serde(default)]
    day: u64,
    /// The experience it gained by trading, which raises its level (`level_of`). Saves from
    /// before the levels have none.
    #[serde(default)]
    pub experience: u32,
    /// The day it last had a child (`market_day`), plus one: 0 for never.
    #[serde(default)]
    pub bred: u64,
    /// Whether it trades, and stands still meanwhile. Neither saved nor sent.
    #[serde(skip)]
    pub trading: bool,
    /// Whether it goes home or stays there: the night. Neither saved nor sent.
    #[serde(skip)]
    pub homeward: bool,
    /// The cells left to walk through, the next one last. Neither saved nor sent.
    #[serde(skip)]
    pub route: Vec<IVec3>,
}

/// The day of `tick` for the trades, which starts at sunrise.
pub fn market_day(tick: u64) -> u64 {
    (tick + DAY_DURATION_IN_TICKS / 2) / DAY_DURATION_IN_TICKS
}

impl Villager {
    /// A villager whose home is the cell `home`.
    pub fn living_at(home: IVec3) -> Self {
        Self {
            home: Some(home),
            ..Self::default()
        }
    }

    /// Its level, from 1 to `MAX_LEVEL`.
    pub fn level(&self) -> u8 {
        level_of(self.experience)
    }

    /// How many times it makes each offer of `kind` before it restocks, on the day `day`.
    pub fn left(&self, kind: MobKind, day: u64) -> Vec<u8> {
        let sold = |offer: usize| match self.day == day {
            true => self.sold.get(offer).copied().unwrap_or(0),
            false => 0,
        };
        let offers = offers(kind).iter().enumerate();
        offers
            .map(|(i, offer)| offer.stock.saturating_sub(sold(i)))
            .collect()
    }

    /// Makes the offer `index` of `kind` to the holder of `inventory`, on the day `day`:
    /// nothing changes when it is refused.
    pub fn trade(
        &mut self,
        kind: MobKind,
        index: usize,
        day: u64,
        inventory: &mut Inventory,
    ) -> Result<Goods, TradeRefusal> {
        let offer = offers(kind).get(index).ok_or(TradeRefusal::SoldOut)?;
        if offer.level > self.level() {
            return Err(TradeRefusal::Locked);
        }
        if self.left(kind, day)[index] == 0 {
            return Err(TradeRefusal::SoldOut);
        }
        *inventory = offer.applied_to(inventory)?;
        self.experience += trade_experience(offer);
        if self.day != day {
            self.day = day;
            self.sold.clear();
        }
        self.sold.resize(offers(kind).len(), 0);
        self.sold[index] += 1;
        Ok(offer.goods)
    }
}

/// A trade, as the client shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TradeView {
    pub mob: MobId,
    pub kind: MobKind,
    /// How many times the villager still makes each of its offers today.
    pub left: Vec<u8>,
    /// Its level (`Villager::level`), which unlocks the offers of that level and below.
    pub level: u8,
    /// Its experience (`Villager::experience`).
    pub experience: u32,
    /// Whether the trade starts: an update of one the player has just closed opens nothing.
    pub opening: bool,
    /// The offers of a merchant of a mod (`players.open-trade`), in place of those of the
    /// profession of `kind`; none for a villager.
    pub own: Vec<OwnOffer>,
}

impl TradeView {
    /// The offers shown: the merchant's own, else those of the villager's profession.
    pub fn offers(&self) -> Vec<Offer> {
        match self.own.is_empty() {
            true => offers(self.kind).to_vec(),
            false => self.own.iter().map(|own| own.offer()).collect(),
        }
    }
}

/// An offer of a merchant of a mod (`players.open-trade`): its cost and its goods, made as
/// often as the player can pay, at any level.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnOffer {
    pub cost: (ItemId, u32),
    pub goods: (ItemId, u32),
}

impl OwnOffer {
    /// The offer, as a villager's.
    pub fn offer(self) -> Offer {
        Offer {
            cost: self.cost,
            goods: Goods::Items(self.goods.0, self.goods.1),
            stock: u8::MAX,
            level: 1,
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

    #[test]
    fn a_trade_takes_its_cost_gives_its_goods_and_is_limited_until_the_next_day() {
        let mut villager = Villager::default();
        let mut inventory = Inventory::new();
        let farmer = MobKind::Farmer;
        let rye = offers(farmer)[0];
        assert_eq!(
            villager.trade(farmer, 0, 3, &mut inventory),
            Err(TradeRefusal::CannotPay)
        );
        inventory.inner.insert(0, stack(ItemId::Rye, 64));
        inventory.inner.insert(20, stack(ItemId::Rye, 64));
        for made in 1..=u32::from(rye.stock) {
            assert!(villager.trade(farmer, 0, 3, &mut inventory).is_ok());
            assert_eq!(held_count(&inventory, ItemId::Coin), made);
            assert_eq!(held_count(&inventory, ItemId::Rye), 128 - 12 * made);
        }
        let before = inventory.clone();
        assert_eq!(
            villager.trade(farmer, 0, 3, &mut inventory),
            Err(TradeRefusal::SoldOut)
        );
        assert_eq!(
            villager.trade(farmer, 99, 3, &mut inventory),
            Err(TradeRefusal::SoldOut)
        );
        assert_eq!(inventory, before);
        assert_eq!(villager.left(farmer, 4)[0], rye.stock);
        // No room for the bread, whose coin is not taken
        for slot in 0..MAX_INVENTORY_SLOTS {
            inventory.inner.insert(slot, stack(ItemId::Dirt, 64));
        }
        inventory.inner.insert(0, stack(ItemId::Coin, 2));
        let before = inventory.clone();
        assert_eq!(
            villager.trade(farmer, 1, 4, &mut inventory),
            Err(TradeRefusal::NoRoom)
        );
        assert_eq!(inventory, before);
        // The stock is saved, the rest of what it does is not
        let saved: Villager = ron::from_str(&ron::to_string(&villager).unwrap()).unwrap();
        assert_eq!(saved, villager);
    }

    #[test]
    fn trading_raises_the_level_which_unlocks_the_next_offers() {
        let mut villager = Villager::default();
        let smith = MobKind::Smith;
        assert_eq!(villager.level(), 1);
        let mut inventory = Inventory::new();
        inventory.inner.insert(0, stack(ItemId::Coal, 64));
        inventory.inner.insert(1, stack(ItemId::IronIngot, 64));
        // The iron is bought from the second level
        assert_eq!(
            villager.trade(smith, 2, 0, &mut inventory),
            Err(TradeRefusal::Locked)
        );
        let mut day = 0;
        while villager.level() < 2 {
            if villager.trade(smith, 0, day, &mut inventory).is_err() {
                day += 1;
            }
        }
        assert_eq!(villager.experience, LEVEL_EXPERIENCE[1].next_multiple_of(3));
        assert!(villager.trade(smith, 2, day, &mut inventory).is_ok());
        assert_eq!(
            villager.trade(smith, 3, day, &mut inventory),
            Err(TradeRefusal::Locked)
        );
        // The experience is saved
        let saved: Villager = ron::from_str(&ron::to_string(&villager).unwrap()).unwrap();
        assert_eq!(saved.level(), villager.level());
        assert_eq!(saved.experience, villager.experience);
        // A save from before the levels starts at the first
        let old: Villager = ron::from_str("(home: None, sold: [], day: 3)").unwrap();
        assert_eq!(old.level(), 1);
        assert_eq!(level_of(u32::MAX), MAX_LEVEL);
    }

    #[test]
    fn every_level_brings_an_offer_and_every_profession_has_a_workstation() {
        for kind in MobKind::ALL.into_iter().filter(|kind| kind.is_villager()) {
            for level in 1..=MAX_LEVEL {
                assert!(
                    offers(kind).iter().any(|offer| offer.level == level),
                    "{kind:?} {level}"
                );
            }
            assert!(offers(kind).windows(2).all(|w| w[0].level <= w[1].level));
            assert!(PROFESSIONS.iter().any(|(k, _)| *k == kind), "{kind:?}");
            let station = workstation(kind).expect("a workstation in the content");
            assert_eq!(profession_at(station), Some(kind));
        }
        assert_eq!(profession_at(BlockId::Stone), None);
    }

    #[test]
    fn every_profession_buys_and_sells() {
        for kind in MobKind::ALL {
            let offers = offers(kind);
            assert_eq!(offers.is_empty(), !kind.is_villager(), "{kind:?}");
            assert!(offers.len() <= MAX_OFFERS);
            if kind.is_villager() {
                assert!(offers.iter().any(|o| o.cost.0 == ItemId::Coin));
                assert!(offers.iter().any(|o| o.cost.0 != ItemId::Coin));
            }
        }
    }
}
