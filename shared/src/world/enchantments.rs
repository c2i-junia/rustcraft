//! The enchantments: what a piece of equipment may carry, how far, for how many levels of
//! experience, and what it does. They are part of the type of the stack (`ItemType::Enchanted`),
//! with its wear, so that they follow it wherever it goes. The engraving table puts them there
//! (`players::enchanting`); only the server does.

use serde::{Deserialize, Serialize};

use super::{ItemId, ItemName, ItemStack, ItemType, ToolKind};
use crate::players::armour::ArmourPiece;

/// The most levels an enchantment has (`Enchantment::max_level`).
pub const MAX_ENCHANTMENT_LEVEL: u32 = 3;
/// What efficiency adds to the speed of a tool at each level, in percent.
const EFFICIENCY_PER_LEVEL: u32 = 50;
/// What durability adds to the durability of an item at each level, in percent.
const DURABILITY_PER_LEVEL: u32 = 50;
/// The points of health sharpness and bow power add to a hit at each level.
const DAMAGE_PER_LEVEL: u32 = 1;
/// The percentage of a hit each level of protection of a piece worn absorbs.
pub const PROTECTION_PER_LEVEL: u32 = 1;
/// The seconds each level of lure takes off the wait for a bite.
pub const LURE_SECONDS_PER_LEVEL: u32 = 4;
/// The share of the catches each level of luck turns into treasures, in percent.
pub const LUCK_PER_LEVEL: u32 = 4;
/// What each level of respiration adds to the time the air lasts, in percent.
const RESPIRATION_PER_LEVEL: u32 = 100;
/// The share of the damage of a fall each level of cushioning takes off, in percent.
pub const CUSHIONING_PER_LEVEL: u32 = 25;
/// What each level of knockback adds to the push of a blow, in percent.
pub const KNOCKBACK_PER_LEVEL: u32 = 60;
/// The points of health each level of thorns of a piece worn takes from a mob that strikes.
pub const THORNS_PER_LEVEL: u32 = 1;
/// The share of the damage of a blow each level of life steal gives back to the striker, in
/// percent.
pub const LIFE_STEAL_PER_LEVEL: u32 = 15;
/// The points of fire damage each level of flame adds to an arrow, and the seconds it sets a
/// player burning.
pub const FLAME_PER_LEVEL: u32 = 2;
/// The chance each level of plunder gives a slain mob to drop its loot once more, in percent.
pub const PLUNDER_PER_LEVEL: u32 = 33;

/// Append only, at most 16: stacks and inputs store the position of the variant, and
/// `Enchantments` two bits of each. Bump `PROTOCOL_ID` with any change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Enchantment {
    Efficiency,
    Durability,
    Sharpness,
    Protection,
    BowPower,
    /// A fishing rod: the fish bite sooner.
    Lure,
    /// A fishing rod: more treasures, fewer fish.
    Luck,
    /// A helmet: the air lasts longer under water.
    Respiration,
    /// Boots: a fall hurts less.
    Cushioning,
    /// A sword, a spear or a mace: a blow throws the mob further.
    Knockback,
    /// Armour: a mob that strikes the player is hurt back.
    Thorns,
    /// Rare: a sword or a spear gives back health from its blows.
    LifeSteal,
    /// Rare: a hoe reaps the ripe crops around the one it breaks.
    Reaping,
    /// Rare: a bow shoots burning arrows.
    Flame,
    /// Rare: a sword or a spear makes the mobs it slays drop more.
    Plunder,
}

