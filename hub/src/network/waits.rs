//! The queue of the network as the admins see it: who waits now, for which game, and how long the
//! players waited for their round. The queue adds the time each player is placed in a game
//! instance that waits for players to `realms.queued_at` ([`super::queue`]); when the instance's
//! server says its round plays ([`super::profiles::set_phase`]), [`round_began`] writes one row
//! per player to `network_waits` (game, seconds, when), without an account, kept
//! [`WAIT_DAYS`]. The time a player spent asking while an instance started is not counted.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Catalogue;

/// How long the waits are kept.
pub const WAIT_DAYS: i64 = 30;

/// The instance `realm` began its round: the waits of its players are written down and its list
/// emptied, in the transaction of its phase.
pub async fn round_began(conn: &mut PgConnection, realm: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO network_waits (game, wait_secs, at) \
         SELECT r.game, GREATEST(0, extract(epoch FROM now() - q))::int, now() \
         FROM realms r, unnest(r.queued_at) AS q WHERE r.id = $1 AND r.game IS NOT NULL",
    )
    .bind(realm)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE realms SET queued_at = '{}' WHERE id = $1")
        .bind(realm)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Forgets the waits older than [`WAIT_DAYS`] before `now`.
pub async fn purge(conn: &mut PgConnection, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM network_waits WHERE at < $1")
        .bind(now - time::Duration::days(WAIT_DAYS))
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

/// A game instance that waits for players.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Waiting {
    pub instance: Uuid,
    pub game: String,
    pub name: String,
    /// Those in it or on their way, as the queue counts them.
    pub players: u32,
    /// What its round needs to begin.
    pub min_players: u32,
    /// When the first of them was placed (Unix seconds); none for a player placed before the
    /// hub kept it.
    pub since: Option<i64>,
}

/// The longest wait of a day, and its game.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LongestWait {
    pub game: String,
    pub secs: i64,
    /// When its round began.
    pub at: i64,
}

/// The queue now, and the longest wait of the day (UTC) for a round that began.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QueueNow {
    pub waiting: Vec<Waiting>,
    pub longest_today: Option<LongestWait>,
}

pub async fn now(db: &PgPool, catalogue: &Catalogue) -> Result<QueueNow, sqlx::Error> {
    let rows: Vec<(Uuid, String, i32, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT id, game, players, (SELECT min(q) FROM unnest(queued_at) AS q) FROM realms \
         WHERE kind = 'game' AND state IN ('starting', 'running') \
             AND (phase IS NULL OR phase = 'waiting') AND players > 0 \
         ORDER BY game, id",
    )
    .fetch_all(db)
    .await?;
    let waiting = rows
        .into_iter()
        .map(|(instance, game, players, since)| {
            let catalogued = catalogue.game(&game);
            Waiting {
                instance,
                name: catalogued.map_or_else(|| game.clone(), |g| g.name.clone()),
                min_players: catalogued.map_or(2, |g| g.min_players),
                game,
                players: u32::try_from(players).unwrap_or(0),
                since: since.map(OffsetDateTime::unix_timestamp),
            }
        })
        .collect();
    let longest: Option<(String, i32, OffsetDateTime)> = sqlx::query_as(
        "SELECT game, wait_secs, at FROM network_waits \
         WHERE at >= date_trunc('day', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' \
         ORDER BY wait_secs DESC, at DESC LIMIT 1",
    )
    .fetch_optional(db)
    .await?;
    Ok(QueueNow {
        waiting,
        longest_today: longest.map(|(game, secs, at)| LongestWait {
            game,
            secs: i64::from(secs),
            at: at.unix_timestamp(),
        }),
    })
}

/// The average wait of each game over the last 7 days, in seconds, and how many waits it
/// averages: by game id.
pub async fn average_week(db: &PgPool) -> Result<HashMap<String, (f64, i64)>, sqlx::Error> {
    let rows: Vec<(String, f64, i64)> = sqlx::query_as(
        "SELECT game, avg(wait_secs)::float8, count(*) FROM network_waits \
         WHERE at > now() - interval '7 days' GROUP BY game",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(game, avg, n)| (game, (avg, n)))
        .collect())
}
