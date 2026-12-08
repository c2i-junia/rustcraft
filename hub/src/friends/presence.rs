//! Where friends are, and whether a player can join them there.
//!
//! [`look`] reads, for a player and some of its friends, in a few queries whatever the hub knows
//! of each: its settings, the server of the official network its server last told
//! (`network_presence`), the hosted world that lists it as connected (`realms.connected`), the
//! relay's sessions, and what its game said ([`super::sync`]). [`Place`] is the best of these
//! for each, in the order of [`rustcraft_protocol::friends`]: appearing offline first, then the
//! official network, a hosted world, the relay (hosting, then a guest), what the game said, and
//! offline last. [`Looked::check`] tells whether the player can join a friend at its place, and
//! why not ([`Refusal`]): the friends' list shows it as `joinable`, and joining
//! ([`super::join`]) checks the same.

use std::collections::{HashMap, HashSet};

use rustcraft_protocol::friends::{Activity, Presence, ONLINE_SECS};
use uuid::Uuid;

use crate::{network::parties, presence::CONNECTED_SECS, AppState};

/// An instance of the official network: a lobby or a game.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Instance {
    pub realm: Uuid,
    /// `lobby` or `game`.
    pub kind: String,
    pub game: Option<String>,
    /// `waiting`, `playing`, `ending`, as its server last told; none before it told.
    pub phase: Option<String>,
    /// Whether it runs, not only starts.
    pub running: bool,
    pub slot: Option<i16>,
    pub token_hash: Option<Vec<u8>>,
    /// Its players, with the places kept for those on their way there.
    pub players: u32,
    /// The most players a game's round takes now, as its server told (`parties::room`).
    pub max_players: Option<u32>,
}

impl Instance {
    pub fn is_lobby(&self) -> bool {
        self.kind == "lobby"
    }
}

/// A hosted world a friend is connected to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RealmPlace {
    pub realm: Uuid,
    pub name: String,
    pub slot: Option<i16>,
    /// Whether the one who looks owns it or is one of its members.
    pub viewer_member: bool,
    /// Whether the friend owns it: its invite to this world makes a member.
    pub friend_owns: bool,
}

/// Where a friend is, as the hub sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    /// It appears offline.
    Hidden,
    Network(Instance),
    Realm(RealmPlace),
    /// In its own world, opened to friends through the relay: `guests` came, and its session
    /// has room for one more or not.
    Hosting {
        guests: u32,
        max: u32,
        room: bool,
    },
    /// In the world of `host`, through the relay. `host_name` is told only when the one who
    /// looks is a friend of `host` and `host` does not appear offline, empty otherwise: a block
    /// or a hidden host never shows through its guests. `joinable_host` when the one who looks
    /// may join `host` too: such a friend, and its session has room.
    Guest {
        host: Uuid,
        host_name: String,
        joinable_host: bool,
    },
    /// What its game said, within [`ONLINE_SECS`].
    Told(Activity),
    Offline {
        seen_secs: Option<u64>,
    },
}

/// Why a player cannot join a friend where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Offline,
    Menus,
    Solo,
    Elsewhere,
    /// Its server still starts.
    Starting,
    /// Its lobby, game or world has no room left.
    Full,
    /// In a round of the game of this name.
    Playing(String),
    /// The player is there already.
    AlreadyThere,
    /// A hosted world the player may not enter.
    NotMember,
    /// The hub runs no relay.
    NoRelay,
    /// In the world of `host`, whom the player may not join: its name, empty when it is not
    /// told.
    GuestOfStranger(String),
}

