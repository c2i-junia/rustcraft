//! The friends of the account, from the hub (`rustcraft_protocol::friends`): the [`Friends`]
//! resource holds the last view, which a sync on a thread asks for every `SYNC_SECS`
//! (`SYNC_OPEN_SECS` while their screen or panel shows), telling the hub where the player is
//! when it cannot see it itself. What changed from one view to the next is told in toasts
//! (`notify`), and an invite to play also in the chat during a game.
//!
//! The friends' screen of the menus and its panel over the game (`ui/menus/friends.rs`), the
//! calls that change the friends (`calls`), and joining a friend wherever it is (`join`) build on
//! it. The
//! relay that opens a solo world to friends is `network::friends`.

pub mod calls;
pub mod join;
pub mod notify;
pub mod presence;

use std::time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rustcraft_protocol::friends::{
    Activity, Friend, FriendsSync, FriendsView, SYNC_OPEN_SECS, SYNC_SECS,
};
use uuid::Uuid;

use crate::account::hub::{HubClient, HubError};
use crate::account::Account;
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::network::friends::FriendBridge;
use crate::network::session::SessionOrigin;
use crate::network::status::InFlight;
use crate::network::{CachedChatConversation, ChatEntry};
use crate::state::{GameState, KeyMap};
use crate::ui::assets::{load_font, MONO_FONT_PATH};
use crate::ui::menus::account::end_revoked_session;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::settings::InterfaceSettings;
use crate::ui::widgets::toast::{show_toast, show_toast_with_key, ToastKey, ToastKind};
use notify::{notices, Notice};
use presence::presence_line;

/// How long a sync may be waited for. The hub client gives up after 10 s, so a sync still there
/// after this one has lost its thread, and another may go.
const SYNC_DEADLINE: Duration = Duration::from_secs(30);

/// The friends of the account logged in, as the hub told them last.
#[derive(Resource, Default)]
pub struct Friends {
    /// The account the view is of.
    account: Option<Uuid>,
    /// The last view, `None` until the hub first answered.
    view: Option<FriendsView>,
    /// Why the hub could not be asked, while it cannot.
    error: Option<String>,
    /// The sync waiting for its answer, with the time it was sent.
    sync: Option<(Instant, InFlight<SyncAnswer>)>,
    /// When the next sync goes; `None` while logged out.
    next: Option<Instant>,
    /// Whether another sync goes as soon as the one under way is answered: what it answers may
    /// be older than a change just made.
    again: bool,
    /// What the last sync told the hub the player does: another activity syncs at once, so that
    /// friends see a world opened or left without waiting for the rhythm.
    told: Option<Activity>,
}

/// The answer to a sync, with the account it was asked for.
type SyncAnswer = (Uuid, Result<FriendsView, HubError>);

impl Friends {
    /// The friends, requests and invites, once the hub told them.
    pub fn view(&self) -> Option<&FriendsView> {
        self.view.as_ref()
    }

    /// Why the hub could not be asked, while it cannot.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Asks the hub again at once, after a change: the screen shows it in a moment.
    pub fn refresh(&mut self) {
        if self.sync.is_some() {
            self.again = true;
        } else if self.account.is_some() {
            self.next = Some(Instant::now());
        }
    }

    /// What waits for the player's answer: the requests sent to it and the invites to play.
    pub fn waiting(&self) -> usize {
        self.view
            .as_ref()
            .map_or(0, |view| view.incoming.len() + view.invites.len())
    }

    /// How many friends are online.
    pub fn online(&self) -> usize {
        self.view.as_ref().map_or(0, |view| {
            view.friends.iter().filter(|f| f.is_online()).count()
        })
    }

    /// The friend `account`, if it is one.
    pub fn friend(&self, account: Uuid) -> Option<&Friend> {
        self.view
            .as_ref()?
            .friends
            .iter()
            .find(|friend| friend.account == account)
    }

    /// The names of the friends, by name.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .view
            .as_ref()
            .map(|view| view.friends.iter().map(|f| f.name.clone()).collect())
            .unwrap_or_default();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    /// Takes the view the hub gave instead of the last one, and returns what changed.
    fn take(&mut self, view: FriendsView, online: bool) -> Vec<Notice> {
        let found = notices(self.view.as_ref(), &view, online);
        self.view = Some(view);
        self.error = None;
        found
    }
}

/// On the root of what shows the friends (their screen, their panel): while one does, the hub
/// is asked every `SYNC_OPEN_SECS`.
#[derive(Component, Default)]
pub struct FriendsWatch;

/// Present in the tests of the UI that are not about the friends: the game asks the hub
/// nothing about them, for the requests of a test to be only its own.
#[derive(Resource)]
pub struct NoFriendsSync;

