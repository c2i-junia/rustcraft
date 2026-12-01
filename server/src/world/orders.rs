//! The order boards of the villages (`shared::world::orders`): a right click on a board hands
//! in the orders of the player it fulfilled, then reads the orders posted today; `/orders`
//! lists, takes and drops them; and the players are told when they fulfil a hunt or an
//! exploration. Every answer is a line of the chat, in English, which the client translates.

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{FullChatMessage, PlayerId, ServerToClientMessage};
use shared::players::Player;
use shared::utils::unix_time_ms;
use shared::world::orders::{
    posted, Order, TakeRefusal, Task, BOARD_REACH, MOST_TAKEN, ORDER_BOARD,
};
use shared::world::trade::{held_count, market_day};
use shared::world::{BlockId, ChunkMap, ItemId, ItemStack};

use super::data::ServerWorldMap;
use crate::init::{ServerLobby, ServerTime};
use crate::network::{commands::SERVER_AUTHOR, extensions::SendGameMessageExtension};

/// Ticks between two looks at the hunts and the explorations of the players.
const PROGRESS_INTERVAL: u64 = 20;

/// What `/orders` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrdersAction {
    /// The orders the player holds.
    List,
    /// Takes the order of this number, from 1, of the board by the player.
    Take(usize),
    /// Drops the order of this number, from 1, of those the player holds.
    Drop(usize),
}

/// The block of the order board, if the content has one.
fn board_block() -> Option<BlockId> {
    BlockId::from_name(ORDER_BOARD)
}

fn tell(server: &mut RenetServer, lobby: &ServerLobby, player: PlayerId, lines: Vec<String>) {
    if !lobby.players.contains_key(&player) {
        return;
    }
    for content in lines {
        let message = FullChatMessage {
            author: SERVER_AUTHOR.to_string(),
            content,
            timestamp: unix_time_ms(),
        };
        server.send_game_message(player, ServerToClientMessage::ChatMessage(message));
    }
}

/// The line of an order of the board: its number, from 1, and whether the player took it.
fn posted_line(number: usize, order: &Order, taken: bool) -> String {
    match taken {
        true => format!("Order {number}, taken: {}", order.describe()),
        false => format!("Order {number}: {}", order.describe()),
    }
}

/// The line of an order the player holds, with how far it went.
fn held_line(number: usize, order: &Order, player: &Player) -> String {
    let progress = match order.task {
        Task::Deliver { item, count } => {
            format!(
                "{}/{count} held",
                held_count(&player.inventory, item).min(count)
            )
        }
        Task::Hunt { count, .. } => format!("{}/{count} beaten", order.progress.min(count)),
        Task::Explore { .. } if order.progress > 0 => "reached".to_string(),
        Task::Explore { .. } => "not reached".to_string(),
    };
    format!("Your order {number}: {}, {progress}", order.describe())
}

/// A right click of `player` on the board `board` on `day`: hands in its orders, pays them, and
/// returns the lines that tell it, then the orders the board posts.
pub fn use_board(
    world_map: &mut ServerWorldMap,
    player: PlayerId,
    board: IVec3,
    day: u64,
) -> Vec<String> {
    let ServerWorldMap {
        players,
        dropped_items,
        ..
    } = world_map;
    let Some(player) = players.get_mut(&player) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    let handed = player.village.hand_in(board, &mut player.inventory);
    for order in &handed {
        let coins = ItemStack {
            item_id: ItemId::Coin,
            item_type: ItemId::Coin.get_default_type(),
            nb: order.coins,
        };
        let left = player.inventory.add_item_to_inventory(coins);
        if left > 0 {
            dropped_items.drop_from_player(ItemStack { nb: left, ..coins }, player);
        }
        lines.push(format!(
            "Order done: {} coins and {} reputation",
            order.coins, order.reputation
        ));
    }
    let standing = &player.village;
    lines.push(format!(
        "The orders of this board, for a reputation of {}:",
        standing.reputation
    ));
    for order in posted(board, day, standing.reputation) {
        let taken = standing.has_taken(board, day, order.slot);
        lines.push(posted_line(usize::from(order.slot) + 1, &order, taken));
    }
    lines.push("Type /orders take <number> by the board to take an order".to_string());
    lines
}

/// The order board nearest to `player`, within `BOARD_REACH`.
fn board_near(chunks: &ChunkMap, player: &Player) -> Option<IVec3> {
    let board = board_block()?;
    let feet = player.position.floor().as_ivec3();
    let reach = BOARD_REACH.ceil() as i32;
    let mut found: Option<(f32, IVec3)> = None;
    for dx in -reach..=reach {
        for dy in -reach..=reach {
            for dz in -reach..=reach {
                let at = feet + IVec3::new(dx, dy, dz);
                if chunks.get_block(at).map(|block| block.id) != Some(board) {
                    continue;
                }
                let distance = (at.as_vec3() + Vec3::splat(0.5)).distance(player.position);
                if distance <= BOARD_REACH && found.is_none_or(|(best, _)| distance < best) {
                    found = Some((distance, at));
                }
            }
        }
    }
    found.map(|(_, at)| at)
}

