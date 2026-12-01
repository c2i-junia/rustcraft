//! Following a server to another one (`ServerToClientMessage::Transfer`), in a session of the
//! official network only (Decision 3): the client leaves the server it is on, as a cancel would,
//! and opens a new session on the other one at once, which the connecting card shows as
//! "Changing servers...". The new session waits for the status port of the server as for a
//! hosted world (`HostedStart::waiting`), then joins with the usual proof, bound to the address
//! it was sent to, and with the connect token of the hub the transfer carried: the servers of
//! the official network let in only the players the hub placed there (`rustcraft_protocol::
//! netcode`). A transfer that fails goes back to the lobby once, then to the error card; with
//! an account, the hub is asked for a lobby again, and a token to join it.
//!
//! A session of the official network is opened by `open_network_session`; anywhere else, a
//! transfer is ignored and logged.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bevy::prelude::*;
use rustcraft_protocol::normalize_address;

use super::address::AddressResolver;
use super::hosted::{HostedStart, START_TIMEOUT};
use super::session::{Hop, NetworkSession, SessionEnd, SessionOrigin};
use super::status::StatusProbe;
use super::{TargetServer, TargetServerState};
use crate::account::Account;
use crate::state::GameState;
use crate::ui::menus::MenuState;

/// How long a server a player is transferred to has to answer on its status port.
pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a server a player is transferred to has to answer (`TRANSFER_TIMEOUT`); the tests
/// shorten it.
#[derive(Resource, Clone, Copy, Debug)]
pub struct TransferTimeout(pub Duration);

impl Default for TransferTimeout {
    fn default() -> Self {
        Self(TRANSFER_TIMEOUT)
    }
}

/// The session to open on the next frame of the menus, which then open no screen: the game was
/// left for another server of the official network. `address` is `host:port`.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct PendingTransfer {
    pub name: String,
    pub address: String,
    pub network: NetworkSession,
    /// The connect token of the hub to join the server at `address`, in bytes.
    pub connect_token: Option<Vec<u8>>,
}

/// The host of `address`, `host:port` as `normalize_address` writes it.
pub(crate) fn host_of(address: &str) -> &str {
    address.rsplit_once(':').map_or(address, |(host, _)| host)
}

/// Opens a session of the official network called `name` on its lobby at `lobby` (`host:port`,
/// as the hub announced it): the connecting card shows while its status port does not answer,
/// for `START_TIMEOUT`, then the session joins it with the account's proof. Only this session
/// follows the transfers of its servers, and only to the host of `lobby`. Stands down when the
/// game already leaves the menus this frame. `Err` when `lobby` is not an address.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the e2e tests open a session on a lobby directly; the game joins the network by \
                  `official::join_official_network`"
    )
)]
pub fn open_network_session(
    name: &str,
    lobby: &str,
    seams: (StatusProbe, AddressResolver),
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) -> Result<(), String> {
    let lobby = normalize_address(lobby).ok_or_else(|| format!("{lobby} is not an address"))?;
    let network = NetworkSession {
        host: host_of(&lobby).to_string(),
        lobby: lobby.clone(),
        hop: Hop::Opened,
    };
    let transfer = PendingTransfer {
        name: name.to_string(),
        address: lobby,
        network,
        connect_token: None,
    };
    let start = HostedStart::waiting(&transfer.address, seams, START_TIMEOUT, None);
    open_hop(&transfer, start, target, commands, (game, menu));
    Ok(())
}

/// Opens the session of `hop`: waits for its server (`start`), then joins it.
fn open_hop(
    hop: &PendingTransfer,
    start: HostedStart,
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    info!(
        "Joining {} of the official network at {} ({:?})",
        hop.name, hop.address, hop.network.hop
    );
    commands.insert_resource(start);
    commands.insert_resource(SessionOrigin::Server {
        name: hop.name.clone(),
        ip: String::new(),
        address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        realm: None,
        network: Some(hop.network.clone()),
    });
    target.address = None;
    target.state = TargetServerState::Initial;
    game.set(GameState::PreGameLoading);
    menu.set(MenuState::Disabled);
}

/// Where the session `origin` goes when its server sends it to `address`, with the connect token
/// `connect_token`: the transfer to open, or why it is ignored (Decision 3).
pub fn transfer_of(
    origin: &SessionOrigin,
    address: &str,
    connect_token: Option<Vec<u8>>,
) -> Result<PendingTransfer, String> {
    let Some(network) = origin.network() else {
        return Err("the session is not one of the official network".into());
    };
    let address = normalize_address(address).ok_or_else(|| "it is not an address".to_string())?;
    if host_of(&address) != network.host {
        return Err(format!("its host is not {}", network.host));
    }
    Ok(PendingTransfer {
        name: origin.name().to_string(),
        address,
        network: NetworkSession {
            hop: Hop::Transferred,
            ..network.clone()
        },
        connect_token,
    })
}

/// The way back to the lobby of a session that failed after a transfer, once: `None` for any
/// other end, which shows as it is.
pub fn back_to_lobby(end: &SessionEnd) -> Option<PendingTransfer> {
    end.error.as_ref()?;
    let network = end.origin.network()?;
    (network.hop == Hop::Transferred).then(|| PendingTransfer {
        name: end.origin.name().to_string(),
        address: network.lobby.clone(),
        network: NetworkSession {
            hop: Hop::BackToLobby,
            ..network.clone()
        },
        // the token of the lobby was used: `start_pending_transfer` asks the hub for another
        connect_token: None,
    })
}