/// What the game knows of where the player is (`FriendsSync::activity`): in the menus, in a solo
/// world, or on a server of its own. On the official network, in a hosted world and in a
/// friend's world through the relay the hub sees the player itself, and is told the menus, the
/// least wrong while it has not seen it yet.
pub fn activity(state: GameState, origin: Option<&SessionOrigin>, through_relay: bool) -> Activity {
    match (state, origin) {
        (GameState::Game, Some(SessionOrigin::World { .. })) => Activity::Solo,
        (
            GameState::Game,
            Some(SessionOrigin::Server {
                realm: None,
                network: None,
                ..
            }),
        ) if !through_relay => Activity::Elsewhere,
        _ => Activity::Menus,
    }
}

/// Where the player is, for the sync.
#[derive(SystemParam)]
pub struct Whereabouts<'w> {
    state: Res<'w, State<GameState>>,
    origin: Option<Res<'w, SessionOrigin>>,
    bridge: Option<Res<'w, FriendBridge>>,
}

impl Whereabouts<'_> {
    fn activity(&self) -> Activity {
        activity(
            *self.state.get(),
            self.origin.as_deref(),
            self.bridge.is_some(),
        )
    }
}

/// What telling the player of a change needs.
#[derive(SystemParam)]
pub struct Teller<'w> {
    assets: Res<'w, AssetServer>,
    key_map: Res<'w, KeyMap>,
    chat: Option<ResMut<'w, CachedChatConversation>>,
    settings: Res<'w, InterfaceSettings>,
    state: Res<'w, State<GameState>>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Friends>()
        .init_resource::<calls::FriendCalls>()
        .add_systems(
            Update,
            (
                sync_friends.run_if(not(resource_exists::<NoFriendsSync>)),
                calls::take_friend_calls,
            )
                .run_if(resource_exists::<Account>),
        );
    join::plugin(app);
}

/// Asks the hub for the friends every `SYNC_SECS` while logged in, `SYNC_OPEN_SECS` while they
/// show, and tells the player what changed. Another account starts anew; a session the hub
/// refuses logs the account out.
fn sync_friends(
    mut friends: ResMut<Friends>,
    account: Res<Account>,
    whereabouts: Whereabouts,
    watched: Query<(), With<FriendsWatch>>,
    mut teller: Teller,
    mut commands: Commands,
) {
    let file = match &*account {
        Account::LoggedIn(file) => Some(file),
        Account::LoggedOut => None,
    };
    let id = file.map(|file| file.account);
    let now = Instant::now();
    if friends.account != id {
        *friends = Friends {
            account: id,
            next: id.map(|_| now),
            ..default()
        };
    }
    let every = Duration::from_secs(if watched.is_empty() {
        SYNC_SECS
    } else {
        SYNC_OPEN_SECS
    });
    if let Some((sent, sync)) = &friends.sync {
        let sent = *sent;
        match sync.take() {
            Some((asked, result)) => {
                friends.sync = None;
                let next = if std::mem::take(&mut friends.again) {
                    now
                } else {
                    now + every
                };
                friends.next = Some(next);
                if let Some(file) = file.filter(|file| file.account == asked) {
                    let hub = file.hub.clone();
                    take_answer(
                        &mut friends,
                        (asked, &hub),
                        result,
                        &mut teller,
                        &mut commands,
                    );
                }
            }
            None if sent.elapsed() > SYNC_DEADLINE => {
                warn!("A sync of the friends never came back, forgetting it");
                friends.sync = None;
                friends.next = Some(now);
            }
            None => {}
        }
    }
    // the screen just opened: no need to wait for the slower rhythm
    if let Some(next) = friends.next {
        if next > now + every {
            friends.next = Some(now + every);
        }
    }
    let (Some(file), None, Some(next)) = (file, &friends.sync, friends.next) else {
        return;
    };
    let activity = whereabouts.activity();
    if now < next && friends.told.as_ref() == Some(&activity) {
        return;
    }
    friends.told = Some(activity.clone());
    let (client, session, asked) = (
        HubClient::new(&file.hub),
        file.session.clone(),
        file.account,
    );
    let sync = FriendsSync { activity };
    friends.sync = Some((
        now,
        InFlight::spawn(
            (
                asked,
                Err(HubError::Unreachable("no thread to ask on".into())),
            ),
            move || (asked, client.sync_friends(&session, &sync)),
        ),
    ));
}

/// Keeps the view the hub answered and tells what changed, or keeps why it could not answer.
fn take_answer(
    friends: &mut Friends,
    (account, hub): (Uuid, &str),
    result: Result<FriendsView, HubError>,
    teller: &mut Teller,
    commands: &mut Commands,
) {
    match result {
        Ok(view) => {
            let found = friends.take(view, !teller.settings.mute_friends_online);
            for notice in found {
                tell(&notice, teller, commands);
            }
        }
        Err(error) if error.is_unauthorized() => {
            warn!("The hub no longer knows the session of the account, logging it out");
            end_revoked_session(commands, account);
        }
        Err(error) => {
            if friends.error.is_none() {
                warn!("Cannot sync the friends: {error}");
            }
            friends.error = Some(calls::friends_error(&error, hub));
        }
    }
}

