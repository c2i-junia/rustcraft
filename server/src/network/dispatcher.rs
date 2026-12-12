use crate::content::ContentFiles;
use crate::init::{RealtimeTick, ServerLobby, ServerOptions, ServerTime};
use crate::mob::behavior::mob_behavior_system;
use crate::mods::Mods;
use crate::network::broadcast_chat::*;
use crate::world;
use crate::world::broadcast_world::{broadcast_block_changes_system, broadcast_world_state};
use crate::world::data::ServerWorldMap;
use crate::world::dropped_items::{
    drop_on_death_system, dropped_items_physics_system, pickup_dropped_items_system,
};
use crate::world::generation::WorldGeneration;
use crate::world::locate::Locator;
use crate::world::save::SaveRequestEvent;
use crate::world::simulation::{
    breathe_system, burn_system, generator_of, handle_player_inputs_system, metabolism_system,
    status_effects_system, tick_damage_timers_system, LoadedGenerator, PlayerInputsEvent,
};
use crate::world::weather::ServerWeather;
use bevy::prelude::*;
use bevy_renet::renet::{ClientId, DisconnectReason, ServerEvent};
use bevy_renet::{RenetReceive, RenetServer, RenetServerEvent};
#[cfg(test)]
use shared::features::ids;
use shared::messages::{ChatConversation, ClientToServerMessage, MAX_CACHED_CHUNKS};
use shared::world::{WorldRules, WorldSeed};
use shared::{
    GameFolderPaths, GameServerConfig, ServerPark, CTS_AUTH_CHANNEL, CTS_INPUT_CHANNEL,
    CTS_STANDARD_CHANNEL, TICKS_PER_SECOND,
};
use std::collections::HashMap;

use super::extensions::SendGameMessageExtension;
use super::handlers::{self, Access, Clients, Join};
use super::input_queue::InputQueues;
use super::join::{
    dismiss_late_clients_system, dismiss_revoked_players_system, send_challenges_system,
    AuthTimeout, Challenges, ServerKey,
};
use super::permissions::{disconnect_dismissed_system, Dismissals, Permissions};
use super::profiles::{finish_lookups_system, ProfileLookups};
use super::transfer::{send_transfers_system, PendingTransfers};

/// bevy_renet reports connections as observer events: this buffers them as a message so that
/// `handle_connection_events_system` still reads them in `Update`. The event is copied field by field
/// because `ServerEvent` is not `Clone`.
#[derive(Message)]
pub(super) enum ServerEventMessage {
    ClientConnected {
        client_id: ClientId,
    },
    ClientDisconnected {
        client_id: ClientId,
        reason: DisconnectReason,
    },
}

fn buffer_server_event(
    event: On<RenetServerEvent>,
    mut messages: MessageWriter<ServerEventMessage>,
) {
    messages.write(match event.0 {
        ServerEvent::ClientConnected { client_id } => {
            ServerEventMessage::ClientConnected { client_id }
        }
        ServerEvent::ClientDisconnected { client_id, reason } => {
            ServerEventMessage::ClientDisconnected { client_id, reason }
        }
    });
}

pub fn setup_resources_and_events(app: &mut App) {
    app.add_message::<SaveRequestEvent>()
        .add_message::<PlayerInputsEvent>()
        .add_message::<ServerEventMessage>()
        .init_resource::<JoinRequests>()
        .init_resource::<crate::agent::AgentBridge>()
        .init_resource::<world::flow::LiquidFlow>()
        .init_resource::<world::ticks::BlockTicks>()
        .init_resource::<world::cracks::Cracks>()
        .init_resource::<world::chest_lids::ChestLids>()
        .init_resource::<world::signal::Signal>()
        .init_resource::<world::power::Power>()
        .init_resource::<world::rooms::Rooms>()
        .init_resource::<world::logistics::Logistics>()
        .init_resource::<Locator>()
        // a dedicated server replaces them with those of its files (`init::run`)
        .init_resource::<Permissions>()
        .init_resource::<Dismissals>()
        .init_resource::<PendingTransfers>()
        // the mods of the server and `/gamerule` set them
        .init_resource::<WorldRules>()
        .init_resource::<ProfileLookups>()
        .init_resource::<Challenges>()
        .init_resource::<AuthTimeout>()
        // a server replaces it with the one of its file (`init::run`)
        .init_resource::<ServerKey>()
        .init_resource::<crate::mob::rewind::RoundTrips>()
        .init_resource::<InputQueues>()
        // a server starts it at 0 (`init::run`)
        .init_resource::<RealtimeTick>()
        .init_resource::<crate::vehicles::VehiclePhysics>()
        .init_resource::<crate::vehicles::VehicleViews>()
        .add_observer(buffer_server_event);

    setup_chat_resources(app);
}

/// The stages of a server tick, in this order. A save is done on the tick of its request and
/// holds every change made until then, which is why the broadcast (it drains the change log
/// into the dirty chunks) comes before it.
///
/// A tick is a real-time tick (`REALTIME_TICKS_PER_SECOND`, `docs/rfcs/netcode-v2.md`, §1):
/// at every one, the messages are read (the inputs into the queue of each client), one input of
/// each client is taken and simulated with the bots' (the moves, the blows and their landing,
/// the clicks on the blocks), the arrows and the pearls fly, and each client is sent its
/// snapshot, the blows, and the blocks and cracks changed. One in `WORLD_TICK_RATIO` is also a world tick (`on_world_tick`):
/// the rest of the world runs then, at 20 Hz as it always did (the mobs, the items, the timers
/// of the players, survival, furnaces, liquids, fire, growth, signals, weather, the mods' ticks,
/// the chunks and the other broadcasts, the saves), and `ServerTime` counts it.
///
/// There is no stage for chunk generation: it happens in `handle_player_inputs_system`, before
/// and after each batch of inputs, so that a falling player is never held on an ungenerated
/// chunk.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum ServerSet {
    /// Connection events and client messages.
    Receive,
    /// The player inputs are applied to the world, then the furnaces smelt, the water
    /// flows and the weather changes.
    Simulate,
    /// The world changes are sent to the clients.
    Broadcast,
    /// The world is handed to the writer.
    Save,
}

/// Whether the real-time tick under way is also a world tick (`RealtimeTick::is_world_tick`):
/// always in an app that counts no real-time tick.
pub fn on_world_tick(tick: Option<Res<RealtimeTick>>) -> bool {
    tick.is_none_or(|tick| tick.is_world_tick())
}

