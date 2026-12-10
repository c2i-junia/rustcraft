//! Joining a hosted world: the hub is asked to start it (a world that runs already only says
//! where), then its status port is asked every `POLL_EVERY` until it answers, for
//! `START_TIMEOUT` at most, all on a thread (a task of the event loop in a page) while the
//! connecting card shows "Starting the world...". The session then connects as to any server.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use web_time::{Duration, Instant};

use bevy::prelude::*;
use rustcraft_protocol::api::{ErrorCode, RealmAddress};
use rustcraft_protocol::normalize_address;
use uuid::Uuid;

use super::address::{parse_server_address, AddressResolver};
use super::session::{end_session, ConnectError, SessionOrigin};
use super::status::{pause, InFlight, ServerStatus, StatusAsker, StatusProbe};
use super::transfer::host_of;
use super::{TargetServer, TargetServerState};
use crate::account::file::AccountFile;
use crate::account::hub::{hub_message, HubClient, HubError};
use crate::state::GameState;
use crate::ui::menus::account::end_revoked_session;
use crate::ui::menus::MenuState;

/// How long a hosted world has to answer on its status port once the hub started it.
pub const START_TIMEOUT: Duration = Duration::from_secs(60);
/// How often the status port of a starting world is asked.
pub const POLL_EVERY: Duration = Duration::from_millis(500);

/// A hosted world to join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedJoin {
    pub realm: Uuid,
    pub name: String,
}

/// The start of the hosted world of the session, in `PreGameLoading` until its server answers:
/// its address as typed (`host:port`) and resolved, or why it did not start. Dropped (the
/// session was cancelled), it tells its thread to stop asking.
#[derive(Resource)]
pub struct HostedStart {
    result: InFlight<Result<(String, SocketAddr), ConnectError>>,
    /// The account the world is joined with: logged out if the hub no longer knows its session.
    /// None for a server of the official network, which the hub is not asked to start.
    account: Option<Uuid>,
    cancel: Arc<AtomicBool>,
    /// The connect token of the hub for the server, a server of the official network, once
    /// known: handed to the connection with its address.
    connect_token: TokenSlot,
}

/// Where the connect token of the hub for the server of a start is put once known, in bytes
/// (`rustcraft_protocol::netcode`): by the thread that asks the hub, or at once for a transfer.
pub type TokenSlot = Arc<Mutex<Option<Vec<u8>>>>;

