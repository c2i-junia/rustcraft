//! Joining a friend wherever it is, and inviting one to where the player is.
//!
//! [`JoinFriend`] asks the hub how (`POST /v1/friends/{account}/join`, which also accepts the
//! friend's invite) on a thread, which also starts the bridge of a world opened through the
//! relay. The answer joins the friend from the menus at once; during a game, the game is left
//! first (saved, for a solo world), and the friend joined once the menus open. A player already
//! on the official network has nothing to do: its server sends it to the friend.
//!
//! [`InviteFriend`] asks the hub to invite the friend; from a solo world not opened to friends,
//! the world is opened first (`network::friends`), and the invite goes once it is.

use web_time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rustcraft_protocol::api::RealmAddress;
use rustcraft_protocol::friends::JoinTicket;
use uuid::Uuid;

use super::calls::{friends_error, FriendCalls};
use super::Friends;
use crate::account::hub::HubClient;
use crate::account::Account;
use crate::i18n::{tr, trf};
use crate::network::address::AddressResolver;
use crate::network::friends::{
    join_through_relay, open_to_friends, start_guest_bridge, FriendsHosting, GuestLink, RelayJoin,
};
use crate::network::hosted::{join_hosted_world, HostedJoin};
use crate::network::leave::LeaveGame;
use crate::network::official::join_network_at;
use crate::network::session::{end_session, SessionOrigin};
use crate::network::status::{InFlight, StatusProbe};
use crate::network::{LocalServerAddress, TargetServer};
use crate::state::GameState;
use crate::ui::assets::load_font;
use crate::ui::menus::account::end_revoked_session;
use crate::ui::menus::MenuState;
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// How long the hub and the relay may take to answer a join: the hub client gives up after
/// 10 s, the relay's host is resolved within a few.
const JOIN_DEADLINE: Duration = Duration::from_secs(40);

/// How long leaving the game may take for the friend to be joined after: a world is saved
/// first. A leave that never ends forgets the join, whose ticket would be stale anyway.
const LEAVE_DEADLINE: Duration = Duration::from_secs(60);

/// How old a ticket of the official network may be when the menus open for it to be used: its
/// connect token lives `TOKEN_EXPIRE_SECS` from when the hub made it, and the connection takes a
/// few seconds more. An older one is asked for again.
const TICKET_FRESH: Duration = Duration::from_secs(45);

/// Joins the friend `account` (`name`) where it is.
#[derive(Event, Clone, Debug)]
pub struct JoinFriend {
    pub account: Uuid,
    pub name: String,
}

/// Invites the friend `account` (`name`) to join the player where it is.
#[derive(Event, Clone, Debug)]
pub struct InviteFriend {
    pub account: Uuid,
    pub name: String,
}

/// Declines the invite of the friend `account` (`name`).
#[derive(Event, Clone, Debug)]
pub struct DeclineInvite {
    pub account: Uuid,
    pub name: String,
}

/// Where a friend is to be joined, as the hub said, the bridge of a world through the relay
/// already started.
enum Ready {
    Network(RealmAddress),
    Moving,
    Realm { realm: Uuid, name: String },
    Hosting { host: String, bridge: GuestLink },
}

/// Why a join cannot be made.
struct Refusal {
    message: String,
    /// The hub refused the session of the account.
    unauthorized: bool,
}

/// The join of a friend under way: the hub, then the relay, are asked on a thread.
#[derive(Resource)]
pub struct FriendJoin {
    /// The account it was asked for: another one logged in since drops its answer.
    account: Uuid,
    /// The friend to join.
    friend: Uuid,
    name: String,
    since: Instant,
    answer: InFlight<Result<Ready, Refusal>>,
}

/// A join to make once the game is left, in the menus.
#[derive(Resource)]
struct JoinAfterLeaving {
    /// The friend, to ask the hub again for a ticket gone stale.
    account: Uuid,
    name: String,
    since: Instant,
    /// When the hub was asked for `ready`: its token is at most as old.
    asked: Instant,
    /// Taken by the join: its bridge moves into the session.
    ready: Option<Ready>,
}

