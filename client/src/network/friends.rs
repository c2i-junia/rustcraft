//! Worlds opened from solo to friends, through the relay of the hub
//! (`rustcraft_protocol::relay`). The host's game asks the hub for a session and runs a
//! [`HostBridge`] between the relay and its integrated server, which it tells the world is open
//! (`shared::SoloHost`); a friend's game turns the code into a guest token and runs a
//! [`GuestBridge`], whose address on 127.0.0.1 its session connects to as to any server. The
//! calls to the hub and the start of the bridges, which resolves the relay's host, run on
//! threads. A page, which has neither socket nor thread for a bridge, reaches the relay through
//! the hub's gateway and frames its packets for it itself ([`GuestLink`], `network::gateway`).

use std::net::SocketAddr;

use bevy::prelude::*;
use rustcraft_protocol::api::{ErrorCode, HostingGuest, HostingSession};
#[cfg(not(target_arch = "wasm32"))]
use rustcraft_protocol::relay::bridge::GuestBridge;
use rustcraft_protocol::relay::bridge::{GuestLinkState, HostBridge};
use rustcraft_protocol::relay::punch::Route;
use rustcraft_protocol::relay::{format_code, RelayToken};
use uuid::Uuid;

use super::session::SessionOrigin;
use super::status::InFlight;
use super::LocalSoloHost;
use super::TargetServer;
use crate::account::file::AccountFile;
use crate::account::hub::{hub_message, HubClient, HubError};
use crate::account::Account;
use crate::i18n::{tr, trf};
use crate::state::GameState;
use crate::ui::assets::load_font;
use crate::ui::menus::multi::join_server;
use crate::ui::menus::servers::ServerItem;
use crate::ui::menus::MenuState;
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The world of the session as its friends see it: closed, being opened, or open with its code.
#[derive(Resource, Default)]
pub enum FriendsHosting {
    #[default]
    Closed,
    /// The hub is asked for a session, then the bridge starts.
    Opening(InFlight<Result<(String, HostBridge), String>>),
    Open {
        /// As players see it, `XXX-XXX`.
        code: String,
        bridge: HostBridge,
    },
}

impl FriendsHosting {
    /// The code of the world while it is open.
    pub fn code(&self) -> Option<&str> {
        match self {
            FriendsHosting::Open { code, .. } => Some(code),
            _ => None,
        }
    }
}

/// How a guest reaches a friend's world: the bridge on 127.0.0.1 its connection goes to.
#[cfg(not(target_arch = "wasm32"))]
pub type GuestLink = GuestBridge;

/// How a guest reaches a friend's world in a page: the relay itself, through the gateway, with
/// the guest token its packets are framed with. The token works for the first connection only:
/// the relay locks a guest to the address of its first packet, and each connection of the
/// gateway has an address of its own.
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Debug)]
pub struct GuestLink {
    /// The relay, `host:port`, as the hub gave it.
    pub relay: String,
    pub token: RelayToken,
}

/// The bridge of a session joined with a friend's code, while the session lasts. It is only
/// held: removed with the session, it drops, which stops it.
#[derive(Resource)]
pub struct FriendBridge(pub GuestLink);

impl FriendBridge {
    /// The token the connection frames its packets for the relay with, in a page; the
    /// desktop's bridge frames them.
    /// How the game's packets go: straight to the friend once punched, through the relay
    /// otherwise; a page, which cannot punch, always through the relay.
    pub fn route(&self) -> Route {
        #[cfg(not(target_arch = "wasm32"))]
        return self.0.route();
        #[cfg(target_arch = "wasm32")]
        Route::Relayed
    }

    pub fn relay_token(&self) -> Option<RelayToken> {
        #[cfg(target_arch = "wasm32")]
        return Some(self.0.token);
        #[cfg(not(target_arch = "wasm32"))]
        None
    }
}

/// How the game reaches the friends of the world it opened, or the friend's world it is in:
/// what the game menu, the debug overlay and the friends' drawer say, never an address.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub enum FriendLink {
    /// Not a world with friends.
    #[default]
    None,
    /// In a friend's world.
    Guest(Route),
    /// In the player's world, open to friends: each friend in it.
    Host(Vec<GuestLinkState>),
}

