//! Electricity (`server::power`) on a server without a network (`server::testing`): a generator
//! burning coal charges a battery through cables, a starved induction furnace smelts slower than
//! a fed one, the signal stops a generator, a gauge reads a battery, a funnel feeds a generator
//! from a side only, a network whose chunk goes keeps balancing what is left, a multimeter
//! within reach is answered, a solar panel works by day only, a lightning rod takes the
//! strikes near it into its batteries, a drill digs into its chest, stops where it may not dig
//! and takes its pipe away when broken, and a Tesla coil strikes the hostile mobs it sees and
//! nothing else.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Mut, Transform};
use bevy_renet::{RenetClient, RenetServer};
use server::modules::FeatureMessageRouter;
use server::power::strikes::{rod_takes_strike, ROD_REACH};
use server::power::Power;
use server::testing::{connect_local, tick_app};
use server::ServerWorldMap;
use shared::features::FeatureCodec;
use shared::messages::ServerToClientMessage;
use shared::players::blocks::INTERACTION_DISTANCE;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::power::specs::INDUCTION_COOK_TICKS;
use shared::world::power::{PowerCell, PowerKind, PowerMsg, PowerReading, HOT_ROD_TICKS};
use shared::world::signal::state;
use shared::world::{
    BlockData, BlockDirection, BlockId, ChunkMap, Container, Furnace, ItemId, ItemStack,
};

const ID: u64 = 1;
/// The half side of the world loaded, in blocks.
const HALF: i32 = 48;

/// A floor of stone whose top is at y = 0, the air above it loaded, and a player standing at
/// the origin.
fn world() -> ServerWorldMap {
    let mut chunks = ChunkMap::with_loaded_region(
        IVec3::new(-HALF, -16, -HALF),
        IVec3::new(HALF - 1, 15, HALF - 1),
    );
    chunks.fill_box(
        IVec3::new(-HALF, -16, -HALF),
        IVec3::new(HALF - 1, 0, HALF - 1),
        BlockId::Stone,
    );
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "power".into(),
        chunks,
        ..Default::default()
    };
    let feet = Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, 0.5);
    let player = Player::new(ID, "Ada".into(), feet, Transform::default());
    world_map.players.insert(ID, player);
    world_map
}

fn chunks_mut(app: &mut App) -> &mut ChunkMap {
    &mut app
        .world_mut()
        .resource_mut::<ServerWorldMap>()
        .into_inner()
        .chunks
}

fn map(app: &App) -> &ServerWorldMap {
    app.world().resource::<ServerWorldMap>()
}

/// Places `id` at `pos` as a player does: with its furnace and its power cell.
fn put(chunks: &mut ChunkMap, pos: IVec3, id: BlockId) {
    put_block(chunks, pos, BlockData::new(id, BlockDirection::Front));
}

fn put_block(chunks: &mut ChunkMap, pos: IVec3, block: BlockData) {
    chunks.set_block(pos, block);
    if block.id.holds_furnace() {
        chunks.insert_furnace(pos, Furnace::default());
    }
    if block.id.holds_power_cell() {
        chunks.insert_power_cell(pos, PowerCell::default());
    }
    if block.id.is_container() {
        chunks.insert_container(pos, Container::default());
    }
}

fn stack(item_id: ItemId, nb: u32) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    }
}

/// A generator at `pos` with `coal` coal in its fuel slot.
fn generator(chunks: &mut ChunkMap, pos: IVec3, coal: u32) {
    put(chunks, pos, BlockId::CombustionGenerator);
    chunks.furnace_mut(pos).unwrap().fuel = Some(stack(ItemId::Coal, coal));
}

/// An induction furnace at `pos` with `sand` sand to smelt.
fn induction(chunks: &mut ChunkMap, pos: IVec3, sand: u32) {
    put(chunks, pos, BlockId::InductionFurnace);
    chunks.furnace_mut(pos).unwrap().input = Some(stack(ItemId::Sand, sand));
}

fn energy(app: &App, pos: IVec3) -> u64 {
    map(app)
        .chunks
        .power_cell(pos)
        .map_or(0, |cell| cell.energy)
}

fn furnace(app: &App, pos: IVec3) -> &Furnace {
    map(app).chunks.furnace(pos).unwrap()
}

fn block_at(app: &App, pos: IVec3) -> Option<BlockData> {
    map(app).chunks.get_block(pos).copied()
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.update();
    }
}

/// Runs `app` until `done`, at most `most` ticks: whether it came.
fn until(app: &mut App, most: u64, done: impl Fn(&App) -> bool) -> bool {
    for _ in 0..most {
        if done(app) {
            return true;
        }
        app.update();
    }
    done(app)
}

#[test]
fn a_generator_burning_coal_charges_a_battery_through_cables() {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let at = IVec3::new(0, 1, 6);
    generator(chunks, at, 4);
    for x in 1..5 {
        put(chunks, at + IVec3::X * x, BlockId::PowerCable);
    }
    let battery = at + IVec3::X * 5;
    put(chunks, battery, BlockId::Battery);
    let mut app = tick_app(world_map, 1);

    ticks(&mut app, 20);
    assert!(energy(&app, battery) > 0);
    assert_eq!(
        block_at(&app, at).unwrap().id,
        BlockId::LitCombustionGenerator
    );
    let cable = block_at(&app, at + IVec3::X).unwrap();
    assert_ne!(cable.level & shared::world::power::state::LIVE, 0);
    let charged = energy(&app, battery);
    ticks(&mut app, 20);
    assert!(energy(&app, battery) > charged, "it goes on charging");
}

/// The items made by `furnaces` induction furnaces in a row fed by `generators` generators, in
/// `ticks` ticks: furnaces under a cable, generators on it.
fn smelted(generators: i32, furnaces: i32, ticks_run: u64) -> u32 {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let row = IVec3::new(0, 1, 6);
    for x in 0..generators.max(furnaces) {
        put(chunks, row + IVec3::new(x, 1, 0), BlockId::PowerCable);
    }
    for x in 0..generators {
        generator(chunks, row + IVec3::new(x, 2, 0), 64);
    }
    for x in 0..furnaces {
        induction(chunks, row + IVec3::new(x, 0, 0), 64);
    }
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, ticks_run);
    (0..furnaces)
        .map(|x| {
            furnace(&app, row + IVec3::new(x, 0, 0))
                .output
                .map_or(0, |s| s.nb)
        })
        .sum()
}

#[test]
fn a_starved_induction_furnace_smelts_slower_than_a_fed_one() {
    let generator = BlockId::CombustionGenerator.power_props().rate;
    let induction = BlockId::InductionFurnace.power_props().rate;
    // more furnaces than one generator runs, and enough generators for them all
    let furnaces = (generator / induction + 1) as i32;
    let generators = (furnaces as u64 * induction).div_ceil(generator) as i32;
    let ticks_run = 4 * u64::from(INDUCTION_COOK_TICKS);
    let starved = smelted(1, furnaces, ticks_run);
    let fed = smelted(generators, furnaces, ticks_run);
    assert!(starved > 0);
    assert!(starved < fed, "{starved} against {fed}");
}

#[test]
fn a_signal_stops_a_generator() {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let at = IVec3::new(0, 1, 6);
    generator(chunks, at, 4);
    put(chunks, at + IVec3::X, BlockId::PowerCable);
    let battery = at + IVec3::X * 2;
    put(chunks, battery, BlockId::Battery);
    let lever = at - IVec3::X;
    let lever_at = |level| BlockData {
        level,
        ..BlockData::new(BlockId::Lever, BlockDirection::Front)
    };
    chunks.set_block(lever, lever_at(state::ON));
    let mut app = tick_app(world_map, 1);

    ticks(&mut app, 20);
    assert_eq!(energy(&app, battery), 0);
    assert_eq!(
        furnace(&app, at).fuel.map(|s| s.nb),
        Some(4),
        "nothing burnt"
    );

    chunks_mut(&mut app).set_block(lever, lever_at(0));
    ticks(&mut app, 20);
    assert!(energy(&app, battery) > 0);
}