impl Refusal {
    /// Why the player cannot join `friend`, told to it.
    pub fn to_joiner(&self, friend: &str) -> String {
        match self {
            Refusal::Offline => format!("{friend} is offline."),
            Refusal::Menus => format!("{friend} is in the menus, not in a world you can join."),
            Refusal::Solo => {
                format!("{friend} plays in a world of their own that is not opened to friends.")
            }
            Refusal::Elsewhere => format!("{friend} is on a server you cannot be sent to."),
            Refusal::Starting => {
                format!("{friend}'s server is still starting. Try again in a moment.")
            }
            Refusal::Full => format!("There is no room left where {friend} is."),
            Refusal::Playing(game) => format!("{friend} is in the middle of a game of {game}."),
            Refusal::AlreadyThere => format!("You are already with {friend}."),
            Refusal::NotMember => {
                format!("{friend} is in a hosted world you are not a member of.")
            }
            Refusal::NoRelay => "This hub cannot open worlds to friends.".into(),
            Refusal::GuestOfStranger(host) if host.is_empty() => {
                format!("{friend} is in the world of a player you cannot join.")
            }
            Refusal::GuestOfStranger(host) => {
                format!("{friend} is in the world of {host}, who would have to invite you.")
            }
        }
    }

    /// Why `friend` could not join the player that invites it, told to that player.
    pub fn to_inviter(&self, friend: &str) -> String {
        match self {
            Refusal::Offline | Refusal::Menus => {
                "Your friends cannot join you here: play on the official server, in a hosted world or in a world opened to friends first.".into()
            }
            Refusal::Solo => "Open your world to friends first.".into(),
            Refusal::Elsewhere => "Your friends cannot be sent to this server.".into(),
            Refusal::Starting => "Your server is still starting. Try again in a moment.".into(),
            Refusal::Full => format!("There is no room left for {friend} where you are."),
            Refusal::Playing(game) => {
                format!("You are in the middle of a game of {game}: invite {friend} once it is over.")
            }
            Refusal::AlreadyThere => format!("{friend} is already with you."),
            Refusal::NotMember => {
                "Only the owner of this world can invite players to it.".into()
            }
            Refusal::NoRelay => "This hub cannot open worlds to friends.".into(),
            Refusal::GuestOfStranger(_) => {
                "You are in a friend's world: only its host can invite players to it.".into()
            }
        }
    }
}

/// Where the one who looks is, as the hub sees it: to tell that it is with a friend already,
/// and whether joining one on the network moves it there from where it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Viewer {
    pub account: Uuid,
    /// The instance of the official network it is on now.
    pub network: Option<Uuid>,
    /// The hosted world it is connected to.
    pub realm: Option<Uuid>,
    /// The host of the relay whose world it is in.
    pub guest_of: Option<Uuid>,
}

/// What [`look`] found: the one who looks, the place of each friend looked at, and the friends
/// whose invite to play it has not answered, each with the hosted world it was invited to, when
/// the invite was sent from one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looked {
    pub viewer: Viewer,
    pub places: HashMap<Uuid, Place>,
    pub invited_by: HashMap<Uuid, Option<Uuid>>,
}

/// A row of `network_presence`, with the instance it names when that one starts or runs.
#[derive(sqlx::FromRow)]
struct NetworkRow {
    account_id: Uuid,
    online: bool,
    seen_secs: i64,
    realm: Option<Uuid>,
    kind: Option<String>,
    game: Option<String>,
    phase: Option<String>,
    state: Option<String>,
    slot: Option<i16>,
    token_hash: Option<Vec<u8>>,
    players: Option<i32>,
    max_players: Option<i32>,
}

/// A hosted world that runs with some of the accounts looked at.
#[derive(sqlx::FromRow)]
struct RealmRow {
    id: Uuid,
    name: String,
    owner_id: Uuid,
    slot: Option<i16>,
    connected: Vec<Uuid>,
}

