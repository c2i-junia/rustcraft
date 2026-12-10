//! Joining the official network from the main menu: the hub is asked where its lobby is
//! (`GET /v1/network`), again every `LOBBY_POLL` while it answers that the lobby starts or that
//! it restarts on a new version, then the status port of the lobby is waited for as for a hosted
//! world, all on a thread (a task of the event loop in a page) while the connecting card shows
//! "Joining the official server...". The session is one of the official network
//! (`NetworkSession`): it learns its lobby, and the host its transfers may go to, from the hub's
//! answer (Decision 3).

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use web_time::{Duration, Instant};

use bevy::prelude::*;
use rustcraft_protocol::api::{ErrorCode, NetworkLobby, RealmAddress};

use super::address::AddressResolver;
use super::hosted::{
    hand_over, typed_address, wait_until_online, HostedStart, TokenSlot, START_TIMEOUT,
};
use super::prefetch::{OfficialPrefetch, Prepared};
use super::session::{ConnectError, Hop, NetworkFailure, NetworkSession, SessionOrigin};
use super::status::{pause, StatusProbe};
use super::{TargetServer, TargetServerState};
use crate::account::file::AccountFile;
use crate::account::hub::{HubClient, HubError};
use crate::state::GameState;
use crate::ui::menus::MenuState;

/// How often the hub is asked again while the lobby starts.
pub const LOBBY_POLL: Duration = Duration::from_secs(2);
/// The name of the session, on the connecting card and the error card.
pub const OFFICIAL_SERVER: &str = "home.official";

/// What the player is told of a call to the hub at `hub` that failed.
fn failure_of(error: HubError, hub: &str) -> ConnectError {
    let failure = match error {
        error if error.is_unauthorized() => return ConnectError::HubSessionEnded,
        HubError::Api {
            code: ErrorCode::NoFreeSlot,
            ..
        } => NetworkFailure::NoFreeSlot,
        HubError::Api {
            code: ErrorCode::Updating,
            ..
        } => NetworkFailure::Updating,
        HubError::Unreachable(_) => {
            let host = hub.split_once("://").map_or(hub, |(_, rest)| rest);
            NetworkFailure::Unreachable(host.trim_end_matches('/').to_string())
        }
        HubError::Api { message, .. } => NetworkFailure::Refused(message),
        error @ HubError::Malformed(_) => NetworkFailure::Refused(error.to_string()),
    };
    ConnectError::NetworkFailed(failure)
}

/// The connect token of a place the hub gave, in bytes: `None` when it gave none, for a lobby
/// that runs without the authenticated transport.
pub(crate) fn token_of(address: &RealmAddress) -> Result<Option<Vec<u8>>, ConnectError> {
    let Some(text) = &address.connect_token else {
        return Ok(None);
    };
    match rustcraft_protocol::netcode::decode_token(text) {
        Some(bytes) => Ok(Some(bytes)),
        None => Err(ConnectError::NetworkFailed(NetworkFailure::Refused(
            "The hub sent a connect token that is not one.".into(),
        ))),
    }
}

/// Asks the hub where the lobby is, every `poll` while it starts, or while the hub restarts on a
/// new version (`updating`, for seconds), for `timeout` at most: the lobby as `host:port`, and
/// the connect token of the hub to join it, if any. Gives up once `cancel` is set. Blocks its
/// thread on the desktop: run it with `InFlight::spawn_async`.
pub async fn find_lobby(
    client: &HubClient,
    hub: &str,
    session: &str,
    (poll, timeout): (Duration, Duration),
    cancel: &AtomicBool,
) -> Result<(String, Option<Vec<u8>>), ConnectError> {
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(ConnectError::NoConnection(
                "the session was cancelled".into(),
            ));
        }
        let asked = Instant::now();
        let answer = client.network(session).await;
        let last = Instant::now() + poll >= deadline;
        match answer {
            Ok(status) => match status.lobby {
                NetworkLobby::Address(address) => {
                    return Ok((typed_address(&address), token_of(&address)?))
                }
                NetworkLobby::Pending(_) if last => {
                    return Err(ConnectError::NetworkFailed(NetworkFailure::NotStarted))
                }
                NetworkLobby::Pending(_) => {}
            },
            Err(HubError::Api {
                code: ErrorCode::Updating,
                ..
            }) if !last => info!("The hub restarts on a new version: asking again"),
            Err(error) => return Err(failure_of(error, hub)),
        }
        pause(poll.saturating_sub(asked.elapsed())).await;
    }
}