#[test]
fn a_gauge_behind_a_battery_lights_a_lamp_once_it_holds_energy() {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let battery = IVec3::new(0, 1, 6);
    put(chunks, battery, BlockId::Battery);
    let at = battery - IVec3::X;
    generator(chunks, at, 1);
    let furnace_at = battery + IVec3::Z;
    put(chunks, furnace_at, BlockId::InductionFurnace);
    // the gauge faces east, its back to the battery, the lamp before it
    chunks.set_block(
        battery + IVec3::X,
        BlockData::new(BlockId::Gauge, BlockDirection::Right),
    );
    let lamp = battery + IVec3::X * 2;
    chunks.set_block(
        lamp,
        BlockData::new(BlockId::SignalLamp, BlockDirection::Front),
    );
    let mut app = tick_app(world_map, 1);
    let lit = |app: &App| block_at(app, lamp).map(|b| b.id) == Some(BlockId::LitSignalLamp);

    assert!(
        until(&mut app, 200, lit),
        "lit once the battery holds energy"
    );
    assert!(energy(&app, battery) > 0);

    // the generator out, an induction furnace drains the battery
    let chunks = chunks_mut(&mut app);
    let fire = chunks.furnace_mut(at).unwrap();
    fire.fuel = None;
    fire.burn_left = 0;
    chunks.power_cell_mut(at).unwrap().work = 0;
    chunks.furnace_mut(furnace_at).unwrap().input = Some(stack(ItemId::Sand, 64));
    assert!(
        until(&mut app, 20_000, |app| !lit(app)),
        "out once the battery is empty"
    );
    assert_eq!(energy(&app, battery), 0);
    assert_eq!(block_at(&app, lamp).unwrap().id, BlockId::SignalLamp);
}

#[test]
fn a_funnel_feeds_a_generator_from_a_side_but_not_from_above() {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let at = IVec3::new(0, 1, 6);
    put(chunks, at, BlockId::CombustionGenerator);
    // a funnel pointing east into its side, and one pointing down into its top
    let side = at - IVec3::X;
    put_block(
        chunks,
        side,
        BlockData::new(BlockId::Funnel, BlockDirection::Right),
    );
    let above = at + IVec3::Y;
    put_block(
        chunks,
        above,
        BlockData {
            level: state::DOWN,
            ..BlockData::new(BlockId::Funnel, BlockDirection::Front)
        },
    );
    for funnel in [side, above] {
        chunks.container_mut(funnel).unwrap().slots[0] = Some(stack(ItemId::Coal, 4));
    }
    let mut app = tick_app(world_map, 1);

    let fed = |app: &App| furnace(app, at).fuel.is_some_and(|fuel| fuel.nb == 4);
    assert!(until(&mut app, 400, fed), "{:?}", furnace(&app, at));
    let left = map(&app).chunks.container(above).unwrap().slots[0];
    assert_eq!(left, Some(stack(ItemId::Coal, 4)), "nothing from above");
    assert_eq!(furnace(&app, at).input, None);
}

#[test]
fn a_battery_stops_charging_once_its_generators_chunk_is_unloaded() {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    // the generator in the chunk at x = -1, the battery in the chunk at x = 0
    let at = IVec3::new(-1, 1, 6);
    generator(chunks, at, 8);
    put(chunks, IVec3::new(0, 1, 6), BlockId::PowerCable);
    let battery = IVec3::new(1, 1, 6);
    put(chunks, battery, BlockId::Battery);
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 10);
    assert!(energy(&app, battery) > 0);

    let gone = shared::world::global_block_to_chunk_pos(&at);
    assert!(chunks_mut(&mut app).remove_chunk(gone).is_some());
    let charged = energy(&app, battery);
    ticks(&mut app, 25);
    assert_eq!(energy(&app, battery), charged);
    let power = app.world().resource::<server::power::Power>();
    assert_eq!(power.sim.net_of(at), None);
    assert!(
        power.sim.net_of(battery).is_some(),
        "what is left is a network"
    );
}

/// A generator burning coal beside a pole at `poles[0]`, a battery beside the pole at the last
/// of `poles`, and a line between each pole and the next: the poles along z = 20, out of the
/// player's reach.
fn line_world(poles: &[IVec3]) -> (ServerWorldMap, IVec3) {
    use shared::world::power::PowerLine;
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    for &pole in poles {
        put(chunks, pole, BlockId::PowerPole);
    }
    for pair in poles.windows(2) {
        assert!(chunks
            .power_lines_mut()
            .insert(PowerLine::new(pair[0], pair[1])));
    }
    generator(chunks, poles[0] - IVec3::X, 8);
    let battery = poles[poles.len() - 1] + IVec3::X;
    put(chunks, battery, BlockId::Battery);
    (world_map, battery)
}

#[test]
fn a_line_carries_power_between_its_poles_until_one_is_broken_and_gives_its_spool_back() {
    let (a, b) = (IVec3::new(2, 1, 20), IVec3::new(14, 1, 20));
    let (world_map, battery) = line_world(&[a, b]);
    let mut app = tick_app(world_map, 1);
    assert!(until(&mut app, 100, |app| energy(app, battery) > 0));
    let power = app.world().resource::<Power>();
    assert_eq!(power.sim.net_of(a), power.sim.net_of(b));

    chunks_mut(&mut app).remove_block(b);
    ticks(&mut app, 2);
    assert!(map(&app).chunks.power_lines().is_empty());
    let spools: u32 = dropped_stacks(&app)
        .iter()
        .filter(|stack| stack.item_id == ItemId::WireSpool)
        .map(|stack| stack.nb)
        .sum();
    assert_eq!(spools, 1, "the spool of its line");
    let charged = energy(&app, battery);
    ticks(&mut app, 25);
    assert_eq!(energy(&app, battery), charged);
}

/// A block to take away at the end of the next tick, after every system of the world but the
/// mods' (`server::mods::events_system`), as a mod does.
#[derive(bevy::prelude::Resource, Default)]
struct RemoveLate(Option<IVec3>);

fn remove_late(
    mut late: bevy::prelude::ResMut<RemoveLate>,
    mut world_map: bevy::prelude::ResMut<ServerWorldMap>,
) {
    if let Some(at) = late.0.take() {
        world_map.chunks.remove_block(at);
    }
}

#[test]
fn a_pole_a_mod_takes_away_has_its_lines_cut_while_its_chunk_stays_loaded() {
    use bevy::prelude::{FixedUpdate, IntoScheduleConfigs};
    let (a, b) = (IVec3::new(2, 1, 20), IVec3::new(14, 1, 20));
    let (world_map, _) = line_world(&[a, b]);
    let mut app = tick_app(world_map, 1);
    app.init_resource::<RemoveLate>()
        .add_systems(FixedUpdate, remove_late.after(server::mods::events_system));
    ticks(&mut app, 2);
    assert!(!map(&app).chunks.power_lines().is_empty());

    // taken away in the world tick that starts the next update, after the lines were cut
    app.world_mut().resource_mut::<RemoveLate>().0 = Some(b);
    ticks(&mut app, 1);
    assert_eq!(block_at(&app, b), None);
    assert!(
        until(&mut app, 2, |app| map(app).chunks.power_lines().is_empty()),
        "cut within a tick"
    );
    let spools: u32 = dropped_stacks(&app)
        .iter()
        .filter(|stack| stack.item_id == ItemId::WireSpool)
        .map(|stack| stack.nb)
        .sum();
    assert_eq!(spools, 1, "the spool of its line, as a pole broken");
}

