//! What the bots of Skyblock read of an island: where they stand to mine the generator, the
//! cells they widen their island with, in order, where they plant, and what their "crafting"
//! gives them (bots have no crafting: the gameplay hands them its yield, slowly).

use crate::{Island, SURFACE_Y, ZONE_RADII};

/// The cell over which a bot stands to mine its generator, in the island's frame: beside the
/// generator's cell, on the stone of its basin, so that what it mines pops at its feet.
const MINE_STAND: [i32; 2] = [-2, 3];
/// Where a bot stands to trade, before its merchant's counter.
const SHOP_STAND: [i32; 2] = [-1, -3];
/// Where a bot plants its saplings and lays its furnace, on the grass of its island, and the
/// cell beside it it stands over to do it.
const SAPLING_SPOTS: [([i32; 2], [i32; 2]); 3] =
    [([0, -3], [0, -2]), ([3, 0], [2, 0]), ([-3, 0], [-2, 0])];
const FURNACE_SPOT: ([i32; 2], [i32; 2]) = ([-1, 2], [-1, 1]);

impl Island {
    /// The top block a bot stands on to mine the generator.
    pub fn mine_stand(&self) -> [i32; 3] {
        let [x, z] = self.at(MINE_STAND[0], MINE_STAND[1]);
        [x, SURFACE_Y, z]
    }

    /// The top block a bot stands on to trade.
    pub fn shop_stand(&self) -> [i32; 3] {
        let [x, z] = self.at(SHOP_STAND[0], SHOP_STAND[1]);
        [x, SURFACE_Y, z]
    }

    /// The cell over the grass a bot plants a sapling in, and the top block it stands on beside
    /// it, for each of its spots.
    pub fn sapling_spots(&self) -> Vec<([i32; 3], [i32; 3])> {
        SAPLING_SPOTS.iter().map(|&spot| self.spot(spot)).collect()
    }

    /// The cell over the grass a bot lays its furnace in, and the top block it stands on.
    pub fn furnace_spot(&self) -> ([i32; 3], [i32; 3]) {
        self.spot(FURNACE_SPOT)
    }

    fn spot(&self, ([a, b], [sa, sb]): ([i32; 2], [i32; 2])) -> ([i32; 3], [i32; 3]) {
        let [x, z] = self.at(a, b);
        let [sx, sz] = self.at(sa, sb);
        ([x, SURFACE_Y + 1, z], [sx, SURFACE_Y, sz])
    }

    /// The cells of the island's top level a bot fills to widen it with the upgrade Expansion at
    /// `expansion`, the nearest the middle first (the notch of the L, then rings around it), each
    /// with the top block it stands on to lay it: a cell beside it, of the island or laid before
    /// it, with room over it (never over the basin's walls or the stall). A cell kept out of the
    /// zone is left.
    pub fn widen_cells(&self, expansion: usize) -> Vec<([i32; 3], [i32; 3])> {
        // a block in from the zone's edge: a bot does not lay the last ring over the void
        let reach = ZONE_RADII[expansion.min(ZONE_RADII.len() - 1)] - 1;
        let top = |[a, b]: [i32; 2]| {
            let [x, z] = self.at(a, b);
            [x, SURFACE_Y, z]
        };
        let mut pending: Vec<(i32, [i32; 2])> = Vec::new();
        for a in -reach..=reach {
            for b in -reach..=reach {
                let [x, y, z] = top([a, b]);
                if crate::in_l(a, b) || self.kept([x, y, z]) || self.kept([x, y + 1, z]) {
                    continue;
                }
                pending.push((a * a + b * b, [a, b]));
            }
        }
        pending.sort();
        let mut laid: Vec<[i32; 2]> = Vec::new();
        let mut cells = Vec::new();
        // in passes: a cell whose neighbours are all to come waits for the next
        loop {
            let mut left = Vec::new();
            let mut progress = false;
            for (d, [a, b]) in pending {
                let stand = [
                    [a - a.signum(), b],
                    [a, b - b.signum()],
                    [a + 1, b],
                    [a - 1, b],
                    [a, b + 1],
                    [a, b - 1],
                ]
                .into_iter()
                .filter(|&n| n != [a, b])
                .find(|&n| {
                    let [x, y, z] = top(n);
                    (crate::in_l(n[0], n[1]) || laid.contains(&n)) && !self.kept([x, y + 1, z])
                });
                match stand {
                    Some(n) => {
                        laid.push([a, b]);
                        cells.push((top([a, b]), top(n)));
                        progress = true;
                    }
                    None => left.push((d, [a, b])),
                }
            }
            pending = left;
            if pending.is_empty() || !progress {
                break;
            }
        }
        cells
    }
}

