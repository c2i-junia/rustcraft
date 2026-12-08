//! Joining a friend where it is, and inviting a friend to do so.
//!
//! [`join`] answers how to get to the friend ([`JoinTicket`]), wherever
//! [`super::presence::Looked::check`] says it can be joined:
//!
//! - On the official network, a place in its lobby or its game (one that waits for players and
//!   has room), counted at once as the queue counts its players. A player on a server of the
//!   network already is moved by that server, as a group follows its leader
//!   (`network_party_moves`): [`JoinTicket::Moving`]. Any other gets the address with its
//!   connect token ([`JoinTicket::Network`]).
//! - In a hosted world: its owner and its members join it as always; a player its owner invited
//!   to that world becomes a member first (audited `realm_member_invited`).
//! - In its world opened to friends, or as a guest of a friend's: a guest token of the relay,
//!   without the code.
//!
//! An invite to play ([`invite`]) asks a friend to join; joining the one who invited answers it.
//! An invite while both are on the official network is also an invite into the inviter's group,
//! which the friend sees in game.

use std::time::Instant;

use rand::rngs::OsRng;
use rustcraft_protocol::{
    api::{ErrorCode, HostingGuest, RealmAddress},
    friends::{JoinTicket, INVITE_SECS},
};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::presence::{self, Place};
use crate::{
    audit,
    error::AppError,
    hosting::relay::JoinError,
    network::{self, netcode, parties},
    AppState,
};

fn not_joinable(message: String) -> AppError {
    AppError::new(ErrorCode::NotJoinable, message)
}

/// The name of `friend` when it is a friend of `account`; `not_friends` otherwise.
async fn friend_name(
    conn: &mut PgConnection,
    account: Uuid,
    friend: Uuid,
) -> Result<String, AppError> {
    if friend == account || !super::are_friends(conn, account, friend).await? {
        return Err(super::not_friends());
    }
    match super::player(conn, friend).await? {
        Some(player) => Ok(player.name),
        None => Err(super::not_friends()),
    }
}

/// How `account` joins its friend `friend` where it is now: `not_friends` when it is not a
/// friend, `not_joinable` with why when it cannot be joined there. A running invite of `friend`
/// is answered by it.
pub async fn join(state: &AppState, account: Uuid, friend: Uuid) -> Result<JoinTicket, AppError> {
    let name = {
        let mut conn = state.db.acquire().await?;
        friend_name(&mut conn, account, friend).await?
    };
    let looked = presence::look(state, account, &[friend]).await?;
    looked
        .check(state, friend)
        .map_err(|why| not_joinable(why.to_joiner(&name)))?;
    let ticket = match looked.places.get(&friend) {
        Some(Place::Network(instance)) => {
            let moving = looked.viewer.network.is_some();
            join_instance(state, account, &name, instance.realm, moving).await?
        }
        Some(Place::Realm(realm)) => {
            if !realm.viewer_member {
                grant_membership(state, account, friend, &name, realm.realm).await?;
            }
            JoinTicket::Realm {
                realm: realm.realm,
                name: realm.name.clone(),
                address: realm.slot.map(|slot| RealmAddress {
                    host: state.realms.host.clone(),
                    port: state.realms.game_port(slot),
                    connect_token: None,
                }),
            }
        }
        Some(Place::Hosting { .. }) => guest_of(state, account, friend, name.clone())?,
        Some(Place::Guest {
            host, host_name, ..
        }) => guest_of(state, account, *host, host_name.clone())?,
        // `check` let none of the others through
        _ => return Err(not_joinable(format!("{name} cannot be joined now."))),
    };
    sqlx::query("DELETE FROM friend_invites WHERE from_id = $1 AND to_id = $2")
        .bind(friend)
        .bind(account)
        .execute(&state.db)
        .await?;
    Ok(ticket)
}

