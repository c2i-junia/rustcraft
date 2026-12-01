//! The orders of the villages. The order board of a village posts three orders a day: deliver
//! goods to it, beat creatures, or explore a place. A player takes one (`/orders take <n>`, by
//! the board), fulfils it, and hands it in with a right click on the board, for coins and
//! reputation. The more reputation a player has, the bigger the orders it is posted, and the
//! better paid.
//!
//! What a player has taken and its reputation are saved with it (`Player::village`). The
//! orders posted are drawn from the board, the day and the tier of the reputation, so that
//! nothing else is kept.

use bevy::math::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::players::Inventory;
use crate::world::trade::held_count;
use crate::world::{ItemId, MobKind};

/// The name of the block of the order board in the content files.
pub const ORDER_BOARD: &str = "order_board";

/// The orders a board posts each day.
pub const POSTED: usize = 3;

/// The most orders a player holds at once.
pub const MOST_TAKEN: usize = 3;

/// How near to a board a player takes its orders, in blocks between the middle of the board and
/// the feet.
pub const BOARD_REACH: f32 = 6.0;

/// How near to the place of an order to explore a player must come, in blocks along x and z.
pub const EXPLORE_REACH: i32 = 12;

/// The reputation each tier of orders starts at: bigger orders, better paid.
pub const TIERS: [u32; 3] = [0, 15, 40];

/// What an order asks.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Task {
    /// Bring `count` of `item` to the board, which takes them.
    Deliver { item: ItemId, count: u32 },
    /// Beat `count` creatures of `kind` once the order is taken.
    Hunt { kind: MobKind, count: u32 },
    /// Go to the column `at`.
    Explore { at: IVec2 },
}

/// An order a player took.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Order {
    /// The board that posted it, which takes it back.
    pub board: IVec3,
    /// The day it was posted (`trade::market_day`), and its place among the orders of that day.
    pub day: u64,
    pub slot: u8,
    pub task: Task,
    pub coins: u32,
    pub reputation: u32,
    /// The creatures beaten for a hunt; 1 once the place of an exploration is reached.
    #[serde(default)]
    pub progress: u32,
    /// Whether the player was told that it is fulfilled: a hunt or an exploration.
    #[serde(default)]
    pub told: bool,
}

/// Why an order is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeRefusal {
    NoSuchOrder,
    AlreadyTaken,
    TooMany,
}

/// The standing of a player with the villages.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Standing {
    pub reputation: u32,
    /// The orders it holds.
    #[serde(default)]
    pub orders: Vec<Order>,
    /// The orders it took on their day, handed in or not, by `(board, day, slot)`: none is
    /// taken twice. Those of the days before are forgotten as an order is taken.
    #[serde(default)]
    pub taken: Vec<(IVec3, u64, u8)>,
}

/// The tier of the orders of a player of `reputation`: 1, 2 or 3.
pub fn tier(reputation: u32) -> u8 {
    TIERS.iter().filter(|&&from| reputation >= from).count() as u8
}

