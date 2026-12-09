//! The merchant's shop: what he buys (Sell), what he sells (Buy), the upgrades of the island and
//! the blocks of the showcase, each paid in sky coins. A ware has a number, the id of its offer,
//! which the command `/buy` takes. The tabs are listed in [`Tab::ALL`]: a tab is added there and
//! in [`Ware::tab`]. The tab of the challenges (with the sky's order) comes first, and the
//! travelling merchant's last while he stays: the gameplay makes both (`challenges`,
//! `timeline`).

use serde::{Deserialize, Serialize};

use crate::{roman, MAX_FORGE, ZONE_RADII};

/// The currency of the merchants.
pub const COIN: &str = "sky_coin";

/// The tabs of the shop, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Challenges,
    Sell,
    Buy,
    Upgrades,
    Showcase,
    Traveller,
}

impl Tab {
    /// The tabs of the wares, in their order.
    pub const ALL: [Tab; 4] = [Tab::Sell, Tab::Buy, Tab::Upgrades, Tab::Showcase];

    pub fn key(self) -> &'static str {
        match self {
            Tab::Challenges => "skyblock.tab.challenges",
            Tab::Sell => "skyblock.tab.sell",
            Tab::Buy => "skyblock.tab.buy",
            Tab::Upgrades => "skyblock.tab.upgrades",
            Tab::Showcase => "skyblock.tab.showcase",
            Tab::Traveller => "skyblock.tab.traveller",
        }
    }

    /// The item drawn before it.
    pub fn icon(self) -> &'static str {
        match self {
            Tab::Challenges => "book",
            Tab::Sell => COIN,
            Tab::Buy => "oak_sapling",
            Tab::Upgrades => "furnace",
            Tab::Showcase => "diamond_block",
            Tab::Traveller => "diamond_pickaxe",
        }
    }
}

/// The animals the merchant calls onto the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animal {
    Cow,
    Chicken,
    Sheep,
}

impl Animal {
    /// The kind of mob it is.
    pub fn mob(self) -> &'static str {
        match self {
            Animal::Cow => "cow",
            Animal::Chicken => "chicken",
            Animal::Sheep => "sheep",
        }
    }
}

/// The upgrades of an island, bought for its team and kept for the round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upgrades {
    /// The tier of the forge, 0 to 4: the ores the generator's cobblestone may turn into.
    pub forge: u8,
    /// The upgrade Expansion, 0 to 2: the build zone's radius.
    pub expansion: u8,
    /// The upgrade Fertile winds, 0 to 2: the crops and saplings of the island grow faster.
    pub winds: u8,
}

/// The coins each level of an upgrade costs, the last its top.
pub const FORGE_COSTS: [u32; MAX_FORGE] = [8, 20, 40, 70];
pub const EXPANSION_COSTS: [u32; ZONE_RADII.len() - 1] = [15, 35];
pub const WINDS_COSTS: [u32; 2] = [12, 30];

/// The seconds between two gusts of the Fertile winds at each of their levels (1 and 2): each
/// gust grows every crop of the island a stage, and each sapling into its tree one time in
/// `SAPLING_ODDS`.
pub const WINDS_SECS: [u64; 2] = [20, 10];
pub const SAPLING_ODDS: u32 = 3;

/// What the shop deals in. Its number is the id of its offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ware {
    // what the merchant buys
    SellCobblestone = 1,
    SellLogs,
    SellPlanks,
    SellRye,
    SellCarrots,
    SellPotatoes,
    SellBerries,
    SellCactus,
    SellCoal,
    SellCopper,
    SellTin,
    SellIron,
    SellGold,
    SellDiamond,
    // what he sells
    SpruceSapling = 21,
    AcaciaSapling,
    JungleSapling,
    WillowSapling,
    AppleSapling,
    RyeSeeds,
    Carrots,
    Potatoes,
    BerryBush,
    Cactus,
    Compost,
    Dirt,
    Sand,
    WaterBucket,
    LavaBucket,
    Torches,
    Cow,
    Chicken,
    Sheep,
    // the upgrades of the island
    Forge = 51,
    Expansion,
    Winds,
    // the showcase
    IronBlock = 61,
    GoldBlock,
    DiamondBlock,
}