impl Drop for HostedStart {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

/// The address of a world as a server list would have it typed: `host:port`.
pub fn typed_address(address: &RealmAddress) -> String {
    format!("{}:{}", address.host, address.port)
}

/// Asks the hub to start the world, again every `POLL_EVERY` while the hub restarts on a new
/// version (`updating`, for seconds), then asks the world's status port every `POLL_EVERY`
/// until it answers, for `timeout` at most from the hub's answer (and from the first ask while
/// the hub restarts). Gives up once `cancel` is set. Blocks its thread on the desktop: run it
/// with `InFlight::spawn_async`.
pub async fn start_and_wait(
    client: &HubClient,
    hub: &str,
    session: &str,
    join: &HostedJoin,
    (probe, resolver): (StatusProbe, AddressResolver),
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(String, SocketAddr), ConnectError> {
    let restarts_until = Instant::now() + timeout;
    let started = loop {
        let asked = Instant::now();
        match client.start_realm(session, join.realm).await {
            Ok(started) => break started,
            Err(HubError::Api {
                code: ErrorCode::Updating,
                ..
            }) if Instant::now() + POLL_EVERY < restarts_until
                && !cancel.load(Ordering::SeqCst) =>
            {
                info!("The hub restarts on a new version: asking again");
                pause(POLL_EVERY.saturating_sub(asked.elapsed())).await;
            }
            Err(error) if error.is_unauthorized() => return Err(ConnectError::HubSessionEnded),
            Err(error) => return Err(ConnectError::HostedWorldFailed(hub_message(&error, hub))),
        }
    };
    let address = RealmAddress {
        host: started.host,
        port: started.port,
        connect_token: None,
    };
    wait_until_online(&typed_address(&address), (probe, resolver), timeout, cancel).await
}

/// Resolves `typed` (`host:port`), then asks its status port every `POLL_EVERY` until it
/// answers, for `timeout` at most. Gives up once `cancel` is set. Blocks its thread on the
/// desktop: run it with `InFlight::spawn_async`. In a page, a server whose status the gateway
/// does not carry is joined at once: the connection tells why it cannot be, if it cannot.
pub async fn wait_until_online(
    typed: &str,
    (probe, resolver): (StatusProbe, AddressResolver),
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(String, SocketAddr), ConnectError> {
    let typed = typed.to_string();
    let not_found = || {
        let host = parse_server_address(&typed).map_or_else(|_| typed.clone(), |a| a.host);
        ConnectError::HostedWorldFailed(format!("Cannot find {host}."))
    };
    let parsed = parse_server_address(&typed).map_err(|_| not_found())?;
    let resolved = (resolver.0)(&parsed).map_err(|_| not_found())?;
    let deadline = Instant::now() + timeout;
    let cancelled = || ConnectError::NoConnection("the session was cancelled".into());
    let mut asker = StatusAsker::new(probe, &typed);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        let asked = Instant::now();
        match asker.ask().await {
            ServerStatus::Online { .. } | ServerStatus::Unavailable => {
                return Ok((typed, resolved))
            }
            ServerStatus::Incompatible => return Err(ConnectError::Incompatible),
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err(ConnectError::HostedWorldFailed(
                "The world did not start in time. Try again in a moment.".to_string(),
            ));
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        pause(POLL_EVERY.saturating_sub(asked.elapsed())).await;
    }
}

/// Opens the session of the hosted world `join` with the account `file`: the connecting card
/// shows while the world starts, and the session connects once it answers. Stands down when the
/// game already leaves the menus this frame.
pub fn join_hosted_world(
    join: &HostedJoin,
    file: &AccountFile,
    seams: (StatusProbe, AddressResolver),
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    info!("Joining the hosted world {:?}", join.name);
    let cancel = Arc::new(AtomicBool::new(false));
    let (client, hub, session, request, stop) = (
        HubClient::new(&file.hub),
        file.hub.clone(),
        file.session.clone(),
        join.clone(),
        Arc::clone(&cancel),
    );
    commands.insert_resource(HostedStart {
        result: InFlight::spawn_async(
            Err(ConnectError::NoConnection(
                "no thread to start the world on".into(),
            )),
            async move {
                start_and_wait(
                    &client,
                    &hub,
                    &session,
                    &request,
                    seams,
                    START_TIMEOUT,
                    &stop,
                )
                .await
            },
        ),
        account: Some(file.account),
        cancel,
        // a hosted world takes no token
        connect_token: TokenSlot::default(),
    });
    commands.insert_resource(SessionOrigin::Server {
        name: join.name.clone(),
        ip: String::new(),
        address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        realm: Some(join.realm),
        network: None,
    });
    target.address = None;
    target.state = TargetServerState::Initial;
    game.set(GameState::PreGameLoading);
    menu.set(MenuState::Disabled);
}

/// Hands the address of the hosted world over to the connection once it answers, or ends the
/// session with why it did not start. Stands down while the session already ends this frame.
pub fn wait_for_hosted_world(
    start: Res<HostedStart>,
    origin: Option<ResMut<SessionOrigin>>,
    mut target: ResMut<TargetServer>,
    mut game: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let Some(mut origin) = origin else {
        return;
    };
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    let Some(result) = start.take_result() else {
        return;
    };
    commands.remove_resource::<HostedStart>();
    match result {
        Ok((typed, resolved)) => {
            info!("The hosted world answers at {typed}, joining it at {resolved}");
            let token = start.take_token();
            hand_over(&mut origin, &mut target, (typed, resolved), token);
        }
        Err(error) => {
            warn!("The hosted world did not start: {error:?}");
            if let (ConnectError::HubSessionEnded, Some(account)) = (&error, start.account) {
                end_revoked_session(&mut commands, account);
            }
            end_session(&mut commands, &mut game, &origin, Some(error));
        }
    }
}

/// Makes the server that answers at `typed` (`host:port`), resolved, the server of the session,
/// joined with `connect_token`, from the hub, when it has one.
pub(crate) fn hand_over(
    origin: &mut SessionOrigin,
    target: &mut TargetServer,
    (typed, resolved): (String, SocketAddr),
    connect_token: Option<Vec<u8>>,
) {
    if let SessionOrigin::Server {
        ip,
        address,
        network,
        ..
    } = origin
    {
        // a session of the official network learns its lobby, and the host its transfers may
        // go to, from the hub
        if let Some(network) = network.as_mut().filter(|n| n.lobby.is_empty()) {
            let lobby = normalize_address(&typed).unwrap_or_else(|| typed.clone());
            network.host = host_of(&lobby).to_string();
            network.lobby = lobby;
        }
        *ip = typed;
        *address = resolved;
    }
    target.address = Some(resolved);
    target.state = TargetServerState::Initial;
    target.connect_token = connect_token;
}

impl HostedStart {
    /// The server found, or why none was, once the thread is done: the first time it is asked
    /// only.
    pub(crate) fn take_result(&self) -> Option<Result<(String, SocketAddr), ConnectError>> {
        self.result.take()
    }

    /// The connect token of the hub for the server, once known: the first time it is asked only.
    pub(crate) fn take_token(&self) -> Option<Vec<u8>> {
        self.connect_token
            .lock()
            .ok()
            .and_then(|mut token| token.take())
    }

    /// The start of a server found by the task `work` (`InFlight::spawn_async`), which is
    /// told by its flag to give up once the session is cancelled. `account` is logged out if
    /// the hub refuses its session.
    pub(crate) fn on_task<F>(account: Option<Uuid>, work: impl FnOnce(Arc<AtomicBool>) -> F) -> Self
    where
        F: std::future::Future<Output = Result<(String, SocketAddr), ConnectError>>
            + bevy::tasks::ConditionalSend
            + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        Self {
            result: InFlight::spawn_async(
                Err(ConnectError::NoConnection(
                    "no thread to wait for the server on".into(),
                )),
                work(Arc::clone(&cancel)),
            ),
            account,
            cancel,
            connect_token: TokenSlot::default(),
        }
    }

    /// The same start, whose server is joined with the connect token put in `slot`.
    pub(crate) fn with_token(mut self, slot: TokenSlot) -> Self {
        self.connect_token = slot;
        self
    }

    /// The start of a server that runs already, or soon will, at `typed` (`host:port`): no hub
    /// is asked, its status port is waited for (`wait_until_online`) for `timeout`. It is
    /// joined with `connect_token`, from the hub, when it has one.
    pub fn waiting(
        typed: &str,
        seams: (StatusProbe, AddressResolver),
        timeout: Duration,
        connect_token: Option<Vec<u8>>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let (typed, stop) = (typed.to_string(), Arc::clone(&cancel));
        Self {
            result: InFlight::spawn_async(
                Err(ConnectError::NoConnection(
                    "no thread to wait for the server on".into(),
                )),
                async move { wait_until_online(&typed, seams, timeout, &stop).await },
            ),
            account: None,
            cancel,
            connect_token: Arc::new(Mutex::new(connect_token)),
        }
    }
}

#[cfg(test)]
impl HostedStart {
    /// A start whose result is already there.
    pub(crate) fn ready(result: Result<(String, SocketAddr), ConnectError>) -> Self {
        Self {
            result: InFlight::ready(result),
            account: Some(Uuid::from_u128(1)),
            cancel: Arc::default(),
            connect_token: TokenSlot::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use bevy::tasks::block_on;

    use super::*;
    use crate::account::test_hub::{Canned, TestHub};
    use crate::network::address::ServerAddress;

    fn join() -> HostedJoin {
        HostedJoin {
            realm: Uuid::from_u128(10),
            name: "Home".into(),
        }
    }

    fn running() -> Canned {
        Canned::ok(r#"{"state":"running","host":"play.example","port":25000}"#)
    }

    fn local(address: &ServerAddress) -> std::io::Result<SocketAddr> {
        Ok(SocketAddr::from(([127, 0, 0, 1], address.port)))
    }

    /// How many times `online_third` was asked.
    static ASKED: AtomicUsize = AtomicUsize::new(0);

    /// Offline twice, then online.
    fn online_third(_: &str) -> ServerStatus {
        if ASKED.fetch_add(1, Ordering::SeqCst) < 2 {
            ServerStatus::Offline
        } else {
            ServerStatus::Online {
                players: 0,
                max_players: 10,
                latency: Duration::from_millis(5),
            }
        }
    }

    fn offline(_: &str) -> ServerStatus {
        ServerStatus::Offline
    }

    #[test]
    fn a_stopped_world_is_started_then_asked_until_it_answers() {
        let hub = TestHub::start(vec![Canned::ok(
            r#"{"state":"starting","host":"play.example","port":25002}"#,
        )]);
        let client = HubClient::new(&hub.url);
        let started = Instant::now();

        let result = block_on(start_and_wait(
            &client,
            &hub.url,
            "tok",
            &join(),
            (StatusProbe(online_third), AddressResolver(local)),
            Duration::from_secs(10),
            &AtomicBool::new(false),
        ));

        assert_eq!(
            result,
            Ok((
                "play.example:25002".to_string(),
                "127.0.0.1:25002".parse().unwrap()
            ))
        );
        assert_eq!(ASKED.load(Ordering::SeqCst), 3);
        // asked every POLL_EVERY
        assert!(
            started.elapsed() >= 2 * POLL_EVERY,
            "{:?}",
            started.elapsed()
        );
        let request = &hub.requests()[0];
        assert_eq!(
            request.path,
            format!("/v1/realms/{}/start", Uuid::from_u128(10))
        );
        assert_eq!(request.header("authorization"), Some("Bearer tok"));
    }

    #[test]
    fn a_refusal_of_the_hub_or_a_silent_world_is_said() {
        let hub = TestHub::start(vec![
            Canned::error(
                429,
                "rate_limited",
                "This world was started too often. Try again later.",
            ),
            Canned::error(401, "unauthorized", "Log in again."),
            running(),
        ]);
        let seams = (StatusProbe(offline), AddressResolver(local));
        let ask = |timeout| {
            block_on(start_and_wait(
                &HubClient::new(&hub.url),
                &hub.url,
                "tok",
                &join(),
                seams,
                timeout,
                &AtomicBool::new(false),
            ))
        };
        assert_eq!(
            ask(Duration::from_secs(10)),
            Err(ConnectError::HostedWorldFailed(
                "This world was started too often. Try again later.".into()
            ))
        );
        assert_eq!(
            ask(Duration::from_secs(10)),
            Err(ConnectError::HubSessionEnded)
        );
        // a running world is asked to start too: the hub only says where it runs
        assert_eq!(
            ask(Duration::from_millis(600)),
            Err(ConnectError::HostedWorldFailed(
                "The world did not start in time. Try again in a moment.".into()
            ))
        );
        assert_eq!(hub.requests().len(), 3);
    }

    #[test]
    fn a_world_is_started_once_the_hub_is_back_from_its_update() {
        let updating = Canned::error(503, "updating", "The hub is restarting.");
        let mut answers = vec![updating.clone(), running()];
        answers.extend(vec![updating; 20]);
        let hub = TestHub::start(answers);
        fn online(_: &str) -> ServerStatus {
            ServerStatus::Online {
                players: 0,
                max_players: 10,
                latency: Duration::from_millis(5),
            }
        }
        let ask = |timeout| {
            block_on(start_and_wait(
                &HubClient::new(&hub.url),
                &hub.url,
                "tok",
                &join(),
                (StatusProbe(online), AddressResolver(local)),
                timeout,
                &AtomicBool::new(false),
            ))
        };
        assert_eq!(
            ask(Duration::from_secs(10)),
            Ok((
                "play.example:25000".to_string(),
                "127.0.0.1:25000".parse().unwrap()
            ))
        );
        assert_eq!(hub.requests().len(), 2);
        // a restart longer than the wait is said, in the hub's words
        assert_eq!(
            ask(Duration::from_millis(600)),
            Err(ConnectError::HostedWorldFailed(
                "The hub is restarting.".into()
            ))
        );
    }

    /// How many times `counted` was asked.
    static COUNTED: AtomicUsize = AtomicUsize::new(0);

    fn counted(_: &str) -> ServerStatus {
        COUNTED.fetch_add(1, Ordering::SeqCst);
        ServerStatus::Offline
    }

    #[test]
    fn a_cancelled_start_stops_asking_the_world() {
        let hub = TestHub::start(vec![running()]);
        let start = HostedStart::ready(Err(ConnectError::NoAnswer));
        let cancel = Arc::clone(&start.cancel);
        // the session is cancelled: the start is dropped with it
        drop(start);
        let began = Instant::now();
        let result = block_on(start_and_wait(
            &HubClient::new(&hub.url),
            &hub.url,
            "tok",
            &join(),
            (StatusProbe(counted), AddressResolver(local)),
            Duration::from_secs(10),
            &cancel,
        ));
        assert!(matches!(result, Err(ConnectError::NoConnection(_))));
        assert_eq!(COUNTED.load(Ordering::SeqCst), 0);
        assert!(began.elapsed() < POLL_EVERY, "{:?}", began.elapsed());
    }

    #[test]
    fn a_hub_that_cannot_be_reached_is_named() {
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let hub = format!("http://127.0.0.1:{port}");
        let result = block_on(start_and_wait(
            &HubClient::new(&hub),
            &hub,
            "tok",
            &join(),
            (StatusProbe(offline), AddressResolver(local)),
            Duration::from_secs(1),
            &AtomicBool::new(false),
        ));
        assert_eq!(
            result,
            Err(ConnectError::HostedWorldFailed(format!(
                "Cannot reach the Rustcraft account service at 127.0.0.1:{port}."
            )))
        );
    }

    fn app_waiting(result: Result<(String, SocketAddr), ConnectError>) -> App {
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<GameState>()
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::Initial,
                connect_token: None,
            })
            .insert_resource(SessionOrigin::Server {
                name: "Home".into(),
                ip: String::new(),
                address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                realm: Some(Uuid::from_u128(10)),
                network: None,
            })
            .insert_resource(HostedStart::ready(result))
            .add_systems(
                Update,
                wait_for_hosted_world.run_if(resource_exists::<HostedStart>),
            );
        app
    }

    #[test]
    fn the_answering_world_becomes_the_server_of_the_session() {
        let address: SocketAddr = "127.0.0.1:25002".parse().unwrap();
        let mut app = app_waiting(Ok(("play.example:25002".into(), address)));
        app.update();
        assert_eq!(
            app.world().resource::<TargetServer>().address,
            Some(address)
        );
        assert!(!app.world().contains_resource::<HostedStart>());
        let SessionOrigin::Server {
            ip, address: at, ..
        } = app.world().resource::<SessionOrigin>()
        else {
            panic!("not a server");
        };
        assert_eq!((ip.as_str(), *at), ("play.example:25002", address));
        assert_eq!(app.world().resource::<TargetServer>().connect_token, None);
    }

    #[test]
    fn the_connect_token_of_the_hub_goes_to_the_connection() {
        let address: SocketAddr = "127.0.0.1:25002".parse().unwrap();
        let mut app = app_waiting(Ok(("play.example:25002".into(), address)));
        let token = TokenSlot::default();
        app.world_mut().resource_mut::<HostedStart>().connect_token = token.clone();
        // the thread that asked the hub put it there
        *token.lock().unwrap() = Some(vec![1, 2, 3]);
        app.update();
        let target = app.world().resource::<TargetServer>();
        assert_eq!(target.address, Some(address));
        assert_eq!(target.connect_token, Some(vec![1, 2, 3]));
    }

    #[test]
    fn a_world_that_did_not_start_ends_the_session_with_why() {
        let error = ConnectError::HostedWorldFailed("No.".into());
        let mut app = app_waiting(Err(error.clone()));
        app.update();
        let end = app
            .world()
            .resource::<crate::network::session::SessionEnd>();
        assert_eq!(end.error, Some(error));
        assert_eq!(app.world().resource::<TargetServer>().address, None);
    }
}
