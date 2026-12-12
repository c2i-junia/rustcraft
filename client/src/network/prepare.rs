//! The solo world prepared in the menus (Video → "Preload in the background"): while a world is
//! selected on the Singleplayer screen, its server starts in the background and loads the world,
//! its mods and its generation, then waits (`shared::ServerPark`). Once it is ready, the session
//! itself is loaded behind the screen (`Backstage`): the client joins the server, whose world
//! stays frozen, receives the chunks around the player and meshes them, all under the screen,
//! which covers it as the loading card would. Play then shows that world at once: the screen
//! stays as the cover of the arrival until the world is drawn (`world::arrival`).
//!
//! Anything else (another world selected, a dialog, the screen left, the setting turned off)
//! discards the server, which stops without having written anything, and a session loaded behind
//! the screen leaves as a cancelled loading does, the screen staying as it is.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::thread::{self, JoinHandle};
use web_time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui::Selected;
use shared::{GameFolderPaths, SaveCounter, ServerPark};

use super::cleanup::join_local_server;
use super::session::{ConnectStep, ConnectWatch, SessionOrigin};
use super::setup::{solo_config, CurrentPlayerProfile, LocalServerHandle};
use crate::bench::BenchSession;
use crate::menus::solo::{SelectedWorld, SoloScreen, WorldCard};
use crate::menus::worlds::start_world;
use crate::menus::MenuState;
use crate::state::GameState;
use crate::ui::menus::connecting::setup_connecting_card;
use crate::ui::widgets::dialog::DialogRoot;
use crate::world::arrival::{ArrivalCover, ARRIVAL_COVER_Z};
use crate::world::GraphicsSettings;

/// How long a world stays selected before its server is prepared: scrolling through the cards
/// starts none.
const SETTLE: Duration = Duration::from_millis(300);

/// The server prepared for a solo world, waiting for Play. Dropped without being claimed, it is
/// discarded.
#[derive(Resource)]
pub struct PreparedWorld {
    pub name: String,
    /// The player it was prepared for: the name of the profile.
    pub player: Option<String>,
    pub handle: Option<JoinHandle<Result<(), String>>>,
    pub addr: SocketAddr,
    pub saves: SaveCounter,
    pub solo_host: Option<shared::SoloHost>,
    pub park: ServerPark,
}

impl Drop for PreparedWorld {
    fn drop(&mut self) {
        if self.handle.is_some() {
            self.park.discard();
        }
    }
}

/// The session of a world loaded behind the Singleplayer screen, from the frame it starts until
/// it is played or the menus are back. The session runs in `GameState::PreGameLoading`, without
/// its card, and stays there until Play.
#[derive(Resource)]
pub struct Backstage {
    pub name: String,
    player: Option<String>,
    /// The server's: staged, then claimed by Play or discarded.
    pub park: ServerPark,
    /// The session is being left: the menus are back next frame.
    leaving: bool,
}

/// A world whose session behind the screen ended on an error: it is not loaded behind the screen
/// again while it stays selected, and Play shows the error as it would without preloading.
#[derive(Resource)]
struct NotPreloaded(String);

/// A world played while the session behind the screen of another one was being left: it starts
/// once the menus are back.
#[derive(Resource)]
struct PlayWhenBack(String);

/// The servers discarded that have not stopped yet: none is prepared beside them.
#[derive(Resource, Default)]
pub(crate) struct DiscardedServers(pub(crate) Vec<JoinHandle<Result<(), String>>>);

/// The world selected, and since when: it is prepared once it stayed selected `SETTLE`.
#[derive(Resource)]
struct Settling {
    name: String,
    since: Instant,
}

pub fn prepare_plugin(app: &mut App) {
    app.init_resource::<DiscardedServers>().add_systems(
        Update,
        (
            prepare_the_selected_world.run_if(in_state(GameState::Menu)),
            stage_or_leave.run_if(in_state(GameState::Menu).or_else(resource_exists::<Backstage>)),
            play_when_back.run_if(in_state(GameState::Menu)),
        )
            .chain(),
    );
}

/// What the player chose on the Singleplayer screen.
#[derive(SystemParam)]
struct Choice<'w, 's> {
    menu: Res<'w, State<MenuState>>,
    graphics: Res<'w, GraphicsSettings>,
    cards: Query<'w, 's, &'static WorldCard, With<Selected>>,
    dialogs: Query<'w, 's, (), With<DialogRoot>>,
    bench: Option<Res<'w, BenchSession>>,
    profile: Option<Res<'w, CurrentPlayerProfile>>,
    not_preloaded: Option<Res<'w, NotPreloaded>>,
}

