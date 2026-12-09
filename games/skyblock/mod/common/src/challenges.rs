//! The challenges of an island: the first tab of the merchant's shop, 24 of them in four tiers
//! (Novice, Artisan, Explorer, Master), a tier opening once [`TO_OPEN`] of the one before are
//! done. A **delivery** is an offer of the shop: its cost the items asked, its goods the reward.
//! A **milestone** is reached by itself (a furnace placed, a level, a tier of the forge...): the
//! gameplay looks at its island each second and shows it done or to do. Each is done once per
//! team, and its points go to the island's level.

/// The tiers, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Novice,
    Artisan,
    Explorer,
    Master,
}

impl Tier {
    pub const ALL: [Tier; 4] = [Tier::Novice, Tier::Artisan, Tier::Explorer, Tier::Master];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn key(self) -> &'static str {
        match self {
            Tier::Novice => "skyblock.tier.novice",
            Tier::Artisan => "skyblock.tier.artisan",
            Tier::Explorer => "skyblock.tier.explorer",
            Tier::Master => "skyblock.tier.master",
        }
    }

    /// The points each challenge of the tier adds to the island (100 a level).
    pub fn points(self) -> u32 {
        match self {
            Tier::Novice => 50,
            Tier::Artisan => 100,
            Tier::Explorer => 150,
            Tier::Master => 250,
        }
    }
}

/// The challenges of a tier done that open the next one.
pub const TO_OPEN: usize = 4;