impl Enchantment {
    /// Every enchantment, in the order they are listed.
    pub const ALL: [Enchantment; 15] = [
        Self::Efficiency,
        Self::Sharpness,
        Self::Knockback,
        Self::BowPower,
        Self::Lure,
        Self::Luck,
        Self::Protection,
        Self::Respiration,
        Self::Cushioning,
        Self::Thorns,
        Self::Durability,
        Self::LifeSteal,
        Self::Plunder,
        Self::Flame,
        Self::Reaping,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Efficiency => "Efficiency",
            Self::Durability => "Durability",
            Self::Sharpness => "Sharpness",
            Self::Protection => "Protection",
            Self::BowPower => "Bow Power",
            Self::Lure => "Lure",
            Self::Luck => "Angler's Luck",
            Self::Respiration => "Respiration",
            Self::Cushioning => "Cushioning",
            Self::Knockback => "Knockback",
            Self::Thorns => "Thorns",
            Self::LifeSteal => "Life Steal",
            Self::Reaping => "Reaping",
            Self::Flame => "Flame",
            Self::Plunder => "Plunder",
        }
    }

    /// Its name and its level, as a player reads them: "Efficiency II".
    pub fn title(self, level: u32) -> String {
        let numeral = ["", " I", " II", " III"];
        let numeral = numeral.get(level as usize).copied().unwrap_or_default();
        format!("{}{numeral}", self.name())
    }

    /// The most levels it has.
    pub fn max_level(self) -> u32 {
        match self {
            Self::Flame => 1,
            Self::LifeSteal | Self::Reaping => 2,
            _ => MAX_ENCHANTMENT_LEVEL,
        }
    }

    /// The scroll that teaches it, for a rare one: the engraving table offers it only to a
    /// player who carries one, and each level spends one. The scrolls are found in the
    /// containers of the dungeons only (`structure_loot`).
    pub fn scroll(self) -> Option<ItemId> {
        Some(match self {
            Self::LifeSteal => ItemId::LifeStealScroll,
            Self::Reaping => ItemId::ReapingScroll,
            Self::Flame => ItemId::FlameScroll,
            Self::Plunder => ItemId::PlunderScroll,
            _ => return None,
        })
    }

    pub fn is_rare(self) -> bool {
        self.scroll().is_some()
    }

    /// The rare enchantment `item` teaches, if it is a scroll.
    pub fn of_scroll(item: ItemId) -> Option<Enchantment> {
        Self::ALL
            .into_iter()
            .find(|enchantment| enchantment.scroll() == Some(item))
    }

    /// The number its effect is measured by at `level`: percent of speed, of durability or
    /// absorbed, or points of damage.
    pub fn amount(self, level: u32) -> u32 {
        level
            * match self {
                Self::Efficiency => EFFICIENCY_PER_LEVEL,
                Self::Durability => DURABILITY_PER_LEVEL,
                Self::Sharpness | Self::BowPower => DAMAGE_PER_LEVEL,
                Self::Protection => PROTECTION_PER_LEVEL,
                Self::Lure => LURE_SECONDS_PER_LEVEL,
                Self::Luck => LUCK_PER_LEVEL,
                Self::Respiration => RESPIRATION_PER_LEVEL,
                Self::Cushioning => CUSHIONING_PER_LEVEL,
                Self::Knockback => KNOCKBACK_PER_LEVEL,
                Self::Thorns => THORNS_PER_LEVEL,
                Self::LifeSteal => LIFE_STEAL_PER_LEVEL,
                Self::Reaping => 1,
                Self::Flame => FLAME_PER_LEVEL,
                Self::Plunder => PLUNDER_PER_LEVEL,
            }
    }

    /// What it does at `level`, in a few words.
    pub fn effect(self, level: u32) -> String {
        let n = self.amount(level);
        match self {
            Self::Efficiency => format!("+{n} % mining speed"),
            Self::Durability => format!("+{n} % durability"),
            Self::Sharpness => format!("+{n} damage"),
            Self::Protection => format!("+{n} % absorbed"),
            Self::BowPower => format!("+{n} arrow damage"),
            Self::Lure => format!("bites {n} s sooner"),
            Self::Luck => format!("+{n} % treasures"),
            Self::Respiration => format!("+{n} % air"),
            Self::Cushioning => format!("-{n} % fall damage"),
            Self::Knockback => format!("+{n} % knockback"),
            Self::Thorns => format!("{n} damage to attackers"),
            Self::LifeSteal => format!("{n} % of a blow healed"),
            Self::Reaping => format!("reaps {n} blocks around"),
            Self::Flame => format!("+{n} fire damage"),
            Self::Plunder => format!("{n} % more loot"),
        }
    }

    /// Whether `item` may carry it.
    pub fn fits(self, item: ItemId) -> bool {
        let tool = item.tool().map(|tool| tool.kind);
        let blade = item == ItemId::Spear || tool == Some(ToolKind::Sword);
        let piece = item.armour().map(|armour| armour.piece);
        match self {
            Self::Efficiency => matches!(
                tool,
                Some(ToolKind::Pickaxe | ToolKind::Axe | ToolKind::Shovel | ToolKind::Hoe)
            ),
            Self::Durability => item.durability().is_some(),
            Self::Sharpness => {
                item == ItemId::Spear || matches!(tool, Some(ToolKind::Sword | ToolKind::Axe))
            }
            Self::Protection | Self::Thorns => piece.is_some(),
            Self::BowPower | Self::Flame => item == ItemId::Bow,
            Self::Lure | Self::Luck => item == ItemId::FishingRod,
            Self::Respiration => piece == Some(ArmourPiece::Helmet),
            Self::Cushioning => piece == Some(ArmourPiece::Boots),
            Self::Knockback => blade || item == ItemId::Mace,
            Self::LifeSteal | Self::Plunder => blade,
            Self::Reaping => tool == Some(ToolKind::Hoe),
        }
    }
}