impl Choice<'_, '_> {
    /// The world selected on the Singleplayer screen, while nothing else asks for the player's
    /// attention.
    fn selected(&self) -> Option<String> {
        if *self.menu.get() != MenuState::Solo
            || !self.graphics.preload
            || !self.dialogs.is_empty()
            || self.bench.is_some()
        {
            return None;
        }
        Some(self.cards.single().ok()?.0.name.clone())
    }

    /// The world to preload: the one selected, unless its session behind the screen failed.
    fn world(&self) -> Option<String> {
        self.selected()
            .filter(|name| self.not_preloaded.as_ref().is_none_or(|not| &not.0 != name))
    }

    /// The player the world is preloaded for: the name of the profile.
    fn player(&self) -> Option<String> {
        self.profile.as_ref().map(|profile| profile.name.clone())
    }
}

/// Prepares the server of the world selected once it settled, while no other server of a world
/// runs, and discards it once another is wanted, or none.
fn prepare_the_selected_world(
    choice: Choice,
    local_server: Option<Res<LocalServerHandle>>,
    paths: Res<GameFolderPaths>,
    prepared: Option<ResMut<PreparedWorld>>,
    settling: Option<Res<Settling>>,
    mut discarded: ResMut<DiscardedServers>,
    mut commands: Commands,
) {
    // the discarded servers that stopped are joined
    let (stopped, running): (Vec<_>, Vec<_>) =
        discarded.0.drain(..).partition(JoinHandle::is_finished);
    discarded.0 = running;
    stopped.into_iter().for_each(join_local_server);

    let running = local_server
        .and_then(|server| server.0.as_ref().map(JoinHandle::is_finished))
        .is_some_and(|finished| !finished);
    let wanted = choice.world().filter(|_| !running);
    let player = choice.player();
    // a world whose session failed behind the screen is tried again once selected again
    if let Some(not) = &choice.not_preloaded {
        if choice.selected().as_ref() != Some(&not.0) {
            commands.remove_resource::<NotPreloaded>();
        }
    }

    if let Some(mut prepared) = prepared {
        if wanted.as_ref() == Some(&prepared.name) && prepared.player == player {
            return;
        }
        info!("Discarding the world {} prepared", prepared.name);
        prepared.park.discard();
        if let Some(handle) = prepared.handle.take() {
            discarded.0.push(handle);
        }
        commands.remove_resource::<PreparedWorld>();
        return;
    }

    let Some(name) = wanted else {
        commands.remove_resource::<Settling>();
        return;
    };
    match settling {
        Some(settling) if settling.name == name => {
            if settling.since.elapsed() < SETTLE || !discarded.0.is_empty() {
                return;
            }
        }
        _ => {
            commands.insert_resource(Settling {
                name,
                since: Instant::now(),
            });
            return;
        }
    }
    commands.remove_resource::<Settling>();
    match prepare(name, player, &paths) {
        Ok(prepared) => commands.insert_resource(prepared),
        Err(err) => warn!("Could not prepare the selected world: {err}"),
    }
}

/// Starts the server of the world `name` for `player`, parked.
fn prepare(
    name: String,
    player: Option<String>,
    paths: &GameFolderPaths,
) -> std::io::Result<PreparedWorld> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let addr = socket.local_addr()?;
    info!("Preparing the world {name} in the background");
    super::solo_player::adopt_older_player(paths, &name);
    let saves = SaveCounter::default();
    // the player of a world is the solo player (`CurrentPlayerProfile::id_in`)
    let solo_host = player
        .as_deref()
        .map(|_| shared::SoloHost::new(super::solo_player::solo_player_id()));
    let park = ServerPark::default();
    let config = solo_config(name.clone(), solo_host.clone(), saves.clone(), paths);
    let (paths, server_park) = (paths.clone(), park.clone());
    let handle = thread::spawn(move || {
        let result = crate::local_server::run_parked(socket, config, paths, server_park);
        if let Err(err) = &result {
            error!("The prepared local server did not start: {err}");
        }
        result
    });
    Ok(PreparedWorld {
        name,
        player,
        handle: Some(handle),
        addr,
        saves,
        solo_host,
        park,
    })
}

