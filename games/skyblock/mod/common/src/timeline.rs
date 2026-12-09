//! The life of a round: the sky's orders and the events of its timeline, laid out for 15
//! minutes and scaled to the round's length (`crate::length_secs`).
//!
//! | 15 min | Event |
//! |---|---|
//! | 2:00 | order 1 |
//! | 4:00 | **Starfall**: for 30 s, stars fall on every island (ores, seeds, coins) |
//! | 5:00 | order 2 |
//! | 7:30 | **The travelling merchant**: for 90 s, a tab of rare wares |
//! | 8:00 | order 3 |
//! | 10:00 | **Fertile winds** for everyone, 60 s |
//! | 11:00 | order 4 |
//! | 13:00 | **The last order**, worth double |
//!
//! An order is posted to every island at once: the first team to deliver it at its own merchant
//! takes its points and its reward, the second half the points; it closes after the second, or
//! after [`ORDER_SECS`] (sooner when the next order or the end comes first).

use serde::{Deserialize, Serialize};

use crate::Draw;

/// The length the timeline is written for, in seconds.
pub const BASE_SECS: u64 = 15 * 60;
/// How long an order stays open at most, in seconds.
pub const ORDER_SECS: u64 = 120;
/// How long the events last, in seconds.
pub const STARFALL_SECS: u64 = 30;
pub const MERCHANT_SECS: u64 = 90;
pub const WINDS_SECS: u64 = 60;
/// The orders of a round; the last one is worth double.
pub const ORDERS_PER_ROUND: usize = 5;
pub const LAST_ORDER: u8 = (ORDERS_PER_ROUND - 1) as u8;
/// The ticks between two stars falling on an island during the Starfall.
pub const STAR_TICKS: u64 = 30;

/// A moment of the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// The order of its slot, from 0 ([`LAST_ORDER`] the last).
    Order(u8),
    Starfall,
    Merchant,
    Winds,
}

impl Event {
    /// The key of its name, in the side panel and the titles.
    pub fn key(self) -> &'static str {
        match self {
            Event::Order(LAST_ORDER) => "skyblock.event.last_order",
            Event::Order(_) => "skyblock.event.order",
            Event::Starfall => "skyblock.event.starfall",
            Event::Merchant => "skyblock.event.merchant",
            Event::Winds => "skyblock.event.winds",
        }
    }
}

/// The timeline of 15 minutes: when each moment comes, in seconds.
const TIMELINE: [(u64, Event); 8] = [
    (120, Event::Order(0)),
    (240, Event::Starfall),
    (300, Event::Order(1)),
    (450, Event::Merchant),
    (480, Event::Order(2)),
    (600, Event::Winds),
    (660, Event::Order(3)),
    (780, Event::Order(4)),
];

/// A moment of a round: when it comes and how long it lasts, in seconds of the round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    pub at: u64,
    pub lasts: u64,
    pub event: Event,
}

impl Moment {
    pub fn end(&self) -> u64 {
        self.at + self.lasts
    }

    /// Whether it is on at the second `secs` of the round.
    pub fn on(&self, secs: u64) -> bool {
        self.at <= secs && secs < self.end()
    }
}

/// The timeline of a round of `length` seconds: the times of 15 minutes scaled to it, the
/// events lasting as long whatever the length, an order closing at the next one or at the end
/// if they come before its two minutes.
pub fn timeline(length: u64) -> Vec<Moment> {
    let at = |secs: u64| secs * length / BASE_SECS;
    TIMELINE
        .iter()
        .map(|&(secs, event)| {
            let start = at(secs);
            let lasts = match event {
                Event::Order(slot) => {
                    let next = TIMELINE
                        .iter()
                        .find(|(_, e)| *e == Event::Order(slot + 1))
                        .map_or(length, |&(s, _)| at(s));
                    ORDER_SECS.min(next - start).min(length - start)
                }
                Event::Starfall => STARFALL_SECS,
                Event::Merchant => MERCHANT_SECS,
                Event::Winds => WINDS_SECS,
            };
            Moment {
                at: start,
                lasts: lasts.min(length.saturating_sub(start)),
                event,
            }
        })
        .collect()
}

/// The next moment to come after the second `secs`, and the seconds until it.
pub fn next(timeline: &[Moment], secs: u64) -> Option<(Moment, u64)> {
    timeline
        .iter()
        .find(|m| m.at > secs)
        .map(|&m| (m, m.at - secs))
}

/// An order of the sky: its id, the items it asks, the stage of the round it fits (0 the first
/// order, 3 the last ones), the rare reward of the first team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub id: u8,
    pub name: &'static str,
    pub item: &'static str,
    pub count: u32,
    pub stage: u8,
    pub reward: (&'static str, u32),
}