#[test]
fn a_line_across_a_pole_whose_chunk_is_not_loaded_carries_nothing() {
    use shared::world::global_block_to_chunk_pos;
    // three poles, each in a chunk of its own along x, the middle one's not loaded
    let poles = [
        IVec3::new(4, 1, 20),
        IVec3::new(20, 1, 20),
        IVec3::new(36, 1, 20),
    ];
    let (mut world_map, battery) = line_world(&poles);
    // no player: no chunk is generated where the middle one was, without its pole
    world_map.players.clear();
    let middle = global_block_to_chunk_pos(&poles[1]);
    assert_ne!(middle, global_block_to_chunk_pos(&poles[0]));
    assert_ne!(middle, global_block_to_chunk_pos(&poles[2]));
    let chunk = world_map.chunks.remove_chunk(middle).unwrap();
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 50);
    assert_eq!(energy(&app, battery), 0);

    chunks_mut(&mut app).insert_chunk(middle, chunk);
    assert!(until(&mut app, 100, |app| energy(app, battery) > 0));
}

#[test]
fn a_line_whose_pole_went_unseen_is_dropped_as_the_world_or_the_poles_chunk_loads() {
    use shared::world::power::PowerLine;
    use shared::world::{global_block_to_chunk_pos, to_local_pos};
    // a pole with a line to a pole gone, as a world saved after a mod took it away, to a pole
    // standing, and to a pole in a chunk not loaded
    let a = IVec3::new(4, 1, 20);
    let gone = IVec3::new(8, 1, 20);
    let standing = IVec3::new(4, 1, 24);
    let far = IVec3::new(20, 1, 20);
    let mut world_map = world();
    // no player: no chunk is generated where the far one was
    world_map.players.clear();
    let chunks = &mut world_map.chunks;
    for pole in [a, standing, far] {
        put(chunks, pole, BlockId::PowerPole);
    }
    for end in [gone, standing, far] {
        assert!(chunks.power_lines_mut().insert(PowerLine::new(a, end)));
    }
    let far_chunk = global_block_to_chunk_pos(&far);
    assert_ne!(far_chunk, global_block_to_chunk_pos(&a));
    let mut chunk = chunks.remove_chunk(far_chunk).unwrap();
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 2);
    let strung = |app: &App, end: IVec3| {
        map(app)
            .chunks
            .power_lines()
            .contains(&PowerLine::new(a, end))
    };
    assert!(!strung(&app, gone), "loaded without the line to nothing");
    assert!(strung(&app, standing));
    assert!(strung(&app, far), "its pole is not known gone");

    // the far pole went while its chunk was away
    chunk.remove(to_local_pos(&far));
    chunks_mut(&mut app).insert_chunk(far_chunk, chunk);
    ticks(&mut app, 2);
    assert!(!strung(&app, far));
    assert!(strung(&app, standing));
}

/// A generator burning coal, a cable, a breaker, a cable and a battery in a row along x, and a
/// lever, off, beside the breaker: the generator, the breaker, the battery and the lever.
fn breaker_world() -> (ServerWorldMap, [IVec3; 4]) {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    let row = IVec3::new(0, 1, 10);
    generator(chunks, row, 8);
    put(chunks, row + IVec3::X, BlockId::PowerCable);
    let breaker = row + IVec3::X * 2;
    put(chunks, breaker, BlockId::Breaker);
    put(chunks, row + IVec3::X * 3, BlockId::PowerCable);
    let battery = row + IVec3::X * 4;
    put(chunks, battery, BlockId::Battery);
    let lever = breaker + IVec3::Z;
    put(chunks, lever, BlockId::Lever);
    (world_map, [row, breaker, battery, lever])
}

/// Uses the block at `at` as a right click does.
fn use_by_hand(app: &mut App, at: IVec3) {
    let chunks = chunks_mut(app);
    let block = *chunks.get_block(at).unwrap();
    let used = shared::world::power::use_power_block(&block).unwrap();
    chunks.set_block(at, used);
}

fn set_lever(app: &mut App, at: IVec3, on: bool) {
    let chunks = chunks_mut(app);
    let mut lever = *chunks.get_block(at).unwrap();
    lever.level = if on { state::ON } else { 0 };
    chunks.set_block(at, lever);
}

/// Whether the generator `from` and the battery `to` are in one network, which charges the
/// battery: after a few ticks to flood the networks again, the battery charges, or it does not.
fn joined(app: &mut App, from: IVec3, to: IVec3) -> bool {
    ticks(app, 3);
    let charged = energy(app, to);
    ticks(app, 10);
    let power = app.world().resource::<Power>();
    let same = power.sim.net_of(from).is_some() && power.sim.net_of(from) == power.sim.net_of(to);
    assert_eq!(same, energy(app, to) > charged, "one network charges");
    same
}

#[test]
fn a_breaker_opened_by_hand_splits_its_network() {
    let (world_map, [generator, breaker, battery, _]) = breaker_world();
    let mut app = tick_app(world_map, 1);
    assert!(joined(&mut app, generator, battery));
    use_by_hand(&mut app, breaker);
    assert!(!joined(&mut app, generator, battery));
    assert_eq!(
        status(&app, breaker),
        None,
        "an open breaker is in no network"
    );
    use_by_hand(&mut app, breaker);
    assert!(joined(&mut app, generator, battery));
}

#[test]
fn a_signal_opens_a_breaker_and_its_loss_closes_it() {
    let (world_map, [generator, _, battery, lever]) = breaker_world();
    let mut app = tick_app(world_map, 1);
    assert!(joined(&mut app, generator, battery));
    set_lever(&mut app, lever, true);
    assert!(!joined(&mut app, generator, battery));
    set_lever(&mut app, lever, false);
    assert!(joined(&mut app, generator, battery));
}

#[test]
fn a_breaker_opened_by_hand_stays_open_without_signal() {
    let (world_map, [generator, breaker, battery, lever]) = breaker_world();
    let mut app = tick_app(world_map, 1);
    // opened by hand, then by the signal too: the signal gone, the hand holds it open
    use_by_hand(&mut app, breaker);
    assert!(!joined(&mut app, generator, battery));
    set_lever(&mut app, lever, true);
    assert!(!joined(&mut app, generator, battery));
    set_lever(&mut app, lever, false);
    assert!(!joined(&mut app, generator, battery));
    // closed by hand, with no signal
    use_by_hand(&mut app, breaker);
    assert!(joined(&mut app, generator, battery));
}

#[test]
fn a_solar_panel_charges_a_battery_by_day_and_not_by_night() {
    use shared::world::signal::daylight;
    let day = (0..shared::DAY_DURATION_IN_TICKS).step_by(20);
    let noon = day.clone().max_by_key(|&tick| daylight(tick)).unwrap();
    let midnight = day.min_by_key(|&tick| daylight(tick)).unwrap();
    let mut world_map = world();
    // no player: no chunk is generated around one, over the panel
    world_map.players.clear();
    let chunks = &mut world_map.chunks;
    let panel = IVec3::new(0, 1, 6);
    put(chunks, panel, BlockId::SolarPanel);
    put(chunks, panel + IVec3::X, BlockId::PowerCable);
    let battery = panel + IVec3::X * 2;
    put(chunks, battery, BlockId::Battery);
    let mut app = tick_app(world_map, noon);

    ticks(&mut app, 20);
    let charged = energy(&app, battery);
    assert!(charged > 0, "by day");
    app.world_mut().resource_mut::<server::ServerTime>().0 = midnight;
    ticks(&mut app, 20);
    assert_eq!(energy(&app, battery), charged, "not by night");
}