/// Loads the session of the prepared world behind the screen once its server is ready, and
/// leaves it, as a cancelled loading, once the world is no longer wanted.
fn stage_or_leave(
    choice: Choice,
    state: Res<State<GameState>>,
    mut game: ResMut<NextState<GameState>>,
    prepared: Option<Res<PreparedWorld>>,
    backstage: Option<ResMut<Backstage>>,
    mut selected: ResMut<SelectedWorld>,
    mut commands: Commands,
) {
    // whichever change of the session comes first in the frame wins
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    let wanted = choice.world();
    let player = choice.player();
    if let Some(mut backstage) = backstage {
        if backstage.leaving
            || (wanted.as_ref() == Some(&backstage.name) && backstage.player == player)
        {
            return;
        }
        info!(
            "Leaving the world {} loaded behind the menus",
            backstage.name
        );
        backstage.park.discard();
        backstage.leaving = true;
        game.set(GameState::Menu);
        return;
    }
    if *state.get() != GameState::Menu {
        return;
    }
    let Some(prepared) = prepared.filter(|prepared| {
        prepared.park.is_ready()
            && wanted.as_ref() == Some(&prepared.name)
            && prepared.player == player
            && prepared
                .handle
                .as_ref()
                .is_some_and(|handle| !handle.is_finished())
    }) else {
        return;
    };
    info!("Loading the world {} behind the menus", prepared.name);
    prepared.park.stage();
    commands.insert_resource(Backstage {
        name: prepared.name.clone(),
        player,
        park: prepared.park.clone(),
        leaving: false,
    });
    selected.name = Some(prepared.name.clone());
    commands.insert_resource(SessionOrigin::World {
        name: prepared.name.clone(),
    });
    game.set(GameState::PreGameLoading);
}

/// The menus are back after a session behind the screen (`menu_setup`): the screen stays as it
/// is, and a session that ended on an error rather than being left is not tried again while its
/// world stays selected. Returns whether there was one.
pub fn back_from_backstage(backstage: Option<&Backstage>, commands: &mut Commands) -> bool {
    let Some(backstage) = backstage else {
        return false;
    };
    if !backstage.leaving {
        warn!(
            "The session of the world {} loaded behind the menus ended",
            backstage.name
        );
        commands.insert_resource(NotPreloaded(backstage.name.clone()));
    }
    commands.remove_resource::<Backstage>();
    // a session that failed behind the screen shows no error card: Play shows it
    commands.remove_resource::<super::session::SessionEnd>();
    true
}

/// Plays the world `name` chosen on the Singleplayer screen: shows its session when it was loaded
/// behind the screen, else starts it as usual. Does nothing once the menus are being left.
pub fn play_world(
    name: &str,
    backstage: Option<&Backstage>,
    state: &GameState,
    selected: &mut SelectedWorld,
    commands: &mut Commands,
    game: &mut NextState<GameState>,
    menu: &mut NextState<MenuState>,
) {
    match backstage {
        Some(backstage) if backstage.leaving => {
            commands.insert_resource(PlayWhenBack(name.to_string()));
        }
        Some(backstage) if backstage.name == name => {
            commands.run_system_cached(show_the_backstage);
        }
        Some(backstage) => {
            // a world selected and played in one frame: the other one leaves first
            backstage.park.discard();
            commands.insert_resource(PlayWhenBack(name.to_string()));
        }
        None if *state == GameState::Menu => start_world(name, selected, commands, game, menu),
        None => {}
    }
}

/// Starts the world played while a session behind the screen was being left.
fn play_when_back(
    play: Option<Res<PlayWhenBack>>,
    backstage: Option<Res<Backstage>>,
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Some(play) = play.filter(|_| backstage.is_none()) else {
        return;
    };
    commands.remove_resource::<PlayWhenBack>();
    start_world(&play.0, &mut selected, &mut commands, &mut game, &mut menu);
}

/// Plays the session loaded behind the screen: the server runs its world, and the screen, frozen,
/// covers the arrival until the world is drawn (`world::arrival`); a session still connecting
/// shows its loading card instead.
fn show_the_backstage(
    backstage: Option<Res<Backstage>>,
    watch: Option<Res<ConnectWatch>>,
    screens: Query<Entity, With<SoloScreen>>,
    mut focus: ResMut<InputFocus>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Some(backstage) = backstage.filter(|backstage| !backstage.leaving) else {
        return;
    };
    info!(
        "Playing the world {} loaded behind the menus",
        backstage.name
    );
    backstage.park.claim();
    commands.insert_resource(crate::world::arrival::EntryClock(Instant::now()));
    commands.remove_resource::<Backstage>();
    focus.clear();
    menu.set(MenuState::Disabled);
    if watch.is_some_and(|watch| watch.step == ConnectStep::Spawning) {
        for screen in &screens {
            commands
                .entity(screen)
                .remove::<DespawnOnExit<MenuState>>()
                .insert((
                    ArrivalCover,
                    GlobalZIndex(ARRIVAL_COVER_Z),
                    DespawnOnExit(GameState::Game),
                ))
                // nothing on the screen takes a click any more
                .with_child((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: percent(100),
                        ..default()
                    },
                    ZIndex(i32::MAX),
                ));
        }
    } else {
        commands.run_system_cached(setup_connecting_card);
    }
}
