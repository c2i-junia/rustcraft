//! The history of the realms: one row per start (`realm_runs`), opened when a start takes its
//! slot ([`open`]), told when the world first answers ([`running`]) and at each check of the
//! monitor ([`checked`]: its peak of players, and the time played), and closed once the realm no
//! longer has a container ([`close_ended`]), with how it ended. The web admin's Realms page reads
//! the last 7 days of a realm from it ([`week`]). Kept [`RUN_DAYS`] after their end.

use serde::Serialize;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// How long a run is kept after its end.
pub const RUN_DAYS: i64 = 90;
/// The most a check adds to the time played: a monitor that did not look for a while (the hub
/// was down) does not count the gap as played.
const MAX_CHECK_SECS: i64 = 120;

/// Closes the runs of realms that have no container any more: `failed`, `archived`, `idle`
/// when the monitor stopped it for want of players, `stopped` otherwise, at the time the realm
/// changed state. Called after every stop, and by the monitor.
pub async fn close_ended(db: &PgPool) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE realm_runs u SET \
             ended_at = GREATEST(u.started_at, r.state_changed_at), \
             outcome = CASE \
                 WHEN r.state = 'failed' THEN 'failed' \
                 WHEN r.state = 'archived' THEN 'archived' \
                 WHEN r.idle_stopped_after IS NOT NULL THEN 'idle' \
                 ELSE 'stopped' END, \
             reason = CASE WHEN r.state = 'failed' THEN r.failed_reason END \
         FROM realms r \
         WHERE r.id = u.realm_id AND u.ended_at IS NULL \
             AND r.state NOT IN ('starting', 'running', 'stopping')",
    )
    .execute(db)
    .await?;
    Ok(done.rows_affected())
}

/// Opens the run of a start of `realm` by `by` at `now`, in the transaction that takes its
/// slot; a run left open by an earlier start is closed first, `stopped`.
pub async fn open(
    tx: &mut Transaction<'_, Postgres>,
    realm: Uuid,
    by: Option<Uuid>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE realm_runs SET ended_at = GREATEST(started_at, $2), outcome = 'stopped' \
         WHERE realm_id = $1 AND ended_at IS NULL",
    )
    .bind(realm)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO realm_runs (realm_id, started_at, started_by) \
         SELECT $1, $2, a.id FROM (SELECT 1) one LEFT JOIN accounts a ON a.id = $3",
    )
    .bind(realm)
    .bind(now)
    .bind(by)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The world of the open run of `realm` answered at `now`.
pub async fn running(db: &PgPool, realm: Uuid, now: OffsetDateTime) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE realm_runs SET running_at = COALESCE(running_at, $2), \
             checked_at = COALESCE(checked_at, $2) \
         WHERE realm_id = $1 AND ended_at IS NULL",
    )
    .bind(realm)
    .bind(now)
    .execute(db)
    .await?;
    Ok(())
}

/// A check of the monitor found `players` in `realm` at `now`: the peak follows, and the time
/// since the last check counts as played when there are players (at most [`MAX_CHECK_SECS`]).
pub async fn checked(
    db: &PgPool,
    realm: Uuid,
    players: u32,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let players = i32::try_from(players).unwrap_or(i32::MAX);
    sqlx::query(
        "UPDATE realm_runs SET peak_players = GREATEST(peak_players, $2), \
             played_secs = played_secs + CASE WHEN $2 > 0 AND checked_at IS NOT NULL AND $3 > checked_at \
                 THEN LEAST(extract(epoch FROM $3 - checked_at)::integer, $4) ELSE 0 END, \
             checked_at = GREATEST(COALESCE(checked_at, $3), $3) \
         WHERE realm_id = $1 AND ended_at IS NULL",
    )
    .bind(realm)
    .bind(players)
    .bind(now)
    .bind(MAX_CHECK_SECS as i32)
    .execute(db)
    .await?;
    Ok(())
}