/// The client turns a rotor at the wind of its time of day, which stands still with the day:
/// the server's turbine gives it as steady, whatever its own clock.
#[test]
fn a_turbine_gives_steady_power_while_the_day_stands_still() {
    use shared::world::power::world::WIND_FULL_HEIGHT;
    use shared::world::{WorldRules, SEA_LEVEL};
    let high = SEA_LEVEL + WIND_FULL_HEIGHT;
    let chunks = ChunkMap::with_loaded_region(
        IVec3::new(-16, high - 16, -16),
        IVec3::new(15, high + 15, 15),
    );
    // no player: no terrain is generated around one
    let mut world_map = ServerWorldMap {
        name: "power".into(),
        chunks,
        ..Default::default()
    };
    let turbine = IVec3::new(0, high, 0);
    put(&mut world_map.chunks, turbine, BlockId::WindTurbine);
    let battery = turbine - BlockDirection::Front.offset();
    put(&mut world_map.chunks, battery, BlockId::Battery);
    let mut app = tick_app(world_map, 1);
    app.insert_resource(WorldRules {
        daylight_cycle: false,
        ..Default::default()
    });
    ticks(&mut app, 3);

    let mut gains = Vec::new();
    for _ in 0..40 {
        let before = energy(&app, battery);
        ticks(&mut app, 1);
        gains.push(energy(&app, battery) - before);
    }
    assert!(gains[0] > 0, "it turns");
    assert!(gains.iter().all(|&gain| gain == gains[0]), "{gains:?}");
}

/// A strike drawn at `at`, as the weather draws one: the rod it lands on instead, if one.
fn strike(app: &mut App, at: IVec3) -> Option<IVec3> {
    app.world_mut()
        .resource_scope(|world, mut power: Mut<Power>| {
            let mut map = world.resource_mut::<ServerWorldMap>();
            rod_takes_strike(&mut map, &mut power, at, &[])
        })
}

/// A world without a player, whose chunks the server generates no terrain into over the rods,
/// with a lightning rod at `rod` and a battery beside it: the app, a few ticks in.
fn rod_and_battery(rod: IVec3, battery: IVec3, roofed: bool) -> App {
    let mut world_map = world();
    world_map.players.clear();
    let chunks = &mut world_map.chunks;
    put(chunks, rod, BlockId::LightningRod);
    put(chunks, battery, BlockId::Battery);
    if roofed {
        put(chunks, rod + IVec3::Y * 3, BlockId::Stone);
    }
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 2);
    app
}

#[test]
fn a_rod_takes_a_strike_near_it_and_charges_its_battery() {
    let rod = IVec3::new(0, 1, 6);
    let battery = rod + IVec3::X;
    let mut app = rod_and_battery(rod, battery, false);
    // on the ground near it
    assert_eq!(strike(&mut app, rod + IVec3::new(20, -1, -10)), Some(rod));
    assert!(energy(&app, battery) > 0);
    // too far, it lands where it was drawn
    let far = rod + IVec3::X * (ROD_REACH as i32 + 1);
    assert_eq!(strike(&mut app, far), None);
}

#[test]
fn a_rod_under_a_roof_takes_no_strike() {
    let rod = IVec3::new(0, 1, 6);
    let battery = rod + IVec3::X;
    let mut app = rod_and_battery(rod, battery, true);
    assert_eq!(strike(&mut app, rod + IVec3::new(5, -1, 0)), None);
    assert_eq!(energy(&app, battery), 0);
    assert_eq!(block_at(&app, rod).unwrap().id, BlockId::LightningRod);

    // one in the open, farther, takes it
    let open = rod + IVec3::new(-30, 0, 0);
    put(chunks_mut(&mut app), open, BlockId::LightningRod);
    ticks(&mut app, 2);
    assert_eq!(strike(&mut app, rod + IVec3::new(5, -1, 0)), Some(open));
}

#[test]
fn a_strike_charges_past_the_battery_rate_but_never_past_its_capacity() {
    let rod = IVec3::new(0, 1, 6);
    let battery = rod + IVec3::X;
    let mut app = rod_and_battery(rod, battery, false);
    let props = BlockId::Battery.power_props();
    let strike_energy = BlockId::LightningRod.power_props().capacity;
    assert_eq!(strike(&mut app, rod), Some(rod));
    let charged = energy(&app, battery);
    assert!(charged > props.rate, "past its rate: {charged}");
    assert!(charged <= props.capacity);
    // enough strikes to fill it and more
    for _ in 0..props.capacity / strike_energy.max(1) + 2 {
        strike(&mut app, rod);
    }
    assert_eq!(energy(&app, battery), props.capacity);
}

#[test]
fn a_rod_glows_hot_after_a_strike_and_cools_down() {
    let rod = IVec3::new(0, 1, 6);
    let mut app = rod_and_battery(rod, rod + IVec3::X, false);
    assert_eq!(strike(&mut app, rod), Some(rod));
    assert_eq!(block_at(&app, rod).unwrap().id, BlockId::HotLightningRod);
    ticks(&mut app, u64::from(HOT_ROD_TICKS) / 2);
    assert_eq!(block_at(&app, rod).unwrap().id, BlockId::HotLightningRod);
    ticks(&mut app, u64::from(HOT_ROD_TICKS));
    assert_eq!(block_at(&app, rod).unwrap().id, BlockId::LightningRod);
}

/// Sends the probe of a multimeter aimed at `at` from the client of the player `ID`, as the
/// server receives it.
fn probe(app: &mut App, at: IVec3) {
    let msg = PowerMsg::Probe { at, vehicle: None }.encode().unwrap();
    assert!(FeatureMessageRouter::route(app.world_mut(), ID, &msg));
}

/// The readings the server sent to `client` since the last call.
fn readings(app: &mut App, client: &mut RenetClient) -> Vec<PowerReading> {
    let mut server = app.world_mut().resource_mut::<RenetServer>();
    for packet in server.get_packets_to_send(ID).unwrap() {
        client.process_packet(&packet);
    }
    let mut read = Vec::new();
    for channel in shared::STC_CHANNELS {
        while let Some(payload) = client.receive_message(channel) {
            let message = shared::payload_to_game_message(&payload).unwrap();
            if let ServerToClientMessage::Feature(msg) = message {
                if let Ok(PowerMsg::Reading(reading)) = PowerMsg::decode(&msg) {
                    read.push(reading);
                }
            }
        }
    }
    read
}

#[test]
fn a_probe_within_reach_is_answered_and_one_out_of_reach_is_not() {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    // the player stands at the origin
    let near = IVec3::new(2, 1, 0);
    put(chunks, near, BlockId::Battery);
    let far = IVec3::new(INTERACTION_DISTANCE as i32 + 4, 1, 0);
    put(chunks, far, BlockId::Battery);
    let mut app = tick_app(world_map, 1);
    let mut client = connect_local(&mut app, ID);
    ticks(&mut app, 2);
    readings(&mut app, &mut client);

    probe(&mut app, near);
    ticks(&mut app, 1);
    let read = readings(&mut app, &mut client);
    assert_eq!(read.len(), 1, "{read:?}");
    assert_eq!(read[0].at, near);
    assert_eq!(read[0].device.kind, PowerKind::Battery);

    // out of reach, or where no electrical block stands: nothing
    probe(&mut app, far);
    ticks(&mut app, 1);
    probe(&mut app, near + IVec3::Y);
    ticks(&mut app, 1);
    assert_eq!(readings(&mut app, &mut client), Vec::new());
}

