//! The power networks aboard the vehicles (`docs/rfcs/electricity-aboard.md`): one sim per
//! vehicle (`Power::vehicles`), stepped right after the world's in the same world tick, with the
//! world's daylight and weather, its panels reading the world at the vehicle's pose
//! (`shared::world::power::step_vehicle`). Nothing of the world's effects of a step runs for
//! them: no gauge, no liquid, no signal, no drill, no strike, no Tesla coil. Their motors and
//! ion thrusters ask what the physics asked of them since the last world tick, and the physics
//! drives with what they got until the next (Ticks, 1 and 3).

use std::collections::HashMap;

use bevy::prelude::*;
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::power::{PowerContext, PowerSim};
use shared::world::{global_block_to_chunk_pos, ChunkMap};

use super::plug::PlugLink;
use super::{context, Power};
use crate::init::ServerTime;
use crate::world::data::ServerWorldMap;
use crate::world::weather::ServerWeather;

/// A world tick of the networks of every vehicle; the sims of the vehicles gone are dropped.
pub fn vehicle_power_system(
    mut power: ResMut<Power>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    weather: Res<ServerWeather>,
) {
    let map = &mut *world_map;
    let power = &mut *power;
    if map.chunks.vehicles().is_empty() {
        power.vehicles.clear();
        return;
    }
    shared::perf_scope!("server.power.vehicles");
    // no drill digs aboard whatever the rule (`NotOnVehicles`), which then shows
    let context = context(map, &time, &weather, Vec::new(), true);
    step_vehicles(&mut power.vehicles, &mut map.chunks, &context, &power.links);
}

/// A world tick of the networks of the vehicles of `chunks`, whose sims are in `sims`, in
/// `context`, their plugs of `links` plugged into the shore; the sims of the vehicles gone are
/// dropped. Those wholly over chunks not loaded stand still (`touches_loaded_chunks`).
pub fn step_vehicles(
    sims: &mut HashMap<VehicleId, PowerSim>,
    chunks: &mut ChunkMap,
    context: &PowerContext,
    links: &[PlugLink],
) {
    // taken out of the world for the time of their step, which reads the world around them
    let mut vehicles = std::mem::take(chunks.vehicles_mut());
    sims.retain(|id, _| vehicles.contains(*id));
    for (id, vehicle) in vehicles.iter_mut() {
        if touches_loaded_chunks(vehicle, chunks) {
            let plugged: Vec<IVec3> = links
                .iter()
                .filter(|link| link.vehicle == id)
                .map(|link| link.plug)
                .collect();
            shared::world::power::step_vehicle(sims, id, vehicle, chunks, context, &plugged);
        }
    }
    *chunks.vehicles_mut() = vehicles;
}

