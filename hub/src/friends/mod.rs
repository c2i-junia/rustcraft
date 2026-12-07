//! Friends: two accounts that both agreed, one sending a request (`POST /v1/friends/requests`)
//! and the other accepting it. The types of the API, and what the game does with them, are in
//! `rustcraft_protocol::friends`.
//!
//! The hub keeps no queue of notifications: the game asks for the whole picture
//! ([`FriendsView`]) every few seconds (`POST /v1/friends/sync`, which also tells where its
//! player is when the hub cannot see it), and tells what changed by comparing it with the one
//! before. Where each friend is comes from what the hub sees ([`presence`]): the official
//! network, the hosted worlds, the relay, then what the game said.
//!
//! A friend is joined where it is without a code ([`join`]): the hub hands the place's address
//! and token, moves a player already on the official network itself, makes a player invited
//! to a hosted world by its owner or an operator a member of it, and gives a guest token of the
//! relay. An invite to play is a friend asking to be joined, for
//! [`rustcraft_protocol::friends::INVITE_SECS`].
//!
//! A block ends everything between two players (friendship, requests, invites) and drops the
//! requests of the blocked one without telling it, so that a block never shows. Only active
//! accounts count anywhere: a suspended friend is out of the list until it is back, and a
//! deleted account's rows are removed with it ([`forget`]).

pub mod join;
pub mod presence;
mod routes;

use rustcraft_protocol::{
    api::ErrorCode,
    friends::{
        Activity, Friend, FriendRequest, FriendRequestOutcome, FriendSettings, FriendsView,
        PlayInvite, Player, MAX_FRIENDS, MAX_OUTGOING,
    },
    progression::level_of,
};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use crate::{error::AppError, AppState};
pub use routes::routes;

/// The most players an account blocks.
pub const MAX_BLOCKED: usize = 500;

fn count(n: i64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

fn secs(secs: i64) -> u64 {
    u64::try_from(secs).unwrap_or(0)
}

/// The refusal of a player that is not a friend.
pub(crate) fn not_friends() -> AppError {
    AppError::new(
        ErrorCode::NotFriends,
        "This player is not one of your friends.",
    )
}

fn no_such_player() -> AppError {
    AppError::new(ErrorCode::NotFound, "No player has that name.")
}

/// The active account of the id `account`.
pub(crate) async fn player(
    conn: &mut PgConnection,
    account: Uuid,
) -> Result<Option<Player>, sqlx::Error> {
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, username::text FROM accounts WHERE id = $1 AND status = 'active'",
    )
    .bind(account)
    .fetch_optional(conn)
    .await?;
    Ok(found.map(|(account, name)| Player { account, name }))
}

/// The active account named `name`, in any case.
async fn player_named(conn: &mut PgConnection, name: &str) -> Result<Option<Player>, sqlx::Error> {
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, username::text FROM accounts WHERE username = $1::citext AND status = 'active'",
    )
    .bind(name.trim())
    .fetch_optional(conn)
    .await?;
    Ok(found.map(|(account, name)| Player { account, name }))
}

/// Takes the lock under which what binds `a` and `b` changes, for the rest of `tx`: two
/// requests crossing each other make friends, never two requests.
async fn lock_pair(
    tx: &mut Transaction<'_, Postgres>,
    a: Uuid,
    b: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended( \
             LEAST($1::uuid, $2::uuid)::text || GREATEST($1::uuid, $2::uuid)::text, 0x46524e44))",
    )
    .bind(a)
    .bind(b)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Whether `a` and `b` are friends.
pub(crate) async fn are_friends(
    conn: &mut PgConnection,
    a: Uuid,
    b: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM friendships \
             WHERE account_a = LEAST($1::uuid, $2::uuid) AND account_b = GREATEST($1::uuid, $2::uuid))",
    )
    .bind(a)
    .bind(b)
    .fetch_one(conn)
    .await
}