const DRILL: IVec3 = IVec3::new(0, 1, 6);

/// A drill at `DRILL` on the floor of stone, a full battery east of it, and a chest above it.
fn drill_world() -> ServerWorldMap {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    put(chunks, DRILL, BlockId::Drill);
    let battery = DRILL + IVec3::X;
    put(chunks, battery, BlockId::Battery);
    chunks.power_cell_mut(battery).unwrap().energy = BlockId::Battery.power_props().capacity;
    put(chunks, DRILL + IVec3::Y, BlockId::Chest);
    world_map
}

fn status(app: &App, pos: IVec3) -> Option<shared::world::power::PowerStatus> {
    app.world().resource::<Power>().sim.status(pos)
}

/// The items in the chest at `pos`.
fn chest_items(app: &App, pos: IVec3) -> Vec<ItemStack> {
    map(app).chunks.container(pos).map_or(Vec::new(), |chest| {
        chest.slots.iter().flatten().copied().collect()
    })
}

#[test]
fn a_drill_digs_into_the_chest_above_it() {
    let mut app = tick_app(drill_world(), 1);
    let chest = DRILL + IVec3::Y;
    assert!(until(&mut app, 400, |app| !chest_items(app, chest).is_empty()));
    let drops: Vec<ItemId> = BlockId::Stone
        .get_drop_table()
        .into_iter()
        .map(|(_, item, _)| item)
        .collect();
    let items = chest_items(&app, chest);
    assert!(
        items.iter().all(|stack| drops.contains(&stack.item_id)),
        "{items:?}"
    );
    // the first cell of its first layer is dug, and nothing fell
    let first = DRILL - IVec3::Y + shared::world::power::drill::RING[0];
    assert_eq!(block_at(&app, first), None);
    assert!(map(&app).dropped_items.ids().is_empty());
}

#[test]
fn a_gauge_beside_the_chest_of_a_drill_reads_it_as_the_drill_fills_it() {
    let mut world_map = drill_world();
    let chest = DRILL + IVec3::Y;
    let chunks = &mut world_map.chunks;
    // the gauge faces west, its back to the chest, the lamp before it, both on stone: away from
    // the battery, whose gauges read it again as it drains
    chunks.fill_box(DRILL - IVec3::X * 2, DRILL - IVec3::X, BlockId::Stone);
    chunks.set_block(
        chest - IVec3::X,
        BlockData::new(BlockId::Gauge, BlockDirection::Left),
    );
    let lamp = chest - IVec3::X * 2;
    chunks.set_block(
        lamp,
        BlockData::new(BlockId::SignalLamp, BlockDirection::Front),
    );
    let mut app = tick_app(world_map, 1);
    assert!(until(&mut app, 400, |app| !chest_items(app, chest).is_empty()));
    assert!(until(&mut app, 40, |app| block_at(app, lamp).map(|b| b.id)
        == Some(BlockId::LitSignalLamp)));
}

#[test]
fn a_drill_with_its_chest_full_stops() {
    let mut world_map = drill_world();
    let chest = DRILL + IVec3::Y;
    let other = stack(ItemId::Coal, 1);
    for slot in world_map
        .chunks
        .container_mut(chest)
        .unwrap()
        .slots
        .iter_mut()
    {
        *slot = Some(other);
    }
    let battery = DRILL + IVec3::X;
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 200);
    assert_eq!(
        status(&app, DRILL),
        Some(shared::world::power::PowerStatus::Full)
    );
    let layer = DRILL - IVec3::Y;
    assert_eq!(
        block_at(&app, layer + IVec3::NEG_Z).unwrap().id,
        BlockId::Stone
    );
    assert_eq!(
        energy(&app, battery),
        BlockId::Battery.power_props().capacity
    );
    assert!(map(&app).dropped_items.ids().is_empty());

    // room again: it digs again
    chunks_mut(&mut app).container_mut(chest).unwrap().slots[0] = None;
    assert!(until(&mut app, 400, |app| !chest_items(app, chest)
        .iter()
        .all(|stack| stack.item_id == ItemId::Coal)));
}

/// The stacks lying on the ground.
fn dropped_stacks(app: &App) -> Vec<ItemStack> {
    let items = &map(app).dropped_items;
    items
        .ids()
        .into_iter()
        .filter_map(|id| items.get(id).map(|item| item.stack))
        .collect()
}

/// How many of the items `block` drops lie in the chest at `chest` and on the ground.
fn found_drops_of(app: &App, chest: IVec3, block: BlockId) -> u32 {
    let drops: Vec<ItemId> = block
        .get_drop_table()
        .into_iter()
        .map(|(_, item, _)| item)
        .collect();
    chest_items(app, chest)
        .into_iter()
        .chain(dropped_stacks(app))
        .filter(|stack| drops.contains(&stack.item_id))
        .map(|stack| stack.nb)
        .sum()
}

#[test]
fn a_drill_digs_a_door_into_one_door_and_what_a_block_held_falls_with_it() {
    let mut world_map = drill_world();
    let chunks = &mut world_map.chunks;
    let layer = DRILL - IVec3::Y;
    // a door standing in the column across its first two layers
    let top = layer + IVec3::X;
    let bottom = top - IVec3::Y;
    chunks.set_block(bottom, BlockData::new(BlockId::Door, BlockDirection::Front));
    chunks.set_block(top, BlockData::new(BlockId::DoorTop, BlockDirection::Front));
    // a torch standing on a cell of its first layer, outside the column
    let torch = layer + IVec3::new(-1, 1, -1);
    chunks.set_block(torch, BlockData::new(BlockId::Torch, BlockDirection::Front));
    let mut app = tick_app(world_map, 1);

    let below = |app: &App| {
        block_at(app, layer - IVec3::Y).map(|block| block.id) == Some(BlockId::DrillPipe)
    };
    assert!(until(&mut app, 4000, below), "both layers dug");
    let chest = DRILL + IVec3::Y;
    assert_eq!(found_drops_of(&app, chest, BlockId::DoorTop), 1, "one door");
    for half in [top, bottom] {
        assert!(
            block_at(&app, half).is_none_or(|block| block.id.door().is_none()),
            "no half of it left"
        );
    }
    assert_eq!(block_at(&app, torch), None, "the torch fell with its block");
    assert!(found_drops_of(&app, chest, BlockId::Torch) > 0);
}

#[test]
fn two_drills_sharing_a_chest_with_room_for_one_block_dig_one() {
    let mut world_map = world();
    // what is dug is lost when it falls: none may fall
    world_map.dropped_items.off = true;
    let chunks = &mut world_map.chunks;
    let (west, east) = (DRILL, DRILL + IVec3::X * 2);
    let chest = DRILL + IVec3::X;
    // one network: the drills and a row of full batteries north of them
    for x in west.x..=east.x {
        let battery = IVec3::new(x, DRILL.y, DRILL.z - 1);
        put(chunks, battery, BlockId::Battery);
        chunks.power_cell_mut(battery).unwrap().energy = BlockId::Battery.power_props().capacity;
    }
    put(chunks, west, BlockId::Drill);
    put(chunks, east, BlockId::Drill);
    put(chunks, chest, BlockId::Chest);
    // room in the chest for what one block of stone drops, and no more
    let [(_, item, nb)] = BlockId::Stone.get_drop_table()[..] else {
        panic!("stone drops one kind of item");
    };
    let other = ItemId::Coal;
    assert_ne!(item, other);
    let slots = &mut chunks.container_mut(chest).unwrap().slots;
    for slot in slots.iter_mut() {
        *slot = Some(stack(other, other.get_max_stack()));
    }
    slots[0] = Some(stack(item, item.get_max_stack() - nb));
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 400);

    let layer = DRILL.y - 1;
    let dug = (west.x - 1..=east.x + 1)
        .flat_map(|x| (DRILL.z - 1..=DRILL.z + 1).map(move |z| IVec3::new(x, layer, z)))
        .filter(|&at| block_at(&app, at).is_none())
        .count();
    let held: u32 = chest_items(&app, chest)
        .iter()
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum();
    assert_eq!(dug, 1, "the chest takes one block");
    assert_eq!(held, item.get_max_stack(), "its drops in the chest");
}

