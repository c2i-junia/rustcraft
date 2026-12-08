//! The friends of an account, as its detail (`GET /v1/admin/accounts/{id}`) tells them: how many
//! friends, requests both ways and blocks it has, how many accounts blocked it (a sign for the
//! moderation), and its settings. The players themselves, by name, are an admin's only, as
//! everything of friend invites is: the friends and blocks of a player are not shown to the
//! other players, unlike a group or a realm's members.

use rustcraft_protocol::friends::FriendSettings;
use serde::Serialize;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::unix;
use crate::friends;

/// The most players each list of [`FriendLists`] holds; the counts tell them all.
const LIST: i64 = 200;

/// The friends side of an account.
#[derive(Debug, Serialize)]
pub(super) struct AccountFriends {
    /// Its friends, its requests waiting for an answer both ways and the players it blocked,
    /// as its game shows them: active accounts only.
    friends: i64,
    requests_sent: i64,
    requests_received: i64,
    blocked: i64,
    /// The accounts that blocked it, suspended ones included: a player blocked by many is
    /// worth a look.
    blocked_by: i64,
    settings: FriendSettings,
    /// The players by name, for an admin only; none for a moderator.
    lists: Option<FriendLists>,
}

/// The players of [`AccountFriends`], the [`LIST`] latest of each.
#[derive(Debug, Serialize)]
struct FriendLists {
    /// By name.
    friends: Vec<FriendItem>,
    /// Newest first.
    requests_sent: Vec<FriendItem>,
    requests_received: Vec<FriendItem>,
    /// By name.
    blocked: Vec<FriendItem>,
}

/// A player of a list, and since when (Unix seconds): friends, asked or blocked.
#[derive(Debug, Serialize)]
struct FriendItem {
    id: Uuid,
    username: String,
    since: i64,
}

/// The other account of a friendship of `$1`.
const FRIENDS: &str = "FROM friendships f \
     JOIN accounts a ON a.id = CASE WHEN f.account_a = $1 THEN f.account_b ELSE f.account_a END \
     WHERE (f.account_a = $1 OR f.account_b = $1) AND a.status = 'active'";
const SENT: &str = "FROM friend_requests r JOIN accounts a ON a.id = r.to_id \
     WHERE r.from_id = $1 AND a.status = 'active'";
/// As the game shows them: not those of a player it blocked.
const RECEIVED: &str = "FROM friend_requests r JOIN accounts a ON a.id = r.from_id \
     WHERE r.to_id = $1 AND a.status = 'active' \
         AND NOT EXISTS (SELECT 1 FROM friend_blocks b \
                         WHERE b.blocker_id = $1 AND b.blocked_id = r.from_id)";
const BLOCKED: &str = "FROM friend_blocks b JOIN accounts a ON a.id = b.blocked_id \
     WHERE b.blocker_id = $1 AND a.status = 'active'";

async fn count(db: &PgPool, from: &str, account: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(&format!("SELECT count(*) {from}"))
        .bind(account)
        .fetch_one(db)
        .await
}

async fn list(
    db: &PgPool,
    since: &str,
    from: &str,
    order: &str,
    account: Uuid,
) -> Result<Vec<FriendItem>, sqlx::Error> {
    let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(&format!(
        "SELECT a.id, a.username::text, {since} {from} ORDER BY {order}, a.id LIMIT $2"
    ))
    .bind(account)
    .bind(LIST)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, username, since)| FriendItem {
            id,
            username,
            since: unix(since),
        })
        .collect())
}

/// The friends side of `account`, with the players by name when `admin`.
pub(super) async fn of(
    db: &PgPool,
    account: Uuid,
    admin: bool,
) -> Result<AccountFriends, sqlx::Error> {
    let blocked_by: i64 =
        sqlx::query_scalar("SELECT count(*) FROM friend_blocks WHERE blocked_id = $1")
            .bind(account)
            .fetch_one(db)
            .await?;
    let settings = friends::settings(&mut *db.acquire().await?, account).await?;
    let lists = if admin {
        let by_name = "lower(a.username::text)";
        Some(FriendLists {
            friends: list(db, "f.created_at", FRIENDS, by_name, account).await?,
            requests_sent: list(db, "r.created_at", SENT, "r.created_at DESC", account).await?,
            requests_received: list(db, "r.created_at", RECEIVED, "r.created_at DESC", account)
                .await?,
            blocked: list(db, "b.created_at", BLOCKED, by_name, account).await?,
        })
    } else {
        None
    };
    Ok(AccountFriends {
        friends: count(db, FRIENDS, account).await?,
        requests_sent: count(db, SENT, account).await?,
        requests_received: count(db, RECEIVED, account).await?,
        blocked: count(db, BLOCKED, account).await?,
        blocked_by,
        settings,
        lists,
    })
}