/// Every ware, in the order of their tabs.
pub const WARES: [Ware; 39] = [
    Ware::SellCobblestone,
    Ware::SellLogs,
    Ware::SellPlanks,
    Ware::SellRye,
    Ware::SellCarrots,
    Ware::SellPotatoes,
    Ware::SellBerries,
    Ware::SellCactus,
    Ware::SellCoal,
    Ware::SellCopper,
    Ware::SellTin,
    Ware::SellIron,
    Ware::SellGold,
    Ware::SellDiamond,
    Ware::SpruceSapling,
    Ware::AcaciaSapling,
    Ware::JungleSapling,
    Ware::WillowSapling,
    Ware::AppleSapling,
    Ware::RyeSeeds,
    Ware::Carrots,
    Ware::Potatoes,
    Ware::BerryBush,
    Ware::Cactus,
    Ware::Compost,
    Ware::Dirt,
    Ware::Sand,
    Ware::WaterBucket,
    Ware::LavaBucket,
    Ware::Torches,
    Ware::Cow,
    Ware::Chicken,
    Ware::Sheep,
    Ware::Forge,
    Ware::Expansion,
    Ware::Winds,
    Ware::IronBlock,
    Ware::GoldBlock,
    Ware::DiamondBlock,
];

/// What an offer does: the goods it gives, an animal it calls, or an upgrade it buys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal {
    Item,
    Animal(Animal),
    Upgrade,
}