/// Forgets the runs ended [`RUN_DAYS`] before `now`.
pub async fn purge(conn: &mut PgConnection, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM realm_runs WHERE ended_at < $1")
        .bind(now - time::Duration::days(RUN_DAYS))
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

/// A day of a realm's week.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RealmDay {
    /// `YYYY-MM-DD`, UTC.
    pub day: String,
    /// The time played in the runs started that day.
    pub played_secs: i64,
    pub starts: i64,
    /// The runs started that day that ended `failed`.
    pub failures: i64,
}

/// The last days of a realm, and their totals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RealmWeek {
    /// Oldest first, every day, those without a start too.
    pub days: Vec<RealmDay>,
    pub played_secs: i64,
    pub starts: i64,
    pub failures: i64,
}

/// The `days` days of `realm` up to the one of `now` (UTC), each run counted on the day it
/// started.
pub async fn week(
    db: &PgPool,
    realm: Uuid,
    days: i64,
    now: OffsetDateTime,
) -> Result<RealmWeek, sqlx::Error> {
    let today = now.date();
    let first = today - time::Duration::days(days - 1);
    let rows: Vec<(Date, i64, i64, i64)> = sqlx::query_as(
        "SELECT (started_at AT TIME ZONE 'UTC')::date AS day, sum(played_secs)::bigint, \
             count(*), count(*) FILTER (WHERE outcome = 'failed') \
         FROM realm_runs WHERE realm_id = $1 AND started_at >= $2 \
         GROUP BY day",
    )
    .bind(realm)
    .bind(first.midnight().assume_utc())
    .fetch_all(db)
    .await?;
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let mut week = RealmWeek {
        days: Vec::new(),
        played_secs: 0,
        starts: 0,
        failures: 0,
    };
    let mut day = first;
    while day <= today {
        let (played_secs, starts, failures) = rows
            .iter()
            .find(|row| row.0 == day)
            .map_or((0, 0, 0), |row| (row.1, row.2, row.3));
        week.played_secs += played_secs;
        week.starts += starts;
        week.failures += failures;
        week.days.push(RealmDay {
            day: day.format(&format).unwrap_or_default(),
            played_secs,
            starts,
            failures,
        });
        day = day.next_day().unwrap_or(day);
        if day == first {
            break;
        }
    }
    Ok(week)
}

/// The last start of a realm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LastStart {
    /// Unix seconds.
    pub at: i64,
    /// Who asked for it; none for the hub, or an account since deleted.
    pub by: Option<String>,
    pub running_at: Option<i64>,
    /// Unix seconds; none while it runs.
    pub ended_at: Option<i64>,
    pub outcome: Option<String>,
    pub reason: Option<String>,
    pub peak_players: i32,
}

type LastRow = (
    OffsetDateTime,
    Option<String>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
    Option<String>,
    Option<String>,
    i32,
);

/// The latest run of `realm`, ended or not.
pub async fn last(db: &PgPool, realm: Uuid) -> Result<Option<LastStart>, sqlx::Error> {
    let row: Option<LastRow> = sqlx::query_as(
        "SELECT u.started_at, a.username::text, u.running_at, u.ended_at, u.outcome, u.reason, \
             u.peak_players \
         FROM realm_runs u LEFT JOIN accounts a ON a.id = u.started_by \
         WHERE u.realm_id = $1 ORDER BY u.started_at DESC, u.id DESC LIMIT 1",
    )
    .bind(realm)
    .fetch_optional(db)
    .await?;
    Ok(row.map(
        |(at, by, running_at, ended_at, outcome, reason, peak_players)| LastStart {
            at: at.unix_timestamp(),
            by,
            running_at: running_at.map(OffsetDateTime::unix_timestamp),
            ended_at: ended_at.map(OffsetDateTime::unix_timestamp),
            outcome,
            reason,
            peak_players,
        },
    ))
}