impl FriendLink {
    /// The friends reached straight, and through the relay (punching or for good).
    pub fn counts(&self) -> (usize, usize) {
        let routes: Vec<Route> = match self {
            FriendLink::None => Vec::new(),
            FriendLink::Guest(route) => vec![*route],
            FriendLink::Host(links) => links.iter().map(|link| link.route).collect(),
        };
        let direct = routes.iter().filter(|&&r| r == Route::Direct).count();
        (direct, routes.len() - direct)
    }

    /// The line that says it, as "connection: direct (hole punching)": none outside a world
    /// with friends, or before a friend came in.
    pub fn line(&self) -> Option<String> {
        match self.counts() {
            (0, 0) => None,
            (_, 0) => Some(tr("connection.link.direct").to_string()),
            (0, _) => Some(tr("connection.link.relayed").to_string()),
            (direct, relayed) => Some(trf(
                "connection.link.mixed",
                &[
                    ("direct", &direct.to_string()),
                    ("relayed", &relayed.to_string()),
                ],
            )),
        }
    }

    /// The word of one route, for a friend's row: "direct" or "relay".
    pub fn route_word(route: Route) -> String {
        match route {
            Route::Direct => tr("connection.route.direct").to_string(),
            Route::Punching | Route::Relayed => tr("connection.route.relayed").to_string(),
        }
    }

    /// The lang key of the toast that tells a change from `before` to this, if any: once the
    /// game goes direct, once a punch fails, once a direct path is lost.
    pub fn toast_since(&self, before: &FriendLink) -> Option<&'static str> {
        match (before, self) {
            (FriendLink::Guest(was), FriendLink::Guest(now)) => match (was, now) {
                (Route::Punching | Route::Relayed, Route::Direct) => {
                    Some("connection.toast.direct")
                }
                (Route::Punching, Route::Relayed) => Some("connection.toast.relayed"),
                (Route::Direct, Route::Relayed | Route::Punching) => Some("connection.toast.lost"),
                _ => None,
            },
            (FriendLink::Host(was), FriendLink::Host(now)) => {
                let route_of = |links: &[GuestLinkState], link: &GuestLinkState| {
                    link.account.and_then(|account| {
                        links
                            .iter()
                            .find(|other| other.account == Some(account))
                            .map(|other| other.route)
                    })
                };
                // the change of the first friend that changed, by account
                now.iter()
                    .find_map(|link| match (route_of(was, link), link.route) {
                        (Some(Route::Punching), Route::Direct) | (None, Route::Direct) => {
                            Some("connection.toast.friend_direct")
                        }
                        (Some(Route::Punching), Route::Relayed) => {
                            Some("connection.toast.friend_relayed")
                        }
                        (Some(Route::Direct), Route::Relayed) => {
                            Some("connection.toast.friend_lost")
                        }
                        _ => None,
                    })
            }
            _ => None,
        }
    }
}

/// Keeps [`FriendLink`] in step with the bridges, and tells the player each change of it in a
/// short toast.
fn watch_friend_link(
    hosting: Res<FriendsHosting>,
    bridge: Option<Res<FriendBridge>>,
    mut link: ResMut<FriendLink>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let now = match (&*hosting, bridge) {
        (FriendsHosting::Open { bridge, .. }, _) => FriendLink::Host(bridge.links()),
        (_, Some(bridge)) => FriendLink::Guest(bridge.route()),
        _ => FriendLink::None,
    };
    if *link == now {
        return;
    }
    if let Some(key) = now.toast_since(&link) {
        info!("Friends' connection: {key}");
        show_toast(&mut commands, &tr(key), ToastKind::Info, load_font(&assets));
    }
    *link = now;
}

/// What the player is told of a refusal of the hub about friends' worlds.
pub fn friends_message(error: &HubError, hub: &str) -> String {
    match error {
        HubError::Api { code, .. } => match code {
            ErrorCode::RelayUnavailable => tr("friends.relay_unavailable").to_string(),
            ErrorCode::NotFound => tr("friends.unknown_code").to_string(),
            ErrorCode::Full => tr("friends.full").to_string(),
            ErrorCode::RateLimited => tr("friends.too_many_tries").to_string(),
            ErrorCode::Unauthorized => tr("friends.log_in").to_string(),
            _ => hub_message(error, hub),
        },
        _ => hub_message(error, hub),
    }
}