#[test]
fn a_drill_stops_at_a_liquid() {
    let mut world_map = drill_world();
    let water = DRILL - IVec3::Y + IVec3::X;
    world_map
        .chunks
        .set_block(water, BlockData::new(BlockId::Water, BlockDirection::Front));
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 100);
    assert_eq!(
        status(&app, DRILL),
        Some(shared::world::power::PowerStatus::Flooded)
    );
    // nothing of its layer is dug
    let layer = DRILL - IVec3::Y;
    assert_eq!(
        block_at(&app, layer + IVec3::NEG_Z).unwrap().id,
        BlockId::Stone
    );
    assert!(chest_items(&app, DRILL + IVec3::Y).is_empty());
}

#[test]
fn water_beside_a_drill_flows_into_the_cell_it_digs_and_stops_it() {
    use shared::world::liquid::WATER;
    let mut world_map = drill_world();
    let layer = DRILL - IVec3::Y;
    // a cell of its ring, and a water source past it, outside its column, in the floor
    let beside = layer + IVec3::X;
    let source = beside + IVec3::X;
    world_map.chunks.set_block(
        source,
        BlockData::new(BlockId::Water, BlockDirection::Front),
    );
    let mut app = tick_app(world_map, 1);
    assert!(until(&mut app, 400, |app| block_at(app, beside)
        .is_none_or(|block| block.id != BlockId::Stone)));
    // the water's next steps find the cell
    let steps = u64::from(WATER.ticks_per_step) * 2;
    assert!(
        until(&mut app, steps, |app| block_at(app, beside)
            .is_some_and(|block| block.id == BlockId::Water)),
        "the water flowed in"
    );
    // a drill looks again at its layer at least once a second
    let second = shared::TICKS_PER_SECOND;
    assert!(until(&mut app, 2 * second, |app| status(app, DRILL)
        == Some(shared::world::power::PowerStatus::Flooded)));
}

#[test]
fn a_drill_digs_nothing_in_a_mods_blast_shield_nor_while_blasts_break_nothing() {
    use shared::world::WorldRules;
    let layer = DRILL - IVec3::Y;
    // a shield over a corner of its layer
    let mut world_map = drill_world();
    world_map.tnt.shields = vec![(layer + IVec3::new(1, 0, 1), layer + IVec3::new(4, 0, 4))];
    let mut app = tick_app(world_map, 1);
    ticks(&mut app, 100);
    assert_eq!(
        status(&app, DRILL),
        Some(shared::world::power::PowerStatus::Shielded)
    );
    assert_eq!(
        block_at(&app, layer + IVec3::NEG_Z).unwrap().id,
        BlockId::Stone
    );

    let mut app = tick_app(drill_world(), 1);
    app.insert_resource(WorldRules {
        blast_breaking: false,
        ..Default::default()
    });
    ticks(&mut app, 100);
    assert_eq!(
        status(&app, DRILL),
        Some(shared::world::power::PowerStatus::Shielded)
    );
    assert_eq!(
        block_at(&app, layer + IVec3::NEG_Z).unwrap().id,
        BlockId::Stone
    );
}

#[test]
fn a_drill_digs_nothing_and_takes_nothing_while_the_rule_drilling_is_off() {
    use shared::world::WorldRules;
    let battery = DRILL + IVec3::X;
    let mut app = tick_app(drill_world(), 1);
    app.insert_resource(WorldRules {
        drilling: false,
        ..Default::default()
    });
    ticks(&mut app, 100);
    assert_eq!(
        status(&app, DRILL),
        Some(shared::world::power::PowerStatus::ForbiddenByRule)
    );
    let layer = DRILL - IVec3::Y;
    for step in shared::world::power::drill::RING {
        assert_eq!(block_at(&app, layer + step).unwrap().id, BlockId::Stone);
    }
    assert_eq!(
        energy(&app, battery),
        BlockId::Battery.power_props().capacity
    );
    // the rule on again, it digs
    app.insert_resource(WorldRules::default());
    let chest = DRILL + IVec3::Y;
    assert!(until(&mut app, 400, |app| !chest_items(app, chest).is_empty()));
}

#[test]
fn a_broken_drill_takes_its_pipe_away() {
    let mut world_map = drill_world();
    // a shaft already dug: the drill lays its pipe down it
    let layer = DRILL - IVec3::Y;
    for x in -1..=1 {
        for down in 0..4 {
            for z in -1..=1 {
                world_map
                    .chunks
                    .remove_block(layer + IVec3::new(x, -down, z));
            }
        }
    }
    let mut app = tick_app(world_map, 1);
    let pipe = |app: &App, y: i32| {
        block_at(app, IVec3::new(DRILL.x, y, DRILL.z)).map(|block| block.id)
            == Some(BlockId::DrillPipe)
    };
    assert!(until(&mut app, 400, |app| (0..3)
        .all(|down| pipe(app, layer.y - down))));

    chunks_mut(&mut app).remove_block(DRILL);
    ticks(&mut app, 2);
    assert!((0..4).all(|down| !pipe(&app, layer.y - down)));
    // the rest of the shaft is as it was
    assert_eq!(
        block_at(&app, layer - IVec3::Y * 4).unwrap().id,
        BlockId::Stone
    );
}

/// `drill_world` with an empty battery, so that the drill digs nothing, and its pipe already laid
/// `depth` blocks down, but for a gap a player broke in it at `gap` blocks down.
fn piped_drill_world(depth: i32, gap: i32) -> ServerWorldMap {
    let mut world_map = drill_world();
    let chunks = &mut world_map.chunks;
    chunks.power_cell_mut(DRILL + IVec3::X).unwrap().energy = 0;
    for down in 1..=depth {
        let at = DRILL - IVec3::Y * down;
        if down == gap {
            chunks.remove_block(at);
        } else {
            put(chunks, at, BlockId::DrillPipe);
        }
    }
    world_map
}

fn pipe_left(app: &App, depth: i32) -> Vec<IVec3> {
    (1..=depth)
        .map(|down| DRILL - IVec3::Y * down)
        .filter(|&at| block_at(app, at).is_some_and(|block| block.id == BlockId::DrillPipe))
        .collect()
}

#[test]
fn a_drill_broken_while_its_network_is_flooded_again_takes_all_its_pipe_past_a_gap() {
    let depth = 6;
    let mut app = tick_app(piped_drill_world(depth, 3), 1);
    ticks(&mut app, 2);
    // in the same tick, a cable beside it, notified first, dissolves its network
    let chunks = chunks_mut(&mut app);
    let cable = DRILL - IVec3::X;
    assert!(cable.to_array() < DRILL.to_array());
    put(chunks, cable, BlockId::PowerCable);
    chunks.remove_block(DRILL);
    ticks(&mut app, 2);
    assert_eq!(pipe_left(&app, depth), Vec::<IVec3>::new());
    // what is under the pipe is as it was
    assert_eq!(
        block_at(&app, DRILL - IVec3::Y * (depth + 1)).unwrap().id,
        BlockId::Stone
    );
}