/// Whether one of the chunks of the world `vehicle` stands in is loaded. A vehicle far from
/// every player stands still, as the world's networks there do; one with an end in the chunks
/// loaded runs whole, its panels over chunks not loaded seeing no sky (`Aboard::sees_sky`).
pub(super) fn touches_loaded_chunks(vehicle: &Vehicle, chunks: &ChunkMap) -> bool {
    let Some((lo, hi)) = vehicle.world_box() else {
        return true;
    };
    let lo = global_block_to_chunk_pos(&lo.floor().as_ivec3());
    let hi = global_block_to_chunk_pos(&hi.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| {
        (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| chunks.is_chunk_loaded(IVec3::new(x, y, z))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::physics::{step, VehiclePhysics};
    use bevy::math::{IVec3, Vec3};
    use shared::vehicles::{fuel::MAX_FUEL, Controls, Vehicle, VehiclePose};
    use shared::world::power::PowerCell;
    use shared::world::{BlockData, BlockDirection, BlockId, WeatherKind};
    use shared::CHUNK_SIZE;

    /// A flat stone ground, its top at y = 0, under a wide strip of loaded chunks.
    fn ground() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-48, -16, -160), IVec3::new(47, 47, 47));
        chunks.fill_box(
            IVec3::new(-48, -4, -160),
            IVec3::new(47, -1, 47),
            BlockId::Stone,
        );
        chunks.take_changed_blocks();
        chunks
    }

    /// The battery of `electric_buggy`, on its motor.
    const BATTERY: IVec3 = IVec3::new(0, 1, 2);

    /// The buggy of `/vehicle spawn buggy` at `at`, whose engine is an electric motor under a
    /// battery holding `energy`, its tank full.
    fn electric_buggy(energy: u64, at: Vec3) -> Vehicle {
        electric_buggy_with(energy, at, &[])
    }

    /// `electric_buggy`, with the blocks of `more` too.
    fn electric_buggy_with(energy: u64, at: Vec3, more: &[(IVec3, BlockId)]) -> Vehicle {
        let (_, text) = crate::vehicles::command::PREFABS
            .iter()
            .find(|(name, _)| *name == "buggy")
            .expect("the buggy");
        let mut blocks = shared::vehicles::blueprint::Blueprint::parse(text)
            .and_then(|blueprint| blueprint.blocks())
            .expect("the buggy reads");
        for (_, block) in &mut blocks {
            if block.id == BlockId::VehicleEngine {
                block.id = BlockId::ElectricMotor;
            }
        }
        assert!(blocks.iter().any(|(cell, _)| *cell == BATTERY - IVec3::Y));
        blocks.push((
            BATTERY,
            BlockData::new(BlockId::Battery, BlockDirection::Front),
        ));
        blocks.extend(
            more.iter()
                .map(|&(cell, id)| (cell, BlockData::new(id, BlockDirection::Front))),
        );
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(at));
        vehicle.grid.insert_power_cell(
            BATTERY,
            PowerCell {
                energy,
                ..PowerCell::default()
            },
        );
        vehicle.fuel = MAX_FUEL;
        vehicle
    }

    /// A world whose vehicles move as on the server: physics steps, and a world tick of their
    /// networks every `WORLD_TICK_RATIO` of them, at night.
    struct Run {
        chunks: ChunkMap,
        physics: VehiclePhysics,
        sims: HashMap<VehicleId, PowerSim>,
        step: u64,
    }

    impl Run {
        fn new(chunks: ChunkMap) -> Self {
            Self {
                chunks,
                physics: VehiclePhysics::default(),
                sims: HashMap::new(),
                step: 0,
            }
        }

        fn steps(&mut self, n: u64) {
            for _ in 0..n {
                step(&mut self.physics, &mut self.chunks, self.step);
                if self.step.is_multiple_of(shared::WORLD_TICK_RATIO) {
                    let tick = self.step / shared::WORLD_TICK_RATIO;
                    let context = PowerContext {
                        tick,
                        day: tick,
                        daylight: 0,
                        weather: WeatherKind::Clear,
                        shields: Vec::new(),
                        drilling: true,
                        sockets: Default::default(),
                    };
                    step_vehicles(&mut self.sims, &mut self.chunks, &context, &[]);
                }
                self.step += 1;
            }
        }

        fn vehicle(&self, id: VehicleId) -> &Vehicle {
            self.chunks.vehicles().get(id).unwrap()
        }

        fn battery(&self, id: VehicleId) -> u64 {
            self.vehicle(id).grid.power_cell(BATTERY).unwrap().energy
        }
    }

    /// `electric_buggy` with a fuel engine in place of its motor and `fuel` in its tank: the
    /// same car, burning fuel.
    fn fuel_buggy(fuel: f32, at: Vec3) -> Vehicle {
        let mut car = electric_buggy(0, at);
        let engine = BlockData::new(BlockId::VehicleEngine, BlockDirection::Front);
        car.set_block(BATTERY - IVec3::Y, Some(engine)).unwrap();
        car.fuel = fuel;
        car
    }

    /// The bugs caught: a motor that drives without power or not at all with it, one weaker or
    /// stronger than the engine it stands for, one that draws while its car stands idle, and
    /// one that burns the tank (`docs/rfcs/electricity-aboard.md`, A9).
    #[test]
    fn a_motor_drives_a_car_with_a_charged_battery_and_not_with_an_empty_one() {
        let full = BlockId::Battery.power_props().capacity;
        let (charged, empty) = (VehicleId(1), VehicleId(2));
        let (fuelled, dry) = (VehicleId(3), VehicleId(4));
        let mut chunks = ground();
        let cars = [
            (charged, electric_buggy(full, Vec3::new(-24.0, 1.5, 0.0))),
            (empty, electric_buggy(0, Vec3::new(-8.0, 1.5, 0.0))),
            (fuelled, fuel_buggy(MAX_FUEL, Vec3::new(8.0, 1.5, 0.0))),
            (dry, fuel_buggy(0.0, Vec3::new(24.0, 1.5, 0.0))),
        ];
        let ids = cars.each_ref().map(|(id, _)| *id);
        for (id, car) in cars {
            chunks.vehicles_mut().insert(id, car);
        }
        let mut run = Run::new(chunks);
        // on its wheels, idle
        run.steps(120);
        assert_eq!(run.battery(charged), full, "idle, the motor draws nothing");
        let from = ids.map(|id| run.vehicle(id).centre_of_mass());
        for id in ids {
            run.chunks.vehicles_mut().get_mut(id).unwrap().controls = Controls {
                forward: 1.0,
                ..Controls::IDLE
            };
        }
        run.steps(180);
        // how far each went ahead: the helm faces north, -Z
        let ahead = |k: usize| from[k].z - run.vehicle(ids[k]).centre_of_mass().z;
        let [went, stayed, engine, creep] = [0, 1, 2, 3].map(ahead);
        assert!(engine > 1.0, "a fuel buggy drives ahead: {engine}");
        assert!(
            (went - engine).abs() < 0.1 * engine,
            "charged, it drove as an engine does: {went} and {engine}"
        );
        // held ahead with no power, it creeps as a dry fuel buggy does (its hull pitched on its
        // suspension), but is never driven ahead
        assert!(
            (stayed - creep).abs() < 0.1 * engine,
            "empty, it was not driven: {stayed} and {creep}"
        );
        assert!(run.battery(charged) < full, "and drew on its battery");
        assert!(run.vehicle(charged).powered);
        assert!(!run.vehicle(empty).powered);
        for id in [charged, empty] {
            assert_eq!(run.vehicle(id).fuel, MAX_FUEL, "a motor burns no fuel");
        }
    }

    /// What the motors of `vehicle` got at the last world tick together, in motors at full
    /// power.
    fn motors_fed(vehicle: &Vehicle) -> f32 {
        vehicle
            .power_fed
            .iter()
            .filter(|(cell, _)| vehicle.block(*cell).unwrap().id == BlockId::ElectricMotor)
            .map(|(_, share)| share)
            .sum()
    }

    /// The bug caught: the drive shared equally by the motors whatever each could give, so that
    /// a dead motor, on a network with no battery, halved what a live one beside it gave, though
    /// the live one alone could cover the drive.
    #[test]
    fn a_dead_motor_beside_a_live_one_takes_nothing_of_the_drive() {
        let full = BlockId::Battery.power_props().capacity;
        let (one, two) = (VehicleId(1), VehicleId(2));
        // on the planks of its front row, apart from the battery and the live motor
        let dead = IVec3::new(-1, 1, -2);
        let mut chunks = ground();
        let cars = [
            (one, electric_buggy(full, Vec3::new(-12.0, 1.5, 0.0))),
            (
                two,
                electric_buggy_with(
                    full,
                    Vec3::new(12.0, 1.5, 0.0),
                    &[(dead, BlockId::ElectricMotor)],
                ),
            ),
        ];
        for (id, mut car) in cars {
            // half the throttle: within what one motor gives
            car.controls = Controls {
                forward: 0.5,
                ..Controls::IDLE
            };
            chunks.vehicles_mut().insert(id, car);
        }
        let mut run = Run::new(chunks);
        run.steps(120);
        let (alone, beside) = (motors_fed(run.vehicle(one)), motors_fed(run.vehicle(two)));
        assert!(alone > 0.0, "{alone}");
        assert!(
            (beside - alone).abs() < 0.02 * alone,
            "beside a dead motor, the live one gives the drive: {beside} of {alone}"
        );
        assert!(run.vehicle(two).powered);
    }

    /// The bug caught: the drive asked of the motors over the physics steps between two world
    /// ticks added up instead of the most of them taken, so that a car drew a multiple of what
    /// it drove with: through the physics, its battery gives each world tick the drive a step
    /// asks, at a throttle its motor covers.
    #[test]
    fn a_motor_draws_the_drive_a_step_asks_at_each_world_tick() {
        let full = BlockId::Battery.power_props().capacity;
        let rate = BlockId::ElectricMotor.power_props().rate;
        let id = VehicleId(1);
        let mut chunks = ground();
        let mut car = electric_buggy(full, Vec3::new(0.0, 1.5, 0.0));
        car.controls = Controls {
            forward: 0.2,
            ..Controls::IDLE
        };
        chunks.vehicles_mut().insert(id, car);
        let mut run = Run::new(chunks);
        // under way, its wheels down, the step after a world tick next
        run.steps(120);
        run.steps(
            shared::WORLD_TICK_RATIO
                - (run.step + shared::WORLD_TICK_RATIO - 1) % shared::WORLD_TICK_RATIO,
        );
        let before = run.battery(id);
        let mut expected = 0;
        for _ in 0..20 {
            // a step asks its drive, and the world tick after the steps between takes it
            run.steps(1);
            let share = f64::from(run.vehicle(id).drive_asked);
            assert!(share > 0.0 && share < 1.0, "within one motor: {share}");
            expected += (rate as f64 * share).round() as u64;
            run.steps(shared::WORLD_TICK_RATIO - 1);
        }
        let drawn = before - run.battery(id);
        assert!(
            drawn.abs_diff(expected) * 100 <= expected,
            "drawn {drawn}, the drive asked {expected}"
        );
    }

    /// The bug caught: a ship far from every player, over chunks not loaded, charged from its
    /// panels as under the open sky, the sky of a chunk not loaded being taken for open.
    #[test]
    fn a_solar_ship_over_chunks_not_loaded_charges_nothing() {
        let ship = |at: Vec3| {
            let blocks = [
                (IVec3::ZERO, BlockId::Battery),
                (IVec3::Y, BlockId::SolarPanel),
            ];
            let mut ship = Vehicle::from_blocks(
                blocks.map(|(cell, id)| (cell, BlockData::new(id, BlockDirection::Front))),
                VehiclePose::at(at),
            );
            for (cell, id) in blocks {
                if id.holds_power_cell() {
                    ship.grid.insert_power_cell(cell, PowerCell::default());
                }
            }
            ship
        };
        let (near, far) = (VehicleId(1), VehicleId(2));
        let mut chunks = ground();
        chunks
            .vehicles_mut()
            .insert(near, ship(Vec3::new(0.0, 8.0, 0.0)));
        // far beyond the strip loaded
        chunks
            .vehicles_mut()
            .insert(far, ship(Vec3::new(4096.0, 8.0, 0.0)));
        let mut sims = HashMap::new();
        for tick in 1..=40 {
            let context = PowerContext {
                tick,
                day: tick,
                daylight: shared::world::signal::MAX_POWER,
                weather: WeatherKind::Clear,
                shields: Vec::new(),
                drilling: true,
                sockets: Default::default(),
            };
            step_vehicles(&mut sims, &mut chunks, &context, &[]);
        }
        let energy = |id: VehicleId| {
            let ship = chunks.vehicles().get(id).unwrap();
            ship.grid.power_cell(IVec3::ZERO).unwrap().energy
        };
        assert!(
            energy(near) > 0,
            "under the sky of chunks loaded, it charges"
        );
        assert_eq!(energy(far), 0, "over chunks not loaded, it stands still");
    }

    /// The bug caught: a station anchored at the edge of the chunks loaded, one end of it over
    /// chunks not loaded, whose networks all stood still, even those in the chunks loaded; or
    /// whose panel over chunks not loaded charged as under the open sky.
    #[test]
    fn a_station_half_over_chunks_not_loaded_runs_and_its_panels_there_see_no_sky() {
        // a panel on a battery at each end of a beam, two networks
        let length = 2 * CHUNK_SIZE;
        let ends = [IVec3::ZERO, IVec3::X * length];
        let mut blocks = Vec::new();
        for end in ends {
            blocks.push((end, BlockId::Battery));
            blocks.push((end + IVec3::Y, BlockId::SolarPanel));
        }
        blocks.extend((1..length).map(|x| (IVec3::X * x, BlockId::OakPlanks)));
        // its near end in the last chunk loaded along +x, its far end beyond
        let near_end = Vec3::new(47.0, 8.0, 0.0);
        let mut station = Vehicle::from_blocks(
            blocks
                .into_iter()
                .map(|(cell, id)| (cell, BlockData::new(id, BlockDirection::Front))),
            VehiclePose::at(near_end),
        );
        let mut chunks = ground();
        assert!(chunks.is_chunk_loaded(global_block_to_chunk_pos(&near_end.as_ivec3())));
        let far_end = near_end.as_ivec3() + IVec3::X * length;
        assert!(!chunks.is_chunk_loaded(global_block_to_chunk_pos(&far_end)));
        for end in ends {
            station.grid.insert_power_cell(end, PowerCell::default());
        }
        station.anchored = true;
        let id = VehicleId(1);
        chunks.vehicles_mut().insert(id, station);
        let mut sims = HashMap::new();
        for tick in 1..=40 {
            let context = PowerContext {
                tick,
                day: tick,
                daylight: shared::world::signal::MAX_POWER,
                weather: WeatherKind::Clear,
                shields: Vec::new(),
                drilling: true,
                sockets: Default::default(),
            };
            step_vehicles(&mut sims, &mut chunks, &context, &[]);
        }
        let energy = |end: IVec3| {
            let station = chunks.vehicles().get(id).unwrap();
            station.grid.power_cell(end).unwrap().energy
        };
        assert!(energy(ends[0]) > 0, "its end in the chunks loaded runs");
        assert_eq!(
            energy(ends[1]),
            0,
            "its panel over chunks not loaded sees no sky"
        );
    }
}
