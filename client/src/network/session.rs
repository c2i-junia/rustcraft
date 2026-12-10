//! A session, from the Solo or Multiplayer screen to the game and back: where it was started
//! from, the step it is at, and why it ended, as plain functions the systems call.

use std::net::SocketAddr;
use web_time::{Duration, Instant};

use bevy::prelude::*;
use bevy_renet::netcode::NetcodeDisconnectReason;
use bevy_renet::RenetClient;
use shared::messages::{sanitize_username, ServerToClientMessage};
use shared::world::{world_position_to_chunk_position, ChunkMap};
use shared::SPAWN_CHUNK_RADIUS;
use shared::STC_AUTH_CHANNEL;

use super::extensions::SendGameMessageExtension;
use super::gateway::GatewayRefusal;
use super::hosted::HostedStart;
use super::leave::Leaving;
use super::status::{InFlight, ServerStatus, StatusProbe};
use super::transport::{ClientTransport, TransportEnd};
use super::{
    authenticated, establish_authenticated_connection_to_server, open_connection,
    CurrentPlayerProfile, LastWorldClosing, LocalServerHandle, TargetServer, TargetServerState,
};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::world::ClientWorldMap;
use uuid::Uuid;

/// Where the session being opened or played was started from.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub enum SessionOrigin {
    World {
        name: String,
    },
    /// `ip` as typed in the server list; `address` what the join resolved it to. A hosted
    /// world (`realm`) is a server whose `ip` and `address` are known once the hub started it:
    /// until then `ip` is empty and `address` unspecified. A server of the official network
    /// (`network`) is one too, whose `ip` is that of the server the session is on now: the
    /// lobby, or the one it was transferred to.
    Server {
        name: String,
        ip: String,
        address: SocketAddr,
        realm: Option<Uuid>,
        network: Option<NetworkSession>,
    },
}

/// A session of the official network (Decision 3): the only one that follows a
/// `ServerToClientMessage::Transfer`, and only to `host`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkSession {
    /// The host the hub announced, as `normalize_address` writes it: a transfer goes to a port
    /// of this host only.
    pub host: String,
    /// The lobby, `host:port`, the session was opened on: a transfer that fails comes back to
    /// it once.
    pub lobby: String,
    /// How the session reached the server it is on.
    pub hop: Hop,
}

/// How a session of the official network reached the server it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hop {
    /// The session was opened on the lobby.
    Opened,
    /// A server sent the player there: a failure goes back to the lobby once.
    Transferred,
    /// A failure after a transfer brought the player back to the lobby: another one ends the
    /// session with its error.
    BackToLobby,
}

impl SessionOrigin {
    /// The name of the world or of the server, as its list shows it.
    pub fn name(&self) -> &str {
        match self {
            SessionOrigin::World { name } | SessionOrigin::Server { name, .. } => name,
        }
    }

    /// Whether the session opens a world of this computer rather than joins a server.
    pub fn is_world(&self) -> bool {
        matches!(self, SessionOrigin::World { .. })
    }

    /// The hosted world the session joins, if it is one.
    pub fn realm(&self) -> Option<Uuid> {
        match self {
            SessionOrigin::Server { realm, .. } => *realm,
            SessionOrigin::World { .. } => None,
        }
    }

    /// The session of the official network this is, if it is one.
    pub fn network(&self) -> Option<&NetworkSession> {
        match self {
            SessionOrigin::Server { network, .. } => network.as_ref(),
            SessionOrigin::World { .. } => None,
        }
    }
}

/// How a session ended other than by the pause menu; read by the menus when they open.
/// `error: None` is a cancel.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct SessionEnd {
    pub origin: SessionOrigin,
    pub error: Option<ConnectError>,
}

/// The step a session is at, from its start to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectStep {
    /// The local server of the last world, told to stop, still saves: the world waits for it.
    ClosingLastWorld,
    /// The local server of a world loads it, then accepts the client.
    StartingWorld,
    /// The hub starts a hosted world, until its status port answers (`HostedStart`).
    StartingHostedWorld,
    /// The client connects to a server and authenticates.
    Connecting,
    /// `received` of the `total` chunks around the spawn are in.
    LoadingChunks { received: u32, total: u32 },
    /// The textures load and the local player spawns.
    Spawning,
}

/// Why a session failed, as the error card tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// The server never answered.
    NoAnswer,
    /// The server answers the status of another protocol.
    Incompatible,
    /// The server answered the join with a message this game cannot read: it announces the same
    /// protocol but runs another build of the game (`UnreadableAnswer`).
    Unreadable,
    /// The server has no room for another player.
    Full,
    /// The server dropped the connection before the authentication: its `name` may be in use.
    /// `name` is the player's name as sent, once `sanitize_username` accepted it.
    Refused { name: String },
    /// The player's `name` is not one a server accepts. `name` is the player's name as given,
    /// which `sanitize_username` refuses.
    InvalidName { name: String },
    /// The connection dropped after the authentication, before the game.
    LostWhileLoading,
    /// The local server could not load the world, for this reason.
    WorldFailed(String),
    /// The local server of the last session still runs.
    WorldBusy,
    /// No socket could be opened, for this reason.
    NoConnection(String),
    /// The server disconnected the player in game.
    ServerStopped,
    /// The connection dropped in game.
    ConnectionLost,
    /// The server dismissed the player, for this reason: kicked or banned by an operator, or
    /// refused when it asked to join (banned, not on the whitelist).
    Dismissed(String),
    /// A hosted world did not start, for this reason: the hub refused or could not be reached,
    /// or the world did not answer in time.
    HostedWorldFailed(String),
    /// The hub no longer knows the session of the account a hosted world was joined with: the
    /// account is logged out.
    HubSessionEnded,
    /// The hub did not say where the lobby of the official network is, or the lobby did not
    /// answer in time.
    NetworkFailed(NetworkFailure),
    /// In a browser page, the hub's gateway would not carry the connection.
    Gateway(GatewayRefusal),
}

