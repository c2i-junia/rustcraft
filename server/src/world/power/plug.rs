//! The ship plugs and the shore sockets (`docs/rfcs/electricity-aboard.md`, A11): a plug aboard a
//! vehicle at rest whose front rests against a shore socket in the world is plugged into it, and
//! carries the socket's power into its vehicle's networks, one way, shore to ship. The vehicle's
//! networks and the world's never join: the plug holds a buffer in its cell (`PowerCell::energy`),
//! the socket asks the room of that buffer in the world's step (`PowerContext::sockets`), what it
//! is delivered goes into the buffer (`deliver`), and the plug offers what the buffer holds in its
//! vehicle's step right after, spending only what its networks used. No energy is made or lost
//! across it: what the shore delivered is what the ship took, and what waits in the buffer.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use shared::vehicles::parts::facing;
use shared::vehicles::VehicleId;
use shared::world::power::{PowerKind, PowerSim};
use shared::world::ChunkMap;

use super::aboard::touches_loaded_chunks;

/// The speed under which a vehicle rests, its plugs plugged in, in blocks a second.
pub const PLUG_REST_SPEED: f32 = 0.5;
/// The speed at which a plug plugged in is unplugged, in blocks a second: well over
/// `PLUG_REST_SPEED`, so that a ship drifting around it does not plug in and out every tick.
const PLUG_PULL_SPEED: f32 = 2.0 * PLUG_REST_SPEED;
/// How far before a plug's centre, along its facing, the world cell it plugs into is felt, in
/// blocks (as the landing gear feels the ground).
pub const PLUG_REACH: f32 = 0.6;

/// A ship plug plugged into a shore socket this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlugLink {
    pub vehicle: VehicleId,
    /// The plug's cell on its vehicle's grid.
    pub plug: IVec3,
    /// The socket's position in the world.
    pub socket: IVec3,
}

/// The plugs plugged in this tick, among those the vehicles' sims of `sims` know: each plug of a
/// vehicle at rest (anchored, or slower than `PLUG_REST_SPEED` where it is, or than
/// `PLUG_PULL_SPEED` once plugged in, as `last`, the links of the last tick, tell) whose front,
/// felt `PLUG_REACH` before its centre, rests in a shore socket of the world. A socket feeds one plug
/// only, the first by vehicle and cell. A vehicle whose networks stand still, wholly over chunks
/// not loaded (`aboard::touches_loaded_chunks`), plugs nothing in: its socket would fill a buffer
/// nothing empties.
pub fn links(
    chunks: &ChunkMap,
    sims: &HashMap<VehicleId, PowerSim>,
    last: &[PlugLink],
) -> Vec<PlugLink> {
    let mut links = Vec::new();
    let mut taken = HashSet::new();
    for (id, vehicle) in chunks.vehicles().iter() {
        let Some(sim) = sims.get(&id) else {
            continue;
        };
        if !touches_loaded_chunks(vehicle, chunks) {
            continue;
        }
        let com = vehicle.centre_of_mass();
        for plug in sim.plugs() {
            let Some(block) = vehicle
                .block(plug)
                .filter(|block| block.id.power() == Some(PowerKind::Plug))
            else {
                continue;
            };
            let at = vehicle.pose.to_world(plug.as_vec3() + Vec3::splat(0.5));
            let speed = vehicle.velocity + vehicle.spin.cross(at - com);
            let was_in = last
                .iter()
                .any(|link| link.vehicle == id && link.plug == plug);
            let rest = if was_in {
                PLUG_PULL_SPEED
            } else {
                PLUG_REST_SPEED
            };
            if !vehicle.anchored && speed.length() >= rest {
                continue;
            }
            let felt = at + vehicle.pose.dir_to_world(facing(block).as_vec3()) * PLUG_REACH;
            let socket = felt.floor().as_ivec3();
            let in_socket = chunks
                .get_block(socket)
                .is_some_and(|block| block.id.power() == Some(PowerKind::Socket));
            if in_socket && taken.insert(socket) {
                links.push(PlugLink {
                    vehicle: id,
                    plug,
                    socket,
                });
            }
        }
    }
    links
}

/// What each socket of `links` may ask this tick, by its position: the room of its plug's
/// buffer.
pub fn rooms(chunks: &ChunkMap, links: &[PlugLink]) -> HashMap<IVec3, u64> {
    links
        .iter()
        .filter_map(|link| {
            let vehicle = chunks.vehicles().get(link.vehicle)?;
            let block = vehicle.block(link.plug)?;
            let capacity = block.id.power_props().capacity;
            let held = vehicle
                .grid
                .power_cell(link.plug)
                .map_or(0, |cell| cell.energy);
            Some((link.socket, capacity.saturating_sub(held)))
        })
        .collect()
}