/// Whether `blocker` blocked `blocked`.
async fn has_blocked(
    conn: &mut PgConnection,
    blocker: Uuid,
    blocked: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM friend_blocks WHERE blocker_id = $1 AND blocked_id = $2)",
    )
    .bind(blocker)
    .bind(blocked)
    .fetch_one(conn)
    .await
}

/// The friends of `account` that are active accounts.
async fn friend_count(conn: &mut PgConnection, account: Uuid) -> Result<usize, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM friendships f \
         JOIN accounts a ON a.id = CASE WHEN f.account_a = $1 THEN f.account_b ELSE f.account_a END \
         WHERE (f.account_a = $1 OR f.account_b = $1) AND a.status = 'active'",
    )
    .bind(account)
    .fetch_one(conn)
    .await?;
    Ok(count(n))
}

/// The settings of `account`, the defaults when it set none.
pub(crate) async fn settings(
    conn: &mut PgConnection,
    account: Uuid,
) -> Result<FriendSettings, sqlx::Error> {
    let found: Option<(bool, bool)> = sqlx::query_as(
        "SELECT accept_requests, appear_offline FROM friend_settings WHERE account_id = $1",
    )
    .bind(account)
    .fetch_optional(conn)
    .await?;
    Ok(match found {
        Some((accept_requests, appear_offline)) => FriendSettings {
            accept_requests,
            appear_offline,
        },
        None => FriendSettings::default(),
    })
}

/// Keeps `settings` for `account`.
pub async fn set_settings(
    state: &AppState,
    account: Uuid,
    settings: &FriendSettings,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO friend_settings (account_id, accept_requests, appear_offline) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (account_id) DO UPDATE SET accept_requests = $2, appear_offline = $3",
    )
    .bind(account)
    .bind(settings.accept_requests)
    .bind(settings.appear_offline)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Refuses a new friend for `account` when it has [`MAX_FRIENDS`]; `name` is how the sentence
/// names it, none for the player that asks.
async fn check_room(
    conn: &mut PgConnection,
    account: Uuid,
    name: Option<&str>,
) -> Result<(), AppError> {
    if friend_count(conn, account).await? < MAX_FRIENDS {
        return Ok(());
    }
    Err(AppError::new(
        ErrorCode::TooManyFriends,
        match name {
            None => {
                format!("You have {MAX_FRIENDS} friends, the most there can be. Remove one first.")
            }
            Some(name) => format!("{name} has as many friends as there can be."),
        },
    ))
}

/// Makes `a` and `b` friends, in `tx`, which holds their lock: the requests between them are
/// answered.
async fn befriend(tx: &mut Transaction<'_, Postgres>, a: Uuid, b: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO friendships (account_a, account_b) \
         VALUES (LEAST($1::uuid, $2::uuid), GREATEST($1::uuid, $2::uuid)) ON CONFLICT DO NOTHING",
    )
    .bind(a)
    .bind(b)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "DELETE FROM friend_requests \
         WHERE (from_id = $1 AND to_id = $2) OR (from_id = $2 AND to_id = $1)",
    )
    .bind(a)
    .bind(b)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Ends the friendship of `a` and `b` and their invites to play, both ways.
async fn unfriend(conn: &mut PgConnection, a: Uuid, b: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM friendships \
         WHERE account_a = LEAST($1::uuid, $2::uuid) AND account_b = GREATEST($1::uuid, $2::uuid)",
    )
    .bind(a)
    .bind(b)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM friend_invites \
         WHERE (from_id = $1 AND to_id = $2) OR (from_id = $2 AND to_id = $1)",
    )
    .bind(a)
    .bind(b)
    .execute(conn)
    .await?;
    Ok(())
}

