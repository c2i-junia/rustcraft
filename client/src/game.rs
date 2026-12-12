use bevy::prelude::*;
use shared::world::ChunkMap;
use shared::TICKS_PER_SECOND;

use crate::camera::camera_plugin;
use crate::dropped_items::dropped_items_plugin;
use crate::input::input_plugin;
use crate::mob::mob_plugin;
use crate::network::chunk_cache::save_session_cache;
use crate::network::hosted::{wait_for_hosted_world, HostedStart};
use crate::network::prepare::Backstage;
use crate::network::session::{
    player_name_accepted, refuse_an_invalid_name, track_connection, ConnectStep, ConnectWatch,
};
use crate::network::{
    init_server_connection, launch_local_server_system, network_plugin,
    terminate_server_connection, DecodingChunkMessages, LastWorldClosing, TargetServer,
    TargetServerState,
};
use crate::player::player_plugin;
use crate::portal::portal_plugin;
use crate::scenery::scenery_plugin;
use crate::state::{GameSet, GameState, PreLoadingCompletion};
use crate::ui::hud::hud_plugin;
use crate::ui::menus::connecting::setup_connecting_card;
use crate::world::arrival::{ArrivalArea, ARRIVAL_WAIT};
use crate::world::weather::ClientWeather;
use crate::world::{setup_materials, world_plugin, ClientWorldMap};

/// Assembles the domain plugins, and holds what spans several of them: the session lifecycle
/// (entering and leaving the game).
pub fn game_plugin(app: &mut App) {
    app.add_plugins(crate::features::client_features_plugin);
    app.add_plugins((
        camera_plugin,
        dropped_items_plugin,
        hud_plugin,
        input_plugin,
        crate::lifecycle::lifecycle_plugin,
        mob_plugin,
        network_plugin,
        player_plugin,
        portal_plugin,
        scenery_plugin,
        crate::spells::spells_plugin,
        crate::photo::photo_plugin,
        crate::vehicles::vehicles_plugin,
        world_plugin,
        crate::world_edit::world_edit_plugin,
    ))
    .add_plugins(crate::replay::replay_plugin)
    // The order of one in-game frame. `GameSet::Meshing` is in `PostUpdate`.
    .configure_sets(
        Update,
        (
            GameSet::UiMode,
            GameSet::Input,
            GameSet::Simulation,
            GameSet::Reconciliation,
            GameSet::Camera,
        )
            .chain(),
    )
    .insert_resource(PreLoadingCompletion {
        textures_loaded: false,
    })
    .insert_resource(Time::<Fixed>::from_hz(TICKS_PER_SECOND as f64))
    .add_systems(
        OnEnter(GameState::PreGameLoading),
        (
            // a name no server accepts ends the session before anything starts
            refuse_an_invalid_name,
            launch_local_server_system.run_if(player_name_accepted),
            init_server_connection.run_if(player_name_accepted),
            setup_materials,
            // a session loaded behind the menus has the Singleplayer screen over it
            setup_connecting_card.run_if(not(resource_exists::<Backstage>)),
        )
            .chain(),
    )
    // a world waiting for the last one to close is launched, then connected to, once it closed
    .add_systems(
        Update,
        (launch_local_server_system, init_server_connection)
            .chain()
            .before(track_connection)
            .run_if(in_state(GameState::PreGameLoading))
            .run_if(resource_exists::<LastWorldClosing>),
    )
    // a hosted world is connected to once the hub started it and it answers
    .add_systems(
        Update,
        (wait_for_hosted_world, init_server_connection)
            .chain()
            .before(track_connection)
            .run_if(in_state(GameState::PreGameLoading))
            .run_if(resource_exists::<HostedStart>),
    )
    .add_systems(
        OnExit(GameState::PreGameLoading),
        |mut commands: Commands| {
            commands.remove_resource::<LastWorldClosing>();
            commands.remove_resource::<HostedStart>();
        },
    )
    .add_systems(
        Update,
        // the game is entered from a step tracked in an earlier frame, which a cancel can still
        // end
        // a session loaded behind the menus stays loading until it is played
        check_pre_loading_complete
            .before(track_connection)
            .run_if(in_state(GameState::PreGameLoading))
            .run_if(not(resource_exists::<Backstage>)),
    );
    add_session_exits(app);
}

/// The ways out of a session: leaving the game, and cancelling the loading screen, which never
/// enters it. Both forget the world received and end the connection.
pub(crate) fn add_session_exits(app: &mut App) {
    app.add_systems(
        OnExit(GameState::Game),
        (
            save_session_cache,
            clear_resources,
            terminate_server_connection,
        )
            .chain(),
    )
    .add_systems(
        OnTransition {
            exited: GameState::PreGameLoading,
            entered: GameState::Menu,
        },
        (
            save_session_cache,
            clear_resources,
            terminate_server_connection,
        )
            .chain(),
    );
}

fn clear_resources(
    mut world_map: ResMut<ClientWorldMap>,
    mut decoding: ResMut<DecodingChunkMessages>,
    mut weather: ResMut<ClientWeather>,
    mut commands: Commands,
) {
    // The meshes made under the loading card, when it is cancelled: those of the game go with it
    // (`DespawnOnExit`)
    let solid = world_map
        .render
        .values()
        .flat_map(|render| render.solid_entities());
    let liquid = world_map
        .liquids
        .values()
        .filter_map(|liquid| liquid.entity);
    for entity in solid.chain(liquid).collect::<Vec<_>>() {
        commands.entity(entity).try_despawn();
    }
    world_map.blocks = ChunkMap::default();
    world_map.render = Default::default();
    world_map.liquids = Default::default();
    world_map.stale_liquids.clear();
    decoding.clear();
    *weather = ClientWeather::default();
    // the next world tells its own
    commands.remove_resource::<shared::ActiveFeatures>();
    commands.remove_resource::<shared::world::WorldRules>();
}

