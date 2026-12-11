//! Electricity aboard vehicles (`docs/rfcs/electricity-aboard.md`, lots 7a, 7b and 7c) on a server
//! without a network (`server::testing`): a panel aboard charges a battery aboard, a vehicle's
//! network never joins the world's, the multimeter reads a battery aboard, the charge aboard and
//! whether its motors are fed reach the clients with the vehicle's motion, and a ship plug resting
//! against a shore socket carries the shore's power aboard, none made or lost.

use bevy::math::{IVec3, Quat, Vec3};
use bevy::prelude::{App, Transform};
use bevy_renet::{RenetClient, RenetServer};
use server::modules::FeatureMessageRouter;
use server::power::Power;
use server::testing::{connect_local, tick_app};
use server::ServerWorldMap;
use shared::features::FeatureCodec;
use shared::messages::vehicle::VehicleNews;
use shared::messages::ServerToClientMessage;
use shared::players::blocks::INTERACTION_DISTANCE;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::vehicles::{Vehicle, VehicleId, VehiclePose};
use shared::world::power::{PowerCell, PowerKind, PowerMsg, PowerReading, PowerStatus};
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap, Furnace, ItemId, ItemStack};

const ID: u64 = 1;
const SHIP: VehicleId = VehicleId(1);
/// The half side of the world loaded, in blocks.
const HALF: i32 = 32;

/// A floor of stone whose top is at y = 0, the air above it loaded, and a player standing at
/// the origin.
fn world() -> ServerWorldMap {
    let mut chunks = ChunkMap::with_loaded_region(
        IVec3::new(-HALF, -16, -HALF),
        IVec3::new(HALF - 1, 31, HALF - 1),
    );
    chunks.fill_box(
        IVec3::new(-HALF, -16, -HALF),
        IVec3::new(HALF - 1, 0, HALF - 1),
        BlockId::Stone,
    );
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "power aboard".into(),
        chunks,
        ..Default::default()
    };
    let feet = Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, 0.5);
    let player = Player::new(ID, "Ada".into(), feet, Transform::default());
    world_map.players.insert(ID, player);
    world_map
}

fn block(id: BlockId) -> BlockData {
    BlockData::new(id, BlockDirection::Front)
}

/// Places `id` at `pos` of the world as a player does: with its furnace and its power cell.
fn put(chunks: &mut ChunkMap, pos: IVec3, id: BlockId) {
    chunks.set_block(pos, block(id));
    if id.holds_furnace() {
        chunks.insert_furnace(pos, Furnace::default());
    }
    if id.holds_power_cell() {
        chunks.insert_power_cell(pos, PowerCell::default());
    }
}

/// Lays an anchored ship of `blocks` with its grid's origin at the world cell `at`, unturned,
/// as `SHIP`: its cell `c` is the world cell `at + c`.
fn ship(world_map: &mut ServerWorldMap, at: IVec3, blocks: &[(IVec3, BlockId)]) {
    let mut vehicle = Vehicle::from_blocks(
        blocks.iter().map(|&(cell, id)| (cell, block(id))),
        VehiclePose::at(at.as_vec3()),
    );
    for &(cell, id) in blocks {
        if id.holds_power_cell() {
            vehicle.grid.insert_power_cell(cell, PowerCell::default());
        }
    }
    vehicle.anchored = true;
    world_map.chunks.vehicles_mut().insert(SHIP, vehicle);
}

fn map(app: &App) -> &ServerWorldMap {
    app.world().resource::<ServerWorldMap>()
}

fn vehicle(app: &App) -> &Vehicle {
    map(app).chunks.vehicles().get(SHIP).expect("the ship")
}

fn energy_aboard(app: &App, cell: IVec3) -> u64 {
    vehicle(app)
        .grid
        .power_cell(cell)
        .map_or(0, |cell| cell.energy)
}