/// The stages of `ServerSet::Simulate`, in this order. They name the ordering contracts of a
/// tick, so that a system added later finds its place with `.in_set(...)` rather than in the
/// middle of a chain. All but `Inputs` are frozen behind the menus (`world_runs`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimulateStage {
    /// The damage timers tick, then the player inputs are applied: the clicks on the
    /// `Scripted` blocks go to the mods at once, but those on the order boards, which the game
    /// answers.
    Inputs,
    /// The mounts and the minecarts move, the bosses and the guardians act once the blows and
    /// the arrows of the tick landed, then breath, fire, status effects, furnaces, hunger and
    /// the villages: every source of damage of the tick.
    Damage,
    /// After every source of damage of the tick, the mobs' included: the spells, the drops of
    /// the dead, the pickups, the depths, the progress, the maps and the decor.
    AfterDamage,
    /// The blocks change: the random ticks (fires, lava, plants...) before the flow, which
    /// washes the fires away; the signal after every other change, then the funnels, the
    /// conveyors and the TNT; the weather; the cracks no longer hit and the ether that runs out.
    BlockChanges,
    /// After every block change of the tick: the portals and the ziplines whose supports broke,
    /// then the mods' events (every damage and every block change of the tick) and their
    /// network answers.
    AfterBlockChanges,
}

/// The features of the game, each a set of the systems that run it, whichever the stage they
/// are in. A set carries no ordering of its own: the order is that of `ServerSet` and
/// `SimulateStage`, so gating a feature never moves another system. A module off turns its
/// features off by a condition on their sets (`FEATURE_MODULES`).
///
/// The systems in no feature set are the core of the server: networking, inputs, chunks,
/// mobs, dropped items, block ticks, saves.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum FeatureSet {
    /// Breath, burning, status effects and hunger.
    Survival,
    /// The minecarts and the riding of mounts.
    Mounts,
    Boss,
    Guardians,
    /// The villagers' trades and days, and the growth of the villages.
    Villages,
    /// The order boards and the progress of the orders.
    Orders,
    Spells,
    /// The columns and slabs of the ether runes.
    Ether,
    Furnaces,
    Decor,
    Cartography,
    /// The treasure maps.
    Treasure,
    Home,
    /// Teams, strikes, the boxes the blows are judged on, and the training dummies.
    Combat,
    Signal,
    /// Funnels and conveyors.
    Logistics,
    /// The power networks (`world::power`).
    Power,
    Tnt,
    /// The natural disasters (`world::disasters`).
    Disasters,
    /// The liquid flow.
    Flow,
    /// The cracks of the blocks no longer hit.
    Cracks,
    Weather,
    Portals,
    Ziplines,
    /// The wasm mods: their reload, calls, ticks, events, network, maps and flush.
    Mods,
    Bots,
    Ghosts,
    /// The groups of players (`super::party`).
    Parties,
    /// The prints of the cameras and the photo frames (`crate::photos`).
    Photos,
    /// The physics of the vehicles and what the clients hear of them (`crate::vehicles`).
    Vehicles,
    /// The operators' edits of the world (`crate::world_edit`).
    WorldEdit,
    /// The sealed rooms and their air (`world::rooms`).
    Rooms,
}