/// Enters the game once the textures are loaded, the player spawned, the chunks around it
/// received and the terrain around it shown (`arrival`), or shown or not `ARRIVAL_WAIT` after
/// the chunks were in; unless the session ended in this frame (a cancel): the first end of a
/// session wins.
fn check_pre_loading_complete(
    loading: Res<PreLoadingCompletion>,
    mut game_state: ResMut<NextState<GameState>>,
    target_server: Res<TargetServer>,
    watch: Option<Res<ConnectWatch>>,
    area: ArrivalArea,
) {
    if !matches!(*game_state, NextState::Unchanged) {
        return;
    }
    let Some(watch) = watch.filter(|watch| watch.step == ConnectStep::Spawning) else {
        return;
    };
    if !loading.textures_loaded || target_server.state != TargetServerState::FullyReady {
        return;
    }
    let waited = watch.step_age();
    let shown = area.shown();
    if shown || waited >= ARRIVAL_WAIT {
        info!(
            "Entering the game {} ms after the chunks around the player came{}",
            waited.as_millis(),
            if shown { "" } else { ", the terrain not shown" }
        );
        game_state.set(GameState::Game);
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use shared::world::{Chunk, WeatherKind};

    use super::*;
    use crate::network::buffered_client::PlayerTickInputsBuffer;
    use crate::network::session::{end_session, SessionEnd, SessionOrigin};
    use crate::network::UnacknowledgedInputs;
    use crate::player::CurrentPlayerMarker;
    use crate::world::arrival::tests::show_area;
    use crate::world::arrival::ARRIVAL_RADIUS;
    use crate::world::RenderDistance;

    #[test]
    fn a_cancel_in_the_frame_loading_completes_keeps_the_game_out() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<GameState>()
            .insert_resource(PreLoadingCompletion {
                textures_loaded: true,
            })
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::FullyReady,
                connect_token: None,
            })
            .insert_resource(ConnectWatch::at(ConnectStep::Spawning))
            .insert_resource(RenderDistance { distance: 8 })
            .init_resource::<ClientWorldMap>()
            .add_systems(
                Update,
                (
                    |mut commands: Commands, mut game: ResMut<NextState<GameState>>| {
                        let origin = SessionOrigin::World {
                            name: "Survie".into(),
                        };
                        end_session(&mut commands, &mut game, &origin, None);
                    },
                    check_pre_loading_complete,
                )
                    .chain(),
            );
        // Everything ready: the terrain around the player shown
        app.world_mut()
            .spawn((CurrentPlayerMarker {}, Transform::default()));
        let mut map = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut map, IVec3::ZERO, ARRIVAL_RADIUS);
        app.update();
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Menu)
        ));
        assert!(app.world().contains_resource::<SessionEnd>());
    }

    #[test]
    fn the_game_is_entered_once_the_terrain_around_the_player_is_shown() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_state(GameState::PreGameLoading)
            .insert_resource(PreLoadingCompletion {
                textures_loaded: true,
            })
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::FullyReady,
                connect_token: None,
            })
            .insert_resource(ConnectWatch::at(ConnectStep::Spawning))
            .insert_resource(RenderDistance { distance: 8 })
            .init_resource::<ClientWorldMap>()
            .add_systems(Update, check_pre_loading_complete);
        app.world_mut()
            .spawn((CurrentPlayerMarker {}, Transform::from_xyz(8.0, 8.0, 8.0)));
        // The chunks are in, their meshes not yet
        let mut map = app.world_mut().resource_mut::<ClientWorldMap>();
        show_area(&mut map, IVec3::ZERO, ARRIVAL_RADIUS);
        let near = map.render.keys().next().copied().unwrap();
        map.render.get_mut(&near).unwrap().meshed = false;
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>(),
            GameState::PreGameLoading
        );

        let mut map = app.world_mut().resource_mut::<ClientWorldMap>();
        map.render.get_mut(&near).unwrap().meshed = true;
        app.update();
        app.update();
        assert_eq!(*app.world().resource::<State<GameState>>(), GameState::Game);
    }

    #[test]
    fn cancelling_the_loading_screen_forgets_the_chunks_and_the_weather_it_received() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::PreGameLoading)
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::FullyReady,
                connect_token: None,
            })
            .init_resource::<UnacknowledgedInputs>()
            .init_resource::<PlayerTickInputsBuffer>()
            .init_resource::<ClientWorldMap>()
            .init_resource::<DecodingChunkMessages>()
            .insert_resource(ClientWeather::settled(WeatherKind::Thunder));
        add_session_exits(&mut app);
        let mut map = app.world_mut().resource_mut::<ClientWorldMap>();
        map.blocks.insert_chunk(IVec3::ZERO, Chunk::new());
        map.chunk_arrived(IVec3::ZERO);
        app.update();

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();

        let map = app.world().resource::<ClientWorldMap>();
        assert_eq!(map.blocks.chunk_positions().count(), 0);
        assert!(map.render.is_empty());
        assert_eq!(
            *app.world().resource::<ClientWeather>(),
            ClientWeather::default()
        );
    }
}