/// The friends to invite once the solo world is open to friends.
#[derive(Resource, Default)]
pub struct PendingInvites(Vec<(Uuid, String)>);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<PendingInvites>()
        .add_observer(start_join)
        .add_observer(invite)
        .add_observer(decline)
        .add_systems(
            Update,
            (
                finish_join.run_if(resource_exists::<FriendJoin>),
                join_after_leaving.run_if(resource_exists::<JoinAfterLeaving>),
                send_pending_invites.run_if(resource_exists::<FriendsHosting>),
            ),
        )
        // an invite waiting for a world that is no longer played goes nowhere
        .add_systems(
            OnExit(GameState::Game),
            |mut pending: ResMut<PendingInvites>| {
                pending.0.clear();
            },
        )
        // a game entered since: the join the menus waited for is no longer wanted
        .add_systems(OnEnter(GameState::Game), |mut commands: Commands| {
            commands.remove_resource::<JoinAfterLeaving>();
        });
}

/// Asks the hub how to join the friend, on a thread, and starts the bridge of a world through
/// the relay.
fn start_join(
    join: On<JoinFriend>,
    account: Res<Account>,
    under_way: Option<Res<FriendJoin>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let font = load_font(&assets);
    let Account::LoggedIn(file) = &*account else {
        show_toast(&mut commands, tr("friends.log_in"), ToastKind::Info, font);
        return;
    };
    if let Some(under_way) = under_way {
        let text = trf("friends.join.already", &[("name", &under_way.name)]);
        show_toast(&mut commands, &text, ToastKind::Info, font);
        return;
    }
    let (client, hub, session, friend) = (
        HubClient::new(&file.hub),
        file.hub.clone(),
        file.session.clone(),
        join.account,
    );
    info!("Joining the friend {}", join.name);
    show_toast(
        &mut commands,
        &trf("friends.join.asking", &[("name", &join.name)]),
        ToastKind::Info,
        font,
    );
    let lost = || Refusal {
        message: tr("friends.failed").to_string(),
        unauthorized: false,
    };
    commands.insert_resource(FriendJoin {
        account: file.account,
        friend,
        name: join.name.clone(),
        since: Instant::now(),
        answer: InFlight::spawn_async(Err(lost()), async move {
            let ticket = client
                .join_friend(&session, friend)
                .await
                .map_err(|error| Refusal {
                    message: friends_error(&error, &hub),
                    unauthorized: error.is_unauthorized(),
                })?;
            Ok(match ticket {
                JoinTicket::Network { address } => Ready::Network(address),
                JoinTicket::Moving => Ready::Moving,
                JoinTicket::Realm { realm, name, .. } => Ready::Realm { realm, name },
                JoinTicket::Hosting { host, guest } => {
                    let bridge = start_guest_bridge(&guest).map_err(|message| Refusal {
                        message,
                        unauthorized: false,
                    })?;
                    Ready::Hosting { host, bridge }
                }
            })
        }),
    });
}

/// What joining needs from the app.
#[derive(SystemParam)]
struct Entering<'w> {
    account: Res<'w, Account>,
    probe: Res<'w, StatusProbe>,
    resolver: Res<'w, AddressResolver>,
    target: ResMut<'w, TargetServer>,
    game: ResMut<'w, NextState<GameState>>,
    menu: ResMut<'w, NextState<MenuState>>,
}

impl Entering<'_> {
    /// Joins the friend `account` (`name`) at `ready`, from the menus.
    fn enter(&mut self, account: Uuid, name: &str, ready: Ready, commands: &mut Commands) {
        let seams = (*self.probe, *self.resolver);
        match ready {
            Ready::Network(address) => join_network_at(
                &address,
                seams,
                &mut self.target,
                commands,
                (&mut self.game, &mut self.menu),
            ),
            Ready::Moving => {}
            Ready::Realm { realm, name } => {
                let Account::LoggedIn(file) = &*self.account else {
                    return;
                };
                join_hosted_world(
                    &HostedJoin { realm, name },
                    file,
                    seams,
                    &mut self.target,
                    commands,
                    (&mut self.game, &mut self.menu),
                );
            }
            Ready::Hosting { host, bridge } => {
                let world = trf("friends.join.world_of", &[("name", &host)]);
                info!("Joining the world of {name} through the relay");
                join_through_relay(
                    bridge,
                    world,
                    RelayJoin::Friend {
                        account,
                        name: name.to_owned(),
                    },
                    &mut self.target,
                    commands,
                    (&mut self.game, &mut self.menu),
                );
            }
        }
    }
}