/// Registers the systems of a tick in `FixedUpdate`, in the order of `ServerSet`. The loop of
/// the server turns faster than the ticks: the transport sends and receives on every turn, so
/// that the round trips of a connection do not each wait for a tick, and a tick runs on the
/// turns its time has come.
///
/// The gates of the feature sets are the modules' (`crate::modules::register_server_modules`).
pub fn register_systems(app: &mut App) {
    app.configure_sets(
        FixedUpdate,
        (
            ServerSet::Receive,
            ServerSet::Simulate,
            ServerSet::Broadcast,
            ServerSet::Save,
        )
            .chain(),
    )
    // a solo world loaded behind the menus answers its player and sends the world around it,
    // but runs and saves nothing of it until it is played (`shared::ServerPark`): of the
    // simulation, only the loading of the chunks around the players runs, which comes with the
    // inputs, none until then
    .configure_sets(FixedUpdate, ServerSet::Save.run_if(world_runs))
    // the chains below already hold this order: these name it and check it
    .configure_sets(
        FixedUpdate,
        (
            SimulateStage::Inputs,
            SimulateStage::Damage,
            SimulateStage::AfterDamage,
            SimulateStage::BlockChanges,
            SimulateStage::AfterBlockChanges,
        )
            .chain()
            .in_set(ServerSet::Simulate),
    )
    .add_systems(
        FixedUpdate,
        (
            handle_connection_events_system,
            handle_client_messages_system,
            finish_lookups_system,
            // after `/reload`
            crate::content::reload_content_system,
            // after the content, whose new names the mods may use
            crate::mods::reload_mods_system.in_set(FeatureSet::Mods),
            // the inputs of the bots, with those of the clients
            crate::bots::bots_system.in_set(FeatureSet::Bots),
            // the inputs of the players Claude plays, to their games
            crate::agent::pilot_frames_system.in_set(FeatureSet::Bots),
            // the round trips the blows of the inputs are judged by
            crate::mob::rewind::record_round_trips_system,
        )
            .chain()
            .in_set(ServerSet::Receive),
    )
    .add_systems(
        FixedUpdate,
        (
            (
                tick_damage_timers_system
                    .run_if(world_runs)
                    .run_if(on_world_tick),
                // The clicks on the `Scripted` blocks go to the mods at once
                // but those on the order boards, which the game answers
                (
                    // the planets stand where the inputs of the tick find them
                    world::planets::planet_clock_system.run_if(world_runs),
                    handle_player_inputs_system,
                    (
                        world::orders::order_board_system.in_set(FeatureSet::Orders),
                        crate::mods::use_system.in_set(FeatureSet::Mods),
                    )
                        .chain()
                        .run_if(world_runs),
                    // the vehicles move at every real-time tick, as their drivers asked
                    crate::vehicles::vehicle_physics_system
                        .in_set(FeatureSet::Vehicles)
                        .run_if(world_runs),
                )
                    .chain(),
            )
                .chain()
                .in_set(SimulateStage::Inputs),
            // the rest of the world tick, frozen behind the menus
            (
                (
                    // The minecarts roll, pushed by their riders, then the mounts go where
                    // their riders took them, and the minecarts carry theirs
                    (
                        crate::mob::minecart::minecart_system,
                        crate::mob::riding::riding_system,
                    )
                        .chain()
                        .in_set(FeatureSet::Mounts),
                    // Once the blows and the arrows of the tick landed
                    (
                        crate::mob::boss::boss_system.in_set(FeatureSet::Boss),
                        crate::mob::guardians::guardians_system.in_set(FeatureSet::Guardians),
                    ),
                    breathe_system.in_set(FeatureSet::Survival),
                    burn_system.in_set(FeatureSet::Survival),
                    status_effects_system.in_set(FeatureSet::Survival),
                    world::furnaces::tick_furnaces_system.in_set(FeatureSet::Furnaces),
                    metabolism_system.in_set(FeatureSet::Survival),
                    (
                        crate::mob::villager::trade_system.in_set(FeatureSet::Villages),
                        crate::mob::village::village_growth_system.in_set(FeatureSet::Villages),
                        world::orders::order_progress_system.in_set(FeatureSet::Orders),
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(SimulateStage::Damage),
                (
                    // After every source of damage of the tick, the mobs' included
                    (
                        crate::spells::spells_system.in_set(FeatureSet::Spells),
                        drop_on_death_system,
                    )
                        .chain(),
                    pickup_dropped_items_system,
                    world::progress::progress_system,
                    (
                        world::home::home_system.in_set(FeatureSet::Home),
                        world::treasure::treasure_maps_system.in_set(FeatureSet::Treasure),
                        world::cartography::cartography_system.in_set(FeatureSet::Cartography),
                        crate::photos::photos_system.in_set(FeatureSet::Photos),
                        crate::mob::combat::send_teams_system.in_set(FeatureSet::Combat),
                        world::decor::decor_system.in_set(FeatureSet::Decor),
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(SimulateStage::AfterDamage),
                (
                    // Fires, lava, plants, cisterns and campfires; before the flow, which washes
                    // the fires away and fills what they burnt
                    // and the mods get the random ticks of their blocks, and their timers
                    (
                        world::ticks::block_ticks_system,
                        crate::mods::tick_system.in_set(FeatureSet::Mods),
                        // the disasters' edits before the flow, so that the water fills the
                        // holes they make in the tick they are made
                        world::disasters::disasters_system.in_set(FeatureSet::Disasters),
                        // the operators' edits too, before the flow and the signal, with the
                        // agent's (`agent`): its requests of the tick ordered before they run,
                        // answered once they ended
                        (
                            crate::agent::agent_switch_system,
                            crate::agent::claude_system,
                            crate::agent::agent_requests_system,
                            crate::world_edit::world_edit_access_system,
                            crate::world_edit::world_edit_system,
                            crate::agent::agent_replies_system,
                        )
                            .chain()
                            .in_set(FeatureSet::WorldEdit),
                    )
                        .chain(),
                    // the signal after every other change of the blocks of the tick, which wakes
                    // it, then the funnels and the conveyors, then the power networks, whose
                    // generators the funnels fed, and right after them those aboard the
                    // vehicles
                    (
                        world::flow::liquid_flow_system.in_set(FeatureSet::Flow),
                        world::signal::signal_system.in_set(FeatureSet::Signal),
                        world::logistics::logistics_system.in_set(FeatureSet::Logistics),
                        world::power::power_system.in_set(FeatureSet::Power),
                        world::power::aboard::vehicle_power_system
                            .in_set(FeatureSet::Power)
                            .in_set(FeatureSet::Vehicles),
                        // the TNT lit by every change of the tick, and the blasts, before the
                        // portals whose walls they broke are looked at
                        world::explosion::tnt_system.in_set(FeatureSet::Tnt),
                    )
                        .chain(),
                    (
                        world::weather::weather_system.in_set(FeatureSet::Weather),
                        world::rules::daylight_system,
                    ),
                    // The blocks no longer hit, once the hits of the tick are in, and the
                    // columns and the slabs of the ether runes run out
                    (
                        world::cracks::mend_cracks_system.in_set(FeatureSet::Cracks),
                        world::ether::fade_ether_system.in_set(FeatureSet::Ether),
                    ),
                )
                    .chain()
                    .in_set(SimulateStage::BlockChanges),
                // After every block change of the tick
                (
                    world::portals::remove_unfit_portals_system.in_set(FeatureSet::Portals),
                    world::ziplines::cut_ziplines_system.in_set(FeatureSet::Ziplines),
                    // the rooms the blocks changed of the tick cut, join or open, and their air,
                    // which the players breathe at the next tick
                    world::rooms::rooms_system.in_set(FeatureSet::Rooms),
                )
                    .chain()
                    .in_set(SimulateStage::AfterBlockChanges),
            )
                .chain()
                .run_if(world_runs)
                .run_if(on_world_tick),
            (
                // after every source of damage and every block broken or placed of the tick: at
                // every real-time tick, as the players' inputs, so that a mod hears of a block
                // broken in the tick its update goes out
                crate::mods::events_system.in_set(FeatureSet::Mods),
                // the answers of the hub to the mods, whose transfers are sent this tick
                crate::mods::network_system
                    .run_if(on_world_tick)
                    .in_set(FeatureSet::Mods),
            )
                .chain()
                .run_if(world_runs)
                .in_set(SimulateStage::AfterBlockChanges),
        )
            .chain()
            .in_set(ServerSet::Simulate),
    )
    .add_systems(
        FixedUpdate,
        (
            // after every block change of the tick, which the broadcast forgets, but before the
            // saved maps: their water stays as it was saved
            world::flow::wake_liquids_system
                .run_if(on_world_tick)
                .in_set(FeatureSet::Flow),
            // the saved maps the mods placed, into the chunks loaded in the tick, before they
            // are sent
            crate::mods::lay_maps_system
                .run_if(on_world_tick)
                .in_set(FeatureSet::Mods),
            // What the mods asked of the network, after every call of the tick
            crate::mods::flush_system.in_set(FeatureSet::Mods),
            // the groups after the mods, whose lines over the hotbar they may cover
            super::party::party_system
                .run_if(resource_exists::<super::party::Parties>)
                .run_if(on_world_tick)
                .in_set(FeatureSet::Parties),
            // the samples of the recordings, once the players moved, and the frames of the
            // ghosts the mods play
            crate::ghosts::ghosts_system
                .run_if(on_world_tick)
                .in_set(FeatureSet::Ghosts),
            // the boxes the players were sent at, which their blows on each other are judged on
            crate::mob::rewind::record_boxes_system.in_set(FeatureSet::Combat),
            (
                // the blows of the tick after the states they changed, in the same order at
                // every tick
                (
                    world::player_states::broadcast_player_states_system,
                    crate::mob::combat::send_strikes_system.in_set(FeatureSet::Combat),
                    // the deaths after the blows that dealt them
                    world::player_states::broadcast_slain_system,
                )
                    .chain(),
                // the blocks and the cracks before the chunks of the world tick, which hold
                // them as they are
                (
                    broadcast_block_changes_system,
                    (
                        broadcast_world_state,
                        world::portals::broadcast_portals_system.in_set(FeatureSet::Portals),
                        world::ziplines::broadcast_ziplines_system.in_set(FeatureSet::Ziplines),
                        world::power::lines::broadcast_power_lines_system.in_set(FeatureSet::Power),
                        world::ether::broadcast_columns_system.in_set(FeatureSet::Ether),
                        world::movers::broadcast_movers_system,
                        world::chest_lids::broadcast_chest_lids_system,
                        world::explosion::broadcast_tnt_system.in_set(FeatureSet::Tnt),
                        crate::mob::giants::broadcast_quakes_system,
                        crate::spells::broadcast_spells_system.in_set(FeatureSet::Spells),
                    )
                        .run_if(on_world_tick),
                )
                    .chain(),
                // the projectiles' motions and landings of the other real-time ticks
                crate::world::broadcast_world::broadcast_projectiles_system,
                // the blocks of the vehicles at every real-time tick, their motions at the
                // world rate
                crate::vehicles::broadcast_vehicles_system.in_set(FeatureSet::Vehicles),
            ),
            // after every system of the tick that may send a player away
            send_transfers_system,
        )
            .chain()
            .in_set(ServerSet::Broadcast),
    )
    .add_systems(
        FixedUpdate,
        (
            super::realm::realm_system.run_if(resource_exists::<super::realm::RealmEvents>),
            super::realm_players::realm_players_system
                .run_if(resource_exists::<super::realm_players::RealmPlayers>),
            super::realm::announce_system.run_if(resource_exists::<super::realm::RealmNotices>),
            crate::shutdown::shutdown_system,
            // at every tick: a save asked as the app exits (`Exit`, a shutdown) is written
            // before it does, whatever the tick
            world::save::save_world_system,
            world::unload::unload_far_chunks_system.run_if(on_world_tick),
        )
            .chain()
            .in_set(ServerSet::Save),
    );

    app.add_systems(
        FixedPostUpdate,
        (
            update_server_time.run_if(world_runs).run_if(on_world_tick),
            advance_realtime_tick,
        )
            .chain(),
    )
    .add_systems(Update, world::locate::answer_locates_system)
    .add_systems(Update, stop_when_discarded)
    .add_systems(
        Update,
        (
            dismiss_late_clients_system,
            dismiss_revoked_players_system,
            disconnect_dismissed_system,
        )
            .chain(),
    )
    .add_systems(
        PreUpdate,
        (send_challenges_system, take_join_requests_system)
            .chain()
            .after(RenetReceive),
    );

    // The mobs and the items move before the inputs of the tick are read; which mobs are awake
    // is worked out first, then the mods tell the mobs of their kinds what to do. At the world
    // rate, but the arrows and the pearls, which fly at every real-time tick as the players they
    // hit move
    app.add_systems(
        FixedUpdate,
        (
            (
                (
                    // the rules of the tick, set by the mods and the commands of the last one
                    world::rules::apply_rules_system,
                    crate::mob::sleep::wake_system,
                    crate::mods::think_system.in_set(FeatureSet::Mods),
                    crate::mob::villager::villager_day_system.in_set(FeatureSet::Villages),
                    mob_behavior_system,
                    crate::mob::giants::giants_system,
                    crate::mob::dummy::training_dummy_system.in_set(FeatureSet::Combat),
                    crate::mob::leash::leash_system,
                    crate::mob::cinder::cinder_system,
                )
                    .chain()
                    .run_if(on_world_tick),
                (
                    crate::mob::arrow::arrow_system,
                    crate::mob::pearl::pearl_system,
                    crate::mob::fireball::fireball_system,
                )
                    .chain(),
                (
                    crate::mob::fishing::fishing_system,
                    crate::mob::spawning::hostile_spawning_system,
                    crate::mob::wildlife::wildlife_system,
                    crate::mob::guards::dungeon_guards_system,
                    crate::mob::fit_boxes_system,
                )
                    .chain()
                    .run_if(on_world_tick),
            )
                .chain(),
            dropped_items_physics_system.run_if(on_world_tick),
        )
            .before(ServerSet::Receive)
            .run_if(world_runs),
    );
}

/// The official module each gated feature set belongs to (`shared::features::ids`): off in a
/// world's `ActiveFeatures`, its systems do not run. The sets of no module, or whose moves the
/// world rules turn off (`ActiveFeatures::apply_module_gates_to_rules`), always run.
#[cfg(test)]
pub const FEATURE_MODULES: [(FeatureSet, &str); 16] = [
    (FeatureSet::Survival, ids::SURVIVAL),
    (FeatureSet::Spells, ids::MAGIC),
    (FeatureSet::Ether, ids::MAGIC),
    (FeatureSet::Boss, ids::BOSSES),
    (FeatureSet::Guardians, ids::BOSSES),
    (FeatureSet::Villages, ids::VILLAGES),
    (FeatureSet::Orders, ids::VILLAGES),
    (FeatureSet::Portals, ids::PORTALS),
    (FeatureSet::Ziplines, ids::TRAVERSAL),
    (FeatureSet::Signal, ids::ENGINEERING),
    (FeatureSet::Logistics, ids::ENGINEERING),
    (FeatureSet::Tnt, ids::ENGINEERING),
    (FeatureSet::Combat, ids::COMBAT),
    (FeatureSet::Disasters, ids::DISASTERS),
    (FeatureSet::Power, ids::ELECTRICITY),
    (FeatureSet::Rooms, ids::SPACE_LIVING),
];

/// Gives each set of `FEATURE_MODULES` the condition that its module is on, through the
/// server's modules (`crate::modules::ServerModule::build`): the features of the modules a world
/// has off do not run (`shared::ActiveFeatures`). A condition on a set skips its systems alone:
/// the systems ordered before and after them still run, in their order.
pub fn gate_features(app: &mut App) {
    crate::modules::build_official_modules(app);
}

/// Whether the world runs: always, but for a solo world loaded behind the menus and not played
/// yet (`shared::ServerPark`).
pub fn world_runs(options: Option<Res<ServerOptions>>) -> bool {
    options.is_none_or(|options| options.park.as_ref().is_none_or(ServerPark::is_claimed))
}

/// A solo world loaded behind the menus and discarded stops at once, having saved nothing: its
/// saves only run once it is played.
fn stop_when_discarded(options: Option<Res<ServerOptions>>, mut exit: MessageWriter<AppExit>) {
    let discarded = options
        .and_then(|options| options.park.clone())
        .is_some_and(|park| park.is_discarded() && !park.is_claimed());
    if discarded {
        info!("The world loaded behind the menus was not played: stopping without saving");
        exit.write(AppExit::Success);
    }
}

fn handle_connection_events_system(
    mut server_events: MessageReader<ServerEventMessage>,
    mut server: ResMut<RenetServer>,
    mut lobby: ResMut<ServerLobby>,
    mut world_map: ResMut<ServerWorldMap>,
    mut ev_save_request: MessageWriter<SaveRequestEvent>,
    mut dismissals: ResMut<Dismissals>,
) {
    for event in server_events.read() {
        match event {
            ServerEventMessage::ClientConnected { client_id } => {
                handlers::client_connected(*client_id);
            }
            ServerEventMessage::ClientDisconnected { client_id, reason } => {
                let announced = dismissals.forget(*client_id);
                handlers::client_disconnected(
                    &mut server,
                    client_id,
                    reason,
                    &mut lobby,
                    &mut world_map,
                    &mut ev_save_request,
                    announced,
                );
            }
        }
    }
}

/// The requests to join that came between two ticks, by client: they are handled by the next
/// tick, after the other messages the client sent before them.
#[derive(Resource, Default)]
pub struct JoinRequests(HashMap<ClientId, Vec<ClientToServerMessage>>);

/// Takes the requests to join of the clients not yet in the lobby as soon as they arrive, and
/// has a tick run in this turn of the loop: a joining player gets its chunks without waiting
/// for the next tick. That tick comes early once, which shifts the following ones.
fn take_join_requests_system(
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    mut requests: ResMut<JoinRequests>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    let mut asked = false;
    for client_id in server.clients_id() {
        if lobby.players.contains_key(&client_id) {
            continue;
        }
        while let Some(Ok(message)) =
            server.receive_game_message_by_channel(client_id, CTS_AUTH_CHANNEL)
        {
            requests.0.entry(client_id).or_default().push(message);
            asked = true;
        }
    }
    if asked {
        let missing = fixed.timestep().saturating_sub(fixed.overstep());
        fixed.accumulate_overstep(missing);
    }
}

/// Reads what every client sent and calls the handler of each message.
fn handle_client_messages_system(
    (mut server, mut chat_conversation, mut lobby): (
        ResMut<RenetServer>,
        ResMut<ChatConversation>,
        ResMut<ServerLobby>,
    ),
    (mut ev_app_exit, mut ev_save_request): (
        MessageWriter<AppExit>,
        MessageWriter<SaveRequestEvent>,
    ),
    config: Res<GameServerConfig>,
    mut world_map: ResMut<ServerWorldMap>,
    mut time: ResMut<ServerTime>,
    (seed, generation, locator): (Res<WorldSeed>, Option<Res<WorldGeneration>>, Res<Locator>),
    game_folder_paths: Res<GameFolderPaths>,
    mut mods: ResMut<Mods>,
    mut join_requests: ResMut<JoinRequests>,
    mut weather: ResMut<ServerWeather>,
    (mut permissions, mut dismissals, mut lookups): (
        ResMut<Permissions>,
        ResMut<Dismissals>,
        ResMut<ProfileLookups>,
    ),
    (challenges, server_key, mut queues, features): (
        Res<Challenges>,
        Res<ServerKey>,
        ResMut<InputQueues>,
        Option<Res<shared::ActiveFeatures>>,
    ),
    (mut content_files, mut agent): (
        Option<ResMut<ContentFiles>>,
        Option<ResMut<crate::agent::AgentBridge>>,
    ),
    (mut commands, loaded, mut transfers, mut rules, mut chat_rate, realm, parties): (
        Commands,
        Option<Res<LoadedGenerator>>,
        ResMut<PendingTransfers>,
        ResMut<WorldRules>,
        ResMut<ChatRate>,
        Option<Res<super::realm::RealmEvents>>,
        Option<Res<super::party::Parties>>,
    ),
) {
    shared::perf_scope!("server.net.messages");
    // the base game's, for the apps of the tests that set up no world
    let default_generation = WorldGeneration::default();
    // The worldgen mods are loaded before a join is answered, which carries their sky wells:
    // the server loads them when it starts, the apps of the tests at the first join
    let mut generator_ready = loaded.is_some_and(|loaded| loaded.0.seed() == seed.0);
    // a message of the chat from `client_id`, a player's or one the agent bridge sends as it
    macro_rules! chat_message {
        ($clients:expr, $client_id:expr, $chat_msg:expr) => {
            handlers::chat_message(
                $clients,
                $client_id,
                $chat_msg,
                &mut chat_conversation,
                &mut world_map,
                &mut time,
                &mut weather,
                &mut mods,
                (
                    *seed,
                    generation.as_deref().unwrap_or(&default_generation),
                    &locator,
                ),
                Access {
                    permissions: &mut permissions,
                    dismissals: &mut dismissals,
                    is_owner: config.is_owner($client_id),
                    auth: &config.auth,
                    lookups: &mut lookups,
                },
                content_files.as_deref_mut(),
                &mut transfers,
                &mut rules,
                (&mut chat_rate, realm.as_deref(), parties.as_deref()),
                &game_folder_paths,
                features.as_deref(),
            )
        };
    }
    for client_id in server.clients_id() {
        // The order of `receive_game_message`, with the requests to join taken early. The
        // inputs come on a channel of their own: those sent before the request to join are
        // read before it, and ignored as the rest
        let mut joins = join_requests
            .0
            .remove(&client_id)
            .unwrap_or_default()
            .into_iter();
        while let Some(Ok(message)) = server
            .receive_game_message_by_channel(client_id, CTS_STANDARD_CHANNEL)
            .or_else(|| server.receive_game_message_by_channel(client_id, CTS_INPUT_CHANNEL))
            .or_else(|| joins.next().map(Ok))
            .or_else(|| server.receive_game_message(client_id))
        {
            if !may_send(&message, client_id, &lobby, &config) {
                warn!(
                    "Ignoring {} message from unauthenticated client {}",
                    message_kind(&message),
                    client_id
                );
                continue;
            }

            // A dismissed client is still connected, for its message to reach it, and does
            // nothing more: an operator being banned could pardon itself. A solo player must
            // still be able to stop its server.
            if dismissals.contains(client_id)
                && !(config.is_owner(client_id) && matches!(message, ClientToServerMessage::Exit))
            {
                continue;
            }

            // A solo world takes its friends only while it is open to them.
            if matches!(message, ClientToServerMessage::AuthRegisterRequest(_))
                && !config.admits(client_id)
            {
                warn!("Refusing client {client_id}: this world is not open to friends");
                server.disconnect(client_id);
                break;
            }

            let clients = Clients {
                server: &mut server,
                lobby: &mut lobby,
            };
            match message {
                ClientToServerMessage::AuthRegisterRequest(auth_req) => {
                    if !generator_ready {
                        generator_of(
                            &mut commands,
                            None,
                            seed.0,
                            generation.as_deref(),
                            Some(&mut *mods),
                            &mut world_map.chunks,
                        );
                        generator_ready = true;
                    }
                    let generation_now = generation.as_deref().unwrap_or(&default_generation);
                    // An ephemeral world (the network's lobbies and games) is made again
                    // with a new seed at each start: its chunks are kept across them, those
                    // made otherwise being sent again (`world_cache_key`)
                    let kept_seed = if world_map.ephemeral { 0 } else { seed.0 };
                    let world_cache =
                        handlers::world_cache_key(&config, kept_seed, generation_now, &mods);
                    let flow = handlers::auth_register_request(
                        clients,
                        client_id,
                        auth_req,
                        &mut world_map,
                        &chat_conversation,
                        &time,
                        (*seed, generation.as_deref().unwrap_or(&default_generation)),
                        &game_folder_paths,
                        config.max_render_distance_of(client_id),
                        &mods,
                        &weather,
                        Access {
                            permissions: &mut permissions,
                            dismissals: &mut dismissals,
                            is_owner: config.is_owner(client_id),
                            auth: &config.auth,
                            lookups: &mut lookups,
                        },
                        Join {
                            auth: &config.auth,
                            nonce: challenges.get(client_id),
                            server_key: &server_key.0,
                            world_cache,
                            rules: *rules,
                            features: features.as_deref(),
                        },
                    );
                    // The client was refused: drop the rest of its messages
                    if flow.is_break() {
                        break;
                    }
                }
                ClientToServerMessage::ChatMessage(chat_msg) => {
                    if let Some(answer) = chat_message!(clients, client_id, chat_msg) {
                        handlers::answer_command(&mut server, client_id, answer);
                    }
                }
                ClientToServerMessage::Exit => {
                    handlers::exit(
                        &mut server,
                        client_id,
                        &config,
                        &mut ev_save_request,
                        &mut ev_app_exit,
                    );
                }
                ClientToServerMessage::PlayerInputs(inputs) => {
                    handlers::player_inputs(client_id, inputs, &mut queues);
                }
                ClientToServerMessage::SaveWorldRequest => {
                    handlers::save_world_request(client_id, &config, &mut ev_save_request);
                }
                ClientToServerMessage::SetRenderDistance(asked) => {
                    handlers::set_render_distance(
                        client_id,
                        asked,
                        &mut world_map,
                        config.max_render_distance_of(client_id),
                    );
                }
                ClientToServerMessage::Respawn => {
                    handlers::respawn(client_id, &mut world_map);
                }
                ClientToServerMessage::Trade { mob, offer } => {
                    world_map.trades.ask(client_id, mob, offer);
                }
                ClientToServerMessage::FirstStep(step) => {
                    if let Some(player) = world_map.players.get_mut(&client_id) {
                        player.learn(step);
                    }
                }
                ClientToServerMessage::EndTrade => {
                    world_map.trades.end(client_id);
                }
                ClientToServerMessage::WriteSign { at, lines } => {
                    crate::world::home::write_sign_lines(&mut world_map, client_id, at, lines);
                }
                ClientToServerMessage::PlaceMarker { at, name, color } => {
                    if let Some(player) = world_map.players.get_mut(&client_id) {
                        player.waypoints.mark(&name, color, at);
                    }
                }
                ClientToServerMessage::RemoveMarker(index) => {
                    if let Some(player) = world_map.players.get_mut(&client_id) {
                        player.waypoints.unmark(usize::from(index));
                    }
                }
                ClientToServerMessage::CachedChunks(held) => {
                    let kept = &mut world_map.sent_chunks.entry(client_id).or_default().kept;
                    kept.held = held.into_iter().take(MAX_CACHED_CHUNKS).collect();
                    kept.waiting_until = None;
                    debug!(
                        "Client {client_id} keeps {} chunks of the world",
                        kept.held.len()
                    );
                }
                ClientToServerMessage::ResendChunks(positions) => {
                    warn!(
                        "Client {client_id} could not read back {} chunks it keeps, sending them",
                        positions.len()
                    );
                    let sent = world_map.sent_chunks.entry(client_id).or_default();
                    for position in positions.into_iter().take(MAX_CACHED_CHUNKS) {
                        sent.chunks.remove(&position);
                        sent.kept.held.remove(&position);
                    }
                    // looked at again from the nearest
                    sent.progress = None;
                    sent.portal_progress = None;
                }
                ClientToServerMessage::Feature(msg) => {
                    handlers::feature_message(&mut commands, client_id, msg);
                }
            }
        }
    }
    // The commands of the agent, as its player typed them (`agent`): the answer is the agent's,
    // the chat of the player is not told
    if let Some(agent) = agent.as_deref_mut() {
        while let Some((ticket, player, line, pose)) = agent.next_command() {
            let waiting = world_map.world_edit.waiting_orders();
            // a thread of `/claude` runs it from where the player asked for its work
            let was = pose.and_then(|pose| crate::agent::stand_at(&mut world_map, player, pose));
            let answer = if lobby.players.contains_key(&player) {
                let clients = Clients {
                    server: &mut server,
                    lobby: &mut lobby,
                };
                chat_message!(
                    clients,
                    player,
                    shared::messages::ChatMessageRequest { content: line }
                )
            } else {
                None
            };
            if let (Some(pose), Some(was)) = (pose, was) {
                crate::agent::stand_back(&mut world_map, player, pose, was);
            }
            // the outcome of an edit it ordered is the agent's too
            let edits = world_map.world_edit.claim(player, ticket, waiting);
            agent.answer_command(ticket, answer, edits);
        }
    }
    // Those of the clients that left
    join_requests.0.clear();
    queues.0.retain(|id, _| world_map.players.contains_key(id));
}

/// Whether the server reads `message` from this client. A client that is not authenticated
/// may only ask to be.
fn may_send(
    message: &ClientToServerMessage,
    client_id: ClientId,
    lobby: &ServerLobby,
    config: &GameServerConfig,
) -> bool {
    let is_auth_request = matches!(message, ClientToServerMessage::AuthRegisterRequest(_));
    // In solo mode the local player must be able to stop its server even before the
    // authentication went through (cancelled connection); its friends cannot.
    let is_solo_exit = config.is_owner(client_id) && matches!(message, ClientToServerMessage::Exit);
    is_auth_request || is_solo_exit || lobby.players.contains_key(&client_id)
}

/// Name of the variant of `message`, to log what a client sent without dumping its payload.
fn message_kind(message: &ClientToServerMessage) -> &'static str {
    match message {
        ClientToServerMessage::AuthRegisterRequest(_) => "AuthRegisterRequest",
        ClientToServerMessage::ChatMessage(_) => "ChatMessage",
        ClientToServerMessage::Exit => "Exit",
        ClientToServerMessage::PlayerInputs(_) => "PlayerInputs",
        ClientToServerMessage::SaveWorldRequest => "SaveWorldRequest",
        ClientToServerMessage::SetRenderDistance(_) => "SetRenderDistance",
        ClientToServerMessage::Respawn => "Respawn",
        ClientToServerMessage::Trade { .. } => "Trade",
        ClientToServerMessage::EndTrade => "EndTrade",
        ClientToServerMessage::FirstStep(_) => "FirstStep",
        ClientToServerMessage::WriteSign { .. } => "WriteSign",
        ClientToServerMessage::PlaceMarker { .. } => "PlaceMarker",
        ClientToServerMessage::RemoveMarker(_) => "RemoveMarker",
        ClientToServerMessage::CachedChunks(_) => "CachedChunks",
        ClientToServerMessage::ResendChunks(_) => "ResendChunks",
        ClientToServerMessage::Feature(_) => "Feature",
    }
}

/// Counts the real-time tick that ended.
fn advance_realtime_tick(mut tick: ResMut<RealtimeTick>) {
    tick.0 += 1;
}

fn update_server_time(mut time: ResMut<ServerTime>) {
    if time.0.is_multiple_of(5 * TICKS_PER_SECOND) {
        trace!("Server time: {}", time.0);
    }
    time.0 += 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk_files::{read_chunks, CHUNKS_DIR};
    use crate::world::simulation::PlayerInputsEvent;
    use crate::world::writer::WorldWriter;
    use bevy::time::{TimePlugin, TimeUpdateStrategy};
    use shared::messages::{NetworkAction, PlayerFrameInput};
    use shared::players::{blocks::HIT_MS, Player};
    use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap, WorldSeed};
    use std::time::Duration;

    const TICK: Duration = Duration::from_millis(1000 / TICKS_PER_SECOND);

    /// A server whose world is `world_map` and whose files are in `folder`, its clock moving by
    /// `update` on each update.
    fn server_app(folder: &std::path::Path, world_map: ServerWorldMap, update: Duration) -> App {
        let mut app = App::new();
        app.add_plugins(TimePlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(update))
            .insert_resource(RenetServer::new(shared::get_shared_renet_config()))
            .insert_resource(ServerLobby::default())
            .insert_resource(GameServerConfig {
                world_name: "w".into(),
                is_solo: true,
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
                game_folder_path: folder.join("game"),
                assets_folder_path: folder.join("assets"),
            })
            .insert_resource(world_map)
            .insert_resource(WorldSeed(1))
            .insert_resource(crate::world::save::Autosave { last_save_tick: 0 })
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWeather::new(&mut rand::thread_rng()))
            .insert_resource(Mods::start(None, Default::default()))
            .insert_resource(WorldWriter::spawn(folder.into(), None).unwrap());
        setup_resources_and_events(&mut app);
        register_systems(&mut app);
        app
    }

    /// The systems after a feature's in a chain, which count their runs.
    #[derive(Resource, Default)]
    struct AfterSpells(u32);

    fn after_spells(mut runs: ResMut<AfterSpells>) {
        runs.0 += 1;
    }

    /// A world whose features are `features` (none: the apps of the tests), with a spell cast
    /// and waiting for `spells_system`, followed in its chain by `after_spells`.
    fn spells_app(features: Option<shared::ActiveFeatures>) -> App {
        let mut app = App::new();
        let mut world_map = ServerWorldMap::default();
        let from = Vec3::new(0.5, 2.6, 0.5);
        let target = Vec3::new(8.5, 2.6, 0.5);
        world_map
            .spells
            .cast
            .push(shared::players::spells::Casting {
                caster: 1,
                spell: shared::players::spells::Spell::Spark,
                grand: false,
                power: 1.0,
                from,
                aim: (target - from).normalize(),
                target,
                block: None,
                raised: None,
                stepped: None,
                ritual: None,
            });
        app.insert_resource(world_map)
            .init_resource::<AfterSpells>()
            .add_systems(
                FixedUpdate,
                (
                    crate::spells::spells_system.in_set(FeatureSet::Spells),
                    after_spells,
                )
                    .chain(),
            );
        if let Some(features) = features {
            app.insert_resource(features);
        }
        gate_features(&mut app);
        app
    }

    /// Without magic the spells do not run, and the casts wait untaken; the systems after them
    /// still run. With it, or in a server that keeps no features, they do.
    #[test]
    fn the_spells_run_only_in_a_world_with_magic_on() {
        let mut without = shared::ActiveFeatures::all_default();
        without.enabled_modules.remove(shared::features::ids::MAGIC);
        for (features, runs) in [
            (Some(without), false),
            (Some(shared::ActiveFeatures::all_default()), true),
            (None, true),
        ] {
            let mut app = spells_app(features.clone());
            app.world_mut().run_schedule(FixedUpdate);
            let waiting = app.world().resource::<ServerWorldMap>().spells.cast.len();
            assert_eq!(waiting, usize::from(!runs), "{features:?}");
            assert_eq!(app.world().resource::<AfterSpells>().0, 1, "{features:?}");
        }
    }

    /// Every set of a module is gated by one of the official modules.
    #[test]
    fn each_gated_feature_belongs_to_an_official_module() {
        for (set, module) in FEATURE_MODULES {
            assert!(
                shared::features::OFFICIAL_MODULES.contains(&module),
                "{set:?} {module}"
            );
        }
    }

    /// A player who asks to join between two ticks is accepted at once, and a tick runs in the
    /// same update to send it its chunks.
    #[test]
    fn a_player_joins_and_gets_a_tick_without_waiting_for_the_next_one() {
        let tmp = tempfile::tempdir().unwrap();
        let world_map = ServerWorldMap {
            name: "w".into(),
            ..default()
        };
        let mut app = server_app(tmp.path(), world_map, Duration::from_millis(1));
        // the first update only starts the clock
        app.update();
        let mut client = app
            .world_mut()
            .resource_mut::<RenetServer>()
            .new_local_client(7);
        client.send_message(
            CTS_AUTH_CHANNEL,
            shared::game_message_to_payload(ClientToServerMessage::AuthRegisterRequest(
                shared::messages::AuthRegisterRequest {
                    username: "p".into(),
                    render_distance: 1,
                    skin: Default::default(),
                    proof: None,
                    chunk_cache: false,
                },
            )),
        );
        app.world_mut()
            .resource_mut::<RenetServer>()
            .process_local_client(7, &mut client)
            .unwrap();

        app.update();

        assert!(app
            .world()
            .resource::<ServerLobby>()
            .players
            .contains_key(&7));
        assert_eq!(app.world().resource::<ServerTime>().0, 1);
        let chunks = &app.world().resource::<ServerWorldMap>().sent_chunks;
        assert!(chunks.get(&7).is_some_and(|sent| !sent.chunks.is_empty()));

        // the next tick comes a whole tick later
        app.update();
        assert_eq!(app.world().resource::<ServerTime>().0, 1);
        drop(app.world_mut().remove_resource::<WorldWriter>());
    }

    /// A client that connects and never asks to join is dismissed once `AuthTimeout` passed,
    /// whatever the mode: it would hold a place, or the id of a player, for ever.
    #[test]
    fn a_client_that_does_not_ask_to_join_in_time_is_dismissed() {
        let tmp = tempfile::tempdir().unwrap();
        let world_map = ServerWorldMap {
            name: "w".into(),
            ..default()
        };
        let mut app = server_app(tmp.path(), world_map, Duration::from_millis(100));
        app.insert_resource(AuthTimeout(Duration::from_millis(250)));
        app.update();
        let _client = app
            .world_mut()
            .resource_mut::<RenetServer>()
            .new_local_client(7);
        // the app of the tests has no transport to report it
        app.world_mut()
            .write_message(ServerEventMessage::ClientConnected { client_id: 7 });
        app.update();
        assert!(app.world().resource::<Challenges>().get(7).is_some());
        assert!(!app.world().resource::<Dismissals>().contains(7));

        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().resource::<Dismissals>().contains(7));
        drop(app.world_mut().remove_resource::<WorldWriter>());
    }

    /// The inputs that break a block and the exit arrive in the same frame: the block change
    /// made by the inputs is in the saved chunk.
    #[test]
    fn a_block_broken_in_the_frame_of_the_exit_is_in_the_exit_save() {
        let tmp = tempfile::tempdir().unwrap();
        let leaves = BlockData::new(BlockId::OakLeaves, BlockDirection::Front);
        let target = IVec3::ZERO;
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        chunks.fill_box(IVec3::splat(-16), IVec3::new(15, -1, 15), BlockId::Stone);
        chunks.set_block(target, leaves);
        chunks.take_changed_blocks();
        let player_position = Vec3::new(0.5, 1.0, 0.5);
        let mut world_map = ServerWorldMap {
            name: "w".into(),
            chunks,
            ..default()
        };
        world_map.players.insert(
            1,
            Player::new(1, "p".into(), player_position, Transform::default()),
        );

        // each update is a tick
        let mut app = server_app(tmp.path(), world_map, TICK);

        let camera = Transform::from_translation(player_position).looking_to(Vec3::NEG_Y, Vec3::Z);
        let hits = leaves.id.break_hits(None, 1).unwrap();
        for time_ms in 1..=u64::from(hits) {
            app.world_mut().write_message(PlayerInputsEvent {
                client_id: 1,
                input: PlayerFrameInput {
                    time_ms,
                    delta_ms: HIT_MS,
                    inputs: [NetworkAction::LeftClick].into(),
                    camera,
                    ..default()
                },
            });
        }
        app.world_mut().write_message(SaveRequestEvent::Player(1));

        // the first update only starts the clock
        app.update();
        app.update();
        drop(app.world_mut().remove_resource::<WorldWriter>());

        assert!(app
            .world()
            .resource::<ServerWorldMap>()
            .chunks
            .get_block(target)
            .is_none());
        let saved = read_chunks(&tmp.path().join(CHUNKS_DIR)).unwrap();
        let chunk = saved
            .get(&IVec3::ZERO)
            .expect("the chunk of the change was not saved");
        assert!(chunk.get(target).is_none(), "the block is back in the save");
    }

    /// The server measures how much the inputs of a sprint tire the player, as the client's
    /// prediction only moves it.
    #[test]
    fn a_sprint_simulated_by_the_server_tires_the_player() {
        let tmp = tempfile::tempdir().unwrap();
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        chunks.fill_box(IVec3::splat(-32), IVec3::new(31, -1, 31), BlockId::Stone);
        let start = Vec3::new(0.5, 0.9, 0.5);
        let mut world_map = ServerWorldMap {
            name: "w".into(),
            chunks,
            ..default()
        };
        world_map
            .players
            .insert(1, Player::new(1, "p".into(), start, Transform::default()));
        let mut app = server_app(tmp.path(), world_map, TICK);
        for time_ms in 1..=20 {
            app.world_mut().write_message(PlayerInputsEvent {
                client_id: 1,
                input: PlayerFrameInput {
                    time_ms,
                    delta_ms: 50,
                    inputs: [NetworkAction::MoveForward, NetworkAction::Sprint].into(),
                    ..default()
                },
            });
        }
        app.update();
        app.update();
        drop(app.world_mut().remove_resource::<WorldWriter>());

        let player = &app.world().resource::<ServerWorldMap>().players[&1];
        assert!(player.is_sprinting);
        let run = start.xz().distance(player.position.xz());
        assert!(run > 5.0, "ran {run} blocks");
        let expected = run * shared::players::hunger::SPRINT_EXHAUSTION;
        assert!(
            (player.exhaustion - expected).abs() < 1e-3,
            "{} not {expected}",
            player.exhaustion
        );
    }
}