/// The key that opens the friends, as its cap shows it, when it has one.
pub fn friends_key(key_map: &KeyMap) -> Option<String> {
    key_map
        .map
        .get(&GameAction::OpenFriends)
        .and_then(|keys| keys.first())
        .map(|&key| key_label(key))
}

/// Tells the player of `notice` in a toast, with the key that opens the friends; an invite during
/// a game also in the chat.
fn tell(notice: &Notice, teller: &mut Teller, commands: &mut Commands) {
    let font = load_font(&teller.assets);
    let key = friends_key(&teller.key_map);
    let with_key = |commands: &mut Commands, text: &str, detail: Option<&str>, kind| {
        let extra = ToastKey {
            detail,
            key: key.as_deref().map(|key| (key, tr("friends.list.title"))),
            glyph_font: teller.assets.load(MONO_FONT_PATH),
        };
        show_toast_with_key(commands, text, extra, kind, font.clone());
    };
    match notice {
        Notice::Request(name) => with_key(
            commands,
            &trf("friends.notice.request", &[("name", name)]),
            None,
            ToastKind::Info,
        ),
        Notice::Requests(count) => with_key(
            commands,
            &trf("friends.notice.requests", &[("count", count)]),
            None,
            ToastKind::Info,
        ),
        Notice::Accepted(name) => {
            let text = trf("friends.notice.accepted", &[("name", name)]);
            show_toast(commands, &text, ToastKind::Info, font.clone());
        }
        Notice::Online(name) => {
            let text = trf("friends.notice.online", &[("name", name)]);
            show_toast(commands, &text, ToastKind::Info, font.clone());
        }
        Notice::Invite(invite) => {
            let name = &invite.from.name;
            let place = presence_line(&invite.place);
            with_key(
                commands,
                &trf("friends.notice.invite", &[("name", name)]),
                Some(&place),
                ToastKind::Invite,
            );
            if *teller.state.get() == GameState::Game {
                if let Some(chat) = teller.chat.as_deref_mut() {
                    let text = match &key {
                        Some(key) => trf(
                            "friends.notice.invite_chat",
                            &[("name", name), ("key", key)],
                        ),
                        None => trf("friends.notice.invite_chat_no_key", &[("name", name)]),
                    };
                    chat.unread.push(ChatEntry::System {
                        text,
                        timestamp: shared::utils::unix_time_ms(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use super::*;

    #[test]
    fn the_hub_is_told_the_menus_a_solo_world_or_a_server_of_its_own() {
        let world = SessionOrigin::World {
            name: "Survie".into(),
        };
        let server = |realm: Option<Uuid>| SessionOrigin::Server {
            name: "Friends".into(),
            ip: "127.0.0.1:8000".into(),
            address: SocketAddr::from(([127, 0, 0, 1], 8000)),
            realm,
            network: None,
        };
        assert_eq!(activity(GameState::Menu, None, false), Activity::Menus);
        assert_eq!(
            activity(GameState::Menu, Some(&world), false),
            Activity::Menus
        );
        assert_eq!(
            activity(GameState::Game, Some(&world), false),
            Activity::Solo
        );
        assert_eq!(
            activity(GameState::Game, Some(&server(None)), false),
            Activity::Elsewhere
        );
        // the hub sees a hosted world and a friend's world itself
        assert_eq!(
            activity(GameState::Game, Some(&server(Some(Uuid::nil()))), false),
            Activity::Menus
        );
        assert_eq!(
            activity(GameState::Game, Some(&server(None)), true),
            Activity::Menus
        );
    }

    #[test]
    fn the_counts_are_those_of_the_view() {
        use rustcraft_protocol::friends::{FriendRequest, Player, Presence};
        let mut friends = Friends::default();
        assert_eq!((friends.waiting(), friends.online()), (0, 0));
        let player = Player {
            account: Uuid::from_u128(2),
            name: "Robin".into(),
        };
        let friend = |id: u128, name: &str, presence| Friend {
            account: Uuid::from_u128(id),
            name: name.into(),
            presence,
            joinable: false,
            level: None,
            friends_for_secs: 0,
        };
        let view = FriendsView {
            friends: vec![
                friend(1, "casey", Presence::Lobby),
                friend(3, "Alex", Presence::Offline { seen_secs: None }),
            ],
            incoming: vec![FriendRequest {
                player,
                sent_secs: 3,
            }],
            ..Default::default()
        };
        assert_eq!(friends.take(view, true), [Notice::Request("Robin".into())]);
        assert_eq!((friends.waiting(), friends.online()), (1, 1));
        assert_eq!(friends.names(), ["Alex", "casey"]);
        assert_eq!(friends.friend(Uuid::from_u128(1)).unwrap().name, "casey");
    }
}