/// The answer to `/orders` of `player` on `day`, a line each.
pub fn orders_command(
    world_map: &mut ServerWorldMap,
    player: PlayerId,
    action: OrdersAction,
    day: u64,
) -> Vec<String> {
    let ServerWorldMap {
        players, chunks, ..
    } = world_map;
    let Some(player) = players.get_mut(&player) else {
        return Vec::new();
    };
    match action {
        OrdersAction::List if player.village.orders.is_empty() => vec![format!(
            "You hold no order; your reputation is {}",
            player.village.reputation
        )],
        OrdersAction::List => {
            let mut lines = vec![format!("Your reputation is {}", player.village.reputation)];
            let player = &*player;
            lines.extend(
                player
                    .village
                    .orders
                    .iter()
                    .enumerate()
                    .map(|(i, order)| held_line(i + 1, order, player)),
            );
            lines
        }
        OrdersAction::Take(number) => {
            let Some(board) = board_near(chunks, player) else {
                return vec!["Stand by an order board to take its orders".to_string()];
            };
            let taken = player
                .village
                .take(board, day, number.wrapping_sub(1))
                .map(Order::describe);
            vec![match taken {
                Ok(task) => format!("Order taken: {task}"),
                Err(TakeRefusal::NoSuchOrder) => format!("This board posts no order {number}"),
                Err(TakeRefusal::AlreadyTaken) => "You took this order already".to_string(),
                Err(TakeRefusal::TooMany) => {
                    format!("You already hold {MOST_TAKEN} orders: hand one in or drop it")
                }
            }]
        }
        OrdersAction::Drop(number) => match player.village.drop_order(number.wrapping_sub(1)) {
            Some(order) => vec![format!("Order dropped: {}", order.describe())],
            None => vec![format!("You hold no order {number}")],
        },
    }
}

/// Takes the right clicks of the tick on the order boards out of those for the mods, and
/// answers them. Runs between `handle_player_inputs_system`, which queues them, and
/// `mods::use_system`.
pub fn order_board_system(
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
) {
    let Some(board) = board_block() else {
        return;
    };
    if world_map.mod_uses.is_empty() {
        return;
    }
    let day = market_day(time.0);
    let uses = std::mem::take(&mut world_map.mod_uses);
    for (player, used) in uses {
        let block = world_map.chunks.get_block(used.pos).map(|block| block.id);
        if block != Some(board) {
            world_map.mod_uses.push((player, used));
            continue;
        }
        let lines = use_board(&mut world_map, player, used.pos, day);
        tell(&mut server, &lobby, player, lines);
    }
}

/// Marks the places the players reached, and tells them of the hunts and the explorations they
/// fulfilled.
pub fn order_progress_system(
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
) {
    if !time.0.is_multiple_of(PROGRESS_INTERVAL) {
        return;
    }
    for (&id, player) in world_map.players.iter_mut() {
        if player.village.orders.is_empty() {
            continue;
        }
        player.village.arrive(player.position);
        let lines = player
            .village
            .newly_fulfilled(&player.inventory)
            .into_iter()
            .map(|order| {
                let at = order.board;
                format!(
                    "Order fulfilled: hand it in at its board, at {} {} {}",
                    at.x, at.y, at.z
                )
            })
            .collect();
        tell(&mut server, &lobby, id, lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection};

    #[test]
    fn a_player_takes_an_order_by_a_board_and_hands_it_in_with_a_click() {
        let mut world = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15)),
            ..Default::default()
        };
        let board = IVec3::new(2, 1, 0);
        let id = board_block().expect("the order board in the content");
        world
            .chunks
            .set_block(board, BlockData::new(id, BlockDirection::Front));
        let far = Vec3::new(14.5, 1.9, 14.5);
        world.players.insert(
            1,
            Player::new(1, "helper".into(), far, Transform::default()),
        );
        assert_eq!(
            orders_command(&mut world, 1, OrdersAction::Take(1), 3),
            ["Stand by an order board to take its orders"]
        );
        world.players.get_mut(&1).unwrap().position = Vec3::new(0.5, 1.9, 0.5);
        let taken = orders_command(&mut world, 1, OrdersAction::Take(1), 3);
        assert!(taken[0].starts_with("Order taken: deliver "), "{taken:?}");
        let listed = orders_command(&mut world, 1, OrdersAction::List, 3);
        assert!(
            listed[1].starts_with("Your order 1: deliver "),
            "{listed:?}"
        );
        assert!(listed[1].ends_with(" held"), "{listed:?}");
        // The board lists it as taken, and hands nothing in yet
        let lines = use_board(&mut world, 1, board, 3);
        assert!(lines[1].starts_with("Order 1, taken: "), "{lines:?}");
        assert_eq!(lines.len(), 1 + 3 + 1);
        // With the goods, a click hands it in for its coins
        let order = world.players[&1].village.orders[0].clone();
        let Task::Deliver { item, count } = order.task else {
            panic!("the first order is a delivery");
        };
        let goods = ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: count,
        };
        let player = world.players.get_mut(&1).unwrap();
        player.inventory.add_item_to_inventory(goods);
        let lines = use_board(&mut world, 1, board, 3);
        assert!(lines[0].starts_with("Order done: "), "{lines:?}");
        let player = &world.players[&1];
        assert_eq!(held_count(&player.inventory, ItemId::Coin), order.coins);
        assert_eq!(held_count(&player.inventory, item), 0);
        assert_eq!(player.village.reputation, order.reputation);
        // Saved with the player
        let saved: Player = ron::from_str(&ron::to_string(player).unwrap()).unwrap();
        assert_eq!(saved.village, player.village);
        assert_eq!(
            orders_command(&mut world, 1, OrdersAction::Drop(1), 3),
            ["You hold no order 1"]
        );
    }
}
