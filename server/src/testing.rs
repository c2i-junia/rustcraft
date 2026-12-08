//! A server without a network for the tests of `server/tests/`: the systems of a tick, run one
//! tick per `App::update`, on a world the test builds, and nothing written.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::{TimePlugin, TimeUpdateStrategy};
use bevy_renet::RenetServer;
use shared::messages::{PlayerFrameInput, PlayerId};
use shared::world::WorldSeed;
use shared::{GameFolderPaths, GameServerConfig, TICKS_PER_SECOND};

use crate::init::{ServerLobby, ServerTime};
use crate::mods::Mods;
use crate::network::dispatcher::{register_systems, setup_resources_and_events};
use crate::world::data::ServerWorldMap;
use crate::world::generation::WorldGenerator;
use crate::world::save::Autosave;
use crate::world::simulation::PlayerInputsEvent;
use crate::world::writer::WorldWriter;

pub use crate::mob::spawning::SPAWN_INTERVAL_TICKS;
pub use crate::world::weather::ServerWeather;

/// Keeps the threads that generate chunks at the normal priority, which those of a server
/// integrated in a client give up so that its frames come first (`world::pool`). Called by the
/// tests before they start a solo server: a test has no player to give way to, and on a machine
/// loaded at the normal priority, those threads were left without a turn for minutes. On a
/// quiet machine, as for the benchmarks, the priority changes nothing.
pub fn generation_at_full_priority() {
    crate::world::pool::keep_full_priority();
}

/// The duration of a tick.
pub const TICK: Duration = Duration::from_millis(1000 / TICKS_PER_SECOND);

/// A server whose world is `world_map`, at the tick `time`, with no client, no mod and a writer
/// that writes nothing: each `App::update` after the first, which starts its clock, is a tick.
pub fn tick_app(world_map: ServerWorldMap, time: u64) -> App {
    let mut app = App::new();
    app.add_plugins(TimePlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
        .insert_resource(Time::<Fixed>::from_hz(TICKS_PER_SECOND as f64))
        .insert_resource(RenetServer::new(shared::get_shared_renet_config()))
        .insert_resource(ServerLobby::default())
        .insert_resource(GameServerConfig {
            world_name: world_map.name.clone(),
            is_solo: false,
            solo_host: None,
            saves: None,
            max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
            max_players: shared::MAX_PLAYERS,
            new_world: Default::default(),
            auth: Default::default(),
            content: Default::default(),
            mods: Default::default(),
        })
        .insert_resource(GameFolderPaths {
            game_folder_path: "/nonexistent/game".into(),
            assets_folder_path: "/nonexistent/assets".into(),
        })
        .insert_resource(world_map)
        .insert_resource(WorldSeed(1))
        .insert_resource(Autosave {
            last_save_tick: time,
        })
        .insert_resource(ServerTime(time))
        .insert_resource(ServerWeather::from_saved(None, &mut rand::thread_rng()))
        .insert_resource(Mods::start(None, Default::default()))
        .insert_resource(WorldWriter::discarding().expect("a writer thread"));
    setup_resources_and_events(&mut app);
    register_systems(&mut app);
    // the first update only starts the clock
    app.update();
    app
}

/// `tick_app` running the mods `mods` on the world of `generator` (its seed, with the worldgen of
/// the packs): a server of a pack whose players and bots move as on a real one.
pub fn tick_app_with_mods(
    world_map: ServerWorldMap,
    time: u64,
    mods: Mods,
    generator: Arc<WorldGenerator>,
) -> App {
    let mut app = tick_app(world_map, time);
    app.insert_resource(mods)
        .insert_resource(WorldSeed(generator.seed()))
        .insert_resource(crate::world::simulation::LoadedGenerator(generator));
    app
}

/// Hands `input` of the player `id` to the next tick, as if its client had sent it.
/// Gives the client of the player `id` a round trip of `rtt_secs`, as renet measures one
/// (`rewind::RoundTrips`): the cap of the rewind of its blows follows it.
pub fn set_round_trip(app: &mut App, id: PlayerId, rtt_secs: f64) {
    app.world_mut()
        .resource_mut::<crate::mob::rewind::RoundTrips>()
        .0
        .insert(id, rtt_secs);
}

pub fn send_input(app: &mut App, id: PlayerId, input: PlayerFrameInput) {
    app.world_mut().write_message(PlayerInputsEvent {
        client_id: id,
        input,
    });
}

/// Lays the chunks `from..=to` (in chunks) not loaded yet in the world of `app` (made by
/// `tick_app_with_mods`) as its generator does.
pub fn load_chunks(app: &mut App, from: IVec3, to: IVec3) {
    let generator = app
        .world()
        .resource::<crate::world::simulation::LoadedGenerator>()
        .0
        .clone();
    let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
    for x in from.x..=to.x {
        for y in from.y..=to.y {
            for z in from.z..=to.z {
                let at = IVec3::new(x, y, z);
                if !world_map.chunks.is_chunk_loaded(at) {
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
    }
}