/// Why the official network could not be joined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkFailure {
    /// The hub runs as many servers as it can (`no_free_slot`).
    NoFreeSlot,
    /// The hub is updating itself (`updating`).
    Updating,
    /// The hub at this host cannot be reached.
    Unreachable(String),
    /// No lobby answered in time.
    NotStarted,
    /// The hub refused, with its message.
    Refused(String),
}

/// The reason the server gave for dismissing the player, received before the authentication
/// (`establish_authenticated_connection_to_server`): `end_dismissed_session` ends the session
/// with it.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct Dismissal(pub String);

/// A message of the server on the authentication channel could not be read
/// (`establish_authenticated_connection_to_server`): the server runs another build of the game
/// under the same `PROTOCOL_ID`. `watch_connection` ends the session with
/// `ConnectError::Unreadable` at once, rather than waiting for it to time out as a silent server.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnreadableAnswer;

/// The longest reason of a dismissal the error card shows, in characters: the text comes from
/// the server.
pub const MAX_DISMISSAL_REASON: usize = 300;

/// The session being opened: its step and when it last changed. Exists in `PreGameLoading` only.
#[derive(Resource)]
pub struct ConnectWatch {
    pub step: ConnectStep,
    since: Instant,
    /// The status asked once a server gave no answer: whether it runs another version.
    verdict: Option<InFlight<ServerStatus>>,
}

/// How long a session may stay at `Connecting` or `LoadingChunks` without a new step.
#[derive(Resource)]
pub struct ConnectTimeout(pub Duration);

impl Default for ConnectTimeout {
    fn default() -> Self {
        Self(CONNECT_TIMEOUT)
    }
}

impl ConnectWatch {
    /// How long the session has been at its step.
    pub fn step_age(&self) -> Duration {
        self.since.elapsed()
    }
}

#[cfg(test)]
impl ConnectWatch {
    /// A watch at `step` since now.
    pub(crate) fn at(step: ConnectStep) -> Self {
        Self {
            step,
            since: Instant::now(),
            verdict: None,
        }
    }
}

/// Watches the session being opened and tells its step, then the session in the game.
pub fn session_plugin(app: &mut App) {
    app.init_resource::<ConnectTimeout>()
        .add_systems(OnEnter(GameState::PreGameLoading), start_watching)
        .add_systems(OnExit(GameState::PreGameLoading), stop_watching)
        .add_systems(
            Update,
            // before the connection the server closes a moment later is seen dropped
            end_dismissed_session
                .after(establish_authenticated_connection_to_server)
                .before(watch_connection)
                .before(watch_session)
                .run_if(in_state(GameState::PreGameLoading).or_else(in_state(GameState::Game))),
        )
        // a session in the game has not ended: no menu may read an end left from before
        .add_systems(OnEnter(GameState::Game), |mut commands: Commands| {
            commands.remove_resource::<SessionEnd>();
        })
        .add_systems(
            Update,
            // the frame the server accepts the player shows `Loading chunks`, even when every
            // chunk comes in the next one
            (
                track_connection.after(establish_authenticated_connection_to_server),
                watch_connection.after(track_connection),
            )
                .run_if(in_state(GameState::PreGameLoading)),
        )
        .add_systems(Update, watch_session.run_if(in_state(GameState::Game)));
}

/// Ends the session as `error` (`None`: cancelled) unless it already ended this frame: inserts
/// `SessionEnd` and sets `GameState::Menu`. Returns whether it did. Never called while the game
/// is being left (`Leaving`): its callers in the game, `watch_session` and the pause menu's
/// buttons, stand down then.
pub fn end_session(
    commands: &mut Commands,
    game: &mut NextState<GameState>,
    origin: &SessionOrigin,
    error: Option<ConnectError>,
) -> bool {
    // whichever end comes first in the frame wins, in whatever order the systems run
    if !matches!(game, NextState::Unchanged) {
        return false;
    }
    commands.insert_resource(SessionEnd {
        origin: origin.clone(),
        error,
    });
    game.set(GameState::Menu);
    true
}

/// Starts watching the session at its first step.
fn start_watching(
    origin: Option<Res<SessionOrigin>>,
    hosted: Option<Res<HostedStart>>,
    mut commands: Commands,
) {
    // the dismissal of an earlier session is not this one's
    commands.remove_resource::<Dismissal>();
    commands.remove_resource::<UnreadableAnswer>();
    let Some(origin) = origin else {
        return;
    };
    let step = if hosted.is_some() {
        ConnectStep::StartingHostedWorld
    } else {
        connect_step(&origin, false, None)
    };
    commands.insert_resource(ConnectWatch {
        step,
        since: Instant::now(),
        verdict: None,
    });
}

fn stop_watching(mut commands: Commands) {
    commands.remove_resource::<ConnectWatch>();
}

/// Moves the watch to the step the session is at, and restarts its clock when it changed. The
/// chunks are counted around the local player once it has spawned.
pub(crate) fn track_connection(
    watch: Option<ResMut<ConnectWatch>>,
    origin: Option<Res<SessionOrigin>>,
    target: Res<TargetServer>,
    world: Res<ClientWorldMap>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    (closing, hosted): (Option<Res<LastWorldClosing>>, Option<Res<HostedStart>>),
) {
    let (Some(mut watch), Some(origin)) = (watch, origin) else {
        return;
    };
    let chunks = player.single().ok().map(|player| {
        let center = world_position_to_chunk_position(player.translation);
        chunks_around(&world.blocks, center, SPAWN_CHUNK_RADIUS)
    });
    let step = if closing.is_some() {
        ConnectStep::ClosingLastWorld
    } else if hosted.is_some() {
        ConnectStep::StartingHostedWorld
    } else {
        connect_step(&origin, authenticated(target), chunks)
    };
    // only a new step marks the watch changed: the card redraws on a change
    if watch.step != step {
        watch.step = step;
        watch.since = Instant::now();
    }
}

