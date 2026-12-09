//! A server without a network for the tests of `server/tests/`: the systems of a tick, run one
//! world tick (`tick_app`) or one real-time tick (`realtime_tick_app`) per `App::update`, on a
//! world the test builds, and nothing written.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::{TimePlugin, TimeUpdateStrategy};
use bevy_renet::{RenetClient, RenetServer};
use shared::messages::{PlayerFrameInput, PlayerId, PoseFlags, ServerToClientMessage};
use shared::players::{
    accessories::WornPassives, armour::WornArmour, effects::StatusEffects, experience::Experience,
    game_mode::DeathCause, game_mode::GameMode, hands::HandUses, wings::WingKind, Held, Inventory,
    MovementState,
};
use shared::world::{Container, Furnace, WorldSeed};
use shared::{GameFolderPaths, GameServerConfig, WORLD_TICK_RATIO};

use crate::init::{LobbyPlayer, RealtimeTick, ServerLobby, ServerTime};
use crate::mods::Mods;
use crate::network::dispatcher::{register_systems, setup_resources_and_events};
use crate::world::data::ServerWorldMap;
use crate::world::generation::WorldGenerator;
use crate::world::save::Autosave;
use crate::world::simulation::PlayerInputsEvent;
use crate::world::writer::WorldWriter;

pub use crate::mob::spawning::SPAWN_INTERVAL_TICKS;
pub use crate::network::input_queue::{INPUT_BUFFER_TARGET, MAX_BUFFERED_INPUTS, MAX_COAST_TICKS};
pub use crate::world::weather::ServerWeather;

/// Keeps the threads that generate chunks at the normal priority, which those of a server
/// integrated in a client give up so that its frames come first (`world::pool`). Called by the
/// tests before they start a solo server: a test has no player to give way to, and on a machine
/// loaded at the normal priority, those threads were left without a turn for minutes. On a
/// quiet machine, as for the benchmarks, the priority changes nothing.
pub fn generation_at_full_priority() {
    crate::world::pool::keep_full_priority();
}

pub use shared::REALTIME_TICK;

/// The duration of a world tick: `WORLD_TICK_RATIO` real-time ticks.
pub const TICK: Duration = Duration::from_nanos(REALTIME_TICK.as_nanos() as u64 * WORLD_TICK_RATIO);

/// A server whose world is `world_map`, at the world tick `time`, with no client, no mod and a
/// writer that writes nothing: each `App::update` after the first, which starts its clock, is a
/// world tick, the real-time ticks of its `WORLD_TICK_RATIO` run in a row, the world tick first.
/// An input of `send_input` is simulated by the world tick, alone.
pub fn tick_app(world_map: ServerWorldMap, time: u64) -> App {
    app_stepping(world_map, time, TICK)
}

/// `tick_app` whose each `App::update` is one real-time tick (`shared::REALTIME_TICK`), one in
/// `WORLD_TICK_RATIO` of them a world tick, the first: the server of the tests of the netcode,
/// which sends its snapshots and takes one input of each client at each.
pub fn realtime_tick_app(world_map: ServerWorldMap, time: u64) -> App {
    app_stepping(world_map, time, REALTIME_TICK)
}

/// The real-time tick of the server of `app`.
pub fn realtime_tick(app: &App) -> u64 {
    app.world().resource::<RealtimeTick>().0
}

