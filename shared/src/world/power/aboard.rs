//! Electricity aboard a vehicle (`docs/rfcs/electricity-aboard.md`): each vehicle's grid has a
//! sim of its own (`PowerSim::for_vehicle`), which the server steps right after the world's
//! (`step_vehicle`), so that its networks never join the world's. Its devices read the world
//! around the vehicle at its pose (`Aboard`): its panels the world's sky and Void, and how far
//! they lean (`Sun`); its generators burn the vehicle's tank. Those that need the world around
//! them do nothing there (`PowerKind::works_aboard`). What changes of their look is told to the
//! clients without weighing the vehicle again (A3), and its batteries' charge is kept for its
//! rider (`Vehicle::charge`, A8).

use std::collections::HashMap;

use bevy::math::{IVec3, Vec3};

use super::specs::FUEL_MJ_PER_TICK;
use super::world::in_the_void;
use super::{PowerContext, PowerSim};
use crate::vehicles::{power_share, sort_shares, Vehicle, VehicleId, VehiclePose};
use crate::world::ticks::sees_sky;
use crate::world::{global_block_to_chunk_pos, BlockId, ChunkMap};

/// Where a vehicle's grid lies in the world, for a step of its sim (`PowerSim::step_aboard`).
#[derive(Debug, Clone, Copy)]
pub struct Aboard<'a> {
    /// The world around the vehicle: its sky and its vault.
    pub world: &'a ChunkMap,
    pub pose: VehiclePose,
    /// The energy in the vehicle's tank, in mJ, which its generators burn (A6): none when it
    /// burns for free (`Vehicle::free_fuel`).
    pub tank: Option<u64>,
    /// What its drive asked of its electric motors together since the last world tick, in
    /// motors at full power (`Vehicle::drive_asked`): its networks serve it in their order, the
    /// running motors of each sharing what the ones before left (A9).
    pub drive: f32,
    /// What its ion thrusters asked since the last world tick, by grid cell, as a share of their
    /// rated power (`Vehicle::power_asked`).
    pub asked: &'a [(IVec3, f32)],
    /// Its ship plugs plugged into a shore socket this tick, by grid cell (A11).
    pub plugged: &'a [IVec3],
}

impl<'a> Aboard<'a> {
    /// `vehicle` in `world`, as it is now, its motors and ion thrusters asking nothing, its plugs
    /// plugged into nothing.
    pub fn of(vehicle: &Vehicle, world: &'a ChunkMap) -> Self {
        let tank = f64::from(vehicle.fuel.max(0.0)) * FUEL_MJ_PER_TICK as f64;
        Self {
            world,
            pose: vehicle.pose,
            tank: (!vehicle.free_fuel).then_some(tank as u64),
            drive: 0.0,
            asked: &[],
            plugged: &[],
        }
    }

    /// What the ion thruster at `cell` asks, in mJ this tick: its share asked of its rated power
    /// `rate`.
    pub(super) fn asked(&self, cell: IVec3, rate: u64) -> u64 {
        let share = f64::from(power_share(self.asked, cell).clamp(0.0, 1.0));
        (rate as f64 * share).round() as u64
    }

    /// The world point at the centre of the grid cell `cell`.
    fn centre(&self, cell: IVec3) -> Vec3 {
        self.pose.to_world(cell.as_vec3() + Vec3::splat(0.5))
    }

    /// Whether the panel at `cell` of `grid` sees the sky (A4): the cells above it on its grid
    /// are free, and so is the column of the world above where it is. A panel whose chunk of the
    /// world is not loaded sees none: its sky would be taken for open, under a roof as it may be.
    pub(super) fn sees_sky(&self, grid: &ChunkMap, cell: IVec3) -> bool {
        let at = self.centre(cell).floor().as_ivec3();
        self.world.is_chunk_loaded(global_block_to_chunk_pos(&at))
            && sees_sky(grid, cell)
            && sees_sky(self.world, at)
    }
}