fn secs(secs: i64) -> u64 {
    u64::try_from(secs).unwrap_or(0)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The places of `friends`, as `viewer` sees them, and where `viewer` is. `friends` are taken
/// as friends of `viewer`: the caller checked it.
pub(crate) async fn look(
    state: &AppState,
    viewer: Uuid,
    friends: &[Uuid],
) -> Result<Looked, sqlx::Error> {
    let db = &state.db;
    let mut accounts: Vec<Uuid> = friends.to_vec();
    accounts.push(viewer);
    let relay_up = state.relay.public().is_some();
    let relay = state.relay.friends_of(&accounts);
    // the hosts whose world a friend is in, whom the viewer may join too
    let hosts: Vec<Uuid> = relay
        .iter()
        .filter(|session| {
            session
                .guests
                .iter()
                .any(|&(guest, arrived)| arrived && friends.contains(&guest))
        })
        .map(|session| session.host)
        .collect();
    let mut with_hosts = accounts.clone();
    with_hosts.extend(&hosts);

    let hidden: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT account_id FROM friend_settings WHERE appear_offline AND account_id = ANY($1)",
    )
    .bind(&with_hosts)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();

    let network: Vec<NetworkRow> = sqlx::query_as(
        "SELECT p.account_id, \
             (p.seen_at > now() - $2 * interval '1 second' AND r.id IS NOT NULL) AS online, \
             floor(extract(epoch FROM now() - p.seen_at))::bigint AS seen_secs, \
             r.id AS realm, r.kind, r.game, r.phase, r.state, r.slot, r.token_hash, \
             (r.players + (SELECT count(*) FROM network_party_moves m \
                           WHERE m.realm_id = r.id))::int AS players, r.max_players \
         FROM network_presence p \
         LEFT JOIN realms r ON r.id = p.realm_id AND r.kind <> 'hosted' \
             AND r.state IN ('starting', 'running') \
         WHERE p.account_id = ANY($1)",
    )
    .bind(&accounts)
    .bind(parties::ONLINE_SECS)
    .fetch_all(db)
    .await?;

    let realms: Vec<RealmRow> = sqlx::query_as(
        "SELECT id, name, owner_id, slot, connected FROM realms \
         WHERE kind = 'hosted' AND state = 'running' AND owner_id IS NOT NULL \
             AND connected && $1 AND connected_at > now() - $2 * interval '1 second'",
    )
    .bind(&accounts)
    .bind(CONNECTED_SECS as f64)
    .fetch_all(db)
    .await?;
    let realm_ids: Vec<Uuid> = realms.iter().map(|realm| realm.id).collect();
    let roles: HashMap<(Uuid, Uuid), String> = if realm_ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (Uuid, Uuid, String)>(
            "SELECT realm_id, account_id, role FROM realm_members \
             WHERE realm_id = ANY($1) AND account_id = ANY($2)",
        )
        .bind(&realm_ids)
        .bind(&accounts)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|(realm, account, role)| ((realm, account), role))
        .collect()
    };

    let activity: Vec<(Uuid, String, bool, i64)> = sqlx::query_as(
        "SELECT account_id, activity, seen_at > now() - $2 * interval '1 second', \
             floor(extract(epoch FROM now() - seen_at))::bigint \
         FROM friend_activity WHERE account_id = ANY($1)",
    )
    .bind(&accounts)
    .bind(ONLINE_SECS as f64)
    .fetch_all(db)
    .await?;

    let invited_by: HashMap<Uuid, Option<Uuid>> = sqlx::query_as(
        "SELECT from_id, realm_id FROM friend_invites \
         WHERE to_id = $1 AND from_id = ANY($2) AND expires_at > now()",
    )
    .bind(viewer)
    .bind(friends)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();

    // the hosts of the relay: their names, and whether they are friends of the viewer
    let (host_names, host_friends): (HashMap<Uuid, String>, HashSet<Uuid>) = if hosts.is_empty() {
        Default::default()
    } else {
        let names = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, username::text FROM accounts WHERE id = ANY($1)",
        )
        .bind(&hosts)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect();
        let friends_of_viewer = sqlx::query_scalar::<_, Uuid>(
            "SELECT a.id FROM friendships f \
             JOIN accounts a ON a.id = CASE WHEN f.account_a = $1 THEN f.account_b \
                                            ELSE f.account_a END \
             WHERE (f.account_a = $1 OR f.account_b = $1) AND a.id = ANY($2) \
                 AND a.status = 'active'",
        )
        .bind(viewer)
        .bind(&hosts)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect();
        (names, friends_of_viewer)
    };

    // where the viewer is
    let mut looked = Looked {
        viewer: Viewer {
            account: viewer,
            network: network
                .iter()
                .find(|row| row.account_id == viewer && row.online)
                .and_then(|row| row.realm),
            realm: realms
                .iter()
                .find(|realm| realm.connected.contains(&viewer))
                .map(|realm| realm.id),
            guest_of: relay
                .iter()
                .find(|session| session.guests.iter().any(|&(guest, _)| guest == viewer))
                .map(|session| session.host),
        },
        places: HashMap::new(),
        invited_by,
    };

    for &friend in friends {
        let place = if hidden.contains(&friend) {
            Place::Hidden
        } else if let Some(row) = network
            .iter()
            .find(|row| row.account_id == friend && row.online)
        {
            Place::Network(Instance {
                realm: row.realm.unwrap_or_default(),
                kind: row.kind.clone().unwrap_or_default(),
                game: row.game.clone(),
                phase: row.phase.clone(),
                running: row.state.as_deref() == Some("running"),
                slot: row.slot,
                token_hash: row.token_hash.clone(),
                players: u32::try_from(row.players.unwrap_or(0)).unwrap_or(0),
                max_players: row.max_players.and_then(|max| u32::try_from(max).ok()),
            })
        } else if let Some(realm) = realms
            .iter()
            .find(|realm| realm.connected.contains(&friend))
        {
            let role = |account| roles.get(&(realm.id, account)).map(String::as_str);
            Place::Realm(RealmPlace {
                realm: realm.id,
                name: realm.name.clone(),
                slot: realm.slot,
                viewer_member: realm.owner_id == viewer || role(viewer).is_some(),
                friend_owns: realm.owner_id == friend,
            })
        } else if let Some(session) = relay.iter().find(|s| s.host == friend) {
            Place::Hosting {
                guests: count(session.guests.iter().filter(|&&(_, came)| came).count()),
                max: count(session.max),
                room: relay_up && session.room,
            }
        } else if let Some(session) = relay.iter().find(|session| {
            session
                .guests
                .iter()
                .any(|&(guest, came)| guest == friend && came)
        }) {
            let host = session.host;
            // a host that blocked the viewer, or hides, is never named
            let told = host == viewer || (host_friends.contains(&host) && !hidden.contains(&host));
            Place::Guest {
                host,
                host_name: match told {
                    true => host_names.get(&host).cloned().unwrap_or_default(),
                    false => String::new(),
                },
                joinable_host: relay_up && told && host != viewer && session.room,
            }
        } else if let Some((_, told, _, _)) = activity
            .iter()
            .find(|(account, _, online, _)| *account == friend && *online)
        {
            Place::Told(parse_activity(told))
        } else {
            // the latest of what the game said and where the network saw it
            let seen = [
                activity
                    .iter()
                    .find(|(account, ..)| *account == friend)
                    .map(|&(.., ago)| secs(ago)),
                network
                    .iter()
                    .find(|row| row.account_id == friend)
                    .map(|row| secs(row.seen_secs)),
            ];
            Place::Offline {
                seen_secs: seen.into_iter().flatten().min(),
            }
        };
        looked.places.insert(friend, place);
    }
    Ok(looked)
}