/// What a challenge asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// Items brought to the merchant, taken by him.
    Deliver(&'static str, u32),
    /// A block of this name placed by the team in its zone.
    Place(&'static str),
    /// The island at this level.
    Level(u32),
    /// The forge at this tier.
    Forge(u8),
    /// The upgrade Expansion at this level.
    Expansion(u8),
    /// This many animals (cows, chickens, sheep) on the island.
    Animals(u32),
}

impl Goal {
    pub fn is_delivery(self) -> bool {
        matches!(self, Goal::Deliver(..))
    }

    /// The item the shop draws as its cost, and its count: the items asked, or a sign of the
    /// milestone (it is never paid).
    pub fn icon(self) -> (&'static str, u32) {
        match self {
            Goal::Deliver(item, n) => (item, n),
            Goal::Place(block) => (block, 1),
            Goal::Level(n) => ("grass", n),
            Goal::Forge(n) => ("furnace", u32::from(n)),
            Goal::Expansion(n) => ("dirt", u32::from(n)),
            Goal::Animals(n) => ("sheep_spawn_egg", n),
        }
    }
}

/// A challenge: its offer's id, its tier, its name (`skyblock.challenge.<name>`), what it asks
/// and what it gives (an item and how many) besides its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub id: u32,
    pub tier: Tier,
    pub name: &'static str,
    pub goal: Goal,
    pub reward: (&'static str, u32),
}

impl Challenge {
    /// The key of its name.
    pub fn key(&self) -> String {
        format!("skyblock.challenge.{}", self.name)
    }

    /// The key of what a milestone asks, under its name in the shop.
    pub fn goal_key(&self) -> String {
        format!("skyblock.challenge.{}.goal", self.name)
    }

    pub fn points(&self) -> u32 {
        self.tier.points()
    }

    /// Its index in [`CHALLENGES`], the bit of a set of them.
    pub fn index(&self) -> usize {
        (self.id - FIRST_ID) as usize
    }
}

/// The id of the first challenge: the offers of the shop below it are its wares.
pub const FIRST_ID: u32 = 101;

const fn c(
    id: u32,
    tier: Tier,
    name: &'static str,
    goal: Goal,
    reward: (&'static str, u32),
) -> Challenge {
    Challenge {
        id,
        tier,
        name,
        goal,
        reward,
    }
}

use Goal::*;
use Tier::*;

/// Every challenge, by tier, their ids following each other from [`FIRST_ID`].
pub const CHALLENGES: [Challenge; 24] = [
    c(
        101,
        Novice,
        "stonecutter",
        Deliver("cobblestone", 64),
        ("sky_coin", 8),
    ),
    c(
        102,
        Novice,
        "lumberjack",
        Deliver("oak_log", 8),
        ("spruce_sapling", 2),
    ),
    c(103, Novice, "first_fire", Place("furnace"), ("torch", 8)),
    c(104, Novice, "farmer", Deliver("rye", 16), ("carrot", 4)),
    c(105, Novice, "first_forge", Forge(1), ("compost", 4)),
    c(106, Novice, "homestead", Level(1), ("dirt", 16)),
    c(
        107,
        Artisan,
        "smith",
        Deliver("iron_ingot", 8),
        ("water_bucket", 1),
    ),
    c(
        108,
        Artisan,
        "baker",
        Deliver("rye_bread", 8),
        ("compost", 8),
    ),
    c(109, Artisan, "herder", Animals(2), ("sheep_spawn_egg", 1)),
    c(
        110,
        Artisan,
        "collier",
        Deliver("coal", 16),
        ("sky_coin", 10),
    ),
    c(111, Artisan, "storekeeper", Place("chest"), ("sand", 16)),
    c(112, Artisan, "bellows", Forge(2), ("sky_coin", 10)),
    c(
        113,
        Explorer,
        "goldsmith",
        Deliver("gold_ingot", 8),
        ("sky_coin", 16),
    ),
    c(
        114,
        Explorer,
        "coppersmith",
        Deliver("copper_ingot", 16),
        ("sky_coin", 12),
    ),
    c(
        115,
        Explorer,
        "tinsmith",
        Deliver("tin_ingot", 8),
        ("sky_coin", 12),
    ),
    c(
        116,
        Explorer,
        "gardener",
        Deliver("carrot", 32),
        ("apple_sapling", 1),
    ),
    c(117, Explorer, "surveyor", Expansion(1), ("iron_block", 1)),
    c(118, Explorer, "rising", Level(10), ("gold_block", 1)),
    c(
        119,
        Master,
        "diamond_island",
        Place("diamond_block"),
        ("sky_coin", 20),
    ),
    c(
        120,
        Master,
        "jeweller",
        Deliver("diamond", 8),
        ("diamond_block", 1),
    ),
    c(121, Master, "great_forge", Forge(4), ("gold_block", 1)),
    c(122, Master, "horizon", Expansion(2), ("diamond", 2)),
    c(123, Master, "sky_high", Level(25), ("diamond_block", 1)),
    c(
        124,
        Master,
        "harvest",
        Deliver("potato", 64),
        ("gold_block", 1),
    ),
];

/// The challenge of an offer's id.
pub fn of(id: u32) -> Option<&'static Challenge> {
    CHALLENGES.iter().find(|c| c.id == id)
}

/// A set of challenges done, a bit each by [`Challenge::index`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Done(pub u32);

impl Done {
    pub fn has(self, c: &Challenge) -> bool {
        self.0 & (1 << c.index()) != 0
    }

    pub fn add(&mut self, c: &Challenge) {
        self.0 |= 1 << c.index();
    }

    pub fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// The challenges of `tier` done.
    pub fn in_tier(self, tier: Tier) -> usize {
        CHALLENGES
            .iter()
            .filter(|c| c.tier == tier && self.has(c))
            .count()
    }

    /// The tiers open: the Novice always, each next one once [`TO_OPEN`] of the one before are
    /// done.
    pub fn open_tiers(self) -> usize {
        let mut open = 1;
        while open < Tier::ALL.len() && self.in_tier(Tier::ALL[open - 1]) >= TO_OPEN {
            open += 1;
        }
        open
    }

    pub fn is_open(self, tier: Tier) -> bool {
        tier.index() < self.open_tiers()
    }

    /// The challenges open and not done, in their order: what the side panel shows next.
    pub fn next(self) -> impl Iterator<Item = &'static Challenge> {
        CHALLENGES
            .iter()
            .filter(move |c| self.is_open(c.tier) && !self.has(c))
    }
}

/// What an island has, that the milestones read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress<'a> {
    pub level: u32,
    pub forge: u8,
    pub expansion: u8,
    pub animals: u32,
    /// The names of the blocks of [`Goal::Place`] the team placed.
    pub placed: &'a [String],
}

impl Goal {
    /// Whether the milestone is reached by an island with `progress`; never for a delivery.
    pub fn reached(self, progress: &Progress) -> bool {
        match self {
            Deliver(..) => false,
            Place(block) => progress.placed.iter().any(|b| b == block),
            Level(n) => progress.level >= n,
            Forge(n) => progress.forge >= n,
            Expansion(n) => progress.expansion >= n,
            Animals(n) => progress.animals >= n,
        }
    }
}

/// The blocks the milestones of [`Goal::Place`] wait for.
pub fn placed_goals() -> impl Iterator<Item = &'static str> {
    CHALLENGES.iter().filter_map(|c| match c.goal {
        Place(block) => Some(block),
        _ => None,
    })
}