#[test]
fn a_drill_broken_takes_its_pipe_in_a_chunk_not_loaded_once_it_is() {
    use shared::world::global_block_to_chunk_pos;
    use shared::CHUNK_SIZE;
    // down into the chunk under the drill's
    let depth = DRILL.y + CHUNK_SIZE / 2;
    let mut app = tick_app(piped_drill_world(depth, 0), 1);
    ticks(&mut app, 2);
    let deep = DRILL - IVec3::Y * depth;
    let below = global_block_to_chunk_pos(&deep);
    assert_ne!(below, global_block_to_chunk_pos(&DRILL));
    let chunks = chunks_mut(&mut app);
    let chunk = chunks.remove_chunk(below).unwrap();
    chunks.remove_block(DRILL);
    ticks(&mut app, 2);
    assert!(
        pipe_left(&app, depth).is_empty(),
        "none in the chunks loaded"
    );

    chunks_mut(&mut app).insert_chunk(below, chunk);
    assert!(!pipe_left(&app, depth).is_empty());
    ticks(&mut app, 2);
    assert_eq!(pipe_left(&app, depth), Vec::<IVec3>::new());
}

#[test]
fn a_gap_of_two_cells_broken_in_the_pipe_of_a_standing_drill_leaves_the_pipe_under_it() {
    let depth = 6;
    let mut app = tick_app(piped_drill_world(depth, 0), 1);
    ticks(&mut app, 2);
    // a player breaks one cell, then the one under it
    for down in [3, 4] {
        chunks_mut(&mut app).remove_block(DRILL - IVec3::Y * down);
        ticks(&mut app, 2);
    }
    let kept: Vec<IVec3> = [1, 2, 5, 6]
        .into_iter()
        .map(|down| DRILL - IVec3::Y * down)
        .collect();
    assert_eq!(pipe_left(&app, depth), kept);
}

#[test]
fn a_gap_in_the_pipe_of_a_standing_drill_filled_by_a_block_or_water_leaves_the_pipe_under_it() {
    let depth = 6;
    let dirt = BlockData::new(BlockId::Dirt, BlockDirection::Front);
    let water = BlockData::new(BlockId::Water, BlockDirection::Front);
    // a gap of one cell, and one of two cells filled a cell at a time, from the top
    for gap in [vec![3], vec![3, 4]] {
        for fill in [dirt, water] {
            let mut app = tick_app(piped_drill_world(depth, 0), 1);
            ticks(&mut app, 2);
            for &down in &gap {
                chunks_mut(&mut app).remove_block(DRILL - IVec3::Y * down);
            }
            ticks(&mut app, 2);
            for &down in &gap {
                put_block(chunks_mut(&mut app), DRILL - IVec3::Y * down, fill);
                ticks(&mut app, 2);
            }
            let kept: Vec<IVec3> = (1..=depth)
                .filter(|down| !gap.contains(down))
                .map(|down| DRILL - IVec3::Y * down)
                .collect();
            assert_eq!(pipe_left(&app, depth), kept, "{:?} in {gap:?}", fill.id);
        }
    }
}

#[test]
fn a_block_placed_where_a_drill_stood_takes_its_pipe_away() {
    let depth = 6;
    let mut app = tick_app(piped_drill_world(depth, 0), 1);
    ticks(&mut app, 2);
    // its chest stays above it
    put(chunks_mut(&mut app), DRILL, BlockId::Stone);
    ticks(&mut app, 2);
    assert_eq!(block_at(&app, DRILL + IVec3::Y).unwrap().id, BlockId::Chest);
    assert_eq!(pipe_left(&app, depth), Vec::<IVec3>::new());
}

const COIL: IVec3 = IVec3::new(0, 1, 6);

/// The ticks a fed air regenerator takes to fill a room of `cells` cells.
fn ticks_to_fill(cells: usize) -> u64 {
    (cells as f32 / shared::world::power::regen::REGEN_AIR_PER_TICK).ceil() as u64
}

/// A sealed box of stone on the floor, an air regenerator on its floor, its vent toward +X, and
/// under it, from the floor down, the full batteries that give it its rate and what it takes to
/// fill the box. Nobody stands in the world. With the cells of its room.
fn regenerator_world() -> (ServerWorldMap, IVec3, Vec<IVec3>, usize) {
    let mut world_map = world();
    world_map.players.clear();
    let chunks = &mut world_map.chunks;
    let (min, max) = (IVec3::new(4, 0, 4), IVec3::new(10, 4, 10));
    for x in min.x..=max.x {
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                let at = IVec3::new(x, y, z);
                if at.cmpeq(min).any() || at.cmpeq(max).any() {
                    put(chunks, at, BlockId::Stone);
                }
            }
        }
    }
    let regenerator = min + IVec3::ONE;
    put_block(
        chunks,
        regenerator,
        BlockData::new(BlockId::AirRegenerator, BlockDirection::Right),
    );
    // inside, less the regenerator
    let cells = (max - min - IVec3::ONE).element_product() as usize - 1;
    let rate = BlockId::AirRegenerator.power_props().rate;
    let battery = BlockId::Battery.power_props();
    let count = rate
        .div_ceil(battery.rate)
        .max((rate * ticks_to_fill(cells)).div_ceil(battery.capacity));
    let batteries = (1..=count as i32)
        .map(|down| {
            let pos = regenerator - IVec3::Y * down;
            put(chunks, pos, BlockId::Battery);
            chunks.power_cell_mut(pos).unwrap().energy = battery.capacity;
            pos
        })
        .collect();
    chunks.take_changed_blocks();
    (world_map, regenerator, batteries, cells)
}

#[test]
fn a_regenerator_fills_its_sealed_room_in_the_void_then_draws_nothing() {
    use shared::world::power::PowerStatus;
    let (world_map, regenerator, batteries, cells) = regenerator_world();
    let mut app = tick_app(world_map, 1);
    // the void of a vault from the floor up, where nobody breathes the open air, set once the
    // world's generator gave the chunks its own vault
    ticks(&mut app, 1);
    chunks_mut(&mut app).set_vault(shared::world::Vault::new(-1100, 0));
    assert!(until(&mut app, shared::TICKS_PER_SECOND, |app| {
        status(app, regenerator) == Some(PowerStatus::Working)
    }));
    assert!(until(
        &mut app,
        ticks_to_fill(cells) + shared::TICKS_PER_SECOND,
        |app| status(app, regenerator) == Some(PowerStatus::Full)
    ));
    let stored = |app: &App| batteries.iter().map(|&pos| energy(app, pos)).sum::<u64>();
    let left = stored(&app);
    assert!(left < batteries.len() as u64 * BlockId::Battery.power_props().capacity);
    ticks(&mut app, 100);
    assert_eq!(stored(&app), left);
}

/// A Tesla coil at `COIL` beside a full battery: its buffer charges.
fn coil_world() -> ServerWorldMap {
    let mut world_map = world();
    let chunks = &mut world_map.chunks;
    put(chunks, COIL, BlockId::TeslaCoil);
    let battery = COIL + IVec3::Z;
    put(chunks, battery, BlockId::Battery);
    chunks.power_cell_mut(battery).unwrap().energy = BlockId::Battery.power_props().capacity;
    world_map
}