/// The name `friend_activity.activity` keeps for `activity`.
pub(crate) fn activity_name(activity: &Activity) -> &'static str {
    match activity {
        Activity::Menus => "menus",
        Activity::Solo => "solo",
        Activity::Elsewhere => "elsewhere",
    }
}

fn parse_activity(name: &str) -> Activity {
    match name {
        "solo" => Activity::Solo,
        "elsewhere" => Activity::Elsewhere,
        _ => Activity::Menus,
    }
}

impl Looked {
    /// Where `friend` is, as the viewer sees it.
    pub fn presence(&self, friend: Uuid) -> Presence {
        match self.places.get(&friend) {
            None | Some(Place::Hidden) => Presence::Offline { seen_secs: None },
            Some(Place::Offline { seen_secs }) => Presence::Offline {
                seen_secs: *seen_secs,
            },
            Some(Place::Network(instance)) if instance.is_lobby() => Presence::Lobby,
            Some(Place::Network(instance)) => Presence::Game {
                game: instance.game.clone().unwrap_or_default(),
                phase: instance.phase.clone(),
            },
            Some(Place::Realm(realm)) => Presence::Realm {
                // told to those who may join it only
                name: self.may_enter(friend, realm).then(|| realm.name.clone()),
            },
            Some(&Place::Hosting { guests, max, .. }) => Presence::Hosting { guests, max },
            Some(Place::Guest { host_name, .. }) => Presence::Guest {
                host: host_name.clone(),
            },
            Some(Place::Told(Activity::Menus)) => Presence::Menus,
            Some(Place::Told(Activity::Solo)) => Presence::Solo,
            Some(Place::Told(Activity::Elsewhere)) => Presence::Elsewhere,
        }
    }