/// Joins the friend once the hub answered: from the menus at once, during a game once it is
/// left; or says why not.
#[allow(clippy::too_many_arguments)]
fn finish_join(
    join: Res<FriendJoin>,
    mut entering: Entering,
    state: Res<State<GameState>>,
    origin: Option<Res<SessionOrigin>>,
    mut friends: ResMut<Friends>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let answer = match join.answer.take() {
        Some(answer) => answer,
        None if join.since.elapsed() > JOIN_DEADLINE => {
            warn!("The join of a friend never came back, forgetting it");
            commands.remove_resource::<FriendJoin>();
            return;
        }
        None => return,
    };
    commands.remove_resource::<FriendJoin>();
    // logged out, or in to another account, since: the ticket is not this player's
    match &*entering.account {
        Account::LoggedIn(file) if file.account == join.account => {}
        _ => {
            info!(
                "The account changed during the join of {}, dropping it",
                join.name
            );
            return;
        }
    }
    let font = load_font(&assets);
    let name = join.name.clone();
    let ready = match answer {
        Ok(ready) => ready,
        Err(refusal) => {
            warn!("Cannot join the friend {name}: {}", refusal.message);
            if refusal.unauthorized {
                end_revoked_session(&mut commands, join.account);
                return;
            }
            show_toast(&mut commands, &refusal.message, ToastKind::Error, font);
            // the friend may have moved: the screen shows where
            friends.refresh();
            return;
        }
    };
    if matches!(ready, Ready::Moving) {
        // the hub still sees the player on the network, which it has left: nothing would come
        if *state.get() == GameState::Menu {
            warn!("The hub would move {name}'s friend, who is in the menus: try again");
            show_toast(&mut commands, tr("friends.failed"), ToastKind::Error, font);
            friends.refresh();
            return;
        }
        let text = trf("friends.join.moving", &[("name", &name)]);
        show_toast(&mut commands, &text, ToastKind::Info, font);
        return;
    }
    match state.get() {
        GameState::Menu => entering.enter(join.friend, &name, ready, &mut commands),
        GameState::Game => {
            info!("Leaving the game to join the friend {name}");
            commands.insert_resource(JoinAfterLeaving {
                account: join.friend,
                name,
                since: Instant::now(),
                asked: join.since,
                ready: Some(ready),
            });
            match origin.as_deref() {
                Some(origin @ SessionOrigin::Server { .. }) => {
                    end_session(&mut commands, &mut entering.game, origin, None);
                }
                // a world is saved first
                _ => commands.trigger(LeaveGame),
            }
        }
        // a session being opened: the player chose it last
        GameState::PreGameLoading => {
            info!("A world is loading, not joining the friend {name}");
            let text = trf("friends.join.busy", &[("name", &name)]);
            show_toast(&mut commands, &text, ToastKind::Info, font);
        }
    }
}

/// Joins the friend the game was left for, once the menus opened; forgets it if the game was
/// not left in time.
fn join_after_leaving(
    mut after: ResMut<JoinAfterLeaving>,
    state: Res<State<GameState>>,
    mut entering: Entering,
    mut commands: Commands,
) {
    if after.since.elapsed() > LEAVE_DEADLINE {
        warn!(
            "The game was not left in time to join {}, forgetting it",
            after.name
        );
        commands.remove_resource::<JoinAfterLeaving>();
        return;
    }
    if *state.get() != GameState::Menu || !matches!(*entering.game, NextState::Unchanged) {
        return;
    }
    commands.remove_resource::<JoinAfterLeaving>();
    let Some(ready) = after.ready.take() else {
        return;
    };
    let name = after.name.clone();
    if stale(&ready, after.asked.elapsed()) {
        // a slow save: the token would be refused, the hub makes another
        info!("The ticket to join {name} is stale after leaving the game, asking again");
        commands.trigger(JoinFriend {
            account: after.account,
            name,
        });
        return;
    }
    entering.enter(after.account, &name, ready, &mut commands);
}

