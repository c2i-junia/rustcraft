//! Worlds opened from solo to friends, through the relay of the hub
//! (`rustcraft_protocol::relay`). The host's game asks the hub for a session and runs a
//! [`HostBridge`] between the relay and its integrated server, which it tells the world is open
//! (`shared::SoloHost`); a friend's game turns the code into a guest token and runs a
//! [`GuestBridge`], whose address on 127.0.0.1 its session connects to as to any server. The
//! calls to the hub and the start of the bridges, which resolves the relay's host, run on
//! threads.

use std::net::SocketAddr;

use bevy::prelude::*;
use rustcraft_protocol::api::{ErrorCode, HostingGuest, HostingSession};
use rustcraft_protocol::relay::bridge::{GuestBridge, HostBridge};
use rustcraft_protocol::relay::format_code;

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

/// The bridge of a session joined with a friend's code, while the session lasts. It is only
/// held: removed with the session, it drops, which stops it.
#[derive(Resource)]
pub struct FriendBridge(
    #[expect(dead_code, reason = "held for its Drop, which stops the bridge")] pub GuestBridge,
);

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
pub fn start_guest_bridge(guest: &HostingGuest) -> Result<GuestBridge, String> {
    GuestBridge::start(&guest.relay, guest.guest_token).map_err(|e| {
        warn!("Cannot reach the relay at {}: {e}", guest.relay);
        trf("friends.no_relay", &[("relay", &guest.relay)])
    })
}

/// Joins the friend's world behind `bridge`, as a server at the bridge's local address, named
/// `name` on the connecting card; the session holds the bridge (`FriendBridge`), which stops
/// with it. Stands down when the game already leaves the menus this frame.
pub fn join_through_relay(
    bridge: GuestBridge,
    name: String,
    target: &mut TargetServer,
    commands: &mut Commands,
    (game, menu): (&mut NextState<GameState>, &mut NextState<MenuState>),
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    let address = bridge.local_addr();
    info!("Joining a friend's world through the relay, at {address}");
    commands.insert_resource(FriendBridge(bridge));
    // the bridge's address: never in servers.ron
    let server = ServerItem {
        name,
        ip: address.to_string(),
    };
    join_server(&server, address, target, commands, game, menu);
}

pub fn friends_plugin(app: &mut App) {
    app.init_resource::<FriendsHosting>()
        .add_systems(
            Update,
            watch_friends_hosting.run_if(in_state(GameState::Game)),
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
    *friends = FriendsHosting::Opening(InFlight::spawn(
        Err(tr("friends.failed").to_string()),
        move || {
            let client = HubClient::new(&hub);
            let HostingSession {
                code,
                host_token,
                relay,
            } = client
                .open_hosting(&session)
                .wait()
                .map_err(|e| friends_message(&e, &hub))?;
            match HostBridge::start(&relay, host_token, server) {
                Ok(bridge) => Ok((format_code(&code), bridge)),
                Err(e) => {
                    warn!("Cannot reach the relay at {relay}: {e}");
                    let _ = client.close_hosting(&session).wait();
                    Err(trf("friends.no_relay", &[("relay", &relay)]))
                }
            }
        },
    ));
}

/// Closes the world to friends: the bridge says so to the relay, the server takes no new friend,
/// and the hub ends the session, on a thread.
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
        let _ = std::thread::Builder::new()
            .name("close hosting".into())
            .spawn(move || {
                if let Err(e) = HubClient::new(&hub).close_hosting(&session).wait() {
                    debug!("The hub did not close the hosting session: {e}");
                }
            });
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
