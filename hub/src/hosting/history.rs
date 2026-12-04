//! The history of the friend invites, without names: one row per session that ended
//! (`relay_sessions`), with when it opened and closed, how many friends came and the bytes it
//! forwarded. Never an account nor a code, so that it never tells who joined whom. Kept
//! [`HISTORY_DAYS`]; the Friend invites page reads its totals ([`summary`]).

use std::time::Instant;

use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};

use super::ClosedSession;

/// How long a closed session is kept.
pub const HISTORY_DAYS: i64 = 90;

/// Writes down the sessions closed, which the relay timed with its monotonic clock: their
/// times are taken back from `now`, the wall clock of the same instant.
pub async fn record(
    db: &PgPool,
    closed: &[ClosedSession],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    if closed.is_empty() {
        return Ok(());
    }
    let instant = Instant::now();
    let at = |then: Instant| now - instant.saturating_duration_since(then);
    let opened: Vec<OffsetDateTime> = closed.iter().map(|c| at(c.opened)).collect();
    let ended: Vec<OffsetDateTime> = closed.iter().map(|c| at(c.closed)).collect();
    let friends: Vec<i32> = closed
        .iter()
        .map(|c| i32::try_from(c.friends).unwrap_or(i32::MAX))
        .collect();
    let bytes: Vec<i64> = closed
        .iter()
        .map(|c| i64::try_from(c.bytes).unwrap_or(i64::MAX))
        .collect();
    sqlx::query(
        "INSERT INTO relay_sessions (opened_at, closed_at, friends, bytes) \
         SELECT * FROM unnest($1::timestamptz[], $2::timestamptz[], $3::int[], $4::bigint[])",
    )
    .bind(&opened)
    .bind(&ended)
    .bind(&friends)
    .bind(&bytes)
    .execute(db)
    .await?;
    Ok(())
}

/// Forgets the sessions closed [`HISTORY_DAYS`] before `now`.
pub async fn purge(conn: &mut PgConnection, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM relay_sessions WHERE closed_at < $1")
        .bind(now - time::Duration::days(HISTORY_DAYS))
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

/// The invites of a day (UTC) that closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct InvitesOfDay {
    /// `YYYY-MM-DD`
    #[serde(with = "day")]
    pub day: Date,
    pub invites: u32,
}

/// The invites closed over some days: totals only.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InviteSummary {
    pub days: u32,
    pub invites: u32,
    /// The friends that came, all invites together.
    pub friends: u32,
    /// How long an invite lasted, its median, in seconds; none without one.
    pub median_secs: Option<i64>,
    /// Forwarded both ways, all invites together.
    pub bytes: i64,
    /// Each day of the period, the oldest first, today (UTC) last, those without an invite too.
    pub by_day: Vec<InvitesOfDay>,
}

/// The invites closed over the `days` days before `now` (today, UTC, the last of them).
pub async fn summary(
    db: &PgPool,
    days: u32,
    now: OffsetDateTime,
) -> Result<InviteSummary, sqlx::Error> {
    let days = days.max(1);
    let first = now.date() - time::Duration::days(i64::from(days) - 1);
    let from = first.midnight().assume_utc();
    let (invites, friends, median, bytes): (i64, i64, Option<f64>, i64) = sqlx::query_as(
        "SELECT count(*), COALESCE(sum(friends), 0)::bigint, \
             percentile_cont(0.5) WITHIN GROUP \
                 (ORDER BY extract(epoch FROM closed_at - opened_at)::float8), \
             COALESCE(sum(bytes), 0)::bigint \
         FROM relay_sessions WHERE closed_at >= $1 AND closed_at <= $2",
    )
    .bind(from)
    .bind(now)
    .fetch_one(db)
    .await?;
    let rows: Vec<(Date, i64)> = sqlx::query_as(
        "SELECT (closed_at AT TIME ZONE 'UTC')::date AS day, count(*) FROM relay_sessions \
         WHERE closed_at >= $1 AND closed_at <= $2 GROUP BY day",
    )
    .bind(from)
    .bind(now)
    .fetch_all(db)
    .await?;
    let count = |n: i64| u32::try_from(n).unwrap_or(u32::MAX);
    let by_day = (0..days)
        .map(|offset| {
            let day = first + time::Duration::days(i64::from(offset));
            InvitesOfDay {
                day,
                invites: rows
                    .iter()
                    .find(|(d, _)| *d == day)
                    .map_or(0, |&(_, n)| count(n)),
            }
        })
        .collect();
    Ok(InviteSummary {
        days,
        invites: count(invites),
        friends: count(friends),
        median_secs: median.map(|secs| secs.round() as i64),
        bytes,
        by_day,
    })
}

mod day {
    use serde::Serializer;
    use time::Date;

    pub fn serialize<S: Serializer>(day: &Date, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!(
            "{:04}-{:02}-{:02}",
            day.year(),
            u8::from(day.month()),
            day.day()
        ))
    }
}