impl Order {
    /// The key of its name ("32 cobblestone").
    pub fn key(&self) -> String {
        format!("skyblock.order.{}", self.name)
    }
}

const fn o(
    id: u8,
    name: &'static str,
    item: &'static str,
    count: u32,
    stage: u8,
    reward: (&'static str, u32),
) -> Order {
    Order {
        id,
        name,
        item,
        count,
        stage,
        reward,
    }
}

/// The orders, by the stage of the round they fit: what an island can have by then. The first
/// comes at 1:20 of a short round: stone and the tree's wood; then coal (Forge I), rye and glass;
/// then the ingots of Forge I and II, bread; at the end gold, tin and diamonds.
pub const ORDERS: [Order; 14] = [
    o(1, "cobblestone", "cobblestone", 32, 0, ("sky_coin", 12)),
    o(2, "logs", "oak_log", 4, 0, ("apple_sapling", 2)),
    o(3, "planks", "oak_planks", 16, 0, ("sky_coin", 12)),
    o(4, "coal", "coal", 4, 1, ("iron_block", 1)),
    o(5, "rye", "rye", 8, 1, ("iron_block", 1)),
    o(6, "glass", "glass", 4, 1, ("iron_block", 1)),
    o(7, "iron", "iron_ingot", 4, 2, ("gold_block", 1)),
    o(8, "copper", "copper_ingot", 4, 2, ("gold_block", 1)),
    o(9, "bread", "rye_bread", 4, 2, ("gold_block", 1)),
    o(10, "gold", "gold_ingot", 3, 3, ("diamond_block", 1)),
    o(11, "much_iron", "iron_ingot", 10, 3, ("diamond_block", 1)),
    o(12, "tin", "tin_ingot", 4, 3, ("diamond_block", 1)),
    o(13, "diamond", "diamond", 1, 3, ("diamond_block", 1)),
    o(14, "carrots", "carrot", 16, 3, ("diamond_block", 1)),
];

/// The id of the offer of the order open in the shop's first tab: its order's id after it.
pub const ORDER_OFFER: u32 = 200;

pub fn order(id: u8) -> Option<&'static Order> {
    ORDERS.iter().find(|o| o.id == id)
}

/// The stage of the order of the slot `slot`: the last two share the last stage.
pub fn stage(slot: u8) -> u8 {
    slot.min(3)
}

/// The points of the order of the slot `slot` to the first team; the second takes half. The last
/// order is worth double.
pub fn order_points(slot: u8) -> u32 {
    let base = [100, 150, 200, 300][stage(slot) as usize];
    if slot == LAST_ORDER {
        2 * base
    } else {
        base
    }
}

/// The orders of a round, one per slot, drawn among those of its stage, never one twice.
pub fn draw_orders(draw: &mut Draw) -> [u8; ORDERS_PER_ROUND] {
    let mut chosen = [0u8; ORDERS_PER_ROUND];
    for slot in 0..ORDERS_PER_ROUND {
        let pool: Vec<u8> = ORDERS
            .iter()
            .filter(|o| o.stage == stage(slot as u8) && !chosen.contains(&o.id))
            .map(|o| o.id)
            .collect();
        chosen[slot] = pool[draw.below(pool.len() as u32) as usize];
    }
    chosen
}

/// What falls from the sky during the Starfall, and how often: an item, how many, its weight.
pub const STARS: [(&str, u32, u32); 10] = [
    ("sky_coin", 1, 6),
    ("coal", 2, 5),
    ("rye", 2, 4),
    ("carrot", 1, 3),
    ("potato", 1, 3),
    ("copper_ore", 1, 3),
    ("iron_ore", 1, 3),
    ("tin_ore", 1, 2),
    ("gold_ore", 1, 1),
    ("diamond", 1, 1),
];

/// The star of the roll `roll`: an index of [`STARS`].
pub fn star(roll: u32) -> usize {
    let total: u32 = STARS.iter().map(|s| s.2).sum();
    let mut left = roll % total;
    for (i, &(_, _, weight)) in STARS.iter().enumerate() {
        if left < weight {
            return i;
        }
        left -= weight;
    }
    0
}

/// The wares of the travelling merchant, while it stays: an id of the shop, the goods, how many,
/// the price in coins. The half-price Forge is the gameplay's ([`HALF_FORGE`]).
pub const TRAVELLER: [(u32, &str, u32, u32); 4] = [
    (71, "diamond_pickaxe", 1, 24),
    (72, "iron_pickaxe", 1, 10),
    (73, "cow_spawn_egg", 1, 6),
    (74, "chicken_spawn_egg", 2, 6),
];
/// The id of the next Forge tier at half price, at the travelling merchant.
pub const HALF_FORGE: u32 = 75;
