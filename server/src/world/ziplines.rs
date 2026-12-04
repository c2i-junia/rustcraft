//! The ziplines on the server (`shared::world::zipline`): the cables whose post went drop a
//! zipline cable and are taken away, and the clients are told of every change.

use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::messages::ServerToClientMessage;
use shared::world::{BlockId, ChunkMap, ItemId, ItemStack, Zipline};
use shared::HALF_BLOCK;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::dropped_items::DroppedItems;

/// Takes away the cables of the posts that changed since the change log was last drained and
/// are no zipline post any more, and returns each with the post that went. A post whose chunk
/// is not loaded stays: its chunk left the log with it. Without a zipline, the log is not looked
/// at.
pub fn cut_ziplines(chunks: &mut ChunkMap) -> Vec<(Zipline, IVec3)> {
    if chunks.ziplines().is_empty() {
        return Vec::new();
    }
    let gone: Vec<IVec3> = chunks
        .changed_blocks()
        .filter(|cell| chunks.ziplines().iter().any(|line| line.has_post(*cell)))
        .filter(|cell| {
            chunks.is_chunk_loaded(shared::world::global_block_to_chunk_pos(cell))
                && chunks.get_block(*cell).map(|b| b.id) != Some(BlockId::ZiplinePost)
        })
        .collect();
    let mut cut = Vec::new();
    for post in gone {
        cut.extend(
            chunks
                .ziplines_mut()
                .remove_post(post)
                .into_iter()
                .map(|line| (line, post)),
        );
    }
    cut
}

/// `cut_ziplines`, once the blocks of the tick changed: each cable cut drops a zipline cable
/// where its post stood.
pub fn cut_ziplines_system(mut world_map: ResMut<ServerWorldMap>) {
    let world_map = world_map.as_mut();
    let cut = cut_ziplines(&mut world_map.chunks);
    drop_cables(&cut, &mut world_map.dropped_items, &mut rand::thread_rng());
}

/// Drops a zipline cable at the post of each cable of `cut`.
fn drop_cables(cut: &[(Zipline, IVec3)], items: &mut DroppedItems, rng: &mut impl Rng) {
    for (_, post) in cut {
        let stack = ItemStack {
            item_id: ItemId::ZiplineCable,
            item_type: ItemId::ZiplineCable.get_default_type(),
            nb: 1,
        };
        items.drop_at(stack, post.as_vec3() + HALF_BLOCK, rng);
    }
}

/// The message that tells a client every zipline of the world.
pub fn all_ziplines(chunks: &ChunkMap) -> ServerToClientMessage {
    ServerToClientMessage::Ziplines(chunks.ziplines().iter().copied().collect())
}

/// Sends every zipline to every player in the world when they changed in this tick.
pub fn broadcast_ziplines_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    if !world_map.chunks.ziplines_mut().take_changed() {
        return;
    }
    let message = all_ziplines(&world_map.chunks);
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
    fn breaking_a_post_cuts_its_cables_and_drops_one_cable_each() {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-16, 48, -16), IVec3::new(47, 79, 15));
        let (a, b, c) = (
            IVec3::new(0, 61, 0),
            IVec3::new(20, 61, 0),
            IVec3::new(20, 61, 10),
        );
        for post in [a, b, c] {
            chunks.set_block(
                post,
                BlockData::new(BlockId::ZiplinePost, BlockDirection::Front),
            );
        }
        chunks.ziplines_mut().insert(Zipline::new(a, b));
        chunks.ziplines_mut().insert(Zipline::new(b, c));
        chunks.ziplines_mut().insert(Zipline::new(a, c));
        chunks.take_changed_blocks();
        // A change that leaves a post in place cuts nothing
        chunks.touch_block(a);
        assert!(cut_ziplines(&mut chunks).is_empty());
        chunks.take_changed_blocks();
        chunks.remove_block(b);
        let cut = cut_ziplines(&mut chunks);
        assert_eq!(cut.len(), 2);
        assert!(cut
            .iter()
            .all(|(line, post)| *post == b && line.has_post(b)));
        let left: Vec<Zipline> = chunks.ziplines().iter().copied().collect();
        assert_eq!(left, vec![Zipline::new(a, c)]);
        let mut items = DroppedItems::default();
        drop_cables(&cut, &mut items, &mut rand::thread_rng());
        assert_eq!(items.ids().len(), 2);
    }
}