/// Where the time the hub gave the lobby is put once it did: its connect token lives 60 s from
/// then.
pub(crate) type FetchedAt = Arc<Mutex<Option<Instant>>>;

/// Finds the lobby (`find_lobby`), then waits for its status port, for `timeout` in all. The
/// connect token of the hub is put in `token`, and the time it came in `fetched`.
async fn find_and_wait(
    client: &HubClient,
    hub: &str,
    session: &str,
    seams: (StatusProbe, AddressResolver),
    timeout: Duration,
    (cancel, token, fetched): (&AtomicBool, &TokenSlot, &FetchedAt),
) -> Result<(String, SocketAddr), ConnectError> {
    let started = Instant::now();
    let (lobby, connect_token) =
        find_lobby(client, hub, session, (LOBBY_POLL, timeout), cancel).await?;
    info!(
        "The hub sends the player to the lobby {lobby} after {:?}",
        started.elapsed()
    );
    if let Ok(mut slot) = token.lock() {
        *slot = connect_token;
    }
    if let Ok(mut at) = fetched.lock() {
        *at = Some(Instant::now());
    }
    let left = timeout.saturating_sub(started.elapsed());
    let answered = wait_until_online(&lobby, seams, left, cancel)
        .await
        .map_err(|error| match error {
            ConnectError::HostedWorldFailed(_) => {
                ConnectError::NetworkFailed(NetworkFailure::NotStarted)
            }
            error => error,
        });
    info!(
        "The lobby {lobby} answered ({}) {:?} after the hub was asked",
        if answered.is_ok() { "online" } else { "failed" },
        started.elapsed()
    );
    answered
}

/// The start of a session on a lobby of the official network with the account `file`: the hub
/// is asked for one (`find_and_wait`), for `timeout`, and the session joins it with the connect
/// token the hub gave.
pub(crate) fn lobby_start(
    file: &AccountFile,
    seams: (StatusProbe, AddressResolver),
    timeout: Duration,
) -> HostedStart {
    lobby_start_timed(file, seams, timeout).0
}

/// `lobby_start`, with where the time the hub gave the lobby is put.
pub(crate) fn lobby_start_timed(
    file: &AccountFile,
    seams: (StatusProbe, AddressResolver),
    timeout: Duration,
) -> (HostedStart, FetchedAt) {
    let (client, hub, session) = (
        HubClient::new(&file.hub),
        file.hub.clone(),
        file.session.clone(),
    );
    let (token, fetched) = (TokenSlot::default(), FetchedAt::default());
    let (slot, at) = (token.clone(), fetched.clone());
    let start = HostedStart::on_task(Some(file.account), move |cancel| async move {
        find_and_wait(
            &client,
            &hub,
            &session,
            seams,
            timeout,
            (&cancel, &slot, &at),
        )
        .await
    })
    .with_token(token);
    (start, fetched)
}

/// Opens a session of the official network with the account `file`: the connecting card shows
/// while the hub finds the lobby and the lobby starts, then the session joins it. A join
/// prepared behind the Multiplayer screen (`OfficialPrefetch`) is used instead when it is fresh:
/// the session connects at once; or adopted while it is under way. Stands down when the game
/// already leaves the menus this frame.
pub fn join_official_network(
    file: &AccountFile,
    seams: (StatusProbe, AddressResolver),
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    info!("Joining the official network of {}", file.hub);
    let mut origin = SessionOrigin::Server {
        name: crate::i18n::tr(OFFICIAL_SERVER).to_string(),
        ip: String::new(),
        address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        realm: None,
        // the lobby and its host come with the hub's answer (`hand_over`)
        network: Some(NetworkSession {
            host: String::new(),
            lobby: String::new(),
            hop: Hop::Opened,
        }),
    };
    target.address = None;
    target.state = TargetServerState::Initial;
    let file = file.clone();
    commands.queue(move |world: &mut World| {
        let prepared = world
            .get_resource_mut::<OfficialPrefetch>()
            .map_or(Prepared::Nothing, |mut prefetch| {
                prefetch.take_for(&file, Instant::now())
            });
        match prepared {
            Prepared::Ready(join) => {
                info!(
                    "Joining the lobby {} prepared {:?} ago",
                    join.typed,
                    join.fetched.elapsed()
                );
                let mut target = world.resource_mut::<TargetServer>();
                hand_over(
                    &mut origin,
                    &mut target,
                    (join.typed, join.resolved),
                    join.connect_token,
                );
            }
            Prepared::InFlight(start) => {
                info!("Joining with the lobby being found in the background");
                world.insert_resource(start);
            }
            Prepared::Nothing => world.insert_resource(lobby_start(&file, seams, START_TIMEOUT)),
        }
        world.insert_resource(origin);
    });
    game.set(GameState::PreGameLoading);
    menu.set(MenuState::Disabled);
}