/// `account` asks the player named `name` to be friends.
///
/// An unknown name is 404, the player itself 400. Already friends, or the other had asked
/// already, they are friends. The other takes no requests: `requests_closed`. One blocked by the
/// other is answered as if its request was sent, and nothing is kept; one that blocked the other
/// must unblock it first. [`MAX_FRIENDS`] on either side, or [`MAX_OUTGOING`] requests
/// unanswered: `too_many_friends`.
pub async fn send_request(
    state: &AppState,
    account: Uuid,
    name: &str,
) -> Result<FriendRequestOutcome, AppError> {
    let mut tx = state.db.begin().await?;
    let other = player_named(&mut tx, name)
        .await?
        .ok_or_else(no_such_player)?;
    if other.account == account {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            "You cannot be friends with yourself.",
        ));
    }
    lock_pair(&mut tx, account, other.account).await?;
    if has_blocked(&mut tx, account, other.account).await? {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("You blocked {}: unblock them first.", other.name),
        ));
    }
    if are_friends(&mut tx, account, other.account).await? {
        return Ok(FriendRequestOutcome::Friends { player: other });
    }
    // never tell a block: the request seems sent, and is lost
    if has_blocked(&mut tx, other.account, account).await? {
        return Ok(FriendRequestOutcome::Sent { player: other });
    }
    let asked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM friend_requests WHERE from_id = $1 AND to_id = $2)",
    )
    .bind(other.account)
    .bind(account)
    .fetch_one(&mut *tx)
    .await?;
    if asked {
        check_room(&mut tx, account, None).await?;
        check_room(&mut tx, other.account, Some(&other.name)).await?;
        befriend(&mut tx, account, other.account).await?;
        tx.commit().await?;
        return Ok(FriendRequestOutcome::Friends { player: other });
    }
    if !settings(&mut tx, other.account).await?.accept_requests {
        return Err(AppError::new(
            ErrorCode::RequestsClosed,
            format!("{} does not take friend requests.", other.name),
        ));
    }
    let sent: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM friend_requests WHERE from_id = $1 AND to_id = $2)",
    )
    .bind(account)
    .bind(other.account)
    .fetch_one(&mut *tx)
    .await?;
    if sent {
        return Ok(FriendRequestOutcome::Sent { player: other });
    }
    check_room(&mut tx, account, None).await?;
    check_room(&mut tx, other.account, Some(&other.name)).await?;
    let outgoing: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM friend_requests r JOIN accounts a ON a.id = r.to_id \
         WHERE r.from_id = $1 AND a.status = 'active'",
    )
    .bind(account)
    .fetch_one(&mut *tx)
    .await?;
    if count(outgoing) >= MAX_OUTGOING {
        return Err(AppError::new(
            ErrorCode::TooManyFriends,
            format!(
                "You have {MAX_OUTGOING} friend requests waiting for an answer. Cancel some first."
            ),
        ));
    }
    sqlx::query("INSERT INTO friend_requests (from_id, to_id) VALUES ($1, $2)")
        .bind(account)
        .bind(other.account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(FriendRequestOutcome::Sent { player: other })
}

/// `account` accepts the request of `from`: they are friends. 404 when `from` sent none (or
/// took it back), `too_many_friends` when either has [`MAX_FRIENDS`].
pub async fn accept(state: &AppState, account: Uuid, from: Uuid) -> Result<Player, AppError> {
    let mut tx = state.db.begin().await?;
    lock_pair(&mut tx, account, from).await?;
    let asked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM friend_requests r JOIN accounts a ON a.id = r.from_id \
             WHERE r.from_id = $1 AND r.to_id = $2 AND a.status = 'active')",
    )
    .bind(from)
    .bind(account)
    .fetch_one(&mut *tx)
    .await?;
    let other = match player(&mut tx, from).await? {
        Some(other) if asked => other,
        _ => {
            return Err(AppError::new(
                ErrorCode::NotFound,
                "This player no longer asks to be your friend.",
            ))
        }
    };
    check_room(&mut tx, account, None).await?;
    check_room(&mut tx, from, Some(&other.name)).await?;
    befriend(&mut tx, account, from).await?;
    tx.commit().await?;
    Ok(other)
}

/// Drops the requests between `account` and `other`: declines the one `other` sent, or cancels
/// the one `account` sent. Nothing to drop is no error.
pub async fn drop_requests(state: &AppState, account: Uuid, other: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM friend_requests \
         WHERE (from_id = $1 AND to_id = $2) OR (from_id = $2 AND to_id = $1)",
    )
    .bind(account)
    .bind(other)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// `account` and `other` are no longer friends, and their invites to play end. Not friends is
