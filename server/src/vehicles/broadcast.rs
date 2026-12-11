//! What the clients hear of the vehicles (`docs/rfcs/vehicles.md`, Network): each is told of
//! the vehicles near it with all their blocks (`VehicleNews::Spawned`), of the blocks changed on
//! them at once (`VehicleNews::Blocks`), of those gone or out of its view (`Removed`), and of
//! their motions at the world rate (`VehicleMotions`, on the snapshot channel): those of the
//! vehicles that move, and of those whose anchor turned or whose charge changed, at rest as
//! they may be; and once a second those of every vehicle with a charge or a motor, whose last
//! change that channel may have lost.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bevy::math::Vec3;
use bevy::prelude::{Res, ResMut, Resource};
use bevy_renet::RenetServer;
use shared::messages::vehicle::{VehicleMotion, VehicleMotions, VehicleNews, VehicleView};
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::vehicles::{Vehicle, VehicleId, Vehicles};
use shared::world::BlockId;
use shared::{CHUNK_SIZE, MOB_VIEW_DISTANCE, WORLD_TICKS_PER_SECOND};

use super::VehiclePhysics;
use crate::init::RealtimeTick;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// How far from a player the vehicles it is told of are, from the nearest point of their box.
pub const VEHICLE_VIEW: f32 = (MOB_VIEW_DISTANCE * CHUNK_SIZE) as f32;
/// How much further a vehicle goes before a player is told it is out of view.
const VIEW_MARGIN: f32 = 16.0;
/// How far from a vehicle's core the players hear its anchor go down or up, and read it.
const ANCHOR_HEARD: f32 = 24.0;

/// What each client was told of the vehicles.
#[derive(Resource, Default)]
pub struct VehicleViews {
    known: HashMap<PlayerId, BTreeSet<VehicleId>>,
    /// The vehicles that moved at the last world tick: one more motion is sent when they stop,
    /// so that the clients draw them where they rest.
    moving: HashSet<VehicleId>,
    /// Whether each vehicle was anchored when last seen, and by its landing gear: a change is
    /// told to the players near it.
    anchors: HashMap<VehicleId, (bool, bool)>,
    /// The charge of each vehicle and whether its motors were fed, when last seen: a change is
    /// told with its motion, for its rider's HUD.
    powers: HashMap<VehicleId, (Option<u8>, bool)>,
    /// The world ticks counted since the server started: the clock of the charges told again.
    world_ticks: u64,
}

impl VehicleViews {
    /// Whether the client was told of the vehicle and holds it.
    pub fn knows(&self, client: PlayerId, id: VehicleId) -> bool {
        self.known
            .get(&client)
            .is_some_and(|known| known.contains(&id))
    }

    /// The vehicles whose anchor went down or up since the last call, with whether it is down,
    /// whether their landing gear dropped or lifted it (`physics::land_on_gear`) and where their
    /// core is. A vehicle seen for the first time is not one of them.
    fn anchors_turned(&mut self, vehicles: &Vehicles) -> Vec<(VehicleId, bool, bool, Vec3)> {
        let mut turned = Vec::new();
        for (id, vehicle) in vehicles.iter() {
            let now = (vehicle.anchored, vehicle.gear_held);
            let was = self.anchors.insert(id, now);
            if let Some((was_anchored, was_held)) = was.filter(|(was, _)| *was != now.0) {
                let gear = if was_anchored { was_held } else { now.1 };
                turned.push((id, vehicle.anchored, gear, core_of(vehicle)));
            }
        }
        self.anchors.retain(|id, _| vehicles.contains(*id));
        turned
    }

    /// The vehicles whose charge or feeding of their motors changed since the last call
    /// (`Vehicle::charge`, `Vehicle::powered`). A vehicle seen for the first time is not one of
    /// them.
    fn powers_changed(&mut self, vehicles: &Vehicles) -> Vec<VehicleId> {
        let mut changed = Vec::new();
        for (id, vehicle) in vehicles.iter() {
            let now = (vehicle.charge, vehicle.powered);
            if self.powers.insert(id, now).is_some_and(|was| was != now) {
                changed.push(id);
            }
        }
        self.powers.retain(|id, _| vehicles.contains(*id));
        changed
    }