fn energy(app: &App, pos: IVec3) -> u64 {
    map(app)
        .chunks
        .power_cell(pos)
        .map_or(0, |cell| cell.energy)
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.update();
    }
}

/// The tick of the brightest noon of the first day.
fn noon() -> u64 {
    use shared::world::signal::daylight;
    (0..shared::DAY_DURATION_IN_TICKS)
        .step_by(20)
        .max_by_key(|&tick| daylight(tick))
        .unwrap()
}

#[test]
fn a_panel_aboard_charges_a_battery_aboard() {
    let mut world_map = world();
    // no player: no terrain is generated around one
    world_map.players.clear();
    let blocks = [
        (IVec3::ZERO, BlockId::Battery),
        (IVec3::Y, BlockId::SolarPanel),
    ];
    ship(&mut world_map, IVec3::new(4, 10, 4), &blocks);
    let mut app = tick_app(world_map, noon());
    ticks(&mut app, 20);
    assert!(energy_aboard(&app, IVec3::ZERO) > 0);
}

/// The bug caught: a ship's cable touching a cable of the world joined their networks, which
/// the sims of two maps cannot share.
#[test]
fn a_vehicles_network_never_joins_the_worlds_even_when_their_cables_touch() {
    // the world's generator, burning for anyone on its cable, and the ship's battery
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let generator = IVec3::new(0, 1, 6);
    put(chunks, generator, BlockId::CombustionGenerator);
    chunks.furnace_mut(generator).unwrap().fuel = Some(ItemStack {
        item_id: ItemId::Coal,
        item_type: ItemId::Coal.get_default_type(),
        nb: 4,
    });
    put(chunks, generator + IVec3::X, BlockId::PowerCable);
    // the ship's cable against the world's, its battery behind it
    let at = generator + IVec3::X * 2;
    ship(
        &mut world_map,
        at,
        &[
            (IVec3::ZERO, BlockId::PowerCable),
            (IVec3::X, BlockId::Battery),
        ],
    );
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 20);
    assert_eq!(
        energy_aboard(&app, IVec3::X),
        0,
        "the world charged the ship"
    );
    assert_eq!(
        map(&app).chunks.get_block(generator).unwrap().id,
        BlockId::CombustionGenerator,
        "the generator burnt for the ship"
    );

    // the ship's panel at noon, the world's battery against its cable
    let mut world_map = world();
    world_map.players.clear();
    let battery = IVec3::new(0, 1, 6);
    put(&mut world_map.chunks, battery, BlockId::Battery);
    ship(
        &mut world_map,
        battery + IVec3::X,
        &[
            (IVec3::ZERO, BlockId::PowerCable),
            (IVec3::X, BlockId::SolarPanel),
        ],
    );
    let mut app = tick_app(world_map, noon());
    ticks(&mut app, 20);
    assert_eq!(energy(&app, battery), 0, "the ship charged the world");
    let power = app.world().resource::<Power>();
    let sim = &power.vehicles[&SHIP];
    let net = sim
        .net(sim.net_of(IVec3::X).expect("the panel's network"))
        .unwrap();
    assert_eq!(net.storages, Vec::<IVec3>::new());
}

/// Sends the probe of a multimeter aimed at the cell `at` of `vehicle` from the client of the
/// player `ID`, as the server receives it.
fn probe(app: &mut App, at: IVec3, vehicle: Option<VehicleId>) {
    let msg = PowerMsg::Probe { at, vehicle }.encode().unwrap();
    assert!(FeatureMessageRouter::route(app.world_mut(), ID, &msg));
}

/// The messages the server sent to `client` since the last call.
fn received(app: &mut App, client: &mut RenetClient) -> Vec<ServerToClientMessage> {
    let mut server = app.world_mut().resource_mut::<RenetServer>();
    for packet in server.get_packets_to_send(ID).unwrap() {
        client.process_packet(&packet);
    }
    let mut messages = Vec::new();
    for channel in shared::STC_CHANNELS {
        while let Some(payload) = client.receive_message(channel) {
            messages.push(shared::payload_to_game_message(&payload).unwrap());
        }
    }
    messages
}

