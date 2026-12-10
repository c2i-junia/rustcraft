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
pub mod here;
pub mod host;
pub mod join;
pub mod notify;
pub mod presence;

use std::collections::HashMap;
use web_time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rustcraft_protocol::friends::{
    Activity, FriendsSync, FriendsView, INVITE_SECS, ONLINE_SECS, SYNC_OPEN_SECS, SYNC_SECS,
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

/// The longest wait between two syncs while the hub cannot be asked: the wait doubles at each
/// failure up to it, unless the hub asks for longer (`Retry-After`).
const BACKOFF_CAP: Duration = Duration::from_secs(60);

/// The longest wait the hub may ask for between two syncs: a wrong header never stops them.
const RETRY_AFTER_CAP: Duration = Duration::from_secs(600);

/// How long a friend must have been offline for its coming online to be told: one missed by a
/// slow sync and seen again is not news.
const OFFLINE_BEFORE_TOLD: Duration = Duration::from_secs(60);

/// How far apart the times an invite was sent, as two views tell them, may be for it to be the
/// same invite: they are rounded to the second, and the view took time to come.
const INVITE_SLACK: Duration = Duration::from_secs(10);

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
    /// Counts each change of the view or of `error`, for what shows them to build again only
    /// then.
    revision: u64,
    /// When the view came: its times (`sent_secs`, `expires_secs`, `seen_secs`) are as old.
    received: Option<Instant>,
    /// The syncs that failed in a row: the next one waits longer.
    failures: u32,
    /// When each friend was last seen online.
    last_online: HashMap<Uuid, Instant>,
    /// The invites told, by the account they were told to, who sent them and when: kept through
    /// a new login, so that an invite told before is not told again.
    told_invites: Vec<(Uuid, Uuid, Instant)>,
}

/// The answer to a sync, with the account it was asked for and the wait the hub asked for.
type SyncAnswer = (Uuid, Result<FriendsView, HubError>, Option<Duration>);

impl Friends {
    /// The friends, requests and invites, once the hub told them.
    pub fn view(&self) -> Option<&FriendsView> {
        self.view.as_ref()
    }