/// Starts the bridge of a guest to the world of a friend through the relay, with the guest token
/// the hub gave: by a code (`ui/menus/multi/friends.rs`) or by joining the friend
/// (`crate::friends::join`). Blocks while the relay's host is resolved: call it from a thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_guest_bridge(guest: &HostingGuest) -> Result<GuestLink, String> {
    GuestBridge::start(&guest.relay, guest.guest_token).map_err(|e| {
        warn!("Cannot reach the relay at {}: {e}", guest.relay);
        trf("friends.no_relay", &[("relay", &guest.relay)])
    })
}

/// The link of a guest to the world of a friend through the relay, in a page: the relay and the
/// guest token the hub gave, which the connection uses (`network::gateway`).
#[cfg(target_arch = "wasm32")]
pub fn start_guest_bridge(guest: &HostingGuest) -> Result<GuestLink, String> {
    Ok(GuestLink {
        relay: guest.relay.clone(),
        token: guest.guest_token,
    })
}

/// How a friend's world was joined through the relay.
#[derive(Clone, Debug)]
pub enum RelayJoin {
    /// With its code, as `relay::parse_code` gives it.
    Code(String),
    /// By joining the friend `account`, named `name` (`crate::friends::join`).
    Friend { account: Uuid, name: String },
}

/// How the last friend's world joined through the relay was joined, kept after its session for
/// Try again (`ui::menus::connect_error`): the desktop's bridge stops with the session, and the
/// guest token of a page is good for one connection only, so trying again asks the hub again.
#[derive(Resource, Clone, Debug)]
pub struct RelayRejoin {
    /// The session's name and address, as its `SessionOrigin` holds them.
    name: String,
    ip: String,
    pub how: RelayJoin,
}

impl RelayRejoin {
    /// Whether `origin` is the session it was kept for.
    pub fn is_of(&self, origin: &SessionOrigin) -> bool {
        matches!(
            origin,
            SessionOrigin::Server { name, ip, realm: None, network: None, .. }
                if *name == self.name && *ip == self.ip
        )
    }
}

/// A friend's world joined again with its code, while the hub is asked for another guest token.
#[derive(Resource)]
struct Rejoining {
    name: String,
    code: String,
    link: InFlight<Result<GuestLink, String>>,
}

/// Joins again, with its code, the friend's world of a session that ended: the hub gives
/// another guest token, on a thread, and the world is joined once it did.
pub fn join_code_again(
    rejoin: &RelayRejoin,
    code: &str,
    file: &AccountFile,
    commands: &mut Commands,
) {
    let (hub, session, typed) = (file.hub.clone(), file.session.clone(), code.to_owned());
    info!("Asking the hub again for the friend's world of {code}");
    commands.insert_resource(Rejoining {
        name: rejoin.name.clone(),
        code: code.to_owned(),
        link: InFlight::spawn_async(Err(tr("friends.failed").to_string()), async move {
            let guest = HubClient::new(&hub)
                .join_hosting(&session, &typed)
                .await
                .map_err(|e| friends_message(&e, &hub))?;
            start_guest_bridge(&guest)
        }),
    });
}

/// Joins the world [`join_code_again`] asked for once the hub answered, or says why not.
fn finish_rejoining(
    rejoining: Res<Rejoining>,
    mut target: ResMut<TargetServer>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Some(link) = rejoining.link.take() else {
        return;
    };
    commands.remove_resource::<Rejoining>();
    match link {
        Ok(link) => join_through_relay(
            link,
            rejoining.name.clone(),
            RelayJoin::Code(rejoining.code.clone()),
            &mut target,
            &mut commands,
            (&mut game, &mut menu),
        ),
        Err(message) => {
            warn!(
                "Cannot join the friend's world of {} again: {message}",
                rejoining.code
            );
            show_toast(
                &mut commands,
                &message,
                ToastKind::Error,
                load_font(&assets),
            );
        }
    }
}

