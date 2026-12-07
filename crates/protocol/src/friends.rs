//! The JSON types of the friends API of the hub (`/v1/friends/*`).
//!
//! A friend is another account both agreed to: one sent a request, the other accepted it. The
//! game keeps its friends' list in step by calling [`FriendsSync`] every few seconds while it is
//! logged in, which also tells the hub where the player is when the hub cannot see it itself
//! (in the menus, in a solo world). The answer, [`FriendsView`], is the whole picture: the
//! friends and where each is, the requests both ways, the invites to play and the settings. The
//! game tells what changed (a new request, a friend that came online, an invite) by comparing it
//! with the one before, so the hub keeps no queue of notifications.
//!
//! Where a friend is ([`Presence`]) is what the hub knows best of it, in this order: on the
//! official network (a lobby or a game), in a hosted world (a realm), inviting friends to its own
//! world through the relay, in a friend's world, then what the game said (menus, solo, a server
//! of its own). A friend that appears offline, or that the hub has not heard of for
//! [`ONLINE_SECS`], is [`Presence::Offline`].
//!
//! Joining a friend ([`JoinTicket`], `POST /v1/friends/{account}/join`) works wherever it can be
//! joined, without a code: the hub hands the address and the token the place needs. An invite to
//! play ([`PlayInvite`]) is a friend asking to be joined; accepting it is joining them.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::{HostingGuest, RealmAddress};

/// How often the game calls [`FriendsSync`] while it is logged in, in seconds.
pub const SYNC_SECS: u64 = 10;
/// How often it calls it while the friends' screen or panel is open, in seconds.
pub const SYNC_OPEN_SECS: u64 = 3;
/// How long after its last [`FriendsSync`] a player that the hub sees nowhere else counts as
/// online, in seconds: a little more than two calls.
pub const ONLINE_SECS: u64 = 25;
/// The most friends an account has.
pub const MAX_FRIENDS: usize = 200;
/// The most requests an account has sent that are not answered yet.
pub const MAX_OUTGOING: usize = 50;
/// How long an invite to play lasts, in seconds.
pub const INVITE_SECS: u64 = 300;

/// `POST /v1/friends/sync`: where the player is, as far as the game knows; the answer is a
/// [`FriendsView`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendsSync {
    pub activity: Activity,
}

/// What the game knows of where its player is. The hub knows better for the official network,
/// the hosted worlds and the relay, and uses this only when it sees the player nowhere else.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    /// In the menus.
    #[default]
    Menus,
    /// In a world of its own, not opened to friends.
    Solo,
    /// On a server that is neither of the official network nor a hosted world: its address is
    /// never told.
    Elsewhere,
}

/// The answer to [`FriendsSync`] and `GET /v1/friends`: everything the friends' screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendsView {
    /// The friends, those online first (the joinable ones before the others), then by name.
    pub friends: Vec<Friend>,
    /// The requests others sent this player, the latest first.
    #[serde(default)]
    pub incoming: Vec<FriendRequest>,
    /// The requests this player sent that are not answered yet, the latest first.
    #[serde(default)]
    pub outgoing: Vec<FriendRequest>,
    /// The invites to play this player has not answered, the latest first. Expired ones are
    /// left out.
    #[serde(default)]
    pub invites: Vec<PlayInvite>,
    /// The friends this player invited to play, whose invite still runs.
    #[serde(default)]
    pub invited: Vec<Uuid>,
    /// The players this player blocked, by name.
    #[serde(default)]
    pub blocked: Vec<Player>,
    #[serde(default)]
    pub settings: FriendSettings,
}

/// Another account, by its id and its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    pub account: Uuid,
    pub name: String,
}

/// A friend, and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Friend {
    pub account: Uuid,
    pub name: String,
    pub presence: Presence,
    /// Whether this player can join it where it is now (`POST /v1/friends/{account}/join`).
    #[serde(default)]
    pub joinable: bool,
    /// Its level on the official network, once it played a round there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// How long they have been friends, in seconds.
    #[serde(default)]
    pub friends_for_secs: u64,
}

impl Friend {
    pub fn is_online(&self) -> bool {
        !matches!(self.presence, Presence::Offline { .. })
    }
}