/// How the sun falls on a solar panel this tick (A4, A5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sun {
    /// Whether it is in the Void (`world::in_the_void`), which knows no night and no weather.
    pub(super) void: bool,
    /// How much its top faces the sky, `max(0, up · Y)` of its grid's up: 1 in the world.
    pub(super) up: f32,
}

impl Sun {
    /// The sun on the panel at `pos` of `world`, a vehicle's grid when `aboard`.
    pub(super) fn on(world: &ChunkMap, pos: IVec3, aboard: Option<&Aboard>) -> Self {
        match aboard {
            None => Self {
                void: in_the_void(world, pos.y as f32 + 0.5),
                up: 1.0,
            },
            Some(aboard) => Self {
                void: in_the_void(aboard.world, aboard.centre(pos).y),
                up: aboard.pose.dir_to_world(Vec3::Y).y.max(0.0),
            },
        }
    }
}

/// A world tick of the networks aboard `vehicle`, the vehicle `id` of `world`, whose sim is in
/// `sims` (`docs/rfcs/electricity-aboard.md`, Ticks, 3). A vehicle without a sim, or whose grid
/// no sim looked at yet (made, loaded, split off), gets a fresh one, which takes in its whole
/// grid. Then the blocks changed on it are taken in, its networks rebuilt and stepped, what its
/// generators burnt taken out of its tank, the look changes told to the clients without
/// weighing the vehicle again (A3), and the charge of its batteries kept for its rider (A8).
/// Its motors and ion thrusters ask what its physics asked of them since the last world tick
/// (`Vehicle::drive_asked`, `Vehicle::power_asked`, taken), and what they got is left for its
/// physics (`Vehicle::power_fed`), with whether they got at least half of it, a drive that no
/// motor could serve counted as asked (`Vehicle::powered`). Its ship plugs at the cells
/// `plugged` are plugged into a shore socket (A11).
pub fn step_vehicle(
    sims: &mut HashMap<VehicleId, PowerSim>,
    id: VehicleId,
    vehicle: &mut Vehicle,
    world: &ChunkMap,
    ctx: &PowerContext,
    plugged: &[IVec3],
) {
    // the edits of its grid not taken in yet change its blocks: they weigh it again
    vehicle.take_in_edits();
    let drive = std::mem::take(&mut vehicle.drive_asked);
    let asked = std::mem::take(&mut vehicle.power_asked);
    let aboard = Aboard {
        drive,
        asked: &asked,
        plugged,
        ..Aboard::of(vehicle, world)
    };
    let fresh = !vehicle.grid.keeps_power_loaded_chunks() || !sims.contains_key(&id);
    let sim = sims.entry(id).or_insert_with(PowerSim::for_vehicle);
    let grid = &mut vehicle.grid;
    if fresh {
        *sim = PowerSim::for_vehicle();
        grid.keep_power_loaded_chunks();
        grid.take_power_loaded_chunks();
        grid.take_power_changed_blocks();
        let mut chunks: Vec<IVec3> = grid.chunk_positions().collect();
        chunks.sort_by_key(|chunk| chunk.to_array());
        for chunk in chunks {
            sim.load_chunk(grid, chunk);
        }
    }
    for chunk in grid.take_power_loaded_chunks() {
        sim.load_chunk(grid, chunk);
    }
    for pos in grid.take_power_changed_blocks() {
        sim.notify(grid, pos);
    }
    sim.rebuild(grid);
    let effects = sim.step_aboard(grid, ctx, &aboard);
    let burnt = effects.burnt;
    // a vehicle that asked nothing of its motors is powered, if it has any; the drive is asked
    // whole, whatever its motors could take of it (a lever holding one)
    let motor_rate = BlockId::ElectricMotor.power_props().rate;
    let drive_asked = effects.drive_asked + (f64::from(drive) * motor_rate as f64).round() as u64;
    vehicle.powered = !effects.fed.is_empty() && effects.drive_got * 2 >= drive_asked;
    vehicle.power_fed = effects.fed;
    sort_shares(&mut vehicle.power_fed);
    if burnt > 0 && !vehicle.free_fuel {
        let ticks = burnt as f64 / FUEL_MJ_PER_TICK as f64;
        vehicle.fuel = (vehicle.fuel - ticks as f32).max(0.0);
    }
    // a battery's bars, a generator lit, a cable live: sent as changed cells, the body as it was
    let mut looks = vehicle.grid.take_changed_blocks();
    looks.extend(vehicle.grid.take_unsent_blocks());
    for cell in looks {
        vehicle.touch(cell);
    }
    vehicle.charge = sim.charge(&vehicle.grid);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::building::interact_on_grid;
    use crate::world::power::devices::{LIVE_HOLD_TICKS, LIVE_OFF_TICKS};
    use crate::world::power::specs::FUEL_MJ_PER_TICK;
    use crate::world::power::world::VOID_SUN_FACTOR;
    use crate::world::power::{state, PowerCell, PowerStatus};
    use crate::world::signal::MAX_POWER;
    use crate::world::{BlockData, BlockDirection, BlockId, Vault, WeatherKind};
    use bevy::math::Quat;

    const ID: VehicleId = VehicleId(1);
    /// Where the vehicles' grids start, high above the ground of `world`.
    const HIGH: f32 = 100.0;

    /// An empty world loaded around the vehicles, with no vault.
    fn world() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-16, 0, -16), IVec3::new(31, 127, 31))
    }

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    /// A vehicle of `blocks` at `pose`, each device with its cell.
    fn vehicle(blocks: &[(IVec3, BlockId)], pose: VehiclePose) -> Vehicle {
        let mut vehicle =
            Vehicle::from_blocks(blocks.iter().map(|&(cell, id)| (cell, block(id))), pose);
        for &(cell, id) in blocks {
            if id.holds_power_cell() {
                vehicle.grid.insert_power_cell(cell, PowerCell::default());
            }
        }
        vehicle
    }

    /// A panel on a battery, and a cable beside them both.
    fn solar() -> Vec<(IVec3, BlockId)> {
        vec![
            (IVec3::Y, BlockId::SolarPanel),
            (IVec3::ZERO, BlockId::Battery),
            (IVec3::X, BlockId::PowerCable),
        ]
    }

    const PANEL: IVec3 = IVec3::Y;
    const BATTERY: IVec3 = IVec3::ZERO;

    /// A vehicle and the world it flies in, ticking as the server does.
    struct Ride {
        world: ChunkMap,
        vehicle: Vehicle,
        sims: HashMap<VehicleId, PowerSim>,
        tick: u64,
        daylight: u8,
        weather: WeatherKind,
        /// Its ship plugs plugged into a shore socket, by grid cell.
        plugged: Vec<IVec3>,
    }

    impl Ride {
        fn new(world: ChunkMap, vehicle: Vehicle) -> Self {
            Self {
                world,
                vehicle,
                sims: HashMap::new(),
                tick: 0,
                daylight: MAX_POWER,
                weather: WeatherKind::Clear,
                plugged: Vec::new(),
            }
        }

        fn ticks(&mut self, n: u64) {
            for _ in 0..n {
                self.tick += 1;
                let ctx = PowerContext {
                    tick: self.tick,
                    day: self.tick,
                    daylight: self.daylight,
                    weather: self.weather,
                    shields: Vec::new(),
                    drilling: true,
                    sockets: HashMap::new(),
                };
                step_vehicle(
                    &mut self.sims,
                    ID,
                    &mut self.vehicle,
                    &self.world,
                    &ctx,
                    &self.plugged,
                );
            }
        }

        fn energy(&self, cell: IVec3) -> u64 {
            self.vehicle
                .grid
                .power_cell(cell)
                .map_or(0, |cell| cell.energy)
        }

        fn status(&self, cell: IVec3) -> Option<PowerStatus> {
            self.sims[&ID].status(cell)
        }

        /// What the battery at `BATTERY` takes in `n` ticks.
        fn charged_in(&mut self, n: u64) -> u64 {
            let before = self.energy(BATTERY);
            self.ticks(n);
            self.energy(BATTERY) - before
        }
    }

    #[test]
    fn a_panel_aboard_charges_a_battery_aboard_and_not_by_night() {
        let mut ride = Ride::new(world(), vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)));
        ride.ticks(20);
        assert!(ride.energy(BATTERY) > 0);
        assert_eq!(ride.status(PANEL), Some(PowerStatus::Working));
        ride.daylight = 0;
        ride.ticks(5);
        assert_eq!(ride.charged_in(20), 0, "the world's night");
        assert_eq!(ride.status(PANEL), Some(PowerStatus::Night));
    }

    /// The bug caught: a battery's bars, a cable lit or a generator lit aboard bumping the
    /// vehicle's revision, which rebuilds its physics body.
    #[test]
    fn a_look_change_aboard_is_told_and_leaves_the_revision_as_it_was() {
        let mut ride = Ride::new(world(), vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)));
        ride.vehicle.take_changed_cells();
        let revision = ride.vehicle.revision();
        ride.ticks(5);
        let cable = ride.vehicle.block(IVec3::X).copied().unwrap();
        assert_ne!(cable.level & state::LIVE, 0, "the cable went live");
        assert!(ride.vehicle.take_changed_cells().contains(&IVec3::X));
        assert_eq!(ride.vehicle.revision(), revision);
    }

    #[test]
    fn every_device_that_needs_the_world_says_so_aboard_and_moves_nothing() {
        let world_only: Vec<BlockId> = BlockId::ENGINE
            .into_iter()
            .filter(|id| id.power().is_some_and(|kind| !kind.works_aboard()))
            .collect();
        assert!(world_only.contains(&BlockId::WindTurbine));
        for id in world_only {
            // beside a battery half full, which neither charges nor gives
            let mut ride = Ride::new(
                world(),
                vehicle(
                    &[(IVec3::ZERO, id), (IVec3::X, BlockId::Battery)],
                    VehiclePose::at(Vec3::Y * HIGH),
                ),
            );
            let half = BlockId::Battery.power_props().capacity / 2;
            ride.vehicle.grid.power_cell_mut(IVec3::X).unwrap().energy = half;
            ride.weather = WeatherKind::Thunder;
            ride.ticks(20);
            assert_eq!(
                ride.status(IVec3::ZERO),
                Some(PowerStatus::NotOnVehicles),
                "{id:?}"
            );
            assert_eq!(ride.energy(IVec3::X), half, "{id:?}");
            assert_eq!(ride.vehicle.len(), 2, "{id:?} dug nothing");
        }
    }

    #[test]
    fn a_panel_in_the_void_gives_twice_its_noon_power_at_night_in_a_storm() {
        let noon = Ride::new(world(), vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)))
            .charged_in_after(5, 20);
        assert!(noon > 0);
        // the Void starts under the vehicle
        let vault = Vault::new(0, HIGH as i32 - 4).unwrap();
        let mut void = world();
        void.set_vault(Some(vault));
        let mut ride = Ride::new(void, vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)));
        (ride.daylight, ride.weather) = (0, WeatherKind::Thunder);
        let in_the_void = ride.charged_in_after(5, 20);
        assert!(
            (in_the_void as f32 - noon as f32 * VOID_SUN_FACTOR).abs() <= 20.0,
            "{in_the_void} in the Void against {noon} at noon"
        );
        assert_eq!(ride.status(PANEL), Some(PowerStatus::Working));
    }

    #[test]
    fn an_upside_down_ships_panel_gives_nothing_and_a_leaning_ones_less() {
        let at = |angle: f32| VehiclePose {
            translation: Vec3::Y * HIGH,
            rotation: Quat::from_rotation_x(angle),
        };
        let gain = |angle: f32| {
            let mut ride = Ride::new(world(), vehicle(&solar(), at(angle)));
            let gain = ride.charged_in_after(5, 20);
            (gain, ride.status(PANEL))
        };
        let (upright, _) = gain(0.0);
        let (leaning, _) = gain(std::f32::consts::FRAC_PI_4);
        let (upside_down, status) = gain(std::f32::consts::PI);
        assert!(upright > leaning && leaning > 0, "{upright} {leaning}");
        assert_eq!(upside_down, 0);
        assert_eq!(status, Some(PowerStatus::NoSky));
    }

    #[test]
    fn a_panel_aboard_under_a_roof_of_the_world_or_of_its_grid_gives_nothing() {
        let mut roofed = world();
        roofed.set_block(IVec3::new(0, HIGH as i32 + 10, 0), block(BlockId::Stone));
        let mut ride = Ride::new(roofed, vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)));
        assert_eq!(ride.charged_in_after(5, 20), 0, "a roof of the world");
        assert_eq!(ride.status(PANEL), Some(PowerStatus::NoSky));

        let mut decked = solar();
        decked.push((PANEL + IVec3::Y * 2, BlockId::OakPlanks));
        let mut ride = Ride::new(world(), vehicle(&decked, VehiclePose::at(Vec3::Y * HIGH)));
        assert_eq!(ride.charged_in_after(5, 20), 0, "a deck above it");
    }

    /// A generator on a battery, `fuel` ticks of a furnace's in the tank.
    fn generator_ride(fuel: f32) -> Ride {
        let mut ship = vehicle(
            &[
                (IVec3::ZERO, BlockId::Battery),
                (IVec3::Y, BlockId::CombustionGenerator),
            ],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        ship.fuel = fuel;
        Ride::new(world(), ship)
    }

    #[test]
    fn a_generator_aboard_burns_the_tank_and_stops_when_it_is_empty() {
        let generator = IVec3::Y;
        let rate = BlockId::CombustionGenerator.power_props().rate;
        // enough for some ticks at full power, not for the run
        let fuel = (rate * 10 / FUEL_MJ_PER_TICK) as f32;
        let mut ride = generator_ride(fuel);
        ride.ticks(3);
        assert_eq!(
            ride.vehicle.block(generator).unwrap().id,
            BlockId::LitCombustionGenerator
        );
        assert_eq!(ride.status(generator), Some(PowerStatus::Working));
        assert!(ride.vehicle.fuel < fuel);
        ride.ticks(20);
        assert_eq!(ride.vehicle.fuel, 0.0);
        let charged = ride.energy(BATTERY);
        let burnt = (f64::from(fuel) * FUEL_MJ_PER_TICK as f64) as u64;
        assert!(charged.abs_diff(burnt) < 1000, "{charged} of {burnt}");
        assert_eq!(ride.charged_in(10), 0, "the tank empty");
        assert_eq!(ride.status(generator), Some(PowerStatus::NoFuel));
        // it goes out by the rule of the cables
        ride.ticks(LIVE_HOLD_TICKS + LIVE_OFF_TICKS);
        assert_eq!(
            ride.vehicle.block(generator).unwrap().id,
            BlockId::CombustionGenerator
        );

        // a Creative driver's burns for nothing
        let mut free = generator_ride(0.0);
        free.vehicle.free_fuel = true;
        assert!(free.charged_in_after(3, 10) > 0);
        assert_eq!(free.vehicle.fuel, 0.0);
    }

    /// A plug below a battery under a generator, its buffer full, the tank full.
    const PLUG: IVec3 = IVec3::NEG_Y;

    fn shore_ride() -> Ride {
        let mut ship = vehicle(
            &[
                (PLUG, BlockId::ShipPlug),
                (BATTERY, BlockId::Battery),
                (IVec3::Y, BlockId::CombustionGenerator),
            ],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        ship.fuel = crate::vehicles::fuel::MAX_FUEL;
        ship.grid.power_cell_mut(PLUG).unwrap().energy = BlockId::ShipPlug.power_props().capacity;
        Ride::new(world(), ship)
    }

    /// The bug caught: a ship plugged into the shore that still burnt its tank, its plug's
    /// offer shared with its generators' (`docs/rfcs/electricity-aboard.md`, A11): the shore
    /// gives first, then the tank.
    #[test]
    fn a_plugged_ship_takes_the_shore_before_burning_its_tank() {
        let mut ride = shore_ride();
        ride.plugged = vec![PLUG];
        let buffer = ride.energy(PLUG);
        let charged = ride.charged_in(10);
        assert!(charged > 0, "its battery charged");
        assert_eq!(
            ride.vehicle.fuel,
            crate::vehicles::fuel::MAX_FUEL,
            "on the shore alone"
        );
        assert_eq!(buffer - ride.energy(PLUG), charged, "none made or lost");
        assert_eq!(ride.status(PLUG), Some(PowerStatus::Working));
        assert_eq!(ride.status(IVec3::Y), Some(PowerStatus::Idle));
    }

    /// The bug caught: the energy left in the buffer of a plug unplugged, lost to its ship.
    /// It is energy aboard: the plug gives it, and says it is unplugged.
    #[test]
    fn an_unplugged_plug_gives_what_its_buffer_holds_and_says_so() {
        let mut ride = shore_ride();
        let buffer = ride.energy(PLUG);
        let charged = ride.charged_in(10);
        assert!(charged > 0, "its battery charged");
        assert_eq!(
            ride.vehicle.fuel,
            crate::vehicles::fuel::MAX_FUEL,
            "from the buffer"
        );
        assert_eq!(buffer - ride.energy(PLUG), charged, "none made or lost");
        assert_eq!(ride.status(PLUG), Some(PowerStatus::Unplugged));
    }

    /// The bug caught: a generator aboard lit only on the ticks it gave, so that a drive that
    /// came and went made it blink, and told its vehicle's blocks again every tick.
    #[test]
    fn a_generator_aboard_does_not_blink_while_a_motor_asks_on_and_off() {
        let generator = IVec3::ZERO;
        let mut ship = vehicle(
            &[
                (generator, BlockId::CombustionGenerator),
                (MOTOR, BlockId::ElectricMotor),
            ],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        ship.fuel = crate::vehicles::fuel::MAX_FUEL;
        let mut ride = Ride::new(world(), ship);
        ride.driven(1.0, 1);
        let lit = |ride: &Ride| ride.vehicle.block(generator).unwrap().id;
        assert_eq!(lit(&ride), BlockId::LitCombustionGenerator);
        ride.vehicle.take_changed_cells();
        for tick in 0..20 {
            ride.driven(if tick % 2 == 0 { 0.0 } else { 1.0 }, 1);
            assert_eq!(lit(&ride), BlockId::LitCombustionGenerator, "tick {tick}");
            assert!(!ride.vehicle.take_changed_cells().contains(&generator));
        }
    }

    #[test]
    fn a_fuel_poured_on_a_generator_aboard_goes_into_the_tank() {
        use crate::messages::{NetworkAction, PlayerFrameInput};
        use crate::players::blocks::{simulate_player_block_interactions, CallerType};
        use crate::players::Player;
        use crate::vehicles::aboard::DeckFrame;
        use crate::world::{ItemId, ItemStack};
        use bevy::prelude::Transform;

        let mut world = world();
        let ship = vehicle(
            &[(IVec3::ZERO, BlockId::CombustionGenerator)],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        world.vehicles_mut().insert(ID, ship);
        // in front of its south face, looking at it
        let position = Vec3::new(0.5, HIGH + 0.5, 3.0);
        let camera = Transform::from_translation(position)
            .looking_at(Vec3::new(0.5, HIGH + 0.5, 0.5), Vec3::Y);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::Coal,
                item_type: ItemId::Coal.get_default_type(),
                nb: 1,
            },
        );
        let frame = DeckFrame::of(ID, world.vehicles().get(ID).unwrap());
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            deck_frame: Some(frame),
            ..Default::default()
        };
        interact_on_grid(
            &mut player,
            &mut world,
            &input,
            frame,
            |player, grid, action| {
                simulate_player_block_interactions(player, grid, action, CallerType::Server)
            },
        );
        assert!(world.vehicles().get(ID).unwrap().fuel > 0.0);
        assert!(!player.inventory.inner.contains_key(&0), "the coal poured");
    }

    #[test]
    fn the_charge_aboard_is_the_batteries_fullness_and_none_without_one() {
        let mut ride = Ride::new(world(), vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)));
        ride.daylight = 0;
        ride.ticks(1);
        assert_eq!(ride.vehicle.charge, Some(0));
        let capacity = BlockId::Battery.power_props().capacity;
        ride.vehicle.grid.power_cell_mut(BATTERY).unwrap().energy = capacity / 2;
        ride.ticks(1);
        assert_eq!(ride.vehicle.charge, Some(50));
        ride.vehicle.grid.power_cell_mut(BATTERY).unwrap().energy = capacity;
        ride.ticks(1);
        assert_eq!(ride.vehicle.charge, Some(100));

        let mut bare = Ride::new(
            world(),
            vehicle(
                &[(IVec3::ZERO, BlockId::SolarPanel)],
                VehiclePose::default(),
            ),
        );
        bare.ticks(2);
        assert_eq!(bare.vehicle.charge, None, "a device, but no battery");
    }

    impl Ride {
        /// What the battery at `BATTERY` takes in `n` ticks after `wait`.
        fn charged_in_after(&mut self, wait: u64, n: u64) -> u64 {
            self.ticks(wait);
            self.charged_in(n)
        }

        /// `n` ticks, its physics asking `drive` of its motors together before each, as the
        /// steps between two world ticks do (`Vehicle::ask_drive`).
        fn driven(&mut self, drive: f32, n: u64) {
            for _ in 0..n {
                self.vehicle.ask_drive(drive);
                self.ticks(1);
            }
        }

        /// `n` ticks, its physics asking `asked` of its ion thrusters before each
        /// (`Vehicle::ask_power`).
        fn pushed(&mut self, asked: &[(IVec3, f32)], n: u64) {
            for _ in 0..n {
                for &(cell, share) in asked {
                    self.vehicle.ask_power(cell, share);
                }
                self.ticks(1);
            }
        }

        /// What the motor or ion thruster at `cell` got at the last tick.
        fn fed(&self, cell: IVec3) -> f32 {
            crate::vehicles::power_share(&self.vehicle.power_fed, cell)
        }
    }

    const MOTOR: IVec3 = IVec3::X;

    /// A motor beside a battery holding `energy`, at night: nothing else feeds it.
    fn motor_ride(energy: u64) -> Ride {
        let mut ship = vehicle(
            &[(BATTERY, BlockId::Battery), (MOTOR, BlockId::ElectricMotor)],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        ship.grid.power_cell_mut(BATTERY).unwrap().energy = energy;
        let mut ride = Ride::new(world(), ship);
        ride.daylight = 0;
        ride
    }

    /// The bugs caught: a motor fed what its drive never asked, one that draws while its
    /// vehicle stands idle, or one whose vehicle is never told it got what it asked.
    #[test]
    fn a_motor_draws_what_its_drive_asked_and_nothing_idle() {
        let full = BlockId::Battery.power_props().capacity;
        let mut ride = motor_ride(full);
        ride.ticks(5);
        assert_eq!(ride.energy(BATTERY), full, "idle, it draws nothing");
        assert_eq!(ride.fed(MOTOR), 0.0);
        assert_eq!(ride.status(MOTOR), Some(PowerStatus::Idle));
        assert!(ride.vehicle.powered, "it asked nothing, and lacks nothing");

        ride.driven(1.0, 5);
        let flat_out = full - ride.energy(BATTERY);
        assert!(flat_out > 0, "driven, it draws");
        assert!(ride.fed(MOTOR) > 0.99, "{}", ride.fed(MOTOR));
        assert!(ride.vehicle.powered);
        assert_eq!(ride.status(MOTOR), Some(PowerStatus::Working));

        // half the drive, half the draw
        let before = ride.energy(BATTERY);
        ride.driven(0.5, 5);
        let half = before - ride.energy(BATTERY);
        assert!(half < flat_out && half > 0, "{half} of {flat_out}");
        assert!((ride.fed(MOTOR) - 0.5).abs() < 0.01, "{}", ride.fed(MOTOR));

        // let go again
        let before = ride.energy(BATTERY);
        ride.ticks(5);
        assert_eq!(ride.energy(BATTERY), before, "idle again, it draws nothing");
        assert_eq!(ride.fed(MOTOR), 0.0);
    }

    /// The bugs caught: a motor fed by an empty battery, a starved one fed in full, or a rider
    /// never told that the motors lack power.
    #[test]
    fn a_starved_motor_gets_less_than_it_asked_and_its_vehicle_is_not_powered() {
        let mut empty = motor_ride(0);
        empty.driven(1.0, 5);
        assert_eq!(empty.fed(MOTOR), 0.0, "an empty battery feeds nothing");
        assert!(!empty.vehicle.powered);
        assert_eq!(empty.status(MOTOR), Some(PowerStatus::Starved));

        // a panel at noon, weaker than the motor
        let sunny = vehicle(
            &[
                (MOTOR + IVec3::Y, BlockId::SolarPanel),
                (MOTOR, BlockId::ElectricMotor),
            ],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        let mut sunny = Ride::new(world(), sunny);
        sunny.driven(1.0, 5);
        let fed = sunny.fed(MOTOR);
        assert!(fed > 0.0 && fed < 1.0, "a panel feeds some of it: {fed}");
        assert_eq!(sunny.status(MOTOR), Some(PowerStatus::Starved));
        assert_eq!(
            sunny.vehicle.powered,
            fed >= 0.5,
            "powered when it got half of what it asked: {fed}"
        );
    }

    /// The bug caught: a car whose only motor a lever holds told it is powered, while it does
    /// not move.
    #[test]
    fn a_vehicle_whose_motor_a_lever_holds_is_not_powered() {
        let full = BlockId::Battery.power_props().capacity;
        let mut ride = motor_ride(full);
        let lever = BlockData {
            level: crate::world::signal::state::ON,
            ..block(BlockId::Lever)
        };
        ride.vehicle.grid.set_block(MOTOR + IVec3::X, lever);
        ride.driven(1.0, 5);
        assert_eq!(ride.status(MOTOR), Some(PowerStatus::StoppedBySignal));
        assert_eq!(ride.fed(MOTOR), 0.0);
        assert_eq!(ride.energy(BATTERY), full);
        assert!(
            !ride.vehicle.powered,
            "its drive got nothing of what it asked"
        );
    }

    /// The bug caught: an ion thruster fed for its neighbour's throttle, which a ship pushing
    /// one way only must not pay for.
    #[test]
    fn each_ion_thruster_draws_for_its_own_throttle() {
        let (pushing, resting) = (IVec3::X, IVec3::NEG_X);
        let full = BlockId::Battery.power_props().capacity;
        let mut ship = vehicle(
            &[
                (BATTERY, BlockId::Battery),
                (pushing, BlockId::IonThruster),
                (resting, BlockId::IonThruster),
            ],
            VehiclePose::at(Vec3::Y * HIGH),
        );
        ship.grid.power_cell_mut(BATTERY).unwrap().energy = full;
        let mut ride = Ride::new(world(), ship);
        ride.daylight = 0;
        // within what a battery gives
        ride.pushed(&[(pushing, 0.5)], 5);
        assert!(
            (ride.fed(pushing) - 0.5).abs() < 0.01,
            "{}",
            ride.fed(pushing)
        );
        assert_eq!(ride.fed(resting), 0.0);
        assert_eq!(ride.status(resting), Some(PowerStatus::Idle));
        assert!(ride.energy(BATTERY) < full);
    }

    /// The bug caught: a vehicle with no motor told it is powered, which its rider reads.
    #[test]
    fn a_vehicle_without_a_motor_is_never_powered() {
        let mut ride = Ride::new(world(), vehicle(&solar(), VehiclePose::at(Vec3::Y * HIGH)));
        ride.ticks(5);
        assert!(!ride.vehicle.powered);
    }
}