/// Ends a session that failed: the local server of a world stopped (`WorldFailed`), the
/// transport dropped (`failure_of`), `CONNECT_TIMEOUT` without a new step while `Connecting` or
/// `LoadingChunks`, then for a server's `NoAnswer` the status verdict: a server of another
/// version says so. Stands down while the session already ends this frame, a cancel: the first
/// end of a session wins.
///
/// A world still starting has no timeout: its server thread is the watchdog. When its
/// connection gives up first (netcode's connect token, 15 s), a new one is opened. A world
/// waiting for the last one to close (`LastWorldClosing`) is not watched: the server running is
/// the last world's, and the launch bounds the wait. Nor is a hosted world the hub starts
/// (`HostedStart`): it has no connection yet, and its start bounds the wait.
///
/// The timeout counts from the last new step, not from the start: on a busy server the chunks
/// around the spawn may come after those of the other players, and each one that comes is a
/// new step.
#[allow(clippy::too_many_arguments)]
fn watch_connection(
    watch: Option<ResMut<ConnectWatch>>,
    origin: Option<Res<SessionOrigin>>,
    client: Option<Res<RenetClient>>,
    transport: Option<Res<ClientTransport>>,
    local_server: Option<ResMut<LocalServerHandle>>,
    mut target: ResMut<TargetServer>,
    profile: Res<CurrentPlayerProfile>,
    timeout: Res<ConnectTimeout>,
    probe: Res<StatusProbe>,
    (closing, hosted, unreadable): (
        Option<Res<LastWorldClosing>>,
        Option<Res<HostedStart>>,
        Option<Res<UnreadableAnswer>>,
    ),
    mut game: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let (Some(mut watch), Some(origin)) = (watch, origin) else {
        return;
    };
    if !matches!(*game, NextState::Unchanged) || closing.is_some() || hosted.is_some() {
        return;
    }
    if unreadable.is_some() {
        warn!(
            "The server answered with a message this game cannot read: it runs another build \
             of the game under the same protocol ({})",
            shared::PROTOCOL_ID
        );
        let error = Some(ConnectError::Unreadable);
        end_session(&mut commands, &mut game, &origin, error);
        return;
    }
    // the handle is that of this session's world: no other one starts while it is held
    let mut local_server = local_server.filter(|_| origin.is_world());
    if let Some(stopped) = local_server.as_deref_mut().and_then(local_server_stopped) {
        let reason = stopped
            .err()
            .unwrap_or_else(|| crate::i18n::tr("connect.lost_loading.world").to_string());
        warn!("The local server stopped while the world was opening: {reason}");
        let error = Some(ConnectError::WorldFailed(reason));
        end_session(&mut commands, &mut game, &origin, error);
        return;
    }
    if let Some(verdict) = &watch.verdict {
        if let Some(status) = verdict.take() {
            let error = if status == ServerStatus::Incompatible {
                ConnectError::Incompatible
            } else {
                ConnectError::NoAnswer
            };
            end_session(&mut commands, &mut game, &origin, Some(error));
        }
        return;
    }
    let dropped = client.is_some_and(|client| client.is_disconnected());
    let stalled = matches!(
        watch.step,
        ConnectStep::Connecting | ConnectStep::LoadingChunks { .. }
    ) && watch.since.elapsed() >= timeout.0;
    if !dropped && !stalled {
        return;
    }
    let running = local_server.is_some_and(|local_server| local_server.0.is_some());
    if dropped && reconnect_to_world(&origin, watch.step, running) {
        if let Some(addr) = target.address {
            match open_connection(addr, profile.id_in(Some(&*origin))) {
                Ok((client, transport)) => {
                    info!("The world is still starting, connecting to it again");
                    commands.insert_resource(client);
                    commands.insert_resource(transport);
                    // the request queued on the connection that gave up is lost: ask again
                    target.state = TargetServerState::Initial;
                    watch.since = Instant::now();
                }
                Err(reason) => {
                    let error = Some(ConnectError::NoConnection(reason));
                    end_session(&mut commands, &mut game, &origin, error);
                }
            }
            return;
        }
    }
    let reached = if authenticated(target.into()) {
        Reached::Authenticated
    } else {
        Reached::Connecting
    };
    let error = transport_failure(
        reached,
        transport.filter(|_| dropped).as_deref(),
        &profile.name,
    );
    if let (ConnectError::NoAnswer, SessionOrigin::Server { ip, .. }) = (&error, &*origin) {
        info!("No answer from {ip}, asking its status");
        // not a new step: the card has nothing to redraw
        watch.bypass_change_detection().verdict = Some(probe.ask(ip.clone()));
        return;
    }
    end_session(&mut commands, &mut game, &origin, Some(error));
}

/// Ends the session the server dismissed, with the reason it gave (`ConnectError::Dismissed`):
/// the reason came before the authentication (`Dismissal`), or after it on the authentication
/// channel, which nothing else reads then. Stands down while the game is being left. A transfer
/// read on that channel is followed (`transfer::follow_transfer`) when nothing dismissed the
/// player.
#[allow(clippy::too_many_arguments)]
fn end_dismissed_session(
    client: Option<ResMut<RenetClient>>,
    target: Res<TargetServer>,
    dismissal: Option<Res<Dismissal>>,
    origin: Option<Res<SessionOrigin>>,
    leaving: Option<Res<Leaving>>,
    bench: Option<Res<crate::bench::BenchSession>>,
    mut game: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let mut reason = dismissal.map(|dismissal| dismissal.0.clone());
    let mut transfer = None;
    if let Some(mut client) = client.filter(|_| authenticated(target)) {
        while let Some(Ok(message)) = client.receive_game_message_by_channel(STC_AUTH_CHANNEL) {
            match message {
                ServerToClientMessage::Dismissed(dismissed) => reason = Some(dismissed),
                ServerToClientMessage::Transfer {
                    address,
                    connect_token,
                } => transfer = Some((address, connect_token)),
                _ => {}
            }
        }
    }
    let Some(origin) = origin else {
        return;
    };
    let Some(reason) = reason else {
        if let Some((address, token)) = transfer.filter(|_| leaving.is_none()) {
            // the bench hub sends a player back to the bench's menu, or to another game
            let place = bench.and(crate::bench::bench_place(&address));
            match place {
                Some(place) => {
                    crate::bench::follow_bench_place(place, &origin, &mut commands, &mut game)
                }
                None => super::transfer::follow_transfer(
                    (&address, token),
                    &origin,
                    &mut commands,
                    &mut game,
                ),
            }
        }
        return;
    };
    commands.remove_resource::<Dismissal>();
    if leaving.is_some() {
        return;
    }
    let reason: String = reason.chars().take(MAX_DISMISSAL_REASON).collect();
    warn!("The server dismissed the player: {reason}");
    end_session(
        &mut commands,
        &mut game,
        &origin,
        Some(ConnectError::Dismissed(reason)),
    );
}