    /// The view while it tells where the friends are now: none while the hub cannot be asked, nor
    /// once it is older than `ONLINE_SECS`. What says who is where shows nothing rather than a
    /// guess; the friends themselves (`view`) do not change in a few seconds.
    pub fn current(&self) -> Option<&FriendsView> {
        self.view
            .as_ref()
            .filter(|_| self.error.is_none() && self.age_secs() <= ONLINE_SECS)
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

    /// Changes with the view and with `error`: what shows them builds again only then.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many seconds old the view is: its times are counted from then.
    pub fn age_secs(&self) -> u64 {
        self.received.map_or(0, |at| at.elapsed().as_secs())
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

    /// Shows `view` as if the hub had told it, in the tests of what shows the friends.
    #[cfg(test)]
    pub fn show_for_test(&mut self, view: FriendsView) {
        self.view = Some(view);
        self.revision += 1;
    }

    /// Takes the view the hub gave instead of the last one, and returns what changed: a friend
    /// coming online only after `OFFLINE_BEFORE_TOLD` offline, an invite only once.
    fn take(&mut self, view: FriendsView, online: bool, now: Instant) -> Vec<Notice> {
        let mut found = notices(self.view.as_ref(), &view, online);
        let me = self.account;
        let told = &mut self.told_invites;
        // those told long ago have expired since
        let kept = Duration::from_secs(INVITE_SECS) + INVITE_SLACK * 6;
        told.retain(|(_, _, sent)| now.saturating_duration_since(*sent) < kept);
        found.retain(|notice| match notice {
            Notice::Online { account, .. } => self
                .last_online
                .get(account)
                .is_none_or(|seen| now.saturating_duration_since(*seen) >= OFFLINE_BEFORE_TOLD),
            Notice::Invite(invite) => {
                let sent = now
                    .checked_sub(Duration::from_secs(invite.sent_secs))
                    .unwrap_or(now);
                let apart = |at: Instant| {
                    at.saturating_duration_since(sent)
                        .max(sent.saturating_duration_since(at))
                };
                let before = told.iter().any(|&(to, from, at)| {
                    Some(to) == me && from == invite.from.account && apart(at) <= INVITE_SLACK
                });
                if let (false, Some(me)) = (before, me) {
                    told.push((me, invite.from.account, sent));
                }
                !before
            }
            _ => true,
        });
        for friend in view.friends.iter().filter(|friend| friend.is_online()) {
            self.last_online.insert(friend.account, now);
        }
        self.view = Some(view);
        self.error = None;
        self.received = Some(now);
        self.revision += 1;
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
        let (revision, told_invites) = (
            friends.revision + 1,
            std::mem::take(&mut friends.told_invites),
        );
        *friends = Friends {
            account: id,
            next: id.map(|_| now),
            revision,
            told_invites,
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
            Some((asked, result, retry_after)) => {
                friends.sync = None;
                let again = std::mem::take(&mut friends.again);
                let next = if result.is_ok() {
                    friends.failures = 0;
                    if again {
                        now
                    } else {
                        now + every
                    }
                } else {
                    friends.failures = friends.failures.saturating_add(1);
                    now + backoff(every, friends.failures, retry_after)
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
    // the screen just opened: no need to wait for the slower rhythm, unless the hub is down
    if let (Some(next), 0) = (friends.next, friends.failures) {
        if next > now + every {
            friends.next = Some(now + every);
        }
    }
    let (Some(file), None, Some(next)) = (file, &friends.sync, friends.next) else {
        return;
    };
    let activity = whereabouts.activity();
    // another activity goes at once, unless the hub is down
    if now < next && (friends.told.as_ref() == Some(&activity) || friends.failures > 0) {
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
        InFlight::spawn_async(
            (
                asked,
                Err(HubError::Unreachable("no thread to ask on".into())),
                None,
            ),
            async move {
                let (result, retry_after) = client.sync_friends(&session, &sync).await;
                (asked, result, retry_after)
            },
        ),
    ));
}

/// The wait before the next sync after `failures` failed in a row: twice longer at each, up to
/// `BACKOFF_CAP`, or what the hub asked for.
fn backoff(every: Duration, failures: u32, retry_after: Option<Duration>) -> Duration {
    let doubled = every.saturating_mul(1 << failures.min(16)).min(BACKOFF_CAP);
    retry_after.map_or(doubled, |asked| doubled.max(asked.min(RETRY_AFTER_CAP)))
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
            let online = !teller.settings.mute_friends_online;
            let found = friends.take(view, online, Instant::now());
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
            let error = calls::friends_error(&error, hub);
            if friends.error.as_ref() != Some(&error) {
                friends.error = Some(error);
                friends.revision += 1;
            }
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
        Notice::Online { name, .. } => {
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

    use rustcraft_protocol::friends::{Friend, PlayInvite, Presence};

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
        use rustcraft_protocol::friends::{FriendRequest, Player};
        let mut friends = Friends::default();
        assert_eq!((friends.waiting(), friends.online()), (0, 0));
        let player = Player {
            account: Uuid::from_u128(2),
            name: "Robin".into(),
        };
        let named = |id, name: &str, presence| Friend {
            name: name.into(),
            ..friend(id, presence)
        };
        let view = FriendsView {
            friends: vec![
                named(1, "casey", Presence::Lobby),
                named(3, "Alex", OFFLINE),
            ],
            incoming: vec![FriendRequest {
                player,
                sent_secs: 3,
            }],
            ..Default::default()
        };
        let revision = friends.revision();
        assert_eq!(
            friends.take(view, true, Instant::now()),
            [Notice::Request("Robin".into())]
        );
        assert_eq!((friends.waiting(), friends.online()), (1, 1));
        assert_eq!(friends.names(), ["Alex", "casey"]);
        assert_ne!(friends.revision(), revision);
    }

    fn friend(id: u128, presence: Presence) -> Friend {
        Friend {
            account: Uuid::from_u128(id),
            name: format!("friend {id}"),
            presence,
            joinable: false,
            level: None,
            friends_for_secs: 0,
        }
    }

    fn with(friends: Vec<Friend>, invites: Vec<PlayInvite>) -> FriendsView {
        FriendsView {
            friends,
            invites,
            ..Default::default()
        }
    }

    const OFFLINE: Presence = Presence::Offline { seen_secs: None };

    #[test]
    fn a_friend_coming_online_is_told_only_after_a_minute_offline() {
        let mut friends = Friends {
            account: Some(Uuid::from_u128(9)),
            ..Default::default()
        };
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let online = || with(vec![friend(1, Presence::Menus)], Vec::new());
        let offline = || with(vec![friend(1, OFFLINE)], Vec::new());
        assert!(friends.take(online(), true, at(0)).is_empty());
        // a sync that missed it: offline 20 s, not news
        assert!(friends.take(offline(), true, at(10)).is_empty());
        assert!(friends.take(online(), true, at(20)).is_empty());
        // gone for longer: told
        assert!(friends.take(offline(), true, at(30)).is_empty());
        assert_eq!(
            friends.take(online(), true, at(90)),
            [Notice::Online {
                account: Uuid::from_u128(1),
                name: "friend 1".into()
            }]
        );
    }

    #[test]
    fn an_invite_is_told_once_through_a_new_login_of_the_account() {
        use rustcraft_protocol::friends::Player;
        let me = Uuid::from_u128(9);
        let invite = |sent_secs| PlayInvite {
            from: Player {
                account: Uuid::from_u128(1),
                name: "Casey".into(),
            },
            place: Presence::Lobby,
            sent_secs,
            expires_secs: INVITE_SECS - sent_secs,
        };
        let start = Instant::now();
        let mut friends = Friends {
            account: Some(me),
            ..Default::default()
        };
        let view = |sent| with(vec![friend(1, Presence::Lobby)], vec![invite(sent)]);
        assert_eq!(friends.take(view(5), true, start).len(), 1);
        // logged out and in again, 2 minutes later: the first view tells it no more
        let mut again = Friends {
            account: Some(me),
            told_invites: std::mem::take(&mut friends.told_invites),
            ..Default::default()
        };
        let later = start + Duration::from_secs(120);
        assert!(again.take(view(125), true, later).is_empty());
        // sent anew since: told
        assert_eq!(again.take(view(1), true, later).len(), 1);
        // another account is told it
        let mut other = Friends {
            account: Some(Uuid::from_u128(10)),
            told_invites: std::mem::take(&mut again.told_invites),
            ..Default::default()
        };
        assert_eq!(other.take(view(126), true, later).len(), 1);
    }

    #[test]
    fn where_the_friends_are_is_told_only_from_a_fresh_view() {
        let mut friends = Friends::default();
        assert!(friends.current().is_none());
        let now = Instant::now();
        friends.take(
            with(vec![friend(1, Presence::Lobby)], Vec::new()),
            true,
            now,
        );
        assert!(friends.current().is_some());
        // the hub cannot be asked: the view stays, but says nothing of where they are now
        friends.error = Some("down".into());
        assert!(friends.view().is_some() && friends.current().is_none());
        friends.error = None;
        // too old, without a new answer
        friends.received = now.checked_sub(Duration::from_secs(ONLINE_SECS + 5));
        assert!(friends.received.is_some());
        assert!(friends.current().is_none());
    }

    #[test]
    fn the_syncs_wait_longer_while_the_hub_fails_and_as_long_as_it_asks() {
        let every = Duration::from_secs(3);
        assert_eq!(backoff(every, 1, None), Duration::from_secs(6));
        assert_eq!(backoff(every, 3, None), Duration::from_secs(24));
        assert_eq!(backoff(every, 40, None), BACKOFF_CAP);
        assert_eq!(
            backoff(every, 1, Some(Duration::from_secs(120))),
            Duration::from_secs(120)
        );
        assert_eq!(
            backoff(every, 1, Some(Duration::from_secs(86_400))),
            RETRY_AFTER_CAP
        );
    }
}
