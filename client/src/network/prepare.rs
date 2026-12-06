//! The solo world prepared in the menus (Video → "Preload in the background"): while a world is
//! selected on the Singleplayer screen, its server starts in the background and loads the world,
//! its mods and its generation, then waits (`shared::ServerPark`). Play claims it
//! (`launch_local_server_system`), so the session skips that part of the loading; anything else
//! (another world selected, a dialog, the screen left, the setting turned off) discards it, and
//! it stops without having written anything.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::ui::Selected;
use shared::{GameFolderPaths, SaveCounter, ServerPark};

use super::cleanup::join_local_server;
use super::setup::{hash_string_to_u64, solo_config, CurrentPlayerProfile, LocalServerHandle};
use crate::bench::BenchSession;
use crate::menus::solo::WorldCard;
use crate::menus::MenuState;
use crate::state::GameState;
use crate::ui::widgets::dialog::DialogRoot;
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
        prepare_the_selected_world.run_if(in_state(GameState::Menu)),
    );
}

/// The world to prepare: the one selected on the Singleplayer screen, while nothing else asks
/// for the player's attention and no other server of a world runs.
#[allow(clippy::too_many_arguments)]
fn wanted_world(
    menu: &MenuState,
    graphics: &GraphicsSettings,
    cards: &Query<&WorldCard, With<Selected>>,
    dialogs: &Query<(), With<DialogRoot>>,
    bench: Option<&BenchSession>,
    local_server: Option<&LocalServerHandle>,
) -> Option<String> {
    let running = local_server
        .and_then(|server| server.0.as_ref())
        .is_some_and(|handle| !handle.is_finished());
    if *menu != MenuState::Solo
        || !graphics.preload
        || !dialogs.is_empty()
        || bench.is_some()
        || running
    {
        return None;
    }
    cards.single().ok().map(|card| card.0.name.clone())
}

/// Prepares the server of the world selected once it settled, and discards it once another is
/// wanted, or none.
#[allow(clippy::too_many_arguments)]
fn prepare_the_selected_world(
    menu: Res<State<MenuState>>,
    graphics: Res<GraphicsSettings>,
    cards: Query<&WorldCard, With<Selected>>,
    dialogs: Query<(), With<DialogRoot>>,
    bench: Option<Res<BenchSession>>,
    local_server: Option<Res<LocalServerHandle>>,
    profile: Option<Res<CurrentPlayerProfile>>,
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

    let wanted = wanted_world(
        menu.get(),
        &graphics,
        &cards,
        &dialogs,
        bench.as_deref(),
        local_server.as_deref(),
    );
    let player = profile.as_ref().map(|profile| profile.name.clone());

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
    let saves = SaveCounter::default();
    // the player of a world is known by the hash of its name (`CurrentPlayerProfile::id_in`)
    let solo_host = player
        .as_deref()
        .map(|player| shared::SoloHost::new(hash_string_to_u64(player)));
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