/// Ends a session whose connection dropped in the game (`failure_of`): the server stopped or the
/// connection was lost. The local server of a world that stopped ends it at once, before
/// netcode gives up: `WorldFailed` with its error, else `ServerStopped`. Stands down while the
/// game is already left this frame, or being left (`Leaving`): leaving on purpose, from the pause
/// menu, is never an error, and the local server stopping then is what it waits for.
fn watch_session(
    client: Option<Res<RenetClient>>,
    transport: Option<Res<ClientTransport>>,
    local_server: Option<ResMut<LocalServerHandle>>,
    origin: Option<Res<SessionOrigin>>,
    profile: Res<CurrentPlayerProfile>,
    leaving: Option<Res<Leaving>>,
    mut game: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let Some(origin) = origin else {
        return;
    };
    if !matches!(*game, NextState::Unchanged) || leaving.is_some() {
        return;
    }
    // the handle is that of this session's world: no other one starts while it is held
    let mut local_server = local_server.filter(|_| origin.is_world());
    if let Some(stopped) = local_server.as_deref_mut().and_then(local_server_stopped) {
        let error = match stopped {
            Ok(()) => ConnectError::ServerStopped,
            Err(reason) => ConnectError::WorldFailed(reason),
        };
        warn!("The local server stopped in the game: {error:?}");
        end_session(&mut commands, &mut game, &origin, Some(error));
        return;
    }
    if !client.is_some_and(|client| client.is_disconnected()) {
        return;
    }
    let reason = transport
        .as_deref()
        .and_then(|transport| transport.disconnect_reason());
    let error = transport_failure(Reached::InGame, transport.as_deref(), &profile.name);
    if end_session(&mut commands, &mut game, &origin, Some(error.clone())) {
        warn!("The connection dropped in the game ({reason:?}): {error:?}");
    }
}

/// What the dropped connection of `transport` means: the refusal of the hub's gateway in a
/// page, else netcode's reason (`failure_of`).
fn transport_failure(
    reached: Reached,
    transport: Option<&ClientTransport>,
    name: &str,
) -> ConnectError {
    if let Some(refusal) = transport.and_then(TransportEnd::gateway_refusal) {
        warn!("The gateway of the hub refused the connection: {refusal:?}");
        return ConnectError::Gateway(refusal);
    }
    let reason = transport.and_then(|transport| transport.disconnect_reason());
    failure_of(reached, reason, name)
}

/// How the thread of the local server of a world finished, which it joins: `Err` with the
/// error it returned, `Ok` when it returned without one or panicked. `None` while it runs.
fn local_server_stopped(local_server: &mut LocalServerHandle) -> Option<Result<(), String>> {
    if !local_server.0.as_ref()?.is_finished() {
        return None;
    }
    match local_server.0.take()?.join() {
        Ok(Err(reason)) => Some(Err(reason)),
        Ok(Ok(())) | Err(_) => Some(Ok(())),
    }
}

/// Whether servers accept the player's name: `sanitize_username` keeps it.
pub fn player_name_accepted(profile: Res<CurrentPlayerProfile>) -> bool {
    sanitize_username(&profile.name).is_some()
}

/// Ends the session being opened when no server would accept the player's name, before a local
/// server starts or a packet leaves.
pub(crate) fn refuse_an_invalid_name(
    profile: Res<CurrentPlayerProfile>,
    origin: Option<Res<SessionOrigin>>,
    mut game: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let Some(origin) = origin else {
        return;
    };
    if sanitize_username(&profile.name).is_some() {
        return;
    }
    let error = ConnectError::InvalidName {
        name: profile.name.clone(),
    };
    end_session(&mut commands, &mut game, &origin, Some(error));
}

/// How far a session got before its connection dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
    /// Not authenticated yet.
    Connecting,
    /// Authenticated, not in the game yet.
    Authenticated,
    /// In the game.
    InGame,
}

/// How long a session may stay at `Connecting` or `LoadingChunks` without a new step before it
/// gives up. Netcode itself gives up on a silent server only after 15 s (the `timeout_seconds` of
/// renetcode's unsecure connect token).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// What a dropped connection means (Decision 5); `name` is the player's.
///
/// Before the authentication, a server denies a client when it is full and drops one whose
/// name is in use or invalid; anything else is no answer. After it, the connection is lost
/// while loading. In the game, a dedicated server only disconnects a player when it shuts down.
pub fn failure_of(
    reached: Reached,
    reason: Option<NetcodeDisconnectReason>,
    name: &str,
) -> ConnectError {
    match (reached, reason) {
        (Reached::Connecting, Some(NetcodeDisconnectReason::ConnectionDenied)) => {
            ConnectError::Full
        }
        (Reached::Connecting, Some(NetcodeDisconnectReason::DisconnectedByServer)) => {
            match sanitize_username(name) {
                Some(accepted) => ConnectError::Refused {
                    name: accepted.to_string(),
                },
                None => ConnectError::InvalidName {
                    name: name.to_string(),
                },
            }
        }
        // the client's own disconnect is a cancel, which ends the session before its connection
        // is watched: it never reaches the card
        (Reached::Connecting, Some(NetcodeDisconnectReason::DisconnectedByClient)) => {
            ConnectError::NoAnswer
        }
        (Reached::Connecting, _) => ConnectError::NoAnswer,
        (Reached::Authenticated, _) => ConnectError::LostWhileLoading,
        (Reached::InGame, Some(NetcodeDisconnectReason::DisconnectedByServer)) => {
            ConnectError::ServerStopped
        }
        (Reached::InGame, _) => ConnectError::ConnectionLost,
    }
}