/// Joins the friend's world behind `bridge`, as a server at the bridge's local address (the
/// relay's in a page), named `name` on the connecting card; the session holds the bridge
/// (`FriendBridge`), which stops with it, and how it was joined (`how`) is kept for Try again.
/// Stands down when the game already leaves the menus this frame.
pub fn join_through_relay(
    bridge: GuestLink,
    name: String,
    how: RelayJoin,
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    let (address, ip) = link_address(&bridge);
    info!("Joining a friend's world through the relay, at {ip}");
    commands.insert_resource(FriendBridge(bridge));
    commands.insert_resource(RelayRejoin {
        name: name.clone(),
        ip: ip.clone(),
        how,
    });
    // the bridge's address: never in servers.ron
    let server = ServerItem { name, ip };
    join_server(&server, address, target, commands, game, menu);
}

/// Where the connection of a guest goes, and the address it is said to be at.
#[cfg(not(target_arch = "wasm32"))]
fn link_address(bridge: &GuestLink) -> (SocketAddr, String) {
    let address = bridge.local_addr();
    (address, address.to_string())
}

/// Where the connection of a guest goes, and the address it is said to be at: the relay, which
/// the gateway resolves.
#[cfg(target_arch = "wasm32")]
fn link_address(bridge: &GuestLink) -> (SocketAddr, String) {
    let address = super::address::parse_server_address(&bridge.relay)
        .ok()
        .and_then(|relay| super::address::resolve(&relay).ok())
        .unwrap_or(SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, 0)));
    (address, bridge.relay.clone())
}

pub fn friends_plugin(app: &mut App) {
    app.init_resource::<FriendsHosting>()
        .init_resource::<FriendLink>()
        .add_systems(
            Update,
            (
                watch_friends_hosting.run_if(in_state(GameState::Game)),
                watch_friend_link,
                finish_rejoining.run_if(resource_exists::<Rejoining>),
            ),
        )
        .add_systems(OnExit(GameState::Game), close_on_leaving)
        .add_systems(OnEnter(GameState::Menu), drop_friend_bridge);
}

/// Opens the world of the session to friends, unless it is open or opening: the hub gives a
/// session, then a bridge links the relay to the local server at `server`.
pub fn open_to_friends(friends: &mut FriendsHosting, file: &AccountFile, server: SocketAddr) {
    if !matches!(friends, FriendsHosting::Closed) {
        return;
    }
    let hub = file.hub.clone();
    let session = file.session.clone();
    *friends = FriendsHosting::Opening(InFlight::spawn_async(
        Err(tr("friends.failed").to_string()),
        async move {
            let client = HubClient::new(&hub);
            let HostingSession {
                code,
                host_token,
                relay,
            } = client
                .open_hosting(&session)
                .await
                .map_err(|e| friends_message(&e, &hub))?;
            match HostBridge::start(&relay, host_token, server) {
                Ok(bridge) => Ok((format_code(&code), bridge)),
                Err(e) => {
                    warn!("Cannot reach the relay at {relay}: {e}");
                    let _ = client.close_hosting(&session).await;
                    Err(trf("friends.no_relay", &[("relay", &relay)]))
                }
            }
        },
    ));
}

/// Closes the world to friends: the bridge says so to the relay, the server takes no new friend,
/// and the hub ends the session, in the background.
pub fn close_to_friends(
    friends: &mut FriendsHosting,
    solo: Option<&LocalSoloHost>,
    account: Option<&Account>,
) {
    let was = std::mem::take(friends);
    if let Some(solo) = solo {
        solo.0.set_open(false);
    }
    let FriendsHosting::Open { bridge, .. } = was else {
        // an opening abandoned: its bridge, if it comes, stops as it is dropped
        return;
    };
    bridge.stop();
    if let Some(Account::LoggedIn(file)) = account {
        let (hub, session) = (file.hub.clone(), file.session.clone());
        // nobody waits for the answer: the call goes on once its `InFlight` is dropped
        drop(InFlight::spawn_async((), async move {
            if let Err(e) = HubClient::new(&hub).close_hosting(&session).await {
                debug!("The hub did not close the hosting session: {e}");
            }
        }));
    }
}