/// no error.
pub async fn remove(state: &AppState, account: Uuid, other: Uuid) -> Result<(), AppError> {
    let mut tx = state.db.begin().await?;
    lock_pair(&mut tx, account, other).await?;
    unfriend(&mut tx, account, other).await?;
    tx.commit().await?;
    Ok(())
}

/// `account` blocks `other`: their friendship, their requests and their invites end, both ways,
/// and the requests of `other` are lost from then on. 404 for an unknown account, 400 for the
/// player itself or past [`MAX_BLOCKED`].
pub async fn block(state: &AppState, account: Uuid, other: Uuid) -> Result<(), AppError> {
    if other == account {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            "You cannot block yourself.",
        ));
    }
    let mut tx = state.db.begin().await?;
    if player(&mut tx, other).await?.is_none() {
        return Err(AppError::new(ErrorCode::NotFound, "No player has that id."));
    }
    lock_pair(&mut tx, account, other).await?;
    let blocked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM friend_blocks WHERE blocker_id = $1")
            .bind(account)
            .fetch_one(&mut *tx)
            .await?;
    if count(blocked) >= MAX_BLOCKED && !has_blocked(&mut tx, account, other).await? {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!(
                "You blocked {MAX_BLOCKED} players, the most there can be. Unblock some first."
            ),
        ));
    }
    sqlx::query(
        "INSERT INTO friend_blocks (blocker_id, blocked_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(account)
    .bind(other)
    .execute(&mut *tx)
    .await?;
    unfriend(&mut tx, account, other).await?;
    sqlx::query(
        "DELETE FROM friend_requests \
         WHERE (from_id = $1 AND to_id = $2) OR (from_id = $2 AND to_id = $1)",
    )
    .bind(account)
    .bind(other)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// `account` unblocks `other`. Not blocked is no error.
pub async fn unblock(state: &AppState, account: Uuid, other: Uuid) -> Result<(), AppError> {
    sqlx::query("DELETE FROM friend_blocks WHERE blocker_id = $1 AND blocked_id = $2")
        .bind(account)
        .bind(other)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Forgets everything of the friends of `account`, which is deleted: in `conn`, the deletion's
/// transaction.
pub async fn forget(conn: &mut PgConnection, account: Uuid) -> Result<(), sqlx::Error> {
    for sql in [
        "DELETE FROM friendships WHERE account_a = $1 OR account_b = $1",
        "DELETE FROM friend_requests WHERE from_id = $1 OR to_id = $1",
        "DELETE FROM friend_blocks WHERE blocker_id = $1 OR blocked_id = $1",
        "DELETE FROM friend_invites WHERE from_id = $1 OR to_id = $1",
        "DELETE FROM friend_settings WHERE account_id = $1",
        "DELETE FROM friend_activity WHERE account_id = $1",
    ] {
        sqlx::query(sql).bind(account).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Keeps where the game of `account` says it is, and drops the invites to play to or from it
/// that expired.
pub async fn sync(state: &AppState, account: Uuid, activity: &Activity) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO friend_activity (account_id, activity, seen_at) VALUES ($1, $2, now()) \
         ON CONFLICT (account_id) DO UPDATE SET activity = $2, seen_at = now()",
    )
    .bind(account)
    .bind(presence::activity_name(activity))
    .execute(&state.db)
    .await?;
    sqlx::query(
        "DELETE FROM friend_invites WHERE (from_id = $1 OR to_id = $1) AND expires_at <= now()",
    )
    .bind(account)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// A friend as `view` reads it: its account, name, for how long, and its rounds and experience
/// on the official network.
type FriendRow = (Uuid, String, i64, Option<i32>, Option<i64>);

/// A request, an invite or a block as `view` reads it: the other's account and name, and how
/// long ago.
type PlayerRow = (Uuid, String, i64);

/// Everything the friends' screen of `account` shows.
pub async fn view(state: &AppState, account: Uuid) -> Result<FriendsView, AppError> {
    let db = &state.db;
    let rows: Vec<FriendRow> = sqlx::query_as(
        "SELECT a.id, a.username::text, floor(extract(epoch FROM now() - f.created_at))::bigint, \
             p.played, p.xp \
         FROM friendships f \
         JOIN accounts a ON a.id = CASE WHEN f.account_a = $1 THEN f.account_b ELSE f.account_a END \
         LEFT JOIN network_profiles p ON p.account_id = a.id \
         WHERE (f.account_a = $1 OR f.account_b = $1) AND a.status = 'active'",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let looked = presence::look(state, account, &ids).await?;
    let mut friends: Vec<Friend> = rows
        .into_iter()
        .map(|(id, name, for_secs, played, xp)| Friend {
            account: id,
            presence: looked.presence(id),
            joinable: looked.check(state, id).is_ok(),
            level: (played.unwrap_or(0) > 0)
                .then(|| level_of(u64::try_from(xp.unwrap_or(0)).unwrap_or(0))),
            friends_for_secs: secs(for_secs),
            name,
        })
        .collect();
    friends.sort_by_cached_key(|friend| {
        (
            !friend.joinable,
            !friend.is_online(),
            friend.name.to_lowercase(),
            friend.account,
        )
    });

    let requests = |sql: &'static str| async move {
        let rows: Vec<PlayerRow> = sqlx::query_as(sql).bind(account).fetch_all(db).await?;
        Ok::<_, sqlx::Error>(
            rows.into_iter()
                .map(|(id, name, ago)| FriendRequest {
                    player: Player { account: id, name },
                    sent_secs: secs(ago),
                })
                .collect::<Vec<_>>(),
        )
    };
    let incoming = requests(
        "SELECT a.id, a.username::text, floor(extract(epoch FROM now() - r.created_at))::bigint \
         FROM friend_requests r JOIN accounts a ON a.id = r.from_id \
         WHERE r.to_id = $1 AND a.status = 'active' ORDER BY r.created_at DESC, a.id",
    )
    .await?;
    let outgoing = requests(
        "SELECT a.id, a.username::text, floor(extract(epoch FROM now() - r.created_at))::bigint \
         FROM friend_requests r JOIN accounts a ON a.id = r.to_id \
         WHERE r.from_id = $1 AND a.status = 'active' ORDER BY r.created_at DESC, a.id",
    )
    .await?;

    // the invites of friends only: an invite ends with the friendship
    let invite_rows: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT from_id, floor(extract(epoch FROM now() - created_at))::bigint, \
             ceil(extract(epoch FROM expires_at - now()))::bigint \
         FROM friend_invites WHERE to_id = $1 AND expires_at > now() \
         ORDER BY created_at DESC, from_id",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    let invites = invite_rows
        .into_iter()
        .filter_map(|(from, ago, left)| {
            let friend = friends.iter().find(|friend| friend.account == from)?;
            Some(PlayInvite {
                from: Player {
                    account: from,
                    name: friend.name.clone(),
                },
                place: friend.presence.clone(),
                sent_secs: secs(ago),
                expires_secs: secs(left),
            })
        })
        .collect();
    let invited: Vec<Uuid> = sqlx::query_scalar(
        "SELECT to_id FROM friend_invites WHERE from_id = $1 AND expires_at > now() \
         ORDER BY created_at DESC, to_id",
    )
    .bind(account)
    .fetch_all(db)
    .await?
    .into_iter()
    .filter(|to| ids.contains(to))
    .collect();
    let blocked: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT a.id, a.username::text FROM friend_blocks b JOIN accounts a ON a.id = b.blocked_id \
         WHERE b.blocker_id = $1 AND a.status = 'active' ORDER BY lower(a.username::text), a.id",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    let mut conn = db.acquire().await?;
    let settings = settings(&mut conn, account).await?;
    Ok(FriendsView {
        friends,
        incoming,
        outgoing,
        invites,
        invited,
        blocked: blocked
            .into_iter()
            .map(|(account, name)| Player { account, name })
            .collect(),
        settings,
    })
}