/// The levels of experience it takes to bring an enchantment to `level`.
pub fn enchantment_cost(level: u32) -> u32 {
    match level {
        0 => 0,
        1 => 3,
        2 => 5,
        _ => 8,
    }
}

/// The level of each enchantment of an item, 2 bits each. Bincode writes it as a varint, so the
/// stacks saved when it was a `u16` read the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Enchantments(u32);

impl Enchantments {
    pub fn level(self, enchantment: Enchantment) -> u32 {
        (self.0 >> (2 * enchantment as u32)) & MAX_ENCHANTMENT_LEVEL
    }

    /// These, with `enchantment` at `level`.
    pub fn with(self, enchantment: Enchantment, level: u32) -> Self {
        let shift = 2 * enchantment as u32;
        let level = level.min(enchantment.max_level());
        Self(self.0 & !(3 << shift) | level << shift)
    }
}

impl ItemId {
    /// The enchantments the item may carry, in the order they are listed.
    pub fn enchantments(self) -> impl Iterator<Item = Enchantment> {
        Enchantment::ALL
            .into_iter()
            .filter(move |enchantment| enchantment.fits(self))
    }

    pub fn is_enchantable(self) -> bool {
        self.enchantments().next().is_some()
    }
}

impl ItemType {
    /// The wear of an item that wears.
    pub fn wear(self) -> Option<u32> {
        match self {
            Self::Tool { wear } | Self::Enchanted { wear, .. } | Self::Forged { wear, .. } => {
                Some(wear)
            }
            Self::Generic
            | Self::Block(_)
            | Self::Map { .. }
            | Self::Treasure { .. }
            | Self::Brewed { .. }
            | Self::Photo { .. }
            | Self::Banner { .. } => None,
        }
    }

    /// The same item, worn by `wear`.
    pub fn with_wear(self, wear: u32) -> Self {
        match self {
            Self::Enchanted { enchantments, .. } => Self::Enchanted { wear, enchantments },
            Self::Tool { .. } => Self::Tool { wear },
            Self::Forged {
                enchantments,
                repairs,
                name,
                ..
            } => Self::Forged {
                wear,
                enchantments,
                repairs,
                name,
            },
            other => other,
        }
    }

    /// The enchantments the item carries, none for one that carries none.
    pub fn enchantments(self) -> Enchantments {
        match self {
            Self::Enchanted { enchantments, .. } | Self::Forged { enchantments, .. } => {
                enchantments
            }
            _ => Enchantments::default(),
        }
    }

    /// How many times the item was repaired or merged at an anvil.
    pub fn repairs(self) -> u8 {
        match self {
            Self::Forged { repairs, .. } => repairs,
            _ => 0,
        }
    }

    /// The name an anvil gave the item, empty for none.
    pub fn name(self) -> ItemName {
        match self {
            Self::Forged { name, .. } => name,
            _ => ItemName::default(),
        }
    }

    /// The type of an item that wears, with all of this: the simplest variant that holds it, so
    /// that an item never worked at an anvil keeps the variant it had.
    pub fn worked(wear: u32, enchantments: Enchantments, repairs: u8, name: ItemName) -> Self {
        if repairs > 0 || !name.is_empty() {
            Self::Forged {
                wear,
                enchantments,
                repairs,
                name,
            }
        } else if enchantments != Enchantments::default() {
            Self::Enchanted { wear, enchantments }
        } else {
            Self::Tool { wear }
        }
    }
}

/// `value` with `percent` per level added.
fn raised(value: u32, percent: u32, level: u32) -> u32 {
    value * (100 + percent * level) / 100
}

impl ItemStack {
    /// The level of `enchantment` the stack carries, 0 for none.
    pub fn enchantment_level(&self, enchantment: Enchantment) -> u32 {
        if !enchantment.fits(self.item_id) {
            return 0;
        }
        self.item_type.enchantments().level(enchantment)
    }

