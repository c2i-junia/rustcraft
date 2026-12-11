//! The overhead lines on the server (`shared::world::power::lines`), as the ziplines' cables
//! (`world::ziplines`): the lines of a pole broken are taken away and drop a wire spool each,
//! those found tied to no pole as a chunk loads are dropped, and the clients are told of every
//! change, and of all the lines as they join.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::features::FeatureCodec;
use shared::messages::ServerToClientMessage;
use shared::world::power::{PowerLine, PowerMsg};
use shared::world::{global_block_to_chunk_pos, BlockId, ChunkMap, ItemId, ItemStack};
use shared::HALF_BLOCK;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::dropped_items::DroppedItems;

/// Takes away the lines of the poles that changed since the change log was last drained and are
/// no power pole any more, and returns each with the pole that went, in the order of the poles.
/// A pole whose chunk is not loaded stays: its chunk left the log with it. Without a line, the
/// log is not looked at.
pub fn cut_power_lines(chunks: &mut ChunkMap) -> Vec<(PowerLine, IVec3)> {
    if chunks.power_lines().is_empty() {
        return Vec::new();
    }
    let mut gone: Vec<IVec3> = chunks
        .changed_blocks()
        .filter(|cell| chunks.power_lines().of_pole(*cell).next().is_some())
        .filter(|cell| {
            chunks.is_chunk_loaded(global_block_to_chunk_pos(cell))
                && chunks.get_block(*cell).map(|b| b.id) != Some(BlockId::PowerPole)
        })
        .collect();
    gone.sort_by_key(|pole| pole.to_array());
    let mut cut = Vec::new();
    for pole in gone {
        cut.extend(
            chunks
                .power_lines_mut()
                .remove_pole(pole)
                .into_iter()
                .map(|line| (line, pole)),
        );
    }
    cut
}

/// Takes away the lines tied in the chunks `loaded`, just loaded, to a cell that is no power
/// pole: one gone where the change log could not tell it (`cut_power_lines`), as a pole a mod
/// took away after the cut of its tick, or one broken in a tick saved before its cut. No spool
/// falls: no player saw the line go.
pub fn drop_loose_power_lines(chunks: &mut ChunkMap, loaded: &[IVec3]) {
    if loaded.is_empty() || chunks.power_lines().is_empty() {
        return;
    }
    let loaded: HashSet<IVec3> = loaded.iter().copied().collect();
    let is_loose = |end: IVec3| {
        loaded.contains(&global_block_to_chunk_pos(&end))
            && chunks.get_block(end).map(|b| b.id) != Some(BlockId::PowerPole)
    };
    let loose: Vec<PowerLine> = chunks
        .power_lines()
        .iter()
        .filter(|line| is_loose(line.a) || is_loose(line.b))
        .copied()
        .collect();
    for line in &loose {
        chunks.power_lines_mut().remove(line);
    }
}

/// `cut_power_lines`, once the blocks of the tick changed: each line cut drops a wire spool where
/// its pole stood.
pub fn cut_power_lines_system(mut world_map: ResMut<ServerWorldMap>) {
    let world_map = world_map.as_mut();
    let cut = cut_power_lines(&mut world_map.chunks);
    drop_spools(&cut, &mut world_map.dropped_items, &mut rand::thread_rng());
}

/// Drops a wire spool at the pole of each line of `cut`.
fn drop_spools(cut: &[(PowerLine, IVec3)], items: &mut DroppedItems, rng: &mut impl Rng) {
    for (_, pole) in cut {
        let stack = ItemStack {
            item_id: ItemId::WireSpool,
            item_type: ItemId::WireSpool.get_default_type(),
            nb: 1,
        };
        items.drop_at(stack, pole.as_vec3() + HALF_BLOCK, rng);
    }
}

/// The message that tells a client every line of the world (`PowerMsg::Lines`).
pub fn all_power_lines(chunks: &ChunkMap) -> Option<ServerToClientMessage> {
    let lines = chunks.power_lines().iter().copied().collect();
    match PowerMsg::Lines(lines).encode() {
        Ok(msg) => Some(ServerToClientMessage::Feature(msg)),
        Err(err) => {
            error!("{err}");
            None
        }
    }
}

/// Sends every line to every player in the world when they changed in this tick, or were told
/// again to correct a client's prediction.
pub fn broadcast_power_lines_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    if !world_map.chunks.power_lines_mut().take_changed() {
        return;
    }
    let Some(message) = all_power_lines(&world_map.chunks) else {
        return;
    };
    for client in server.clients_id() {
        if world_map.players.contains_key(&client) {
            server.send_game_message(client, message.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection};

    #[test]
    fn breaking_a_pole_cuts_its_lines_and_drops_one_spool_each() {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-16, 48, -16), IVec3::new(47, 79, 15));
        let (a, b, c) = (
            IVec3::new(0, 61, 0),
            IVec3::new(20, 61, 0),
            IVec3::new(20, 61, 10),
        );
        for pole in [a, b, c] {
            chunks.set_block(
                pole,
                BlockData::new(BlockId::PowerPole, BlockDirection::Front),
            );
        }
        for line in [
            PowerLine::new(a, b),
            PowerLine::new(b, c),
            PowerLine::new(a, c),
        ] {
            chunks.power_lines_mut().insert(line);
        }
        chunks.take_changed_blocks();
        // a change that leaves a pole in place cuts nothing
        chunks.touch_block(a);
        assert!(cut_power_lines(&mut chunks).is_empty());
        chunks.take_changed_blocks();

        chunks.remove_block(b);
        let cut = cut_power_lines(&mut chunks);
        assert_eq!(cut.len(), 2);
        assert!(cut
            .iter()
            .all(|(line, pole)| *pole == b && line.has_pole(b)));
        let left: Vec<PowerLine> = chunks.power_lines().iter().copied().collect();
        assert_eq!(left, vec![PowerLine::new(a, c)]);
        let mut items = DroppedItems::default();
        drop_spools(&cut, &mut items, &mut rand::thread_rng());
        assert_eq!(items.ids().len(), cut.len());
    }
}