/// A number drawn from `board`, `day`, `slot` and `salt`.
fn draw(board: IVec3, day: u64, slot: u8, salt: u64) -> u64 {
    let mut x = (board.x as u32 as u64)
        ^ (board.y as u32 as u64).rotate_left(21)
        ^ (board.z as u32 as u64).rotate_left(42)
        ^ day.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (u64::from(slot) << 56)
        ^ salt.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    // splitmix64
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The goods asked for, and how many at the first tier.
const DELIVERIES: [(ItemId, u32); 10] = [
    (ItemId::Rye, 16),
    (ItemId::Carrot, 12),
    (ItemId::Potato, 12),
    (ItemId::Wool, 6),
    (ItemId::Cobblestone, 32),
    (ItemId::OakLog, 16),
    (ItemId::Coal, 12),
    (ItemId::Leather, 4),
    (ItemId::RawRoach, 6),
    (ItemId::Paper, 8),
];

/// The creatures to beat, and from which tier.
const HUNTS: [(MobKind, u8); 6] = [
    (MobKind::Stumpling, 1),
    (MobKind::Bramble, 1),
    (MobKind::Gnawer, 1),
    (MobKind::Roller, 2),
    (MobKind::Drowner, 2),
    (MobKind::Shardling, 3),
];

/// The orders `board` posts on `day` for a player of `reputation`.
pub fn posted(board: IVec3, day: u64, reputation: u32) -> [Order; POSTED] {
    let tier = tier(reputation);
    let scale = |base: u32| base * (1 + u32::from(tier)) / 2;
    std::array::from_fn(|slot| {
        let slot = slot as u8;
        let roll = |salt| draw(board, day, slot, salt);
        // The first is always a delivery, the others any kind
        let kind = if slot == 0 { 0 } else { roll(1) % 3 };
        let (task, coins) = match kind {
            0 => {
                let (item, count) = DELIVERIES[(roll(2) % DELIVERIES.len() as u64) as usize];
                (
                    Task::Deliver {
                        item,
                        count: scale(count).max(1),
                    },
                    1 + 2 * u32::from(tier),
                )
            }
            1 => {
                let open: Vec<MobKind> = HUNTS
                    .iter()
                    .filter(|(_, from)| *from <= tier)
                    .map(|(kind, _)| *kind)
                    .collect();
                let kind = open[(roll(3) % open.len() as u64) as usize];
                let count = 2 + u32::from(tier) + (roll(4) % 2) as u32;
                (Task::Hunt { kind, count }, 2 + 3 * u32::from(tier))
            }
            _ => {
                let angle = (roll(5) % 3600) as f32 / 3600.0 * std::f32::consts::TAU;
                let distance = (100 + 80 * u32::from(tier) + (roll(6) % 60) as u32) as f32;
                let at = IVec2::new(board.x, board.z)
                    + IVec2::new(
                        (angle.cos() * distance) as i32,
                        (angle.sin() * distance) as i32,
                    );
                (Task::Explore { at }, 3 + 3 * u32::from(tier))
            }
        };
        Order {
            board,
            day,
            slot,
            task,
            coins,
            reputation: 1 + u32::from(tier),
            progress: 0,
            told: false,
        }
    })
}

impl Order {
    /// Whether it is fulfilled, for a player holding `inventory`.
    pub fn is_done(&self, inventory: &Inventory) -> bool {
        match self.task {
            Task::Deliver { item, count } => held_count(inventory, item) >= count,
            Task::Hunt { count, .. } => self.progress >= count,
            Task::Explore { .. } => self.progress > 0,
        }
    }

    /// What it asks and pays, in English, as the board and `/orders` tell it: the client
    /// translates it (`server.order_*`).
    pub fn describe(&self) -> String {
        let coins = self.coins;
        match self.task {
            Task::Deliver { item, count } => {
                format!("deliver {count} {} for {coins} coins", item.name())
            }
            Task::Hunt { kind, count } => {
                format!("beat {count} {} for {coins} coins", kind.display_name())
            }
            Task::Explore { at } => {
                format!("explore the place at {} {} for {coins} coins", at.x, at.y)
            }
        }
    }

    /// How far it went, in English, as `/orders` tells it.
    pub fn progress_text(&self, inventory: &Inventory) -> String {
        match self.task {
            Task::Deliver { item, count } => {
                format!("{}/{count} held", held_count(inventory, item).min(count))
            }
            Task::Hunt { count, .. } => format!("{}/{count} beaten", self.progress.min(count)),
            Task::Explore { .. } if self.progress > 0 => "reached".to_string(),
            Task::Explore { .. } => "not reached".to_string(),
        }
    }
}

impl Standing {
    /// Takes the order `slot` of those `board` posts on `day`.
    pub fn take(&mut self, board: IVec3, day: u64, slot: usize) -> Result<&Order, TakeRefusal> {
        let order = posted(board, day, self.reputation)
            .into_iter()
            .nth(slot)
            .ok_or(TakeRefusal::NoSuchOrder)?;
        self.taken.retain(|&(_, taken_on, _)| taken_on == day);
        if self.taken.contains(&(board, day, order.slot)) {
            return Err(TakeRefusal::AlreadyTaken);
        }
        if self.orders.len() >= MOST_TAKEN {
            return Err(TakeRefusal::TooMany);
        }
        self.taken.push((board, day, order.slot));
        self.orders.push(order);
        Ok(self.orders.last().unwrap())
    }

    /// Whether the order `slot` of `board` on `day` was taken.
    pub fn has_taken(&self, board: IVec3, day: u64, slot: u8) -> bool {
        self.taken.contains(&(board, day, slot))
    }

    /// Drops the order of index `index`, if any.
    pub fn drop_order(&mut self, index: usize) -> Option<Order> {
        (index < self.orders.len()).then(|| self.orders.remove(index))
    }

    /// The player beat a creature of `kind`.
    pub fn beat(&mut self, kind: MobKind) {
        for order in &mut self.orders {
            if let Task::Hunt {
                kind: wanted,
                count,
            } = order.task
            {
                if wanted == kind && order.progress < count {
                    order.progress += 1;
                }
            }
        }
    }

    /// The player stands at `position`: the places of its orders it reached are marked.
    pub fn arrive(&mut self, position: Vec3) {
        let cell = position.floor().as_ivec3();
        let column = IVec2::new(cell.x, cell.z);
        for order in &mut self.orders {
            if let Task::Explore { at } = order.task {
                if (at - column).abs().max_element() <= EXPLORE_REACH {
                    order.progress = 1;
                }
            }
        }
    }

    /// The orders fulfilled since last asked, a hunt or an exploration, which the player is
    /// told of.
    pub fn newly_fulfilled(&mut self, inventory: &Inventory) -> Vec<Order> {
        let mut fulfilled = Vec::new();
        for order in &mut self.orders {
            let deliver = matches!(order.task, Task::Deliver { .. });
            if !deliver && !order.told && order.is_done(inventory) {
                order.told = true;
                fulfilled.push(order.clone());
            }
        }
        fulfilled
    }

    /// Hands the fulfilled orders of `board` in: the goods delivered are taken from
    /// `inventory`, and the reputation earned. Returns the orders handed in; the caller pays
    /// their coins.
    pub fn hand_in(&mut self, board: IVec3, inventory: &mut Inventory) -> Vec<Order> {
        let mut handed = Vec::new();
        let mut kept = Vec::new();
        for order in std::mem::take(&mut self.orders) {
            if order.board != board || !order.is_done(inventory) {
                kept.push(order);
                continue;
            }
            if let Task::Deliver { item, count } = order.task {
                let mut left = count;
                for slot in (0..crate::MAX_INVENTORY_SLOTS).rev() {
                    let Some(stack) = inventory.inner.get_mut(&slot).filter(|s| s.item_id == item)
                    else {
                        continue;
                    };
                    let taken = stack.nb.min(left);
                    stack.nb -= taken;
                    left -= taken;
                    if stack.nb == 0 {
                        inventory.inner.remove(&slot);
                    }
                    if left == 0 {
                        break;
                    }
                }
            }
            self.reputation += order.reputation;
            handed.push(order);
        }
        self.orders = kept;
        handed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ItemStack;

    const BOARD: IVec3 = IVec3::new(40, 70, -12);

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    #[test]
    fn a_board_posts_the_same_orders_all_day_and_others_the_next() {
        assert_eq!(posted(BOARD, 4, 0), posted(BOARD, 4, 0));
        assert_ne!(posted(BOARD, 4, 0), posted(BOARD, 5, 0));
        for day in 0..50 {
            let orders = posted(BOARD, day, 0);
            assert!(matches!(orders[0].task, Task::Deliver { .. }));
            for (slot, order) in orders.iter().enumerate() {
                assert_eq!(order.slot as usize, slot);
                assert!(order.coins > 0 && order.reputation > 0);
                if let Task::Hunt { kind, .. } = order.task {
                    assert!(kind.is_hostile());
                }
            }
        }
        // A higher reputation, bigger orders, better paid
        let first = posted(BOARD, 4, 0);
        let third = posted(BOARD, 4, TIERS[2]);
        assert!(third[0].coins > first[0].coins);
        assert_eq!((tier(0), tier(TIERS[1]), tier(1000)), (1, 2, 3));
    }

    #[test]
    fn an_order_is_taken_once_fulfilled_and_handed_in_for_reputation() {
        let mut standing = Standing::default();
        let mut inventory = Inventory::new();
        let order = standing.take(BOARD, 2, 0).unwrap().clone();
        assert_eq!(standing.take(BOARD, 2, 0), Err(TakeRefusal::AlreadyTaken));
        assert_eq!(standing.take(BOARD, 2, 7), Err(TakeRefusal::NoSuchOrder));
        let Task::Deliver { item, count } = order.task else {
            panic!("the first order is a delivery");
        };
        // Not yet fulfilled: nothing is handed in
        assert!(standing.hand_in(BOARD, &mut inventory).is_empty());
        inventory.inner.insert(0, stack(item, count + 3));
        assert!(order.is_done(&inventory));
        // Another board does not take it
        assert!(standing
            .hand_in(BOARD + IVec3::X, &mut inventory)
            .is_empty());
        let handed = standing.hand_in(BOARD, &mut inventory);
        assert_eq!(handed, std::slice::from_ref(&order));
        assert_eq!(held_count(&inventory, item), 3);
        assert_eq!(standing.reputation, order.reputation);
        assert!(standing.orders.is_empty());
        // Handed in, it is not posted again that day
        assert_eq!(standing.take(BOARD, 2, 0), Err(TakeRefusal::AlreadyTaken));
        // The next day it is forgotten
        assert!(standing.take(BOARD, 3, 0).is_ok());
        assert_eq!(standing.taken.len(), 1);
    }

    #[test]
    fn hunts_and_explorations_are_counted_and_told_once() {
        let inventory = Inventory::new();
        let mut standing = Standing::default();
        let hunt = Order {
            task: Task::Hunt {
                kind: MobKind::Gnawer,
                count: 2,
            },
            ..posted(BOARD, 0, 0)[0].clone()
        };
        let explore = Order {
            task: Task::Explore {
                at: IVec2::new(300, -50),
            },
            ..hunt.clone()
        };
        standing.orders = vec![hunt, explore];
        standing.beat(MobKind::Stumpling);
        standing.beat(MobKind::Gnawer);
        assert!(standing.newly_fulfilled(&inventory).is_empty());
        standing.beat(MobKind::Gnawer);
        standing.beat(MobKind::Gnawer);
        assert_eq!(standing.orders[0].progress, 2);
        assert_eq!(standing.newly_fulfilled(&inventory).len(), 1);
        assert!(standing.newly_fulfilled(&inventory).is_empty());
        standing.arrive(Vec3::new(200.0, 70.0, -50.0));
        assert_eq!(standing.orders[1].progress, 0);
        standing.arrive(Vec3::new(295.5, 64.0, -41.0));
        assert_eq!(standing.newly_fulfilled(&inventory).len(), 1);
        // Saved with the player, and a save from before has none
        let saved: Standing = ron::from_str(&ron::to_string(&standing).unwrap()).unwrap();
        assert_eq!(saved, standing);
        let mut taken = Standing::default();
        for slot in 0..POSTED {
            taken.take(BOARD, 0, slot).unwrap();
        }
        assert_eq!(
            taken.take(BOARD + IVec3::Y, 0, 0),
            Err(TakeRefusal::TooMany)
        );
    }
}