    /// The enchantments the stack carries, with their levels.
    pub fn enchantments(&self) -> impl Iterator<Item = (Enchantment, u32)> + '_ {
        self.item_id
            .enchantments()
            .map(|enchantment| (enchantment, self.enchantment_level(enchantment)))
            .filter(|&(_, level)| level > 0)
    }

    pub fn is_enchanted(&self) -> bool {
        self.enchantments().next().is_some()
    }

    /// The stack with `enchantment` one level higher, its wear kept: `None` when it does not
    /// take it, or no further.
    pub fn enchanted(&self, enchantment: Enchantment) -> Option<ItemStack> {
        let level = self.enchantment_level(enchantment) + 1;
        if !enchantment.fits(self.item_id) || level > enchantment.max_level() {
            return None;
        }
        let kind = self.item_type;
        let carried = kind.enchantments();
        Some(ItemStack {
            item_type: ItemType::worked(
                kind.wear().unwrap_or(0),
                carried.with(enchantment, level),
                kind.repairs(),
                kind.name(),
            ),
            ..*self
        })
    }

    /// The wear at which this very item breaks: `ItemId::durability`, raised by its enchantment.
    pub fn durability(&self) -> Option<u32> {
        let level = self.enchantment_level(Enchantment::Durability);
        let durability = self.item_id.durability()?;
        Some(raised(durability, DURABILITY_PER_LEVEL, level))
    }

    /// The mining hits a hit of this very tool counts for, `speed` without its enchantment.
    pub fn mining_speed(&self, speed: u8) -> u8 {
        let level = self.enchantment_level(Enchantment::Efficiency);
        let speed = raised(u32::from(speed), EFFICIENCY_PER_LEVEL, level);
        u8::try_from(speed).unwrap_or(u8::MAX)
    }

    /// The points of health its enchantments add to a blow.
    pub fn bonus_blow_damage(&self) -> u32 {
        self.enchantment_level(Enchantment::Sharpness) * DAMAGE_PER_LEVEL
    }

    /// The points of health its enchantments add to an arrow it shoots.
    pub fn bonus_arrow_damage(&self) -> u32 {
        self.enchantment_level(Enchantment::BowPower) * DAMAGE_PER_LEVEL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_enchantment_keeps_its_level_beside_the_others_and_stops_at_its_last() {
        let mut all = Enchantments::default();
        for enchantment in Enchantment::ALL {
            all = all.with(enchantment, MAX_ENCHANTMENT_LEVEL);
        }
        for enchantment in Enchantment::ALL {
            assert_eq!(
                all.level(enchantment),
                enchantment.max_level(),
                "{enchantment:?}"
            );
            assert!(enchantment.max_level() <= MAX_ENCHANTMENT_LEVEL);
            assert_eq!(enchantment.is_rare(), enchantment.scroll().is_some());
            assert!(
                ItemId::all().any(|item| enchantment.fits(item)),
                "{enchantment:?}"
            );
        }
        // however many there are: each has its own 2 bits in the u32 of `Enchantments`
        let mut bits = 0_u32;
        for enchantment in Enchantment::ALL {
            let shift = 2 * enchantment as u32;
            assert!(shift + 2 <= u32::BITS, "{enchantment:?} leaves the u32");
            assert_eq!(bits & (3 << shift), 0, "{enchantment:?} shares its bits");
            bits |= 3 << shift;
        }
        // The stacks saved with the levels in a u16 read the same
        let old: u16 = 0b11_01;
        let bytes = crate::game_message_to_payload(old);
        let read = crate::payload_to_game_message::<Enchantments>(&bytes).unwrap();
        assert_eq!(read.level(Enchantment::Efficiency), 1);
        assert_eq!(read.level(Enchantment::Durability), 3);
        // A sword takes five, a helmet four
        assert_eq!(ItemId::IronSword.enchantments().count(), 5);
        assert_eq!(ItemId::IronHelmet.enchantments().count(), 4);
        let flame = ItemStack {
            item_id: ItemId::Bow,
            item_type: ItemType::Tool { wear: 0 },
            nb: 1,
        }
        .enchanted(Enchantment::Flame)
        .unwrap();
        assert_eq!(flame.enchanted(Enchantment::Flame), None);
    }

    #[test]
    fn an_enchantment_rises_to_its_last_level_on_what_takes_it_and_keeps_the_wear() {
        let mut axe = ItemStack {
            item_id: ItemId::IronAxe,
            item_type: ItemType::Tool { wear: 40 },
            nb: 1,
        };
        assert_eq!(axe.enchanted(Enchantment::Protection), None);
        for level in 1..=MAX_ENCHANTMENT_LEVEL {
            axe = axe.enchanted(Enchantment::Efficiency).unwrap();
            axe = axe.enchanted(Enchantment::Durability).unwrap();
            assert_eq!(axe.enchantment_level(Enchantment::Efficiency), level);
        }
        assert_eq!(axe.enchanted(Enchantment::Efficiency), None);
        assert_eq!(axe.enchantment_level(Enchantment::Sharpness), 0);
        assert_eq!(axe.item_type.wear(), Some(40));
        assert_eq!(axe.durability(), Some(625));
        assert_eq!(axe.mining_speed(6), 15);
        // As a save holds it, in RON, and a chest file, in bincode
        let text = ron::to_string(&axe).unwrap();
        assert_eq!(ron::from_str::<ItemStack>(&text).unwrap(), axe);
        let bytes = crate::game_message_to_payload(axe);
        assert_eq!(
            crate::payload_to_game_message::<ItemStack>(&bytes).unwrap(),
            axe
        );
    }
}