/// Whether `ready`, asked `age` ago, can no longer be used: a server of the official network
/// takes its connect token only `TOKEN_EXPIRE_SECS`. A realm is asked for its address when it
/// is joined, and the bridge of a friend's world is already connected to the relay.
fn stale(ready: &Ready, age: Duration) -> bool {
    matches!(ready, Ready::Network(_)) && age > TICKET_FRESH
}

/// Invites the friend where the player is: a solo world not open to friends is opened first.
#[allow(clippy::too_many_arguments)]
fn invite(
    invite: On<InviteFriend>,
    account: Res<Account>,
    state: Res<State<GameState>>,
    origin: Option<Res<SessionOrigin>>,
    hosting: Option<ResMut<FriendsHosting>>,
    server: Option<Res<LocalServerAddress>>,
    mut pending: ResMut<PendingInvites>,
    mut calls: ResMut<FriendCalls>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Account::LoggedIn(file) = &*account else {
        let font = load_font(&assets);
        show_toast(&mut commands, tr("friends.log_in"), ToastKind::Info, font);
        return;
    };
    let solo = *state.get() == GameState::Game
        && matches!(origin.as_deref(), Some(SessionOrigin::World { .. }));
    if let (true, Some(mut hosting)) = (solo, hosting) {
        match &*hosting {
            FriendsHosting::Open { .. } => {}
            FriendsHosting::Opening(_) => {
                pending.0.push((invite.account, invite.name.clone()));
                return;
            }
            FriendsHosting::Closed => {
                let Some(server) = server else {
                    return;
                };
                info!("Opening the world to friends to invite {}", invite.name);
                open_to_friends(&mut hosting, file, server.0);
                pending.0.push((invite.account, invite.name.clone()));
                return;
            }
        }
    }
    send_invite(&mut calls, file, invite.account, invite.name.clone());
}

/// Asks the hub to invite the friend `account`.
fn send_invite(
    calls: &mut FriendCalls,
    file: &crate::account::file::AccountFile,
    account: Uuid,
    name: String,
) {
    calls.spawn(file, None, move |client, session| async move {
        client
            .invite_friend(&session, account)
            .await
            .map(|()| Some(trf("friends.invite.sent", &[("name", &name)])))
    });
}

/// Sends the invites that waited for the world to open; drops them if it could not.
fn send_pending_invites(
    hosting: Res<FriendsHosting>,
    account: Res<Account>,
    mut pending: ResMut<PendingInvites>,
    mut calls: ResMut<FriendCalls>,
) {
    if pending.0.is_empty() {
        return;
    }
    match (&*hosting, &*account) {
        (FriendsHosting::Open { .. }, Account::LoggedIn(file)) => {
            for (friend, name) in std::mem::take(&mut pending.0) {
                send_invite(&mut calls, file, friend, name);
            }
        }
        // the world did not open: the game said why
        (FriendsHosting::Closed, _) => pending.0.clear(),
        _ => {}
    }
}

/// Declines the invite of a friend.
fn decline(decline: On<DeclineInvite>, account: Res<Account>, mut calls: ResMut<FriendCalls>) {
    let Account::LoggedIn(file) = &*account else {
        return;
    };
    let (friend, name) = (decline.account, decline.name.clone());
    calls.spawn(file, None, move |client, session| async move {
        client
            .decline_invite(&session, friend)
            .await
            .map(|()| Some(trf("friends.invite.declined", &[("name", &name)])))
    });
}

#[cfg(test)]
mod tests {
    use rustcraft_protocol::netcode::TOKEN_EXPIRE_SECS;

    use super::*;

    /// A ticket of the official network held through a slow save is asked for again before its
    /// token expires; the others keep.
    #[test]
    fn a_ticket_of_the_network_goes_stale_before_its_token() {
        assert!(TICKET_FRESH < Duration::from_secs(TOKEN_EXPIRE_SECS));
        let network = Ready::Network(RealmAddress {
            host: "127.0.0.1".into(),
            port: 25000,
            connect_token: None,
        });
        assert!(!stale(&network, Duration::from_secs(10)));
        assert!(stale(&network, Duration::from_secs(50)));
        let realm = Ready::Realm {
            realm: Uuid::nil(),
            name: "Home".into(),
        };
        assert!(!stale(&realm, Duration::from_secs(300)));
        assert!(!stale(&Ready::Moving, Duration::from_secs(300)));
    }
}
