//! The ether runes on the server (`shared::players::ether`, `shared::world::ether`): the rising
//! columns and the slabs of the ether bridges run out by the ticks, the clients are told every
//! column when they change, and no save keeps a slab.

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;
use shared::world::{BlockId, Chunk, ChunkMap};
use shared::TICKS_PER_SECOND;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The simulated ms of a tick.
const TICK_MS: u32 = (1000 / TICKS_PER_SECOND) as u32;

/// Runs the columns and the slabs of the world down by `delta_ms`: the columns run out go, and
/// the slabs run out are taken away, as any block (`ChunkMap::fade_ether_slabs`).
pub fn fade_ether(chunks: &mut ChunkMap, delta_ms: u32) {
    chunks.ether_columns_mut().fade(delta_ms);
    chunks.fade_ether_slabs(delta_ms);
}

/// `fade_ether` by a tick, once the inputs of the tick laid their slabs and raised their
/// columns.
pub fn fade_ether_system(mut world_map: ResMut<ServerWorldMap>) {
    fade_ether(&mut world_map.chunks, TICK_MS);
}

/// The message that tells a client every rising column standing.
pub fn all_columns(chunks: &ChunkMap) -> ServerToClientMessage {
    ServerToClientMessage::EtherColumns(chunks.ether_columns().iter().copied().collect())
}

/// Sends every column to every player in the world when one was raised or ran out in this
/// tick.
pub fn broadcast_columns_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    if !world_map.chunks.ether_columns_mut().take_changed() {
        return;
    }
    let message = all_columns(&world_map.chunks);
    for client in server.clients_id() {
        if world_map.players.contains_key(&client) {
            server.send_game_message(client, message.clone());
        }
    }
}

/// `chunk` as a save keeps it: without the slabs of the ether bridges, which last seconds and
/// are no one's to keep.
pub fn without_ether_slabs(chunk: &Chunk) -> Chunk {
    let mut chunk = chunk.clone();
    if !chunk.may_hold(|block| block.is_some_and(|b| b.id == BlockId::EtherSlab)) {
        return chunk;
    }
    let slabs: Vec<IVec3> = chunk
        .iter()
        .filter(|(_, block)| block.id == BlockId::EtherSlab)
        .map(|(local, _)| local)
        .collect();
    for local in slabs {
        chunk.remove(local);
    }
    chunk
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, EtherColumn};

    #[test]
    fn the_slabs_of_a_bridge_are_taken_away_when_they_run_out_and_the_change_is_sent() {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        assert!(chunks.lay_ether_slab(IVec3::new(2, 3, 4), 3000));
        chunks.take_changed_blocks();
        // 59 ticks: still there
        for _ in 0..59 {
            fade_ether(&mut chunks, TICK_MS);
        }
        assert_eq!(
            chunks.get_block(IVec3::new(2, 3, 4)).map(|b| b.id),
            Some(BlockId::EtherSlab)
        );
        fade_ether(&mut chunks, TICK_MS);
        assert_eq!(chunks.get_block(IVec3::new(2, 3, 4)), None);
        // A block change as any other, which the broadcast sends to the clients
        assert_eq!(chunks.take_changed_blocks(), [IVec3::new(2, 3, 4)]);
    }

    #[test]
    fn a_save_never_keeps_a_slab() {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        chunks.set_block(IVec3::new(1, 1, 1), stone);
        chunks.lay_ether_slab(IVec3::new(1, 2, 1), 3000);
        let saved = without_ether_slabs(chunks.chunk(IVec3::ZERO).unwrap());
        assert_eq!(saved.get(IVec3::new(1, 1, 1)), Some(&stone));
        assert_eq!(saved.get(IVec3::new(1, 2, 1)), None);
        // The world itself keeps it until it runs out
        assert!(chunks.get_block(IVec3::new(1, 2, 1)).is_some());
    }

    fn sent(chunks: &ChunkMap) -> Vec<EtherColumn> {
        let ServerToClientMessage::EtherColumns(columns) = all_columns(chunks) else {
            panic!("not the columns");
        };
        columns
    }

    #[test]
    fn the_columns_are_sent_when_one_is_raised_or_runs_out() {
        let mut chunks = ChunkMap::default();
        let column = EtherColumn {
            base: Vec3::new(0.5, 64.0, 0.5),
            height: shared::players::constants::COLUMN_HEIGHT,
            left_ms: 120,
            caster: 1,
            cast_ms: 16,
        };
        chunks.ether_columns_mut().raise(column);
        assert!(chunks.ether_columns_mut().take_changed());
        assert_eq!(sent(&chunks), [column]);
        fade_ether(&mut chunks, TICK_MS);
        assert!(!chunks.ether_columns_mut().take_changed());
        fade_ether(&mut chunks, TICK_MS);
        fade_ether(&mut chunks, TICK_MS);
        assert!(chunks.ether_columns_mut().take_changed());
        assert!(sent(&chunks).is_empty());
    }
}