/// What a bot's "crafting" turns its items into, one recipe every few seconds, the first it can:
/// the items it takes, how many, and what it gets. A pickaxe is made only when the bot has none
/// as good; a furnace only until it laid one; the ores are smelted once its furnace stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub takes: &'static str,
    pub count: u32,
    pub gives: &'static str,
    pub makes: u32,
}

const fn r(takes: &'static str, count: u32, gives: &'static str, makes: u32) -> Recipe {
    Recipe {
        takes,
        count,
        gives,
        makes,
    }
}

pub const STONE_PICKAXE: Recipe = r("cobblestone", 3, "stone_pickaxe", 1);
pub const IRON_PICKAXE: Recipe = r("iron_ingot", 3, "iron_pickaxe", 1);
pub const FURNACE: Recipe = r("cobblestone", 8, "furnace", 1);
/// The smelting, an ore at a time, and the planks of the logs.
pub const SMELTING: [Recipe; 5] = [
    r("iron_ore", 1, "iron_ingot", 1),
    r("copper_ore", 1, "copper_ingot", 1),
    r("tin_ore", 1, "tin_ingot", 1),
    r("gold_ore", 1, "gold_ingot", 1),
    r("rye", 3, "rye_bread", 1),
];

/// The pickaxes, the best first.
pub const PICKAXES: [&str; 4] = [
    "diamond_pickaxe",
    "iron_pickaxe",
    "stone_pickaxe",
    "wooden_pickaxe",
];

/// The blocks a bot widens its island with, the first it holds first: its dirt, then the
/// cobblestone past what it keeps.
pub const FILLERS: [&str; 2] = ["dirt", "cobblestone"];

/// The cobblestone a bot keeps for its building and its Stonecutter: it sells only past it.
pub const KEEP_COBBLESTONE: u32 = 16;

/// Every item a bot can come to hold: what it starts with, mines, picks up of the Starfall,
/// gets of its crafting, of its merchant and of its challenges. Its hotbar is put in order from
/// them (`gameplay::bots`), which empties its inventory first: an item not named here would be
/// lost.
pub const HELD: [&str; 40] = [
    "wooden_pickaxe",
    "stone_pickaxe",
    "iron_pickaxe",
    "diamond_pickaxe",
    "cobblestone",
    "dirt",
    "furnace",
    "oak_sapling",
    "spruce_sapling",
    "acacia_sapling",
    "jungle_sapling",
    "willow_sapling",
    "apple_sapling",
    "rye",
    "rye_bread",
    "carrot",
    "potato",
    "compost",
    "torch",
    "sand",
    "water_bucket",
    "sheep_spawn_egg",
    "cow_spawn_egg",
    "chicken_spawn_egg",
    "coal",
    "copper_ore",
    "iron_ore",
    "tin_ore",
    "gold_ore",
    "diamond",
    "copper_ingot",
    "iron_ingot",
    "tin_ingot",
    "gold_ingot",
    "iron_block",
    "gold_block",
    "diamond_block",
    "oak_log",
    "oak_planks",
    "sky_coin",
];