/// Puts what each socket was delivered this tick (`socketed`, by its position) into the buffer
/// of its plug of `links`.
pub fn deliver(chunks: &mut ChunkMap, links: &[PlugLink], socketed: &[(IVec3, u64)]) {
    for &(socket, got) in socketed {
        let Some(link) = links.iter().find(|link| link.socket == socket) else {
            continue;
        };
        let Some(vehicle) = chunks.vehicles_mut().get_mut(link.vehicle) else {
            continue;
        };
        if let Some(cell) = vehicle.grid.power_cell_mut(link.plug) {
            cell.energy += got;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Quat;
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::{Vehicle, VehiclePose};
    use shared::world::power::{step_vehicle, PowerCell, PowerContext};
    use shared::world::{
        global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, Chunk, WeatherKind,
    };

    /// The shore socket of the tests, in an empty world loaded from x = -16 to 15.
    const SOCKET: IVec3 = IVec3::new(4, 4, 0);

    fn shore() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-16, 0, -16), IVec3::new(15, 31, 15));
        chunks.set_block(
            SOCKET,
            BlockData::new(BlockId::ShoreSocket, BlockDirection::Front),
        );
        chunks
    }

    /// An anchored ship whose plug, at its grid's origin, faces `facing` from `at`, with a battery
    /// and the planks of `beam` blocks along +x.
    fn ship(at: IVec3, facing: IVec3, beam: i32) -> Vehicle {
        let mut blocks = vec![
            (IVec3::ZERO, facing_block(BlockId::ShipPlug, facing)),
            (
                -facing,
                BlockData::new(BlockId::Battery, BlockDirection::Front),
            ),
        ];
        blocks.extend((1..=beam).map(|x| {
            (
                IVec3::X * x,
                BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
            )
        }));
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(at.as_vec3()));
        vehicle
            .grid
            .insert_power_cell(IVec3::ZERO, PowerCell::default());
        vehicle
            .grid
            .insert_power_cell(-facing, PowerCell::default());
        vehicle.anchored = true;
        vehicle
    }

    /// `chunks` with `ships`, each stepped once, as the vehicles' pass of a tick does, and the
    /// sims that knows their plugs.
    fn moored(
        mut chunks: ChunkMap,
        ships: Vec<(VehicleId, Vehicle)>,
    ) -> (ChunkMap, HashMap<VehicleId, PowerSim>) {
        let ctx = PowerContext {
            tick: 1,
            day: 1,
            daylight: 0,
            weather: WeatherKind::Clear,
            shields: Vec::new(),
            drilling: true,
            sockets: HashMap::new(),
        };
        let mut sims = HashMap::new();
        for (id, mut ship) in ships {
            step_vehicle(&mut sims, id, &mut ship, &chunks, &ctx, &[]);
            chunks.vehicles_mut().insert(id, ship);
        }
        (chunks, sims)
    }

    /// The bugs caught: a ship that does not plug in while it rests, anchored or still, or that
    /// stays plugged in while it moves.
    #[test]
    fn a_resting_ship_is_plugged_in_and_a_moving_one_is_not() {
        let id = VehicleId(1);
        let (mut chunks, sims) = moored(
            shore(),
            vec![(id, ship(SOCKET + IVec3::Y, IVec3::NEG_Y, 0))],
        );
        let plugged = vec![PlugLink {
            vehicle: id,
            plug: IVec3::ZERO,
            socket: SOCKET,
        }];
        assert_eq!(links(&chunks, &sims, &[]), plugged, "anchored");
        let vehicle = chunks.vehicles_mut().get_mut(id).unwrap();
        vehicle.anchored = false;
        assert_eq!(links(&chunks, &sims, &[]), plugged, "still");
        let vehicle = chunks.vehicles_mut().get_mut(id).unwrap();
        vehicle.velocity = Vec3::X * PLUG_REST_SPEED * 3.0;
        assert_eq!(links(&chunks, &sims, &plugged), Vec::new(), "moving away");
    }

    /// The bug caught: a ship drifting around its rest speed, its plug plugged in and out from
    /// one tick to the next: the multimeter read Unplugged and Working by turns. Plugged in, it
    /// stays so until the ship moves well beyond its rest speed.
    #[test]
    fn a_ship_drifting_around_its_rest_speed_stays_plugged_in() {
        let id = VehicleId(1);
        let mut resting = ship(SOCKET + IVec3::Y, IVec3::NEG_Y, 0);
        resting.anchored = false;
        let (mut chunks, sims) = moored(shore(), vec![(id, resting)]);
        let plugged = links(&chunks, &sims, &[]);
        assert_eq!(plugged.len(), 1, "at rest");
        let drift = |chunks: &mut ChunkMap, speed: f32| {
            let vehicle = chunks.vehicles_mut().get_mut(id).unwrap();
            vehicle.velocity = Vec3::X * speed;
        };
        drift(&mut chunks, PLUG_REST_SPEED * 1.2);
        // each tick's links are the next one's `last`
        let mut last = plugged.clone();
        for tick in 0..3 {
            last = links(&chunks, &sims, &last);
            assert_eq!(last, plugged, "drifting, tick {tick}");
        }
        assert_eq!(
            links(&chunks, &sims, &[]),
            Vec::new(),
            "one not plugged in yet waits for the ship to rest"
        );
        drift(&mut chunks, PLUG_REST_SPEED * 3.0);
        assert_eq!(links(&chunks, &sims, &last), Vec::new(), "moving away");
    }

    /// The bug caught: the way a plug faces on its grid taken for the way it faces in the world:
    /// a ship turned about plugs in where its plug faces now.
    #[test]
    fn a_turned_ship_is_plugged_in_where_its_plug_faces_in_the_world() {
        let id = VehicleId(1);
        let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let facing = IVec3::X;
        // once turned, the plug faces the socket from the cell beside it
        let toward = (rotation * facing.as_vec3()).round().as_ivec3();
        assert_ne!(toward, facing);
        let centre = (SOCKET - toward).as_vec3() + Vec3::splat(0.5);
        let mut turned = ship(IVec3::ZERO, facing, 0);
        turned.pose = VehiclePose {
            translation: centre - rotation * Vec3::splat(0.5),
            rotation,
        };
        let (chunks, sims) = moored(shore(), vec![(id, turned)]);
        let found = links(&chunks, &sims, &[]);
        assert_eq!(
            found,
            vec![PlugLink {
                vehicle: id,
                plug: IVec3::ZERO,
                socket: SOCKET,
            }]
        );
    }

    /// The bug caught: a ship spinning in place taken for one at rest, though its plug, far from
    /// its centre of mass, sweeps past the socket.
    #[test]
    fn a_ship_spinning_in_place_is_not_at_rest_at_its_plug() {
        let id = VehicleId(1);
        let mut spinning = ship(SOCKET + IVec3::Y, IVec3::NEG_Y, 12);
        spinning.anchored = false;
        let (mut chunks, sims) = moored(shore(), vec![(id, spinning)]);
        assert_eq!(links(&chunks, &sims, &[]).len(), 1, "still");
        let vehicle = chunks.vehicles_mut().get_mut(id).unwrap();
        let arm = vehicle.pose.to_world(Vec3::splat(0.5)) - vehicle.centre_of_mass();
        let arm = Vec3::new(arm.x, 0.0, arm.z).length();
        // its centre still and its spin slow, its plug well beyond its rest speed
        vehicle.spin = Vec3::Y * (PLUG_REST_SPEED * 3.0 / arm);
        assert!(vehicle.spin.length() < PLUG_REST_SPEED, "an arm of {arm}");
        assert_eq!(links(&chunks, &sims, &[]), Vec::new(), "spinning");
    }

    /// The bug caught: a socket that feeds two plugs, or none of two.
    #[test]
    fn a_socket_feeds_one_plug_only() {
        let (first, second) = (VehicleId(1), VehicleId(2));
        let ships = vec![
            (first, ship(SOCKET + IVec3::Y, IVec3::NEG_Y, 0)),
            (second, ship(SOCKET - IVec3::Y, IVec3::Y, 0)),
        ];
        let (chunks, sims) = moored(shore(), ships);
        let found = links(&chunks, &sims, &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].vehicle, first, "the first in their order");
    }

    /// The bug caught: a ship wholly over chunks not loaded, whose networks stand still, plugged
    /// into a socket of the chunks loaded: its socket would fill a buffer nothing empties.
    #[test]
    fn a_ship_over_chunks_not_loaded_is_not_plugged_in() {
        let mut shore = shore();
        // a socket at the edge of the chunks loaded, the ship's plug just beyond it
        let socket = IVec3::new(15, 4, 0);
        shore.set_block(
            socket,
            BlockData::new(BlockId::ShoreSocket, BlockDirection::Front),
        );
        let at = socket + IVec3::X;
        let beyond = global_block_to_chunk_pos(&at);
        assert!(!shore.is_chunk_loaded(beyond));
        let id = VehicleId(1);
        let (mut chunks, sims) = moored(shore, vec![(id, ship(at, IVec3::NEG_X, 0))]);
        assert_eq!(links(&chunks, &sims, &[]), Vec::new());
        chunks.insert_chunk(beyond, Chunk::new());
        assert_eq!(
            links(&chunks, &sims, &[]).len(),
            1,
            "once its chunk is loaded"
        );
    }
}