/// Adds a mob of `kind` standing on the floor at `at`, pinned there, owned by `owner`: its id.
fn add_mob(
    world_map: &mut ServerWorldMap,
    kind: shared::world::MobKind,
    at: IVec3,
    owner: Option<&str>,
) -> u128 {
    let id = 9_000 + world_map.mobs.len() as u128;
    let mut mob = shared::world::ServerMob::new(kind, Vec3::ZERO);
    mob.position = at.as_vec3() + Vec3::new(0.5, mob.height / 2.0, 0.5);
    mob.pinned = true;
    mob.owner = owner.map(str::to_string);
    world_map.mobs.insert(id, mob);
    id
}

/// The server of `world_map` by night, with no mob coming of itself.
fn night_app(world_map: ServerWorldMap) -> App {
    use shared::world::signal::daylight;
    let midnight = (0..shared::DAY_DURATION_IN_TICKS)
        .step_by(20)
        .min_by_key(|&tick| daylight(tick))
        .unwrap();
    let mut app = tick_app(world_map, midnight);
    app.insert_resource(shared::world::WorldRules {
        mob_spawning: false,
        ..Default::default()
    });
    app
}

/// What the mob `id` lost of its health: all of it if it is gone.
fn mob_damage(app: &App, id: u128) -> u32 {
    map(app).mobs.get(&id).map_or(u32::MAX, |mob| mob.damage)
}

/// The arcs the server sent to `client` since the last call.
fn arcs(app: &mut App, client: &mut RenetClient) -> Vec<(Vec3, Vec3)> {
    let mut server = app.world_mut().resource_mut::<RenetServer>();
    for packet in server.get_packets_to_send(ID).unwrap() {
        client.process_packet(&packet);
    }
    let mut arcs = Vec::new();
    for channel in shared::STC_CHANNELS {
        while let Some(payload) = client.receive_message(channel) {
            let message = shared::payload_to_game_message(&payload).unwrap();
            if let ServerToClientMessage::Feature(msg) = message {
                if let Ok(PowerMsg::Arc { from, to }) = PowerMsg::decode(&msg) {
                    arcs.push((from, to));
                }
            }
        }
    }
    arcs
}

#[test]
fn a_tesla_coil_hurts_a_hostile_mob_in_sight() {
    let mut world_map = coil_world();
    let near = COIL + IVec3::new(4, 0, 0);
    let gnawer = add_mob(&mut world_map, shared::world::MobKind::Gnawer, near, None);
    let mut app = night_app(world_map);
    let mut client = connect_local(&mut app, ID);
    assert!(until(&mut app, 100, |app| mob_damage(app, gnawer) > 0));
    // its buffer spent on it
    let capacity = BlockId::TeslaCoil.power_props().capacity;
    assert!(energy(&app, COIL) < capacity);
    // an arc from its top to the mob, to the player near
    let arcs = arcs(&mut app, &mut client);
    assert_eq!(arcs.len(), 1, "{arcs:?}");
    let (from, to) = arcs[0];
    assert!(
        from.distance(COIL.as_vec3() + Vec3::splat(0.5)) < 1.0,
        "{from}"
    );
    assert!(to.distance(near.as_vec3() + Vec3::splat(0.5)) < 1.0, "{to}");

    // the next strike waits for the buffer and the countdown, a second
    let hurt = mob_damage(&app, gnawer);
    ticks(&mut app, shared::TICKS_PER_SECOND / 2);
    assert_eq!(mob_damage(&app, gnawer), hurt);
}

#[test]
fn a_tesla_coil_never_hurts_a_player_a_villager_or_a_tame_animal() {
    use shared::world::MobKind;
    let mut world_map = coil_world();
    // the player stands at the origin, within its reach
    let health = map_player_health(&world_map);
    let villager = add_mob(
        &mut world_map,
        MobKind::Farmer,
        COIL + IVec3::new(3, 0, 0),
        None,
    );
    let wolf = add_mob(
        &mut world_map,
        MobKind::Wolf,
        COIL + IVec3::new(-3, 0, 0),
        Some("Ada"),
    );
    let tamed = add_mob(
        &mut world_map,
        MobKind::Gnawer,
        COIL + IVec3::new(0, 0, 3),
        Some("Ada"),
    );
    let mut app = night_app(world_map);
    ticks(&mut app, 100);
    for id in [villager, wolf, tamed] {
        assert_eq!(mob_damage(&app, id), 0);
    }
    assert_eq!(map_player_health(map(&app)), health);
    let capacity = BlockId::TeslaCoil.power_props().capacity;
    assert_eq!(
        energy(&app, COIL),
        capacity,
        "nothing struck, nothing spent"
    );
}

#[test]
fn a_tesla_coil_never_strikes_a_boss_nor_a_guardian() {
    use shared::world::MobKind;
    let hostile = |is: fn(MobKind) -> bool| {
        MobKind::ALL
            .into_iter()
            .find(|&kind| is(kind) && kind.is_hostile())
            .unwrap()
    };
    let spots = [COIL + IVec3::new(3, 0, 0), COIL + IVec3::new(-3, 0, 0)];
    // the control: an ordinary hostile at either spot is struck
    for spot in spots {
        let mut world_map = coil_world();
        let gnawer = add_mob(&mut world_map, MobKind::Gnawer, spot, None);
        let mut app = night_app(world_map);
        assert!(
            until(&mut app, 100, |app| mob_damage(app, gnawer) > 0),
            "{spot}"
        );
    }
    let mut world_map = coil_world();
    let boss = add_mob(&mut world_map, hostile(MobKind::is_boss), spots[0], None);
    let guardian = add_mob(
        &mut world_map,
        hostile(MobKind::is_guardian),
        spots[1],
        None,
    );
    let mut app = night_app(world_map);
    ticks(&mut app, 100);
    for id in [boss, guardian] {
        assert_eq!(mob_damage(&app, id), 0);
    }
    let capacity = BlockId::TeslaCoil.power_props().capacity;
    assert_eq!(energy(&app, COIL), capacity, "nothing struck");
}

fn map_player_health(world_map: &ServerWorldMap) -> u32 {
    world_map.players[&ID].health
}

#[test]
fn a_tesla_coil_behind_a_wall_does_not_strike() {
    let mut world_map = coil_world();
    world_map.chunks.fill_box(
        COIL + IVec3::new(2, 0, -3),
        COIL + IVec3::new(2, 4, 3),
        BlockId::Stone,
    );
    let gnawer = add_mob(
        &mut world_map,
        shared::world::MobKind::Gnawer,
        COIL + IVec3::new(4, 0, 0),
        None,
    );
    let mut app = night_app(world_map);
    ticks(&mut app, 100);
    assert_eq!(mob_damage(&app, gnawer), 0);
    let capacity = BlockId::TeslaCoil.power_props().capacity;
    assert_eq!(energy(&app, COIL), capacity);
}

#[test]
fn a_tesla_coil_spends_its_charge_only_when_it_strikes() {
    let mut app = night_app(coil_world());
    let capacity = BlockId::TeslaCoil.power_props().capacity;
    assert!(until(&mut app, 100, |app| energy(app, COIL) == capacity));
    ticks(&mut app, 100);
    assert_eq!(energy(&app, COIL), capacity, "no target, nothing spent");

    // one comes within its reach
    let gnawer = {
        let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
        add_mob(
            &mut world_map,
            shared::world::MobKind::Gnawer,
            COIL + IVec3::new(0, 0, -4),
            None,
        )
    };
    assert!(until(&mut app, 2 * shared::TICKS_PER_SECOND, |app| {
        mob_damage(app, gnawer) > 0
    }));
    assert!(energy(&app, COIL) < capacity);
}
