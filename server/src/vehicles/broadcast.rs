//! What the clients hear of the vehicles (`docs/rfcs/vehicles.md`, Network): each is told of
//! the vehicles near it with all their blocks (`VehicleNews::Spawned`), of the blocks changed on
//! them at once (`VehicleNews::Blocks`), of those gone or out of its view (`Removed`), and of
//! their motions at the world rate (`VehicleMotions`, on the snapshot channel).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bevy::math::Vec3;
use bevy::prelude::{Res, ResMut, Resource};
use bevy_renet::RenetServer;
use shared::messages::vehicle::{VehicleMotion, VehicleMotions, VehicleNews, VehicleView};
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::vehicles::VehicleId;
use shared::world::BlockId;
use shared::{CHUNK_SIZE, MOB_VIEW_DISTANCE};

use super::VehiclePhysics;
use crate::init::RealtimeTick;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// How far from a player the vehicles it is told of are, from the nearest point of their box.
pub const VEHICLE_VIEW: f32 = (MOB_VIEW_DISTANCE * CHUNK_SIZE) as f32;
/// How much further a vehicle goes before a player is told it is out of view.
const VIEW_MARGIN: f32 = 16.0;

/// What each client was told of the vehicles.
#[derive(Resource, Default)]
pub struct VehicleViews {
    known: HashMap<PlayerId, BTreeSet<VehicleId>>,
    /// The vehicles that moved at the last world tick: one more motion is sent when they stop,
    /// so that the clients draw them where they rest.
    moving: HashSet<VehicleId>,
}

impl VehicleViews {
    /// Whether the client was told of the vehicle and holds it.
    pub fn knows(&self, client: PlayerId, id: VehicleId) -> bool {
        self.known
            .get(&client)
            .is_some_and(|known| known.contains(&id))
    }
}

/// The distance from `at` to the vehicle's world box, 0 inside it.
fn distance_to(world_box: (Vec3, Vec3), at: Vec3) -> f32 {
    at.clamp(world_box.0, world_box.1).distance(at)
}

/// Tells each client of the blocks changed on the vehicles it knows, at every real-time tick;
/// at a world tick, also of the vehicles come into or gone out of its view, and of their
/// motions.
pub fn broadcast_vehicles_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
    mut views: ResMut<VehicleViews>,
    mut physics: Option<ResMut<VehiclePhysics>>,
    tick: Option<Res<RealtimeTick>>,
) {
    let world_tick = tick.as_deref().is_none_or(|tick| tick.is_world_tick());
    let tick = tick.map_or(0, |tick| tick.0);
    let views = views.as_mut();
    if world_map.chunks.vehicles().is_empty() && views.known.values().all(BTreeSet::is_empty) {
        return;
    }
    shared::perf_scope!("server.vehicles.broadcast");
    let clients: Vec<PlayerId> = server
        .clients_id()
        .into_iter()
        .filter(|client| world_map.players.contains_key(client))
        .collect();
    views.known.retain(|client, _| clients.contains(client));

    // the blocks changed, to those who know the vehicle
    // The crashes, heard and seen by the players near them
    let torn = physics
        .as_mut()
        .map(|physics| physics.take_torn())
        .unwrap_or_default();
    let mut crashes: BTreeMap<VehicleId, Vec<(Vec3, BlockId)>> = BTreeMap::new();
    for piece in torn {
        crashes
            .entry(piece.vehicle)
            .or_default()
            .push((piece.at, piece.block.id));
    }
    for (id, blocks) in crashes {
        let at = blocks[0].0;
        let message = ServerToClientMessage::Vehicles(VehicleNews::Torn { id, blocks });
        for client in &clients {
            let near = world_map
                .players
                .get(client)
                .is_some_and(|player| player.position.distance(at) <= VEHICLE_VIEW);
            if near {
                server.send_game_message(*client, message.clone());
            }
        }
    }

    let ids: Vec<VehicleId> = world_map.chunks.vehicles().ids().collect();
    for id in ids {
        let Some(vehicle) = world_map.chunks.vehicles_mut().get_mut(id) else {
            continue;
        };
        let cells = vehicle.take_changed_cells();
        if cells.is_empty() {
            continue;
        }
        let updates: Vec<_> = cells
            .into_iter()
            .map(|cell| (cell, vehicle.block(cell).copied()))
            .collect();
        let message = ServerToClientMessage::Vehicles(VehicleNews::Blocks { id, updates });
        for client in &clients {
            if views.knows(*client, id) {
                server.send_game_message(*client, message.clone());
            }
        }
    }
    if !world_tick {
        return;
    }

    let vehicles = world_map.chunks.vehicles();
    let resting = |id: VehicleId| {
        physics
            .as_ref()
            .is_some_and(|physics| physics.is_resting(id))
    };
    let moving: HashSet<VehicleId> = vehicles.ids().filter(|id| !resting(*id)).collect();
    for client in &clients {
        let Some(player) = world_map.players.get(client) else {
            continue;
        };
        let at = player.position;
        let known = views.known.entry(*client).or_default();
        // out of view, or gone
        let gone: Vec<VehicleId> = known
            .iter()
            .copied()
            .filter(|id| {
                vehicles.get(*id).is_none_or(|vehicle| {
                    vehicle.world_box().is_none_or(|world_box| {
                        distance_to(world_box, at) > VEHICLE_VIEW + VIEW_MARGIN
                    })
                })
            })
            .collect();
        for id in gone {
            known.remove(&id);
            server.send_game_message(
                *client,
                ServerToClientMessage::Vehicles(VehicleNews::Removed(id)),
            );
        }
        // come into view
        let mut motions = Vec::new();
        for (id, vehicle) in vehicles.iter() {
            if known.contains(&id) {
                if moving.contains(&id) || views.moving.contains(&id) {
                    motions.push(VehicleMotion::of(id, vehicle));
                }
                continue;
            }
            if vehicle
                .world_box()
                .is_some_and(|world_box| distance_to(world_box, at) <= VEHICLE_VIEW)
            {
                known.insert(id);
                server.send_game_message(
                    *client,
                    ServerToClientMessage::Vehicles(VehicleNews::Spawned(Box::new(
                        VehicleView::of(id, vehicle),
                    ))),
                );
            }
        }
        if !motions.is_empty() {
            server.send_game_message(
                *client,
                ServerToClientMessage::VehicleMotions(VehicleMotions { tick, motions }),
            );
        }
    }
    views.moving = moving;
}