/// The step of a session; `chunks` is `None` while the local player has not spawned.
pub fn connect_step(
    origin: &SessionOrigin,
    authenticated: bool,
    chunks: Option<(u32, u32)>,
) -> ConnectStep {
    if !authenticated {
        return if origin.is_world() {
            ConnectStep::StartingWorld
        } else {
            ConnectStep::Connecting
        };
    }
    let side = (2 * SPAWN_CHUNK_RADIUS + 1) as u32;
    match chunks.unwrap_or((0, side.pow(3))) {
        (received, total) if received < total => ConnectStep::LoadingChunks { received, total },
        _ => ConnectStep::Spawning,
    }
}

/// How far the progress bar is filled at `step` (Decision 3), from 0 to 1.
pub fn progress(step: ConnectStep) -> f32 {
    match step {
        ConnectStep::ClosingLastWorld | ConnectStep::StartingHostedWorld => 0.0,
        ConnectStep::StartingWorld | ConnectStep::Connecting => 0.1,
        ConnectStep::LoadingChunks { received, total } => {
            let loaded = if total == 0 {
                1.0
            } else {
                received.min(total) as f32 / total as f32
            };
            0.2 + 0.7 * loaded
        }
        ConnectStep::Spawning => 0.95,
    }
}

/// How many of the chunks within `radius` of the chunk `center` `map` holds, and how many
/// there are.
pub fn chunks_around(map: &ChunkMap, center: IVec3, radius: i32) -> (u32, u32) {
    let range = -radius..=radius;
    let mut received = 0;
    let mut total = 0;
    for x in range.clone() {
        for y in range.clone() {
            for z in range.clone() {
                total += 1;
                if map.is_chunk_loaded(center + IVec3::new(x, y, z)) {
                    received += 1;
                }
            }
        }
    }
    (received, total)
}

