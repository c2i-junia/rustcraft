//! Joining the official network from the main menu: the hub is asked where its lobby is
//! (`GET /v1/network`), again every `LOBBY_POLL` while it answers that the lobby starts, then the
//! status port of the lobby is waited for as for a hosted world, all on a thread while the
//! connecting card shows "Joining the official server...". The session is one of the official
//! network (`NetworkSession`): it learns its lobby, and the host its transfers may go to, from
//! the hub's answer (Decision 3).

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use rustcraft_protocol::api::{ErrorCode, NetworkLobby, RealmAddress};

use super::address::AddressResolver;
use super::hosted::{typed_address, wait_until_online, HostedStart, TokenSlot, START_TIMEOUT};
use super::session::{ConnectError, Hop, NetworkFailure, NetworkSession, SessionOrigin};
use super::status::StatusProbe;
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

/// Asks the hub where the lobby is, every `poll` while it starts, for `timeout` at most: the
/// lobby as `host:port`, and the connect token of the hub to join it, if any. Gives up once
/// `cancel` is set. Blocks: call it from a thread.
pub fn find_lobby(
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
        let status = client
            .network(session)
            .map_err(|error| failure_of(error, hub))?;
        match status.lobby {
            NetworkLobby::Address(address) => {
                return Ok((typed_address(&address), token_of(&address)?))
            }
            NetworkLobby::Pending(_) => {}
        }
        if Instant::now() + poll >= deadline {
            return Err(ConnectError::NetworkFailed(NetworkFailure::NotStarted));
        }
        thread::sleep(poll.saturating_sub(asked.elapsed()));
    }
}

/// Finds the lobby (`find_lobby`), then waits for its status port, for `timeout` in all. The
/// connect token of the hub is put in `token`.
fn find_and_wait(
    client: &HubClient,
    hub: &str,
    session: &str,
    seams: (StatusProbe, AddressResolver),
    timeout: Duration,
    (cancel, token): (&AtomicBool, &TokenSlot),
) -> Result<(String, SocketAddr), ConnectError> {
    let started = Instant::now();
    let (lobby, connect_token) = find_lobby(client, hub, session, (LOBBY_POLL, timeout), cancel)?;
    info!("The hub sends the player to the lobby {lobby}");
    if let Ok(mut slot) = token.lock() {
        *slot = connect_token;
    }
    let left = timeout.saturating_sub(started.elapsed());
    wait_until_online(&lobby, seams, left, cancel).map_err(|error| match error {
        ConnectError::HostedWorldFailed(_) => {
            ConnectError::NetworkFailed(NetworkFailure::NotStarted)
        }
        error => error,
    })
}

/// The start of a session on a lobby of the official network with the account `file`: the hub
/// is asked for one (`find_and_wait`), for `timeout`, and the session joins it with the connect
/// token the hub gave.
pub(crate) fn lobby_start(
    file: &AccountFile,
    seams: (StatusProbe, AddressResolver),
    timeout: Duration,
) -> HostedStart {
    let (client, hub, session) = (
        HubClient::new(&file.hub),
        file.hub.clone(),
        file.session.clone(),
    );
    let token = TokenSlot::default();
    let slot = token.clone();
    HostedStart::on_thread(Some(file.account), move |cancel| {
        find_and_wait(&client, &hub, &session, seams, timeout, (cancel, &slot))
    })
    .with_token(token)
}

/// Opens a session of the official network with the account `file`: the connecting card shows
/// while the hub finds the lobby and the lobby starts, then the session joins it. Stands down
/// when the game already leaves the menus this frame.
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
    commands.insert_resource(lobby_start(file, seams, START_TIMEOUT));
    commands.insert_resource(SessionOrigin::Server {
        name: crate::i18n::tr(OFFICIAL_SERVER).to_string(),
        ip: String::new(),
        address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        realm: None,
        // the lobby and its host come with the hub's answer (`wait_for_hosted_world`)
        network: Some(NetworkSession {
            host: String::new(),
            lobby: String::new(),
            hop: Hop::Opened,
        }),
    });
    target.address = None;
    target.state = TargetServerState::Initial;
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
        find_lobby(
            &HubClient::new(hub),
            hub,
            "tok",
            (Duration::from_millis(50), timeout),
            &AtomicBool::new(false),
        )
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
    fn each_refusal_of_the_hub_is_told_apart() {
        let hub = TestHub::start(vec![
            Canned::error(503, "no_free_slot", "Full."),
            Canned::error(503, "updating", "The hub is updating."),
            Canned::error(401, "unauthorized", "Log in again."),
            Canned::error(403, "forbidden", "Your account is suspended."),
        ]);
        let timeout = Duration::from_secs(5);
        assert_eq!(
            ask(&hub.url, timeout),
            Err(ConnectError::NetworkFailed(NetworkFailure::NoFreeSlot))
        );
        assert_eq!(
            ask(&hub.url, timeout),
            Err(ConnectError::NetworkFailed(NetworkFailure::Updating))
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