    /// Whether the viewer may enter the hosted world `realm` where `friend` is: it is a member,
    /// or the friend owns it and invited it there.
    pub fn may_enter(&self, friend: Uuid, realm: &RealmPlace) -> bool {
        realm.viewer_member
            || (realm.friend_owns && self.invited_by.get(&friend) == Some(&Some(realm.realm)))
    }

    /// Whether the viewer can join `friend` where it is now, and why not.
    pub fn check(&self, state: &AppState, friend: Uuid) -> Result<(), Refusal> {
        let viewer = &self.viewer;
        match self.places.get(&friend) {
            None | Some(Place::Hidden | Place::Offline { .. }) => Err(Refusal::Offline),
            Some(Place::Told(Activity::Menus)) => Err(Refusal::Menus),
            Some(Place::Told(Activity::Solo)) => Err(Refusal::Solo),
            Some(Place::Told(Activity::Elsewhere)) => Err(Refusal::Elsewhere),
            Some(Place::Network(instance)) => {
                if viewer.network == Some(instance.realm) {
                    return Err(Refusal::AlreadyThere);
                }
                if !instance.running || instance.slot.is_none() || instance.token_hash.is_none() {
                    return Err(Refusal::Starting);
                }
                if instance.is_lobby() {
                    return match instance.players < state.realms.lobby_players {
                        true => Ok(()),
                        false => Err(Refusal::Full),
                    };
                }
                let catalogue = state.realms.games.get();
                let game = instance.game.as_deref().and_then(|id| catalogue.game(id));
                let name = game.map_or_else(
                    || instance.game.clone().unwrap_or_else(|| "a game".into()),
                    |game| game.name.clone(),
                );
                if instance
                    .phase
                    .as_deref()
                    .is_some_and(|phase| phase != "waiting")
                {
                    return Err(Refusal::Playing(name));
                }
                match game {
                    Some(game)
                        if instance.players
                            < parties::room(game.max_players, instance.max_players) =>
                    {
                        Ok(())
                    }
                    _ => Err(Refusal::Full),
                }
            }
            Some(Place::Realm(realm)) => {
                if viewer.realm == Some(realm.realm) {
                    Err(Refusal::AlreadyThere)
                } else if !self.may_enter(friend, realm) {
                    Err(Refusal::NotMember)
                } else if realm.slot.is_none() {
                    Err(Refusal::Starting)
                } else {
                    Ok(())
                }
            }
            Some(&Place::Hosting { room, .. }) => {
                if viewer.guest_of == Some(friend) {
                    Err(Refusal::AlreadyThere)
                } else if state.relay.public().is_none() {
                    Err(Refusal::NoRelay)
                } else if !room {
                    Err(Refusal::Full)
                } else {
                    Ok(())
                }
            }
            Some(Place::Guest {
                host,
                host_name,
                joinable_host,
            }) => {
                if viewer.account == *host || viewer.guest_of == Some(*host) {
                    Err(Refusal::AlreadyThere)
                } else if !joinable_host {
                    Err(Refusal::GuestOfStranger(host_name.clone()))
                } else {
                    Ok(())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refusals_read_as_sentences_for_both_sides() {
        let playing = Refusal::Playing("Bed Wars".into());
        assert_eq!(
            playing.to_joiner("Casey"),
            "Casey is in the middle of a game of Bed Wars."
        );
        assert_eq!(
            playing.to_inviter("Alex"),
            "You are in the middle of a game of Bed Wars: invite Alex once it is over."
        );
        assert_eq!(
            Refusal::AlreadyThere.to_inviter("Alex"),
            "Alex is already with you."
        );
        for name in ["menus", "solo", "elsewhere"] {
            assert_eq!(activity_name(&parse_activity(name)), name);
        }
    }
}