/// An offer of the shop to a team holding `Upgrades`: what it gives (an item and how many, the
/// icon of an animal or of an upgrade), its name and a line under it (keys of the language files,
/// with a parameter), its cost (an item and how many), and whether it can be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub ware: Ware,
    pub goods: &'static str,
    pub count: u32,
    pub name: &'static str,
    pub note: (&'static str, String),
    pub cost: (&'static str, u32),
    pub enabled: bool,
    pub deal: Deal,
}

impl Ware {
    /// Its id, which `/buy` takes, and the ware of an id.
    pub fn id(self) -> u32 {
        self as u32
    }

    pub fn of(id: u32) -> Option<Ware> {
        WARES.iter().copied().find(|ware| ware.id() == id)
    }

    pub fn tab(self) -> Tab {
        match self.id() {
            1..=20 => Tab::Sell,
            21..=50 => Tab::Buy,
            51..=60 => Tab::Upgrades,
            _ => Tab::Showcase,
        }
    }

    /// The key of its name.
    pub fn key(self) -> &'static str {
        use Ware::*;
        match self {
            SellCobblestone => "skyblock.ware.cobblestone",
            SellLogs => "skyblock.ware.logs",
            SellPlanks => "skyblock.ware.planks",
            SellRye => "skyblock.ware.rye",
            SellCarrots => "skyblock.ware.carrots",
            SellPotatoes => "skyblock.ware.potatoes",
            SellBerries => "skyblock.ware.berries",
            SellCactus => "skyblock.ware.cactus",
            SellCoal => "skyblock.ware.coal",
            SellCopper => "skyblock.ware.copper",
            SellTin => "skyblock.ware.tin",
            SellIron => "skyblock.ware.iron",
            SellGold => "skyblock.ware.gold",
            SellDiamond => "skyblock.ware.diamond",
            SpruceSapling => "skyblock.ware.spruce_sapling",
            AcaciaSapling => "skyblock.ware.acacia_sapling",
            JungleSapling => "skyblock.ware.jungle_sapling",
            WillowSapling => "skyblock.ware.willow_sapling",
            AppleSapling => "skyblock.ware.apple_sapling",
            RyeSeeds => "skyblock.ware.rye_seeds",
            Carrots => "skyblock.ware.carrots",
            Potatoes => "skyblock.ware.potatoes",
            BerryBush => "skyblock.ware.berry_bush",
            Cactus => "skyblock.ware.cactus",
            Compost => "skyblock.ware.compost",
            Dirt => "skyblock.ware.dirt",
            Sand => "skyblock.ware.sand",
            WaterBucket => "skyblock.ware.water_bucket",
            LavaBucket => "skyblock.ware.lava_bucket",
            Torches => "skyblock.ware.torches",
            Cow => "skyblock.ware.cow",
            Chicken => "skyblock.ware.chicken",
            Sheep => "skyblock.ware.sheep",
            Forge => "skyblock.ware.forge",
            Expansion => "skyblock.ware.expansion",
            Winds => "skyblock.ware.winds",
            IronBlock => "skyblock.ware.iron_block",
            GoldBlock => "skyblock.ware.gold_block",
            DiamondBlock => "skyblock.ware.diamond_block",
        }
    }

    /// What the merchant pays for it, when he buys it: the item, how many, and the coins.
    pub fn sale(self) -> Option<(&'static str, u32, u32)> {
        use Ware::*;
        Some(match self {
            SellCobblestone => ("cobblestone", 16, 2),
            SellLogs => ("oak_log", 8, 2),
            SellPlanks => ("oak_planks", 32, 2),
            SellRye => ("rye", 8, 2),
            SellCarrots => ("carrot", 8, 3),
            SellPotatoes => ("potato", 8, 3),
            SellBerries => ("berries", 8, 2),
            SellCactus => ("cactus", 8, 3),
            SellCoal => ("coal", 4, 2),
            SellCopper => ("copper_ingot", 2, 2),
            SellTin => ("tin_ingot", 2, 3),
            SellIron => ("iron_ingot", 1, 3),
            SellGold => ("gold_ingot", 1, 5),
            SellDiamond => ("diamond", 1, 12),
            _ => return None,
        })
    }

    /// What the merchant sells, when he does: the goods, how many, and their price in coins.
    pub fn purchase(self) -> Option<(&'static str, u32, u32)> {
        use Ware::*;
        Some(match self {
            SpruceSapling => ("spruce_sapling", 1, 4),
            AcaciaSapling => ("acacia_sapling", 1, 4),
            JungleSapling => ("jungle_sapling", 1, 4),
            WillowSapling => ("willow_sapling", 1, 4),
            AppleSapling => ("apple_sapling", 1, 6),
            RyeSeeds => ("rye", 4, 1),
            Carrots => ("carrot", 2, 2),
            Potatoes => ("potato", 2, 2),
            BerryBush => ("berry_bush", 1, 3),
            Cactus => ("cactus", 1, 3),
            Compost => ("compost", 4, 2),
            Dirt => ("dirt", 8, 2),
            Sand => ("sand", 8, 3),
            WaterBucket => ("water_bucket", 1, 6),
            LavaBucket => ("lava_bucket", 1, 10),
            Torches => ("torch", 8, 2),
            Cow => ("cow_spawn_egg", 1, 12),
            Chicken => ("chicken_spawn_egg", 1, 8),
            Sheep => ("sheep_spawn_egg", 1, 12),
            IronBlock => ("iron_block", 1, 12),
            GoldBlock => ("gold_block", 1, 25),
            DiamondBlock => ("diamond_block", 1, 80),
            _ => return None,
        })
    }

    /// The animal it calls onto the island.
    pub fn animal(self) -> Option<Animal> {
        match self {
            Ware::Cow => Some(Animal::Cow),
            Ware::Chicken => Some(Animal::Chicken),
            Ware::Sheep => Some(Animal::Sheep),
            _ => None,
        }
    }

    /// Its offer to a team holding `up`.
    pub fn offer(self, up: &Upgrades) -> Offer {
        let plain = |goods, count, cost, note: &'static str| Offer {
            ware: self,
            goods,
            count,
            name: self.key(),
            note: (note, String::new()),
            cost,
            enabled: true,
            deal: Deal::Item,
        };
        if let Some((item, count, coins)) = self.sale() {
            return plain(COIN, coins, (item, count), "skyblock.note.sell");
        }
        // an upgrade of levels: the next one, or the last greyed once it is had
        let tiered = |goods, level: u8, costs: &[u32]| {
            let cost = costs.get(level as usize).copied();
            Offer {
                note: match cost {
                    Some(_) => (
                        "skyblock.note.tier",
                        roman(u32::from(level) + 1).to_string(),
                    ),
                    None => ("skyblock.note.max", String::new()),
                },
                enabled: cost.is_some(),
                deal: Deal::Upgrade,
                ..plain(goods, 1, (COIN, cost.unwrap_or(0)), "")
            }
        };
        match self {
            Ware::Forge => tiered("furnace", up.forge, &FORGE_COSTS),
            Ware::Expansion => tiered("grass", up.expansion, &EXPANSION_COSTS),
            Ware::Winds => tiered("compost", up.winds, &WINDS_COSTS),
            _ => {
                let (goods, count, coins) = self.purchase().unwrap_or((COIN, 1, 0));
                let (note, deal) = match self.animal() {
                    Some(animal) => ("skyblock.note.animal", Deal::Animal(animal)),
                    None if self.tab() == Tab::Showcase => ("skyblock.note.showcase", Deal::Item),
                    None => ("", Deal::Item),
                };
                Offer {
                    deal,
                    ..plain(goods, count, (COIN, coins), note)
                }
            }
        }
    }
}
