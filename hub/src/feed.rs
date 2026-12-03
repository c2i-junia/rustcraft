//! The feed of the network on the web admin's Pulse (`admin_feed`): a line for what happened
//! worth telling, written where it happens (a new record in the Hall, the end of a Game Night, a
//! new peak of players of the day), kept [`FEED_DAYS`] days. The live watch
//! (`crate::live::Watch`) sees a new line and tells the admin's pages.

use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;

/// How long a line of the feed is kept.
pub const FEED_DAYS: i64 = 30;
/// The lines the Pulse shows.
pub const FEED_LINES: i64 = 30;

/// A line of the feed, as the web admin shows it.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct FeedItem {
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    /// `record`, `night` or `peak`.
    pub kind: String,
    pub text: String,
    pub data: Value,
}

/// Adds a line to the feed, in the transaction of what it tells.
pub async fn push(
    conn: &mut PgConnection,
    kind: &str,
    text: &str,
    data: Value,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO admin_feed (kind, text, data) VALUES ($1, $2, $3) RETURNING id")
        .bind(kind)
        .bind(text)
        .bind(data)
        .fetch_one(conn)
        .await
}

/// The latest `limit` lines, newest first.
pub async fn latest(db: &PgPool, limit: i64) -> Result<Vec<FeedItem>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, extract(epoch FROM at)::bigint AS at, kind, text, data FROM admin_feed \
         ORDER BY at DESC, id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Forgets the lines older than [`FEED_DAYS`] before `now`, and the peaks of those days.
pub async fn purge(conn: &mut PgConnection, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let before = now - time::Duration::days(FEED_DAYS);
    let done = sqlx::query("DELETE FROM admin_feed WHERE at < $1")
        .bind(before)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM network_peaks WHERE at < $1")
        .bind(before)
        .execute(&mut *conn)
        .await?;
    Ok(done.rows_affected())
}

/// The peak of players online on the network today (UTC), 0 before any.
pub async fn peak_today(db: &PgPool) -> Result<u32, sqlx::Error> {
    let peak: Option<i32> = sqlx::query_scalar(
        "SELECT players FROM network_peaks WHERE day = (now() AT TIME ZONE 'utc')::date",
    )
    .fetch_optional(db)
    .await?;
    Ok(peak.map_or(0, |peak| u32::try_from(peak).unwrap_or(0)))
}

/// Records `players` online on the network now: when it is more than today's peak, it is the new
/// peak, and the line of the feed that tells today's peak says so. Whether it was.
pub async fn record_peak(db: &PgPool, players: u32) -> Result<bool, sqlx::Error> {
    if players == 0 {
        return Ok(false);
    }
    let players = i32::try_from(players).unwrap_or(i32::MAX);
    let mut tx = db.begin().await?;
    let raised: Option<(time::Date, Option<i64>)> = sqlx::query_as(
        "INSERT INTO network_peaks (day, players) VALUES ((now() AT TIME ZONE 'utc')::date, $1) \
         ON CONFLICT (day) DO UPDATE SET players = EXCLUDED.players, at = now() \
             WHERE network_peaks.players < EXCLUDED.players \
         RETURNING day, feed_id",
    )
    .bind(players)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((day, feed_id)) = raised else {
        return Ok(false);
    };
    let text = format!(
        "New peak of the day: {players} player{} online",
        if players == 1 { "" } else { "s" }
    );
    let data = json!({ "players": players });
    let updated = match feed_id {
        Some(id) => {
            sqlx::query("UPDATE admin_feed SET at = now(), text = $2, data = $3 WHERE id = $1")
                .bind(id)
                .bind(&text)
                .bind(&data)
                .execute(&mut *tx)
                .await?
                .rows_affected()
        }
        None => 0,
    };
    if updated == 0 {
        let id = push(&mut tx, "peak", &text, data).await?;
        sqlx::query("UPDATE network_peaks SET feed_id = $2 WHERE day = $1")
            .bind(day)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// A time of a record as the feed writes it: `1:23.456`, or `9.870 s` under a minute.
pub fn record_time(ms: u64) -> String {
    let (minutes, rest) = (ms / 60_000, ms % 60_000);
    let (seconds, millis) = (rest / 1000, rest % 1000);
    if minutes == 0 {
        format!("{seconds}.{millis:03} s")
    } else {
        format!("{minutes}:{seconds:02}.{millis:03}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_time_reads_in_minutes_seconds_and_thousandths() {
        assert_eq!(record_time(9_870), "9.870 s");
        assert_eq!(record_time(83_456), "1:23.456");
        assert_eq!(record_time(600_005), "10:00.005");
    }
}