fn app_stepping(world_map: ServerWorldMap, time: u64, step: Duration) -> App {
    let mut app = App::new();
    app.add_plugins(TimePlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(step))
        .insert_resource(Time::<Fixed>::from_duration(REALTIME_TICK))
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
    let features = app
        .world()
        .get_resource::<shared::ActiveFeatures>()
        .cloned()
        .unwrap_or_default();
    crate::modules::register_server_modules(&mut app, &features);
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

/// Connects a client to the server of `app` (made by `tick_app`) in memory, as the player `id`
/// already in its world, joined: the test carries the packets between them
/// (`RenetServer::get_packets_to_send`, `RenetClient::get_packets_to_send`) and updates both.
pub fn connect_local(app: &mut App, id: PlayerId) -> RenetClient {
    app.world_mut()
        .resource_mut::<ServerLobby>()
        .players
        .insert(id, LobbyPlayer::new(format!("player {id}")));
    // not `RenetServer::new_local_client`, whose client sends on the channels of the server
    let mut client = RenetClient::new(shared::get_shared_renet_config());
    client.set_connected();
    app.world_mut()
        .resource_mut::<RenetServer>()
        .add_connection(id);
    client
}

/// The number of each input of its clients the server simulated, by player, in the order its
/// ticks simulated them (`record_inputs`); not those it made up for the ones missing at their
/// tick (`network::input_queue`).
#[derive(Resource, Default)]
pub struct TakenInputs(pub Vec<(PlayerId, u32)>);

/// Records in `TakenInputs` each input the server of `app` simulates
/// (`world::simulation::handle_player_inputs_system`).
pub fn record_inputs(app: &mut App) {
    app.init_resource::<TakenInputs>();
}

/// Queues `inputs` of the client `id` on the server of `app`, as an `InputPacket` of its client
/// would (`network::input_queue`): a real-time tick takes one, by `seq`, the copies dropped.
pub fn push_inputs(
    app: &mut App,
    id: PlayerId,
    inputs: impl IntoIterator<Item = PlayerFrameInput>,
) {
    app.world_mut()
        .resource_mut::<crate::network::input_queue::InputQueues>()
        .push(id, inputs);
}

/// How many inputs of the client `id` wait in its queue on the server of `app`
/// (`network::input_queue`).
pub fn queued_inputs(app: &App, id: PlayerId) -> usize {
    app.world()
        .resource::<crate::network::input_queue::InputQueues>()
        .queued(id)
}

/// The pace of the chunks sent to the player `id` (`broadcast_world::ChunkPace`): the most
/// chunks of a broadcast, and the most bytes of chunks in flight.
pub fn chunk_pace(app: &App, id: PlayerId) -> Option<(usize, usize)> {
    let sent = app
        .world()
        .resource::<ServerWorldMap>()
        .sent_chunks
        .get(&id)?;
    Some((sent.pace.budget(), sent.pace.in_flight_cap()))
}

/// The channels the clients of the tests read, in this order: the snapshots last, after the
/// states and the inventories they come with, which travel reliable.
pub const STC_READ_ORDER: [u8; 5] = [
    shared::STC_AUTH_CHANNEL,
    shared::STC_GAMEPLAY_CHANNEL,
    shared::STC_STANDARD_CHANNEL,
    shared::STC_CHUNK_DATA_CHANNEL,
    shared::STC_SNAPSHOT_CHANNEL,
];

/// What a client of the tests knows of a player: what the messages of the players tell of it
/// in parts (`PlayerSnapshot`, `PlayerState`, `OwnInventory`, `OwnVitals`), put together.
#[derive(Clone, Debug)]
pub struct PlayerView {
    pub id: PlayerId,
    /// The tick of the last snapshot that moved it.
    pub tick: u64,
    pub movement: MovementState,
    pub orientation: Quat,
    /// The last input the server simulated, of the client's own player only.
    pub last_ack_seq: u32,
    pub last_ack_time: u64,
    /// The inventory and the open containers, of the client's own player only, once sent.
    pub inventory: Option<Inventory>,
    pub open_chest: Option<Box<Container>>,
    pub open_chest_half: Option<Box<Container>>,
    pub open_furnace: Option<Box<Furnace>>,
    pub health: u32,
    pub air: u16,
    pub food: u8,
    pub experience: Experience,
    pub burning_ticks: u16,
    pub effects: StatusEffects,
    pub game_mode: GameMode,
    pub death_cause: Option<DeathCause>,
    pub swinging: bool,
    pub eat_ms: u32,
    pub parries: u8,
    pub hand_uses: HandUses,
    pub held: Option<Held>,
    pub worn: WornArmour,
    pub passives: WornPassives,
    pub wings: Option<WingKind>,
    pub cape: bool,
    pub off_hand: Option<Held>,
}

impl PlayerView {
    fn new(id: PlayerId) -> Self {
        Self {
            id,
            tick: 0,
            movement: MovementState::default(),
            orientation: Quat::IDENTITY,
            last_ack_seq: 0,
            last_ack_time: 0,
            inventory: None,
            open_chest: None,
            open_chest_half: None,
            open_furnace: None,
            health: 0,
            air: 0,
            food: 0,
            experience: Experience::default(),
            burning_ticks: 0,
            effects: StatusEffects::default(),
            game_mode: GameMode::default(),
            death_cause: None,
            swinging: false,
            eat_ms: 0,
            parries: 0,
            hand_uses: HandUses::default(),
            held: None,
            worn: WornArmour::default(),
            passives: WornPassives::default(),
            wings: None,
            cape: false,
            off_hand: None,
        }
    }
}

/// Puts together the messages of the players a client of the tests reads into a `PlayerView`
/// of each, and queues the view of a player each time a snapshot moves it, as the server sent
/// the whole state of each player every tick before netcode v2: the tests wait for the view they
/// expect as they waited for that state. The state, inventory and vitals of the client's own
/// player, sent when they change before the snapshot of their tick (`STC_READ_ORDER`), come with
/// its next view; the state of another player queues its view at once, as that player may be
/// too far for its motion to be sent.
pub struct PlayerViews {
    /// The client's own player, which `OwnInventory`, `OwnVitals` and `PlayerSnapshot::own`
    /// are of.
    own: PlayerId,
    players: HashMap<PlayerId, PlayerView>,
    queued: Vec<PlayerView>,
}

impl PlayerViews {
    pub fn new(own: PlayerId) -> Self {
        Self {
            own,
            players: HashMap::new(),
            queued: Vec::new(),
        }
    }

    /// Takes in what `message` tells of the players, if anything.
    pub fn read(&mut self, message: &ServerToClientMessage) {
        let own = self.own;
        match message {
            ServerToClientMessage::PlayerSnapshot(snapshot) => {
                if let Some(motion) = &snapshot.own {
                    self.queue(own, |view| {
                        view.tick = snapshot.tick;
                        view.movement = motion.movement;
                        view.orientation = motion.orientation;
                        view.last_ack_seq = motion.last_ack_seq;
                        view.last_ack_time = motion.last_ack_time;
                        view.parries = motion.parries;
                    });
                }
                for motion in &snapshot.others {
                    self.queue(motion.id, |view| {
                        view.tick = snapshot.tick;
                        view.movement = motion.movement();
                        view.orientation = motion.orientation.rotation();
                        view.swinging = motion.pose.flags.has(PoseFlags::SWINGING);
                        view.eat_ms = motion.pose.eat_ms;
                        view.parries = motion.pose.parries;
                        view.hand_uses = motion.pose.hand_uses;
                    });
                }
            }
            ServerToClientMessage::PlayerState(state) => {
                self.tell(state.id, |view| {
                    view.health = state.health;
                    view.game_mode = state.game_mode;
                    view.death_cause = state.death_cause;
                    view.held = state.held;
                    view.worn = state.worn;
                    view.passives = state.passives;
                    view.wings = state.wings;
                    view.cape = state.cape;
                    view.off_hand = state.off_hand;
                });
                if state.id != own {
                    self.queued.push(self.players[&state.id].clone());
                }
            }
            ServerToClientMessage::OwnInventory(inventory) => self.tell(own, |view| {
                view.inventory = Some(inventory.inventory.clone());
                view.open_chest.clone_from(&inventory.open_chest);
                view.open_chest_half.clone_from(&inventory.open_chest_half);
                view.open_furnace.clone_from(&inventory.open_furnace);
            }),
            ServerToClientMessage::OwnVitals(vitals) => self.tell(own, |view| {
                view.air = vitals.air;
                view.food = vitals.food;
                view.experience = vitals.experience;
                view.burning_ticks = vitals.burning_ticks;
                view.effects = vitals.effects.clone();
            }),
            _ => {}
        }
    }

    fn tell(&mut self, id: PlayerId, change: impl FnOnce(&mut PlayerView)) {
        change(
            self.players
                .entry(id)
                .or_insert_with(|| PlayerView::new(id)),
        );
    }

    fn queue(&mut self, id: PlayerId, change: impl FnOnce(&mut PlayerView)) {
        self.tell(id, change);
        self.queued.push(self.players[&id].clone());
    }

    /// The first view queued that `pick` accepts, with what `pick` made of it. It is taken from
    /// the queue with the views of its player before it, which it is newer than.
    pub fn take<T>(&mut self, mut pick: impl FnMut(&PlayerView) -> Option<T>) -> Option<T> {
        let index = self.queued.iter().position(|view| pick(view).is_some())?;
        let view = self.queued.remove(index);
        let mut at = 0;
        self.queued.retain(|older| {
            at += 1;
            at > index || older.id != view.id
        });
        pick(&view)
    }

    /// The views queued, oldest first.
    pub fn queued(&self) -> &[PlayerView] {
        &self.queued
    }

    /// What is known of the player `id` now.
    pub fn latest(&self, id: PlayerId) -> Option<&PlayerView> {
        self.players.get(&id)
    }
}