/// Makes `account` a member of the hosted world `realm` on the invite of its owner `friend`,
/// named `name`, in one statement that checks again that `friend` owns it and that its invite
/// to that world still runs; audited `realm_member_invited`. `not_joinable` when it no longer
/// holds (the invite was taken back or expired, the world changed hands).
async fn grant_membership(
    state: &AppState,
    account: Uuid,
    friend: Uuid,
    name: &str,
    realm: Uuid,
) -> Result<(), AppError> {
    let mut tx = state.db.begin().await?;
    let granted = sqlx::query(
        "INSERT INTO realm_members (realm_id, account_id, role) \
         SELECT $1, $2, 'member' \
         WHERE EXISTS (SELECT 1 FROM realms WHERE id = $1 AND owner_id = $3 \
                           AND state <> 'archived') \
             AND EXISTS (SELECT 1 FROM friend_invites WHERE from_id = $3 AND to_id = $2 \
                             AND realm_id = $1 AND expires_at > now()) \
         ON CONFLICT DO NOTHING",
    )
    .bind(realm)
    .bind(account)
    .bind(friend)
    .execute(&mut *tx)
    .await?;
    if granted.rows_affected() == 0 {
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM realm_members WHERE realm_id = $1 AND account_id = $2)",
        )
        .bind(realm)
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
        if !member {
            return Err(not_joinable(format!(
                "{name}'s invite to this world has ended. Ask them for a new one."
            )));
        }
        return Ok(());
    }
    audit::record(
        &mut tx,
        audit::SELF,
        "realm_member_invited",
        Some(account),
        json!({"realm_id": realm.to_string(), "invited_by": friend.to_string()}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A guest token of the relay for `account` in the world of `host`, named `host_name`.
fn guest_of(
    state: &AppState,
    account: Uuid,
    host: Uuid,
    host_name: String,
) -> Result<JoinTicket, AppError> {
    let relay = state.relay.public().map(str::to_owned).ok_or_else(|| {
        AppError::new(
            ErrorCode::RelayUnavailable,
            "This hub cannot open worlds to friends.",
        )
    })?;
    let mut out = Vec::new();
    let joined = state.relay.with_sessions(|sessions| {
        sessions.join_host(host, account, &mut OsRng, Instant::now(), &mut out)
    });
    // the token it had before dies
    state.relay.send_now(&out);
    match joined {
        Ok(guest_token) => Ok(JoinTicket::Hosting {
            host: host_name,
            guest: HostingGuest { guest_token, relay },
        }),
        Err(JoinError::SessionFull) => Err(AppError::new(
            ErrorCode::Full,
            format!("{host_name}'s world has as many friends as it takes."),
        )),
        Err(JoinError::NotHosting | JoinError::UnknownCode) => Err(not_joinable(format!(
            "{host_name} no longer has their world opened to friends."
        ))),
    }
}

/// A place for `account` in the instance `realm` of the official network, where its friend
/// `name` is: under the groups' and the slots' locks, as the queue takes them, the instance is
/// read again, and must still run, wait for players and have room. The place is counted at once:
/// a move kept for a player `moving` from a server of the network, which its server sends it
/// to, or a player more for the others, who get the address and their connect token.
async fn join_instance(
    state: &AppState,
    account: Uuid,
    name: &str,
    realm: Uuid,
    moving: bool,
) -> Result<JoinTicket, AppError> {
    let hosting = &state.realms;
    let mut tx = state.db.begin().await?;
    parties::lock_parties(&mut tx).await?;
    network::lock_slots(&mut tx).await?;
    let found: Option<InstanceRow> = sqlx::query_as(
        "SELECT r.kind, r.game, r.phase, r.slot, \
                 r.players + (SELECT count(*) FROM network_party_moves m \
                              WHERE m.realm_id = r.id AND m.account_id <> $2)::int, \
                 r.token_hash, r.max_players FROM realms r \
             WHERE r.id = $1 AND r.state = 'running' AND r.slot IS NOT NULL \
                 AND r.token_hash IS NOT NULL",
    )
    .bind(realm)
    .bind(account)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((kind, game, phase, slot, players, token_hash, told)) = found else {
        return Err(not_joinable(format!(
            "{name} just left that server. Try again in a moment."
        )));
    };
    let players = u32::try_from(players).unwrap_or(0);
    let is_game = kind == "game";
    let room = if is_game {
        let catalogue = hosting.games.get();
        let game = game.as_deref().and_then(|id| catalogue.game(id));
        if phase.as_deref().is_some_and(|phase| phase != "waiting") {
            let game = game.map_or("a game", |game| game.name.as_str());
            return Err(not_joinable(format!(
                "{name} is in the middle of a game of {game}."
            )));
        }
        let told = told.and_then(|told| u32::try_from(told).ok());
        game.is_some_and(|game| players < parties::room(game.max_players, told))
    } else {
        players < hosting.lobby_players
    };
    if !room {
        return Err(not_joinable(format!(
            "There is no room left where {name} is."
        )));
    }
    let address = RealmAddress {
        host: hosting.host.clone(),
        port: hosting.game_port(slot),
        connect_token: netcode::token(hosting, &token_hash, slot, account),
    };
    // a join asked again while its move waits is the same wait
    let mut waiting_already = false;
    if moving {
        waiting_already = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM network_party_moves \
                 WHERE account_id = $1 AND realm_id = $2 AND NOT delivered)",
        )
        .bind(account)
        .bind(realm)
        .fetch_one(&mut *tx)
        .await?;
        // counted in the instance's players until the player arrives
        parties::move_to(&mut tx, account, realm, &address).await?;
    } else if is_game {
        sqlx::query("UPDATE realms SET players = players + 1 WHERE id = $1")
            .bind(realm)
            .execute(&mut *tx)
            .await?;
    }
    if is_game && !waiting_already {
        // the player waits for the round from now (`network::waits`)
        sqlx::query("UPDATE realms SET queued_at = queued_at || now() WHERE id = $1")
            .bind(realm)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(match moving {
        true => JoinTicket::Moving,
        false => JoinTicket::Network { address },
    })
}

/// `account` invites its friend `friend` to join it where it is, for [`INVITE_SECS`], replacing
/// the invite it had sent it. Refused with `not_joinable` when the friend could not join it
/// there (in the menus, in a world not opened to friends, in a hosted world where it may not
/// invite, appearing offline...). While both are on the official network, the friend is also
/// invited into the group of `account`.
pub async fn invite(state: &AppState, account: Uuid, friend: Uuid) -> Result<(), AppError> {
    state.friends.invite(account, Instant::now())?;
    let mut conn = state.db.acquire().await?;
    let name = friend_name(&mut conn, account, friend).await?;
    if super::settings(&mut conn, account).await?.appear_offline {
        return Err(not_joinable(
            "You appear offline, so your friends cannot join you. Turn it off in the friends' settings first.".into(),
        ));
    }
    drop(conn);
    // where `account` is as the friend sees it, once invited there
    let mut looked = presence::look(state, friend, &[account]).await?;
    let realm = match looked.places.get(&account) {
        Some(Place::Realm(realm)) => Some(realm.realm),
        _ => None,
    };
    looked.invited_by.insert(account, realm);
    looked
        .check(state, account)
        .map_err(|why| not_joinable(why.to_inviter(&name)))?;
    // an invite from a hosted world is to that world only
    sqlx::query(
        "INSERT INTO friend_invites (from_id, to_id, expires_at, realm_id) \
         VALUES ($1, $2, now() + $3 * interval '1 second', $4) \
         ON CONFLICT (from_id, to_id) \
         DO UPDATE SET created_at = clock_timestamp(), expires_at = EXCLUDED.expires_at, \
             realm_id = EXCLUDED.realm_id",
    )
    .bind(account)
    .bind(friend)
    .bind(INVITE_SECS as f64)
    .bind(realm)
    .execute(&state.db)
    .await?;
    let both_on_network = matches!(looked.places.get(&account), Some(Place::Network(_)))
        && looked.viewer.network.is_some();
    if both_on_network {
        parties::invite_friend(state, account, friend).await?;
    }
    Ok(())
}

/// `account` declines the invite to play of `friend`. None is no error.
pub async fn decline(state: &AppState, account: Uuid, friend: Uuid) -> Result<(), AppError> {
    sqlx::query("DELETE FROM friend_invites WHERE from_id = $1 AND to_id = $2")
        .bind(friend)
        .bind(account)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// An instance of the network as the join reads it: its kind, game, phase, slot, players
/// (counting those on their way), the hash of its token and the most players its server told.
type InstanceRow = (
    String,
    Option<String>,
    Option<String>,
    i16,
    i32,
    Vec<u8>,
    Option<i32>,
);