/// Where a friend is, as its friends see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Presence {
    /// Not playing, or appearing offline. `seen_secs` is how long ago it was last online, when
    /// the hub knows and the friend does not appear offline.
    Offline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seen_secs: Option<u64>,
    },
    /// In the menus of the game.
    Menus,
    /// In a world of its own, not opened to friends.
    Solo,
    /// In a lobby of the official network.
    Lobby,
    /// In a game of the official network: its id (`floor`, `bedwars`...), which the game
    /// translates as `<game>.name`, and its phase when the hub knows it (`waiting`, `playing`...).
    Game {
        game: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
    },
    /// In a hosted world. Its name is told only to those who may join it (its owner and its
    /// members); the others see `None`.
    Realm {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// In its own world, opened to friends through the relay, with `guests` friends of at most
    /// `max`.
    Hosting { guests: u32, max: u32 },
    /// In the world of `host`, opened to friends through the relay. `host` is told only when it
    /// is a friend of this player too and does not appear offline; it is empty otherwise, which
    /// the game shows as "in a friend's world".
    Guest { host: String },
    /// On a server of its own (an address typed by hand).
    Elsewhere,
}

/// A request to be friends, from or to `player`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendRequest {
    pub player: Player,
    /// How long ago it was sent, in seconds.
    pub sent_secs: u64,
}

/// An invite to play: `from` asks this player to join it at `place`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayInvite {
    pub from: Player,
    /// Where `from` is now, as [`Friend::presence`] tells it.
    pub place: Presence,
    /// How long ago it was sent, in seconds.
    pub sent_secs: u64,
    /// How long it still runs, in seconds.
    pub expires_secs: u64,
}

/// What an account lets its friends and the others do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendSettings {
    /// Whether others may send it friend requests. When not, a request to it is refused with
    /// [`crate::api::ErrorCode::RequestsClosed`].
    pub accept_requests: bool,
    /// Whether it appears offline to its friends, wherever it is. It can still join them, and
    /// they cannot join it.
    pub appear_offline: bool,
}

impl Default for FriendSettings {
    fn default() -> Self {
        Self {
            accept_requests: true,
            appear_offline: false,
        }
    }
}

/// `POST /v1/friends/requests`: asks the player of this name (any case) to be friends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendFriendRequest {
    pub name: String,
}

/// The answer to [`SendFriendRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum FriendRequestOutcome {
    /// The request waits for the other's answer.
    Sent { player: Player },
    /// The other had sent this player a request already: they are friends now.
    Friends { player: Player },
}

/// The answer to `POST /v1/friends/{account}/join`, and to accepting an invite: how to join the
/// friend where it is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JoinTicket {
    /// A server of the official network (the friend's lobby or its game), with the connect token
    /// of this player: the game connects as it does to the official network.
    Network { address: RealmAddress },
    /// The player is on a server of the official network already: that server sends it to the
    /// friend within a few seconds (as a group follows its leader), and the game has nothing to
    /// do.
    Moving,
    /// A hosted world this player may join (it is a member, or the invite of its owner to that
    /// world made it one).
    Realm {
        realm: Uuid,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<RealmAddress>,
    },
    /// The friend's own world, through the relay: the game starts a guest bridge with it, as
    /// "Join with a code" does.
    Hosting { host: String, guest: HostingGuest },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_and_tickets_read_as_the_hub_writes_them() {
        let presence: Presence =
            serde_json::from_str(r#"{"state":"game","game":"bedwars","phase":"waiting"}"#).unwrap();
        assert_eq!(
            presence,
            Presence::Game {
                game: "bedwars".into(),
                phase: Some("waiting".into())
            }
        );
        let offline = serde_json::to_value(Presence::Offline { seen_secs: None }).unwrap();
        assert_eq!(offline, serde_json::json!({"state": "offline"}));
        let ticket = serde_json::to_value(JoinTicket::Moving).unwrap();
        assert_eq!(ticket, serde_json::json!({"kind": "moving"}));
        let view: FriendsView = serde_json::from_str(r#"{"friends":[]}"#).unwrap();
        assert_eq!(view.settings, FriendSettings::default());
    }
}