/// Whether a dropped connection is opened again: a world still starting whose server runs.
pub fn reconnect_to_world(
    origin: &SessionOrigin,
    step: ConnectStep,
    local_server_running: bool,
) -> bool {
    origin.is_world() && step == ConnectStep::StartingWorld && local_server_running
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy_renet::netcode::NetcodeDisconnectReason as Reason;
    use shared::get_shared_renet_config;
    use shared::world::Chunk;

    /// The chunks a client waits for around its spawn.
    const SPAWN_CHUNKS: u32 = ((2 * SPAWN_CHUNK_RADIUS + 1) as u32).pow(3);

    use crate::network::status::ServerStatus;
    use crate::ui::menus::connect_error::back_label;
    use bevy_renet::netcode::{
        NetcodeClientTransport, NetcodeServerTransport, ServerAuthentication, ServerConfig,
    };
    use bevy_renet::RenetServer;
    use shared::PROTOCOL_HASH;
    use std::net::UdpSocket;
    use std::thread::JoinHandle;
    use web_time::{SystemTime, UNIX_EPOCH};

    fn world() -> SessionOrigin {
        SessionOrigin::World {
            name: "Survie".into(),
        }
    }

    fn server() -> SessionOrigin {
        SessionOrigin::Server {
            name: "Friends".into(),
            ip: "127.0.0.1:8000".into(),
            address: "127.0.0.1:8000".parse().unwrap(),
            realm: None,
            network: None,
        }
    }

    #[test]
    fn a_dropped_connection_reads_as_what_the_player_can_do() {
        for reason in [
            Some(Reason::ConnectionRequestTimedOut),
            Some(Reason::ConnectionResponseTimedOut),
            Some(Reason::ConnectTokenExpired),
            Some(Reason::ConnectionTimedOut),
            Some(Reason::DisconnectedByClient),
            None,
        ] {
            assert_eq!(
                failure_of(Reached::Connecting, reason, "Tester"),
                ConnectError::NoAnswer,
                "{reason:?}"
            );
        }
        assert_eq!(
            failure_of(
                Reached::Connecting,
                Some(Reason::ConnectionDenied),
                "Tester"
            ),
            ConnectError::Full
        );
        assert_eq!(
            failure_of(
                Reached::Connecting,
                Some(Reason::DisconnectedByServer),
                "Tester"
            ),
            ConnectError::Refused {
                name: "Tester".into()
            }
        );
        assert_eq!(
            failure_of(Reached::Connecting, Some(Reason::DisconnectedByServer), ""),
            ConnectError::InvalidName { name: "".into() }
        );
        for reason in [
            Some(Reason::DisconnectedByServer),
            Some(Reason::ConnectionTimedOut),
            Some(Reason::ConnectionDenied),
            Some(Reason::DisconnectedByClient),
            None,
        ] {
            assert_eq!(
                failure_of(Reached::Authenticated, reason, "Tester"),
                ConnectError::LostWhileLoading,
                "{reason:?}"
            );
        }
        assert_eq!(
            failure_of(
                Reached::InGame,
                Some(Reason::DisconnectedByServer),
                "Tester"
            ),
            ConnectError::ServerStopped
        );
        for reason in [Some(Reason::ConnectionTimedOut), None] {
            assert_eq!(
                failure_of(Reached::InGame, reason, "Tester"),
                ConnectError::ConnectionLost,
                "{reason:?}"
            );
        }
    }

    #[test]
    fn the_first_end_of_a_session_wins() {
        let mut world = World::new();
        world.init_resource::<NextState<GameState>>();
        let ended = world
            .run_system_once(
                |mut commands: Commands, mut game: ResMut<NextState<GameState>>| {
                    let origin = server();
                    let first = end_session(
                        &mut commands,
                        &mut game,
                        &origin,
                        Some(ConnectError::NoAnswer),
                    );
                    let second = end_session(&mut commands, &mut game, &origin, None);
                    (first, second)
                },
            )
            .unwrap();
        assert_eq!(ended, (true, false));
        assert_eq!(
            world.resource::<SessionEnd>().error,
            Some(ConnectError::NoAnswer)
        );
        assert!(matches!(
            world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Menu)
        ));
    }

    #[test]
    fn the_steps_follow_the_session() {
        assert_eq!(
            connect_step(&world(), false, None),
            ConnectStep::StartingWorld
        );
        assert_eq!(
            connect_step(&server(), false, None),
            ConnectStep::Connecting
        );
        assert_eq!(
            connect_step(&world(), true, None),
            ConnectStep::LoadingChunks {
                received: 0,
                total: SPAWN_CHUNKS
            }
        );
        assert_eq!(
            connect_step(&server(), true, Some((12, 27))),
            ConnectStep::LoadingChunks {
                received: 12,
                total: 27
            }
        );
        assert_eq!(
            connect_step(&server(), true, Some((27, 27))),
            ConnectStep::Spawning
        );
    }

    #[test]
    fn progress_only_moves_forward() {
        let loading = |received| ConnectStep::LoadingChunks {
            received,
            total: 27,
        };
        let steps = [
            ConnectStep::Connecting,
            loading(0),
            loading(13),
            loading(27),
            ConnectStep::Spawning,
        ];
        let values = steps.map(progress);
        assert_eq!(values[0], 0.1);
        assert_eq!(values[1], 0.2);
        assert!((values[3] - 0.9).abs() < 1e-6);
        assert_eq!(values[4], 0.95);
        assert!(
            values.windows(2).all(|pair| pair[0] < pair[1]),
            "{values:?}"
        );
        assert!(values[4] <= 1.0);
        assert_eq!(progress(ConnectStep::StartingWorld), 0.1);
        // nothing of the session has begun while the last world closes
        assert_eq!(progress(ConnectStep::ClosingLastWorld), 0.0);
        // no chunk to wait for is all of them; more than expected is no more than all
        let all = 0.2 + 0.7;
        let empty = progress(ConnectStep::LoadingChunks {
            received: 0,
            total: 0,
        });
        assert!((empty - all).abs() < 1e-6, "{empty}");
        let over = progress(ConnectStep::LoadingChunks {
            received: 30,
            total: 27,
        });
        assert!((over - all).abs() < 1e-6, "{over}");
    }

    #[test]
    fn the_chunks_around_the_spawn_are_counted() {
        let mut map = ChunkMap::default();
        for pos in [IVec3::ZERO, IVec3::new(1, 0, -1), IVec3::new(5, 5, 5)] {
            map.insert_chunk(pos, Chunk::new());
        }
        assert_eq!(chunks_around(&map, IVec3::ZERO, 1), (2, 27));
    }

    #[test]
    fn the_step_counts_the_chunks_around_the_local_player() {
        let mut app = App::new();
        app.insert_resource(world())
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::FullyReady,
                connect_token: None,
            })
            .insert_resource(ConnectWatch::at(ConnectStep::StartingWorld))
            .init_resource::<ClientWorldMap>()
            .add_systems(Update, track_connection);
        // in the chunk (0, 2, 0)
        app.world_mut()
            .spawn((CurrentPlayerMarker {}, Transform::from_xyz(8., 40., 8.)));
        let mut cube = Vec::new();
        let r = SPAWN_CHUNK_RADIUS;
        for x in -r..=r {
            for y in 2 - r..=2 + r {
                for z in -r..=r {
                    cube.push(IVec3::new(x, y, z));
                }
            }
        }
        let load = |app: &mut App, chunks: &[IVec3]| {
            let mut map = app.world_mut().resource_mut::<ClientWorldMap>();
            for &pos in chunks {
                map.blocks.insert_chunk(pos, Chunk::new());
            }
        };

        load(&mut app, &cube[..12]);
        app.update();
        assert_eq!(
            app.world().resource::<ConnectWatch>().step,
            ConnectStep::LoadingChunks {
                received: 12,
                total: SPAWN_CHUNKS
            }
        );

        load(&mut app, &cube[12..]);
        app.update();
        assert_eq!(
            app.world().resource::<ConnectWatch>().step,
            ConnectStep::Spawning
        );
    }

    /// A bare app watching a session to the server `Nowhere` at `step`, without a new step for
    /// `stalled`, the client still connecting (no transport), the status asked with `probe`.
    fn watched(step: ConnectStep, stalled: Duration, probe: fn(&str) -> ServerStatus) -> App {
        let authenticated = !matches!(step, ConnectStep::Connecting);
        let mut app = App::new();
        app.init_resource::<NextState<GameState>>()
            .insert_resource(SessionOrigin::Server {
                name: "Nowhere".into(),
                ip: "127.0.0.1:9".into(),
                address: "127.0.0.1:9".parse().unwrap(),
                realm: None,
                network: None,
            })
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: if authenticated {
                    TargetServerState::ConnectionEstablished
                } else {
                    TargetServerState::Establishing
                },
                connect_token: None,
            })
            .insert_resource(RenetClient::new(get_shared_renet_config()))
            .insert_resource(CurrentPlayerProfile {
                id: 1,
                name: "Tester".into(),
            })
            .insert_resource(StatusProbe(probe))
            .init_resource::<ConnectTimeout>()
            .insert_resource(ConnectWatch {
                step,
                since: Instant::now() - stalled,
                verdict: None,
            })
            .add_systems(Update, watch_connection);
        app
    }

    /// Runs frames of `app` until its session ends, and returns its error. Fails after 5 s.
    fn ended(app: &mut App) -> Option<ConnectError> {
        let start = Instant::now();
        while !app.world().contains_resource::<SessionEnd>() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "the session never ended"
            );
            app.update();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Menu)
        ));
        app.world().resource::<SessionEnd>().error.clone()
    }

    /// Whether `app` ended its session after a few frames.
    fn ends_soon(app: &mut App) -> bool {
        for _ in 0..3 {
            app.update();
        }
        app.world().contains_resource::<SessionEnd>()
            || !matches!(
                app.world().resource::<NextState<GameState>>(),
                NextState::Unchanged
            )
    }

    fn never_asked(_: &str) -> ServerStatus {
        panic!("the status was asked")
    }

    const ELEVEN: Duration = Duration::from_secs(11);

    #[test]
    fn a_server_silent_for_too_long_times_out() {
        let mut app = watched(ConnectStep::Connecting, ELEVEN, |_| ServerStatus::Offline);
        assert_eq!(ended(&mut app), Some(ConnectError::NoAnswer));

        let mut app = watched(ConnectStep::Connecting, Duration::from_secs(9), |_| {
            ServerStatus::Offline
        });
        assert!(!ends_soon(&mut app));
        assert!(app.world().resource::<ConnectWatch>().verdict.is_none());
    }

    /// A server of another build answered the join with a message the game cannot read: the
    /// session ends at once on `Unreadable`, without waiting for a silent server's timeout nor
    /// asking its status.
    #[test]
    fn an_unreadable_answer_ends_the_session_at_once_as_another_version() {
        let mut app = watched(ConnectStep::Connecting, Duration::ZERO, never_asked);
        app.insert_resource(UnreadableAnswer);
        assert!(ends_soon(&mut app));
        assert_eq!(ended(&mut app), Some(ConnectError::Unreadable));
    }

    #[test]
    fn a_silent_server_of_another_version_says_so() {
        let mut app = watched(ConnectStep::Connecting, ELEVEN, |_| {
            ServerStatus::Incompatible
        });
        assert_eq!(ended(&mut app), Some(ConnectError::Incompatible));
    }

    #[test]
    fn a_stall_while_loading_chunks_is_a_lost_connection() {
        let loading = ConnectStep::LoadingChunks {
            received: 3,
            total: 27,
        };
        let mut app = watched(loading, ELEVEN, never_asked);
        assert_eq!(ended(&mut app), Some(ConnectError::LostWhileLoading));

        // authenticated, the local player never spawns: the step stays at no chunk, and the
        // tracking that runs before the watch never restarts its clock
        let mut app = watched(
            ConnectStep::LoadingChunks {
                received: 0,
                total: SPAWN_CHUNKS,
            },
            ELEVEN,
            never_asked,
        );
        app.init_resource::<ClientWorldMap>()
            .add_systems(Update, track_connection.before(watch_connection));
        assert_eq!(ended(&mut app), Some(ConnectError::LostWhileLoading));
    }

    #[test]
    fn the_spawning_step_never_times_out() {
        let mut app = watched(ConnectStep::Spawning, Duration::from_secs(60), never_asked);
        assert!(!ends_soon(&mut app));
    }

    #[test]
    fn a_cancel_in_the_frame_of_a_failure_shows_no_error() {
        let mut app = watched(ConnectStep::Connecting, ELEVEN, |_| ServerStatus::Offline);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        for _ in 0..3 {
            app.update();
        }
        assert!(!app.world().contains_resource::<SessionEnd>());
        assert!(app.world().resource::<ConnectWatch>().verdict.is_none());
    }

    /// A bare app watching the world `Broken` starting since long ago, its local server
    /// `server`, the client `client`.
    fn world_watched(server: JoinHandle<Result<(), String>>, client: RenetClient) -> App {
        let mut app = App::new();
        app.init_resource::<NextState<GameState>>()
            .insert_resource(SessionOrigin::World {
                name: "Broken".into(),
            })
            .insert_resource(TargetServer {
                address: Some("127.0.0.1:9".parse().unwrap()),
                username: None,
                session_token: None,
                state: TargetServerState::Establishing,
                connect_token: None,
            })
            .insert_resource(client)
            .insert_resource(CurrentPlayerProfile {
                id: 1,
                name: "Tester".into(),
            })
            .insert_resource(StatusProbe(never_asked))
            .init_resource::<ConnectTimeout>()
            .insert_resource(LocalServerHandle(Some(server)))
            .insert_resource(ConnectWatch {
                step: ConnectStep::StartingWorld,
                since: Instant::now() - ELEVEN,
                verdict: None,
            })
            .add_systems(Update, watch_connection);
        app
    }

    #[test]
    fn a_world_whose_server_stopped_says_why() {
        let server = std::thread::spawn(|| Err("saves/Broken/world.ron: bad".to_string()));
        let client = RenetClient::new(get_shared_renet_config());
        let mut app = world_watched(server, client);
        assert_eq!(
            ended(&mut app),
            Some(ConnectError::WorldFailed(
                "saves/Broken/world.ron: bad".into()
            ))
        );
        assert!(app.world().resource::<LocalServerHandle>().0.is_none());

        // a panicking server reads the same, but the dev profile (Cranelift) cannot unwind one
        let server = std::thread::spawn(|| Ok(()));
        let client = RenetClient::new(get_shared_renet_config());
        let mut app = world_watched(server, client);
        assert_eq!(
            ended(&mut app),
            Some(ConnectError::WorldFailed(
                crate::i18n::tr("connect.lost_loading.world").into()
            ))
        );
    }

    #[test]
    fn a_world_still_starting_gets_a_new_connection() {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let _ = wait.recv();
            Ok(())
        });
        let mut client = RenetClient::new(get_shared_renet_config());
        client.disconnect();
        let mut app = world_watched(server, client);
        assert!(!ends_soon(&mut app));
        assert!(app.world().contains_resource::<NetcodeClientTransport>());
        assert!(!app.world().resource::<RenetClient>().is_disconnected());
        // the authentication is asked again on the new connection
        assert_eq!(
            app.world().resource::<TargetServer>().state,
            TargetServerState::Initial
        );
        let watch = app.world().resource::<ConnectWatch>();
        assert!(
            watch.since.elapsed() < ELEVEN,
            "{:?}",
            watch.since.elapsed()
        );

        release.send(()).unwrap();
    }

    #[test]
    fn a_world_still_starting_is_reconnected() {
        let loading = ConnectStep::LoadingChunks {
            received: 3,
            total: 27,
        };
        assert!(reconnect_to_world(
            &world(),
            ConnectStep::StartingWorld,
            true
        ));
        assert!(!reconnect_to_world(
            &world(),
            ConnectStep::StartingWorld,
            false
        ));
        assert!(!reconnect_to_world(&world(), loading, true));
        assert!(!reconnect_to_world(
            &server(),
            ConnectStep::Connecting,
            true
        ));
    }

    /// A bare app in the game of `origin`, with the client `client` and no transport.
    fn in_game(origin: SessionOrigin, client: RenetClient) -> App {
        let mut app = App::new();
        app.init_resource::<NextState<GameState>>()
            .insert_resource(origin)
            .insert_resource(client)
            .insert_resource(CurrentPlayerProfile {
                id: 1,
                name: "Tester".into(),
            })
            .add_systems(Update, watch_session);
        app
    }

    #[test]
    fn leaving_on_purpose_is_never_an_error() {
        let mut client = RenetClient::new(get_shared_renet_config());
        client.disconnect();
        let mut app = in_game(server(), client);
        // the pause menu leaves the game in the frame the connection drops
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();
        assert!(!app.world().contains_resource::<SessionEnd>());
    }

    #[test]
    fn saving_and_quitting_is_never_an_error() {
        // the local server stopped and dropped the connection after saving
        let server = std::thread::spawn(|| Ok(()));
        while !server.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut client = RenetClient::new(get_shared_renet_config());
        client.disconnect();
        let mut app = in_game(world(), client);
        app.insert_resource(LocalServerHandle(Some(server)))
            .insert_resource(Leaving {
                since: Instant::now(),
            });
        app.update();
        assert!(!app.world().contains_resource::<SessionEnd>());
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Unchanged
        ));
        // its end is the leave's to read
        assert!(app.world().resource::<LocalServerHandle>().0.is_some());
    }

    #[test]
    fn a_connection_dropped_in_game_ends_the_session() {
        let mut client = RenetClient::new(get_shared_renet_config());
        client.disconnect();
        let mut app = in_game(server(), client);
        app.update();
        assert_eq!(
            app.world()
                .get_resource::<SessionEnd>()
                .map(|end| end.error.clone()),
            Some(Some(ConnectError::ConnectionLost))
        );
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Menu)
        ));
    }

    /// The local server of a world in game whose thread finished on `result`.
    fn world_in_game_whose_server_finished(result: Result<(), String>) -> App {
        let server = std::thread::spawn(move || result);
        while !server.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        // still connected: netcode has not given up yet
        let client = RenetClient::new(get_shared_renet_config());
        let mut app = in_game(world(), client);
        app.insert_resource(LocalServerHandle(Some(server)));
        app.update();
        app
    }

    #[test]
    fn a_world_whose_server_thread_ends_in_game_says_so_at_once() {
        let app = world_in_game_whose_server_finished(Ok(()));
        let end = app.world().get_resource::<SessionEnd>().cloned();
        assert_eq!(
            end.map(|end| end.error),
            Some(Some(ConnectError::ServerStopped))
        );
        assert!(app.world().resource::<LocalServerHandle>().0.is_none());
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Menu)
        ));

        let app = world_in_game_whose_server_finished(Err("world.ron: bad".into()));
        assert_eq!(
            app.world().resource::<SessionEnd>().error,
            Some(ConnectError::WorldFailed("world.ron: bad".into()))
        );
    }

    /// A client whose server, a bare one of the test, closed its connection once connected.
    fn closed_by_its_server() -> (RenetClient, NetcodeClientTransport) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let config = ServerConfig {
            current_time: SystemTime::now().duration_since(UNIX_EPOCH).unwrap(),
            max_clients: 1,
            protocol_id: PROTOCOL_HASH,
            public_addresses: vec![addr],
            authentication: ServerAuthentication::Unsecure,
        };
        let mut server = RenetServer::new(get_shared_renet_config());
        let mut server_transport = NetcodeServerTransport::new(config, socket).unwrap();
        let (mut client, mut transport) = open_connection(addr, 1).unwrap();
        let step = Duration::from_millis(5);
        let start = Instant::now();
        while !client.is_disconnected() {
            assert!(start.elapsed() < Duration::from_secs(5), "never closed");
            client.update(step);
            // fails once disconnected, which the loop reads from the client
            let _ = transport.update(step, &mut client);
            let _ = transport.send_packets(&mut client);
            server.update(step);
            server_transport.update(step, &mut server).unwrap();
            if client.is_connected() {
                server_transport.disconnect_all(&mut server);
            }
            server_transport.send_packets(&mut server);
            std::thread::sleep(step);
        }
        (client, transport)
    }

    #[test]
    fn a_world_whose_server_dies_in_game_says_it_stopped_and_leads_back_to_the_worlds() {
        let (client, transport) = closed_by_its_server();
        assert_eq!(
            transport.disconnect_reason(),
            Some(Reason::DisconnectedByServer)
        );
        let mut app = in_game(world(), client);
        app.insert_resource(transport);
        app.update();
        let end = app.world().resource::<SessionEnd>();
        assert_eq!(end.error, Some(ConnectError::ServerStopped));
        assert_eq!(end.origin, world());
        assert_eq!(back_label(&end.origin), "Back to Worlds");
    }
}