/// Opens the world once its bridge is up, says why it could not be, and closes it when the
/// relay ended the session.
fn watch_friends_hosting(
    mut friends: ResMut<FriendsHosting>,
    solo: Option<Res<LocalSoloHost>>,
    account: Option<Res<Account>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let opened = match &*friends {
        FriendsHosting::Opening(call) => call.take(),
        FriendsHosting::Open { bridge, .. } => {
            if let Some(end) = bridge.ended() {
                warn!("The relay ended the world's session with friends: {end:?}");
                close_to_friends(&mut friends, solo.as_deref(), account.as_deref());
                let text = tr("friends.closed_by_relay");
                show_toast(&mut commands, text, ToastKind::Error, load_font(&assets));
            }
            return;
        }
        FriendsHosting::Closed => return,
    };
    let Some(opened) = opened else {
        return;
    };
    match opened {
        Ok((code, bridge)) => {
            info!("The world is open to friends with the code {code}");
            if let Some(solo) = &solo {
                solo.0.set_open(true);
            }
            *friends = FriendsHosting::Open { code, bridge };
        }
        Err(message) => {
            *friends = FriendsHosting::Closed;
            show_toast(
                &mut commands,
                &message,
                ToastKind::Error,
                load_font(&assets),
            );
        }
    }
}

/// Leaving the game closes the world to friends.
fn close_on_leaving(
    mut friends: ResMut<FriendsHosting>,
    solo: Option<Res<LocalSoloHost>>,
    account: Option<Res<Account>>,
) {
    close_to_friends(&mut friends, solo.as_deref(), account.as_deref());
}

/// The session joined with a code is over: its bridge stops.
fn drop_friend_bridge(mut commands: Commands) {
    commands.remove_resource::<FriendBridge>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(routes: &[(u128, Route)]) -> FriendLink {
        FriendLink::Host(
            routes
                .iter()
                .map(|&(account, route)| GuestLinkState {
                    account: Some(Uuid::from_u128(account)),
                    route,
                })
                .collect(),
        )
    }

    #[test]
    fn a_guest_is_told_once_the_game_goes_direct_cannot_or_loses_it() {
        let guest = FriendLink::Guest;
        let told = |before: Route, now: Route| guest(now).toast_since(&guest(before));
        assert_eq!(
            told(Route::Punching, Route::Direct),
            Some("connection.toast.direct")
        );
        assert_eq!(
            told(Route::Punching, Route::Relayed),
            Some("connection.toast.relayed")
        );
        assert_eq!(
            told(Route::Direct, Route::Relayed),
            Some("connection.toast.lost")
        );
        assert_eq!(told(Route::Relayed, Route::Relayed), None);
        // joining says nothing yet: the punch is under way
        assert_eq!(guest(Route::Punching).toast_since(&FriendLink::None), None);
    }

    #[test]
    fn a_host_is_told_of_each_friend_whose_route_changes() {
        let before = host(&[(1, Route::Punching), (2, Route::Direct)]);
        assert_eq!(
            host(&[(1, Route::Direct), (2, Route::Direct)]).toast_since(&before),
            Some("connection.toast.friend_direct")
        );
        assert_eq!(
            host(&[(1, Route::Relayed), (2, Route::Direct)]).toast_since(&before),
            Some("connection.toast.friend_relayed")
        );
        assert_eq!(
            host(&[(1, Route::Punching), (2, Route::Relayed)]).toast_since(&before),
            Some("connection.toast.friend_lost")
        );
        assert_eq!(before.toast_since(&before), None);
    }

    #[test]
    fn the_line_says_direct_only_when_every_friend_is() {
        assert_eq!(FriendLink::None.line(), None);
        assert_eq!(host(&[]).line(), None, "no friend came in yet");
        let direct = host(&[(1, Route::Direct)]).line();
        let relayed = host(&[(1, Route::Punching)]).line();
        let mixed = host(&[(1, Route::Direct), (2, Route::Relayed)]).line();
        assert_eq!(direct, FriendLink::Guest(Route::Direct).line());
        assert_eq!(relayed, FriendLink::Guest(Route::Relayed).line());
        assert!(direct.is_some() && relayed.is_some() && mixed.is_some());
        assert_ne!(direct, relayed);
        assert_ne!(mixed, direct);
        assert_ne!(mixed, relayed);
    }
}