/// Opens a session of the official network on the server at `address`, with the connect token
/// the hub gave with it (the lobby or the game of a friend, `JoinTicket::Network`): the
/// connecting card shows while its status port is waited for, as after a transfer. Stands down
/// when the game already leaves the menus this frame.
pub fn join_network_at(
    address: &RealmAddress,
    seams: (StatusProbe, AddressResolver),
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    let typed = typed_address(address);
    info!("Joining the official network at {typed}");
    let token = token_of(address).unwrap_or_else(|error| {
        warn!("The hub sent a connect token that is not one: {error:?}");
        None
    });
    let origin = SessionOrigin::Server {
        name: crate::i18n::tr(OFFICIAL_SERVER).to_string(),
        ip: String::new(),
        address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        realm: None,
        // the server joined counts as the lobby: a transfer that fails comes back to it
        network: Some(NetworkSession {
            host: String::new(),
            lobby: String::new(),
            hop: Hop::Opened,
        }),
    };
    target.address = None;
    target.state = TargetServerState::Initial;
    commands.insert_resource(HostedStart::waiting(&typed, seams, START_TIMEOUT, token));
    commands.insert_resource(origin);
    game.set(GameState::PreGameLoading);
    menu.set(MenuState::Disabled);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::test_hub::{Canned, TestHub};

    const STARTING: &str = r#"{"lobby":"starting","games":[]}"#;
    const READY: &str = r#"{"lobby":{"host":"play.example","port":25000},"games":[]}"#;

    fn ask(hub: &str, timeout: Duration) -> Result<String, ConnectError> {
        ask_with_token(hub, timeout).map(|(lobby, _)| lobby)
    }

    fn ask_with_token(
        hub: &str,
        timeout: Duration,
    ) -> Result<(String, Option<Vec<u8>>), ConnectError> {
        bevy::tasks::block_on(find_lobby(
            &HubClient::new(hub),
            hub,
            "tok",
            (Duration::from_millis(50), timeout),
            &AtomicBool::new(false),
        ))
    }

    mod prepared {
        use web_time::Instant;

        use bevy::ecs::system::RunSystemOnce;
        use bevy::state::app::StatesPlugin;
        use rustcraft_protocol::api::AccountSummary;
        use uuid::Uuid;

        use super::*;
        use crate::network::address::ServerAddress;
        use crate::network::prefetch::{PreparedJoin, FRESH_FOR};

        fn account(hub: &str) -> AccountFile {
            let summary = AccountSummary {
                id: Uuid::from_u128(1),
                username: "Steve".into(),
            };
            AccountFile::new(hub, &summary, "tok".into())
        }

        fn offline(_: &str) -> crate::network::status::ServerStatus {
            crate::network::status::ServerStatus::Offline
        }

        fn local(address: &ServerAddress) -> std::io::Result<SocketAddr> {
            Ok(SocketAddr::from(([127, 0, 0, 1], address.port)))
        }

        /// Joins the official network with a prefetch holding a join prepared `age` ago.
        fn join_prepared(age: Duration) -> App {
            let file = account("http://127.0.0.1:1");
            let join = PreparedJoin {
                typed: "play.example:25000".into(),
                resolved: "127.0.0.1:25000".parse().unwrap(),
                connect_token: Some(vec![1, 2, 3]),
                fetched: Instant::now() - age,
            };
            let mut app = App::new();
            app.add_plugins(StatesPlugin)
                .init_state::<GameState>()
                .insert_resource(NextState::<MenuState>::Unchanged)
                .insert_resource(TargetServer {
                    address: None,
                    username: None,
                    session_token: None,
                    state: TargetServerState::Initial,
                    connect_token: None,
                })
                .insert_resource(OfficialPrefetch::holding(&file, join));
            app.world_mut()
                .run_system_once(
                    move |mut target: ResMut<TargetServer>,
                          mut commands: Commands,
                          mut game: ResMut<NextState<GameState>>,
                          mut menu: ResMut<NextState<MenuState>>| {
                        join_official_network(
                            &file,
                            (StatusProbe(offline), AddressResolver(local)),
                            &mut target,
                            &mut commands,
                            (&mut game, &mut menu),
                        );
                    },
                )
                .unwrap();
            app
        }

        #[test]
        fn a_fresh_prepared_join_connects_at_once_without_the_hub() {
            let app = join_prepared(Duration::from_secs(5));
            let target = app.world().resource::<TargetServer>();
            assert_eq!(target.address, Some("127.0.0.1:25000".parse().unwrap()));
            assert_eq!(target.connect_token, Some(vec![1, 2, 3]));
            assert!(!app.world().contains_resource::<HostedStart>());
            assert_eq!(
                app.world().resource::<SessionOrigin>().network(),
                Some(&NetworkSession {
                    host: "play.example".into(),
                    lobby: "play.example:25000".into(),
                    hop: Hop::Opened,
                })
            );
        }

        #[test]
        fn a_stale_prepared_join_is_not_used() {
            let app = join_prepared(FRESH_FOR + Duration::from_secs(1));
            assert_eq!(app.world().resource::<TargetServer>().address, None);
            // the hub is asked, as without one
            assert!(app.world().contains_resource::<HostedStart>());
        }
    }

    #[test]
    fn the_connect_token_of_the_hub_comes_with_the_lobby() {
        let hub = TestHub::start(vec![
            Canned::ok(
                r#"{"lobby":{"host":"play.example","port":25000,"connect_token":"AQID"},"games":[]}"#,
            ),
            Canned::ok(READY),
            Canned::ok(
                r##"{"lobby":{"host":"play.example","port":25000,"connect_token":"#!"},"games":[]}"##,
            ),
        ]);
        let timeout = Duration::from_secs(5);
        assert_eq!(
            ask_with_token(&hub.url, timeout),
            Ok(("play.example:25000".into(), Some(vec![1, 2, 3])))
        );
        assert_eq!(
            ask_with_token(&hub.url, timeout),
            Ok(("play.example:25000".into(), None))
        );
        assert!(matches!(
            ask_with_token(&hub.url, timeout),
            Err(ConnectError::NetworkFailed(NetworkFailure::Refused(_)))
        ));
    }

    #[test]
    fn the_hub_is_asked_again_while_the_lobby_starts() {
        let hub = TestHub::start(vec![
            Canned::ok(STARTING),
            Canned::ok(STARTING),
            Canned::ok(READY),
        ]);
        assert_eq!(
            ask(&hub.url, Duration::from_secs(10)),
            Ok("play.example:25000".into())
        );
        let requests = hub.requests();
        assert_eq!(requests.len(), 3);
        assert!(requests
            .iter()
            .all(|r| r.path == "/v1/network" && r.header("authorization") == Some("Bearer tok")));
    }

    #[test]
    fn a_lobby_that_never_starts_is_given_up() {
        let hub = TestHub::start(vec![Canned::ok(STARTING); 20]);
        assert_eq!(
            ask(&hub.url, Duration::from_millis(200)),
            Err(ConnectError::NetworkFailed(NetworkFailure::NotStarted))
        );
    }

    #[test]
    fn the_hub_is_asked_again_while_it_restarts_on_a_new_version() {
        let updating = Canned::error(503, "updating", "The hub is restarting.");
        let mut answers = vec![updating.clone(), updating.clone(), Canned::ok(READY)];
        answers.extend(vec![updating; 20]);
        let hub = TestHub::start(answers);
        assert_eq!(
            ask(&hub.url, Duration::from_secs(10)),
            Ok("play.example:25000".into())
        );
        assert_eq!(hub.requests().len(), 3);
        // a restart longer than the wait is said
        assert_eq!(
            ask(&hub.url, Duration::from_millis(200)),
            Err(ConnectError::NetworkFailed(NetworkFailure::Updating))
        );
    }

    #[test]
    fn each_refusal_of_the_hub_is_told_apart() {
        let hub = TestHub::start(vec![
            Canned::error(503, "no_free_slot", "Full."),
            Canned::error(401, "unauthorized", "Log in again."),
            Canned::error(403, "forbidden", "Your account is suspended."),
        ]);
        let timeout = Duration::from_secs(5);
        assert_eq!(
            ask(&hub.url, timeout),
            Err(ConnectError::NetworkFailed(NetworkFailure::NoFreeSlot))
        );
        assert_eq!(ask(&hub.url, timeout), Err(ConnectError::HubSessionEnded));
        assert_eq!(
            ask(&hub.url, timeout),
            Err(ConnectError::NetworkFailed(NetworkFailure::Refused(
                "Your account is suspended.".into()
            )))
        );
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        assert_eq!(
            ask(&format!("http://127.0.0.1:{port}/"), timeout),
            Err(ConnectError::NetworkFailed(NetworkFailure::Unreachable(
                format!("127.0.0.1:{port}")
            )))
        );
    }
}
