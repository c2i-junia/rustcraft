//! The lids of the chests: the server counts the players who have each chest open, by the chest
//! of its lid (`shared::world::chest_lid`: the two halves of a large chest share one), and tells
//! each player the chests open near it when they change (`ServerToClientMessage::ChestLids`).
//! A client draws their lids opening, and closing once the last player closed it.
//!
//! A chest is open while a player's inventory says so (`PlayerInventory::open_chest`): a player
//! who closes it, walks away from it (the simulation of its inputs closes it), or leaves the
//! game no longer counts, and the lid closes when none is left.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::players::Player;
use shared::world::{chest_lid, BlockId, ChunkMap};

use super::data::ServerWorldMap;
use crate::network::extensions::SendGameMessageExtension;

/// How far from a player, in blocks, the lids it is told of may be: beyond, a lid is too small
/// to be seen open.
pub const LID_VIEW_DISTANCE: f32 = 64.0;

/// What each player was last told of the chests open near it (`ServerToClientMessage::ChestLids`).
#[derive(Resource, Default, Debug)]
pub struct ChestLids {
    told: HashMap<PlayerId, Vec<IVec3>>,
}

/// How many of `players` have each chest open, by the chest of its lid: those open on a chest
/// still standing.
pub fn open_lid_counts<'a>(
    chunks: &ChunkMap,
    players: impl IntoIterator<Item = &'a Player>,
) -> HashMap<IVec3, u32> {
    let mut counts = HashMap::new();
    for player in players {
        let Some(chest) = player.inventory.open_chest else {
            continue;
        };
        if chunks.get_block(chest).map(|block| block.id) != Some(BlockId::Chest) {
            continue;
        }
        *counts.entry(chest_lid(chunks, chest)).or_insert(0) += 1;
    }
    counts
}

impl ChestLids {
    /// What to tell each of `players` (its id and where it is) of the lids `open`: the lids open
    /// within `LID_VIEW_DISTANCE` of it, in order, to those told otherwise before. A player told
    /// nothing yet is told only of lids open. The players gone are forgotten.
    pub fn changes(
        &mut self,
        open: &HashMap<IVec3, u32>,
        players: impl IntoIterator<Item = (PlayerId, Vec3)>,
    ) -> Vec<(PlayerId, Vec<IVec3>)> {
        let mut told = HashMap::with_capacity(self.told.len());
        let mut changes = Vec::new();
        for (id, at) in players {
            let mut near: Vec<IVec3> = open
                .keys()
                .filter(|lid| {
                    (lid.as_vec3() + Vec3::splat(0.5)).distance_squared(at)
                        <= LID_VIEW_DISTANCE * LID_VIEW_DISTANCE
                })
                .copied()
                .collect();
            near.sort_by_key(|lid| (lid.x, lid.y, lid.z));
            let before = self.told.remove(&id);
            if before
                .as_ref()
                .map_or(!near.is_empty(), |before| *before != near)
            {
                changes.push((id, near.clone()));
            }
            told.insert(id, near);
        }
        self.told = told;
        changes
    }
}

/// Tells each player the chests open near it, when they changed.
pub fn broadcast_chest_lids_system(
    world_map: Res<ServerWorldMap>,
    mut lids: ResMut<ChestLids>,
    mut server: ResMut<RenetServer>,
) {
    let open = open_lid_counts(&world_map.chunks, world_map.players.values());
    let players = world_map
        .players
        .values()
        .map(|player| (player.id, player.position));
    for (id, near) in lids.changes(&open, players) {
        server.send_game_message(id, ServerToClientMessage::ChestLids(near));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{join_placed_chest, BlockData, BlockDirection};

    fn player(id: PlayerId, open_chest: Option<IVec3>) -> Player {
        let mut player = Player::new(
            id,
            format!("Player{id}"),
            Vec3::new(0.5, 1.0, 0.5),
            Transform::default(),
        );
        player.inventory.open_chest = open_chest;
        player
    }

    fn chests() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(16, 16, 16));
        for x in [0, 1, 5] {
            let pos = IVec3::new(x, 1, 0);
            world.set_block(pos, BlockData::new(BlockId::Chest, BlockDirection::Front));
            join_placed_chest(&mut world, pos);
        }
        world
    }

    #[test]
    fn the_players_with_a_chest_open_are_counted_by_its_lid_both_halves_as_one() {
        let world = chests();
        let (first, second, alone) = (
            IVec3::new(0, 1, 0),
            IVec3::new(1, 1, 0),
            IVec3::new(5, 1, 0),
        );
        let mut players = vec![
            player(1, Some(first)),
            player(2, Some(second)),
            player(3, Some(alone)),
            player(4, None),
            // a chest no longer there
            player(5, Some(IVec3::new(9, 1, 0))),
        ];
        let counts = open_lid_counts(&world, &players);
        assert_eq!(counts, HashMap::from([(first, 2), (alone, 1)]));
        // one closes the large chest: it stays open for the other
        players[0].inventory.open_chest = None;
        assert_eq!(open_lid_counts(&world, &players).get(&first), Some(&1));
        // the other leaves the game: closed
        players.remove(1);
        assert_eq!(open_lid_counts(&world, &players).get(&first), None);
    }

    #[test]
    fn a_player_is_told_the_lids_open_near_it_when_they_change() {
        let mut lids = ChestLids::default();
        let near = IVec3::new(0, 1, 0);
        let far = IVec3::new(200, 1, 0);
        let open = HashMap::from([(near, 1), (far, 1)]);
        let here = Vec3::new(2.0, 1.0, 0.0);
        // a newcomer is told of the lids open near it, then of nothing while they stay so
        assert_eq!(lids.changes(&open, [(1, here)]), vec![(1, vec![near])]);
        assert_eq!(lids.changes(&open, [(1, here)]), vec![]);
        // it walks to the far one
        let there = Vec3::new(190.0, 1.0, 0.0);
        assert_eq!(lids.changes(&open, [(1, there)]), vec![(1, vec![far])]);
        // the last player closes it: told it closed
        let open = HashMap::from([(near, 1)]);
        assert_eq!(lids.changes(&open, [(1, there)]), vec![(1, vec![])]);
        // a newcomer with nothing open near it is told nothing
        assert_eq!(lids.changes(&open, [(1, there), (2, there)]), vec![]);
        // a player gone is forgotten: back, it is told again
        assert_eq!(lids.changes(&open, [(2, there)]), vec![]);
        assert_eq!(lids.changes(&open, [(1, here)]), vec![(1, vec![near])]);
    }
}