fn readings(messages: &[ServerToClientMessage]) -> Vec<PowerReading> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerToClientMessage::Feature(msg) => match PowerMsg::decode(msg) {
                Ok(PowerMsg::Reading(reading)) => Some(reading),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The bugs caught: a battery aboard read from out of reach, or out of reach from beside it, its
/// reach measured from its cell on the grid instead of from where the turned ship carries it.
#[test]
fn the_multimeter_reads_a_battery_aboard_within_reach_only() {
    let mut world_map = world();
    // the ship far from the origin and turned a quarter round, its battery at the end of a beam
    let cell = IVec3::new(4, 0, 0);
    let mut blocks: Vec<(IVec3, BlockId)> =
        (0..4).map(|x| (IVec3::X * x, BlockId::OakPlanks)).collect();
    blocks.push((cell, BlockId::Battery));
    ship(&mut world_map, IVec3::new(20, 3, -20), &blocks);
    let vehicle = world_map.chunks.vehicles_mut().get_mut(SHIP).unwrap();
    vehicle.pose.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let battery = vehicle.pose.to_world(cell.as_vec3() + Vec3::splat(0.5));
    // the player beside it, its eyes two blocks off on each side
    let player = world_map.players.get_mut(&ID).unwrap();
    let eyes = player.eye_position() - player.position;
    player.position = battery + Vec3::new(-2.0, 0.0, -2.0) - eyes;
    let mut app = tick_app(world_map, 1);
    let mut client = connect_local(&mut app, ID);
    ticks(&mut app, 2);
    received(&mut app, &mut client);

    probe(&mut app, cell, Some(SHIP));
    ticks(&mut app, 1);
    let read = readings(&received(&mut app, &mut client));
    assert_eq!(read.len(), 1, "{read:?}");
    assert_eq!((read[0].at, read[0].vehicle), (cell, Some(SHIP)));
    assert_eq!(read[0].device.kind, PowerKind::Battery);

    // the world's cell where it stands holds nothing; a ship's cell where nothing stands neither
    probe(&mut app, battery.floor().as_ivec3(), None);
    ticks(&mut app, 1);
    probe(&mut app, cell + IVec3::Y, Some(SHIP));
    ticks(&mut app, 1);
    assert_eq!(readings(&received(&mut app, &mut client)), Vec::new());

    // the player gone out of reach of the ship
    let far = Vec3::NEG_X * (INTERACTION_DISTANCE + 4.0);
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .players
        .get_mut(&ID)
        .unwrap()
        .position += far;
    probe(&mut app, cell, Some(SHIP));
    ticks(&mut app, 1);
    assert_eq!(readings(&received(&mut app, &mut client)), Vec::new());
}

/// The charges of `SHIP` the client was told, by its sighting and its motions, in order.
fn charges(messages: &[ServerToClientMessage]) -> Vec<Option<u8>> {
    let mut told = Vec::new();
    for message in messages {
        match message {
            ServerToClientMessage::Vehicles(VehicleNews::Spawned(view)) if view.id == SHIP => {
                told.push(view.charge);
            }
            ServerToClientMessage::VehicleMotions(motions) => told.extend(
                motions
                    .motions
                    .iter()
                    .filter(|motion| motion.id == SHIP)
                    .map(|motion| motion.charge),
            ),
            _ => {}
        }
    }
    told
}

/// The bug caught: a ship resting at anchor, whose motion the server does not send, never
/// telling its rider that its battery charged or ran out.
#[test]
fn the_charge_aboard_reaches_the_clients_with_the_ships_motion_even_at_rest() {
    let mut world_map = world();
    let cell = IVec3::ZERO;
    ship(
        &mut world_map,
        IVec3::new(3, 1, 3),
        &[(cell, BlockId::Battery)],
    );
    let capacity = BlockId::Battery.power_props().capacity;
    let vehicle = world_map.chunks.vehicles_mut().get_mut(SHIP).unwrap();
    vehicle.grid.power_cell_mut(cell).unwrap().energy = capacity / 2;
    let mut app = tick_app(world_map, 1);
    let mut client = connect_local(&mut app, ID);
    ticks(&mut app, 3);
    // told by its sighting, and maybe again by the resend of the second (its tick falls where
    // the vehicle's id says)
    let told = charges(&received(&mut app, &mut client));
    assert_eq!(told.first(), Some(&Some(50)), "{told:?}");
    assert!(told.iter().all(|charge| *charge == Some(50)), "{told:?}");

    let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
    let vehicle = world_map.chunks.vehicles_mut().get_mut(SHIP).unwrap();
    vehicle.grid.power_cell_mut(cell).unwrap().energy = capacity;
    ticks(&mut app, 3);
    let told = charges(&received(&mut app, &mut client));
    assert_eq!(told.last(), Some(&Some(100)), "{told:?}");
    ticks(&mut app, 3);
    let told = charges(&received(&mut app, &mut client));
    assert!(
        told.len() <= 1 && told.iter().all(|charge| *charge == Some(100)),
        "told once, at rest, but for the resend of the second: {told:?}"
    );
}

/// The bug caught: the charge of a ship at rest told once, on a channel that may lose it (the
/// snapshots'), so that a packet lost left its rider's HUD stale until it changed again.
#[test]
fn the_charge_of_a_ship_at_rest_is_told_again_each_second() {
    let mut world_map = world();
    let cell = IVec3::ZERO;
    ship(
        &mut world_map,
        IVec3::new(3, 1, 3),
        &[(cell, BlockId::Battery)],
    );
    let capacity = BlockId::Battery.power_props().capacity;
    let vehicle = world_map.chunks.vehicles_mut().get_mut(SHIP).unwrap();
    vehicle.grid.power_cell_mut(cell).unwrap().energy = capacity / 2;
    let mut app = tick_app(world_map, 1);
    let mut client = connect_local(&mut app, ID);
    ticks(&mut app, 3);
    received(&mut app, &mut client);

    // each update is a world tick
    let seconds = 3;
    ticks(&mut app, seconds * shared::WORLD_TICKS_PER_SECOND);
    let told = charges(&received(&mut app, &mut client));
    assert!(
        told.len() as u64 >= seconds,
        "at least once a second: {told:?}"
    );
    assert!(
        (told.len() as u64) < seconds * shared::WORLD_TICKS_PER_SECOND / 2,
        "not at every tick: {told:?}"
    );
    assert!(told.iter().all(|charge| *charge == Some(50)), "{told:?}");
}

/// Whether the motors of `SHIP` got what they asked, as the client was told by its sighting and
/// its motions, in order.
fn powers(messages: &[ServerToClientMessage]) -> Vec<bool> {
    let mut told = Vec::new();
    for message in messages {
        match message {
            ServerToClientMessage::Vehicles(VehicleNews::Spawned(view)) if view.id == SHIP => {
                told.push(view.powered);
            }
            ServerToClientMessage::VehicleMotions(motions) => told.extend(
                motions
                    .motions
                    .iter()
                    .filter(|motion| motion.id == SHIP)
                    .map(|motion| motion.powered),
            ),
            _ => {}
        }
    }
    told
}

/// `n` world ticks of `app`, `SHIP`'s physics asking its motor at `motor` all it gives before
/// each, as a driver flat out between two world ticks does (`Vehicle::ask_power`).
fn ticks_driven(app: &mut App, motor: IVec3, n: u64) {
    for _ in 0..n {
        let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
        let vehicle = world_map.chunks.vehicles_mut().get_mut(SHIP).unwrap();
        vehicle.ask_power(motor, 1.0);
        app.update();
    }
}

/// The bug caught: a pilot never told that the motors lack the power they ask, or never told
/// that they have it again (`docs/rfcs/electricity-aboard.md`, A8).
#[test]
fn a_motor_short_of_power_reaches_the_clients_with_the_ships_motion() {
    let mut world_map = world();
    let (battery, motor) = (IVec3::ZERO, IVec3::X);
    ship(
        &mut world_map,
        IVec3::new(3, 1, 3),
        &[(battery, BlockId::Battery), (motor, BlockId::ElectricMotor)],
    );
    let mut app = tick_app(world_map, 1);
    let mut client = connect_local(&mut app, ID);
    ticks(&mut app, 3);
    received(&mut app, &mut client);

    // its battery empty
    ticks_driven(&mut app, motor, 3);
    let told = powers(&received(&mut app, &mut client));
    assert_eq!(told.last(), Some(&false), "{told:?}");

    let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
    let vehicle = world_map.chunks.vehicles_mut().get_mut(SHIP).unwrap();
    vehicle.grid.power_cell_mut(battery).unwrap().energy = BlockId::Battery.power_props().capacity;
    ticks_driven(&mut app, motor, 3);
    let told = powers(&received(&mut app, &mut client));
    assert_eq!(told.last(), Some(&true), "{told:?}");
}

/// The shore socket of `moored`, and the world's battery that feeds it.
const SOCKET: IVec3 = IVec3::new(6, 1, 5);
const SHORE_BATTERY: IVec3 = IVec3::new(5, 1, 5);
/// The plug of the ship of `moored`, at its grid's origin, and its battery, by grid cell.
const PLUG: IVec3 = IVec3::ZERO;
const SHIP_BATTERY: IVec3 = IVec3::Y;

/// The world of `world` with a battery holding `shore` that feeds a shore socket, and `SHIP`
/// anchored on the socket, its plug facing `facing` under a battery holding `aboard`: facing down,
/// the plug rests against the socket.
fn moored(shore: u64, aboard: u64, facing: IVec3) -> ServerWorldMap {
    let mut world_map = world();
    put(&mut world_map.chunks, SHORE_BATTERY, BlockId::Battery);
    world_map
        .chunks
        .power_cell_mut(SHORE_BATTERY)
        .unwrap()
        .energy = shore;
    put(&mut world_map.chunks, SOCKET, BlockId::ShoreSocket);
    world_map.chunks.take_changed_blocks();
    let plug = shared::vehicles::parts::facing_block(BlockId::ShipPlug, facing);
    let mut vehicle = Vehicle::from_blocks(
        [(PLUG, plug), (SHIP_BATTERY, block(BlockId::Battery))],
        VehiclePose::at((SOCKET + IVec3::Y).as_vec3()),
    );
    vehicle.grid.insert_power_cell(PLUG, PowerCell::default());
    vehicle.grid.insert_power_cell(
        SHIP_BATTERY,
        PowerCell {
            energy: aboard,
            ..PowerCell::default()
        },
    );
    vehicle.anchored = true;
    world_map.chunks.vehicles_mut().insert(SHIP, vehicle);
    world_map
}

/// The bugs caught: a ship resting on a shore socket that takes nothing from the shore
/// (`docs/rfcs/electricity-aboard.md`, A11), or a plug and a socket that do not show it.
#[test]
fn a_plugged_ships_battery_charges_from_the_shore() {
    let capacity = BlockId::Battery.power_props().capacity;
    let mut app = tick_app(moored(capacity, 0, IVec3::NEG_Y), 1);
    ticks(&mut app, 40);
    assert!(energy_aboard(&app, SHIP_BATTERY) > 0, "the ship charged");
    assert!(energy(&app, SHORE_BATTERY) < capacity, "from the shore");
    // both show it
    use shared::world::power::state::LIVE;
    let socket = map(&app).chunks.get_block(SOCKET).unwrap();
    assert_ne!(socket.level & LIVE, 0, "the socket lit");
    let plug = vehicle(&app).block(PLUG).unwrap();
    assert_ne!(plug.level & LIVE, 0, "the plug lit");
    assert_eq!(
        shared::vehicles::parts::facing(plug),
        IVec3::NEG_Y,
        "still facing the socket"
    );
}

/// The bug caught: energy made or lost across a plug, at any tick: what the shore gave must be
/// what the ship took and what waits in the plug's buffer.
#[test]
fn what_the_shore_gives_is_what_the_ship_takes_and_what_its_plug_holds() {
    let capacity = BlockId::Battery.power_props().capacity;
    let mut app = tick_app(moored(capacity, 0, IVec3::NEG_Y), 1);
    for tick in 0..200 {
        ticks(&mut app, 1);
        let given = capacity - energy(&app, SHORE_BATTERY);
        let taken = energy_aboard(&app, SHIP_BATTERY) + energy_aboard(&app, PLUG);
        assert_eq!(given, taken, "tick {tick}");
    }
    let buffer = BlockId::ShipPlug.power_props().capacity;
    assert!(
        energy_aboard(&app, SHIP_BATTERY) > buffer,
        "it flowed through"
    );
}

/// The bug caught: a plug that takes from a socket its front does not rest against, or a
/// plug and a socket apart that read as anything but unplugged on the multimeter.
#[test]
fn a_plug_whose_front_faces_no_socket_moves_nothing_and_says_unplugged() {
    let capacity = BlockId::Battery.power_props().capacity;
    // turned up, its front against its own battery
    let mut world_map = moored(capacity, 0, IVec3::Y);
    // the player beside them
    let player = world_map.players.get_mut(&ID).unwrap();
    player.position.x = 4.5;
    player.position.z = 3.5;
    let mut app = tick_app(world_map, 1);
    let mut client = connect_local(&mut app, ID);
    ticks(&mut app, 40);
    received(&mut app, &mut client);
    assert_eq!(energy(&app, SHORE_BATTERY), capacity);
    assert_eq!(energy_aboard(&app, SHIP_BATTERY), 0);
    assert_eq!(energy_aboard(&app, PLUG), 0);
    for (at, vehicle) in [(PLUG, Some(SHIP)), (SOCKET, None)] {
        probe(&mut app, at, vehicle);
        ticks(&mut app, 1);
        let read = readings(&received(&mut app, &mut client));
        assert_eq!(read.len(), 1, "{at}: {read:?}");
        assert_eq!(read[0].device.status, PowerStatus::Unplugged, "{at}");
    }
}

/// The bug caught: a ship whose batteries are full still drawing from the shore, through a
/// buffer that never fills or that loses what it holds.
#[test]
fn a_full_ship_draws_nothing_from_the_shore() {
    let capacity = BlockId::Battery.power_props().capacity;
    let mut app = tick_app(moored(capacity, capacity, IVec3::NEG_Y), 1);
    // long enough for the plug's buffer to fill at what the socket and the shore's battery
    // give, and a few ticks more
    let buffer = BlockId::ShipPlug.power_props().capacity;
    let rate = BlockId::ShoreSocket.power_props().rate;
    let fill = buffer.div_ceil(rate.min(BlockId::Battery.power_props().rate));
    ticks(&mut app, fill + 5);
    let drawn = capacity - energy(&app, SHORE_BATTERY);
    assert_eq!(drawn, energy_aboard(&app, PLUG), "into the buffer only");
    ticks(&mut app, 40);
    assert_eq!(capacity - energy(&app, SHORE_BATTERY), drawn, "and no more");
    let status = app.world().resource::<Power>().sim.status(SOCKET);
    assert_eq!(status, Some(PowerStatus::Full));
}