/// Follows a transfer the server of the session sent, or logs why it is ignored: the game (or
/// the loading) is left for the menus, which open no screen (`PendingTransfer`) and open the
/// session on the other server at once. Stands down while the session already ends this frame.
pub(crate) fn follow_transfer(
    (address, connect_token): (&str, Option<Vec<u8>>),
    origin: &SessionOrigin,
    commands: &mut Commands,
    game: &mut NextState<GameState>,
) {
    // the address comes from a server: shown cut short
    let shown: String = address.chars().take(80).collect();
    match transfer_of(origin, address, connect_token) {
        Ok(transfer) => {
            if !matches!(game, NextState::Unchanged) {
                return;
            }
            info!("The server sends the player to {}", transfer.address);
            commands.insert_resource(transfer);
            game.set(GameState::Menu);
        }
        Err(reason) => warn!("Ignoring a transfer to {shown:?}: {reason}"),
    }
}

/// Turns the end of a session that failed after a transfer into the way back to its lobby, once,
/// before the menus read it. Runs as the menus open.
pub fn retry_the_lobby(end: Option<Res<SessionEnd>>, mut commands: Commands) {
    let Some(back) = end.as_deref().and_then(back_to_lobby) else {
        return;
    };
    warn!(
        "The transfer failed ({:?}), back to the lobby {}",
        end.map(|end| end.error.clone()),
        back.address
    );
    commands.remove_resource::<SessionEnd>();
    commands.insert_resource(back);
}

/// Opens the session of the transfer the menus were entered for. Back to the lobby with an
/// account, the hub is asked for a lobby, and a connect token to join it, as the Official
/// server button does: the token of the first one was used.
#[allow(clippy::too_many_arguments)]
pub fn start_pending_transfer(
    transfer: Res<PendingTransfer>,
    seams: (Res<StatusProbe>, Res<AddressResolver>),
    timeout: Res<TransferTimeout>,
    account: Option<Res<Account>>,
    mut target: ResMut<TargetServer>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    commands.remove_resource::<PendingTransfer>();
    let seams = (*seams.0, *seams.1);
    let start = match account.as_deref() {
        Some(Account::LoggedIn(file))
            if transfer.network.hop == Hop::BackToLobby && transfer.connect_token.is_none() =>
        {
            super::official::lobby_start(file, seams, START_TIMEOUT)
        }
        _ => HostedStart::waiting(
            &transfer.address,
            seams,
            timeout.0,
            transfer.connect_token.clone(),
        ),
    };
    open_hop(
        &transfer,
        start,
        &mut target,
        &mut commands,
        (&mut game, &mut menu),
    );
}

/// The transfers: followed from the menus, entered for them.
pub fn transfer_plugin(app: &mut App) {
    app.init_resource::<TransferTimeout>().add_systems(
        Update,
        start_pending_transfer
            .run_if(in_state(GameState::Menu))
            .run_if(resource_exists::<PendingTransfer>),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::session::ConnectError;

    fn network(hop: Hop) -> SessionOrigin {
        SessionOrigin::Server {
            name: "Official server".into(),
            ip: "play.example:25001".into(),
            address: "127.0.0.1:25001".parse().unwrap(),
            realm: None,
            network: Some(NetworkSession {
                host: "play.example".into(),
                lobby: "play.example:25000".into(),
                hop,
            }),
        }
    }

    #[test]
    fn a_transfer_is_followed_in_the_official_network_to_its_host_only() {
        let transfer =
            transfer_of(&network(Hop::Opened), "Play.Example:25003", Some(vec![7])).unwrap();
        assert_eq!(transfer.address, "play.example:25003");
        assert_eq!(transfer.connect_token, Some(vec![7]));
        assert_eq!(transfer.name, "Official server");
        assert_eq!(transfer.network.hop, Hop::Transferred);
        assert_eq!(transfer.network.lobby, "play.example:25000");

        assert!(transfer_of(&network(Hop::Opened), "evil.example:25003", None).is_err());
        assert!(transfer_of(&network(Hop::Opened), "play.example.evil:1", None).is_err());
        assert!(transfer_of(&network(Hop::Opened), "not an address", None).is_err());
        let plain = SessionOrigin::Server {
            name: "Friends".into(),
            ip: "play.example:25000".into(),
            address: "127.0.0.1:25000".parse().unwrap(),
            realm: None,
            network: None,
        };
        assert!(transfer_of(&plain, "play.example:25003", None).is_err());
        let world = SessionOrigin::World {
            name: "Survie".into(),
        };
        assert!(transfer_of(&world, "play.example:25003", None).is_err());
    }

    #[test]
    fn a_failed_transfer_goes_back_to_the_lobby_once() {
        let end = |hop, error| SessionEnd {
            origin: network(hop),
            error,
        };
        let back = back_to_lobby(&end(Hop::Transferred, Some(ConnectError::NoAnswer))).unwrap();
        assert_eq!(back.address, "play.example:25000");
        assert_eq!(back.network.hop, Hop::BackToLobby);
        // a cancel is no failure; the lobby itself failing ends the session
        assert_eq!(back_to_lobby(&end(Hop::Transferred, None)), None);
        let failed = Some(ConnectError::NoAnswer);
        assert_eq!(back_to_lobby(&end(Hop::BackToLobby, failed.clone())), None);
        assert_eq!(back_to_lobby(&end(Hop::Opened, failed)), None);
    }
}