    /// The vehicles whose charge and feeding of their motors are told at this world tick: those
    /// where they changed (`powers_changed`), and once a second every one with a charge or a
    /// motor, at rest as it may be, since a motion that told a change may have been lost. Each
    /// is told again at the tick of the second its id falls on, so that the vehicles told again
    /// are spread over the second, not one burst too big for a message.
    fn powers_to_tell(&mut self, vehicles: &Vehicles) -> Vec<VehicleId> {
        let mut told = self.powers_changed(vehicles);
        let tick = self.world_ticks % WORLD_TICKS_PER_SECOND;
        told.extend(
            vehicles
                .iter()
                .filter(|(id, vehicle)| {
                    id.0 % WORLD_TICKS_PER_SECOND == tick
                        && (vehicle.charge.is_some() || !vehicle.power_fed.is_empty())
                })
                .map(|(id, _)| id),
        );
        self.world_ticks += 1;
        told
    }
}

/// Where the vehicle's core is in the world, or its centre of mass when it has none.
fn core_of(vehicle: &Vehicle) -> Vec3 {
    vehicle
        .blocks()
        .find(|(_, block)| block.id == BlockId::VehicleCore)
        .map_or_else(
            || vehicle.centre_of_mass(),
            |(cell, _)| vehicle.pose.to_world(cell.as_vec3() + Vec3::splat(0.5)),
        )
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
    // The anchors dropped or lifted, by a click on a core or by a command: heard and read by the
    // players near, so that a vehicle held still is never taken for a broken one
    // or by a landing gear, which clanks as an anchor
    for (id, anchored, gear, at) in views.anchors_turned(world_map.chunks.vehicles()) {
        let (text, sound) = match (anchored, gear) {
            (true, false) => ("hud.vehicle.anchored", "vehicle/anchor_drop"),
            (false, false) => ("hud.vehicle.unanchored", "vehicle/anchor_lift"),
            (true, true) => ("hud.vehicle.landed", "vehicle/anchor_drop"),
            (false, true) => ("hud.vehicle.lifted", "vehicle/anchor_lift"),
        };
        for client in &clients {
            let near = world_map
                .players
                .get(client)
                .is_some_and(|player| player.position.distance(at) <= ANCHOR_HEARD);
            if near {
                server.send_game_message(
                    *client,
                    ServerToClientMessage::ModActionBar { text: text.into() },
                );
                server.send_game_message(
                    *client,
                    ServerToClientMessage::ModSound {
                        name: sound.into(),
                        at,
                        volume: 1.0,
                    },
                );
            }
        }
        // its motion tells the clients, at rest as it may be
        views.moving.insert(id);
    }
    if !world_tick {
        return;
    }
    // the charge aboard, which changes at the world ticks
    let powers = views.powers_to_tell(world_map.chunks.vehicles());
    views.moving.extend(powers);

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

#[cfg(test)]
mod tests {
    use bevy::math::IVec3;
    use shared::vehicles::VehiclePose;
    use shared::world::{BlockData, BlockDirection};

    use super::*;

    /// The bug caught: the anchor told at each tick, or at a vehicle's first sighting (a Core
    /// placed in the world founds an anchored vehicle), or never once it changed.
    #[test]
    fn an_anchor_is_told_once_when_it_turns_and_never_at_first_sight() {
        let mut vehicles = Vehicles::default();
        let core = BlockData::new(BlockId::VehicleCore, BlockDirection::Front);
        let mut vehicle = Vehicle::from_blocks([(IVec3::ZERO, core)], VehiclePose::at(Vec3::ZERO));
        vehicle.anchored = true;
        let id = VehicleId(1);
        vehicles.insert(id, vehicle);
        let mut views = VehicleViews::default();
        assert!(views.anchors_turned(&vehicles).is_empty(), "first sight");
        assert!(views.anchors_turned(&vehicles).is_empty(), "unchanged");

        vehicles.get_mut(id).unwrap().anchored = false;
        let turned = views.anchors_turned(&vehicles);
        assert_eq!(turned.len(), 1);
        assert!(!turned[0].1, "told lifted");
        assert!(!turned[0].2, "by hand");
        assert!(
            turned[0].3.distance(Vec3::splat(0.5)) < 1e-3,
            "heard at the core"
        );
        assert!(views.anchors_turned(&vehicles).is_empty(), "told once");

        // the landing gear holds it, then lets it go at once with its hold
        let held = vehicles.get_mut(id).unwrap();
        (held.anchored, held.gear_held) = (true, true);
        let turned = views.anchors_turned(&vehicles);
        assert!(turned[0].1 && turned[0].2, "told landed");
        let lifted = vehicles.get_mut(id).unwrap();
        (lifted.anchored, lifted.gear_held) = (false, false);
        let turned = views.anchors_turned(&vehicles);
        assert!(!turned[0].1 && turned[0].2, "told lifted off its gear");

        vehicles.remove(id);
        views.anchors_turned(&vehicles);
        assert!(views.anchors.is_empty(), "a vehicle gone is forgotten");
    }

    /// The bug caught: the charge of a vehicle at rest never told, or told at every tick.
    #[test]
    fn a_change_of_the_charge_is_told_once_and_never_at_first_sight() {
        let mut vehicles = Vehicles::default();
        let battery = BlockData::new(BlockId::Battery, BlockDirection::Front);
        let id = VehicleId(1);
        let mut vehicle =
            Vehicle::from_blocks([(IVec3::ZERO, battery)], VehiclePose::at(Vec3::ZERO));
        vehicle.charge = Some(10);
        vehicles.insert(id, vehicle);
        let mut views = VehicleViews::default();
        assert!(views.powers_changed(&vehicles).is_empty(), "first sight");
        vehicles.get_mut(id).unwrap().charge = Some(11);
        assert_eq!(views.powers_changed(&vehicles), vec![id]);
        assert!(views.powers_changed(&vehicles).is_empty(), "told once");
        vehicles.remove(id);
        views.powers_changed(&vehicles);
        assert!(views.powers.is_empty(), "a vehicle gone is forgotten");
    }

    /// The bug caught: every electric vehicle told again in the same world tick, one burst too
    /// big for a message, sliced on an unreliable channel where a lost slice drops the motions
    /// of the moving vehicles too; or a vehicle at rest never told again.
    #[test]
    fn the_powers_told_again_are_spread_over_the_second_and_each_told_once() {
        let mut vehicles = Vehicles::default();
        let battery = BlockData::new(BlockId::Battery, BlockDirection::Front);
        let count = 3 * WORLD_TICKS_PER_SECOND;
        for n in 0..count {
            let mut vehicle =
                Vehicle::from_blocks([(IVec3::ZERO, battery)], VehiclePose::at(Vec3::ZERO));
            vehicle.charge = Some(10);
            vehicles.insert(VehicleId(n), vehicle);
        }
        let mut views = VehicleViews::default();
        let mut told = HashMap::<VehicleId, u32>::new();
        for _ in 0..WORLD_TICKS_PER_SECOND {
            let now = views.powers_to_tell(&vehicles);
            assert!(
                now.len() as u64 <= count.div_ceil(WORLD_TICKS_PER_SECOND),
                "{} told in one tick",
                now.len()
            );
            for id in now {
                *told.entry(id).or_default() += 1;
            }
        }
        assert_eq!(
            told.len() as u64,
            count,
            "every vehicle told within a second"
        );
        assert!(told.values().all(|&times| times == 1), "{told:?}");
    }
}
