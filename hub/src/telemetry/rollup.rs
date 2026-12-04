//! `telemetry_daily`: a day of play per build, GPU and kind of session, kept forever once the
//! seconds it sums are gone.

use sqlx::PgPool;
use time::{Date, OffsetDateTime};

use super::midnight;

/// A day's sums per build, GPU and kind of session, from the seconds between `$2` and `$3`
/// (`$1` is the day). `frame_p50` is the median of the seconds' median frames, `frame_p95` the
/// 95th percentile of their 95th percentiles, `under30_share` the share of seconds of fewer
/// than 30 frames.
const DAILY_SELECT: &str = "\
    SELECT $1::date AS day, s.build_commit, s.gpu, s.kind, \
        (count(*) / 3600.0)::real AS hours, count(DISTINCT s.id)::int AS sessions, \
        count(DISTINCT s.installation_id)::int AS players, \
        (percentile_cont(0.5) WITHIN GROUP (ORDER BY x.frame_p50))::real AS frame_p50, \
        (percentile_cont(0.95) WITHIN GROUP (ORDER BY x.frame_p95))::real AS frame_p95, \
        avg((x.frames < 30)::int)::real AS under30_share, \
        (sum(x.hitches) * 60.0 / count(*))::real AS hitches_per_min \
    FROM telemetry_seconds x JOIN telemetry_sessions s ON s.id = x.session_id \
    WHERE x.at >= $2 AND x.at < $3 AND s.build_profile <> 'debug' \
    GROUP BY s.build_commit, s.gpu, s.kind";

/// A row of `telemetry_daily`.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct DailyRow {
    pub day: Date,
    pub build_commit: String,
    pub gpu: String,
    pub kind: String,
    pub hours: f32,
    pub sessions: i32,
    pub players: i32,
    pub frame_p50: f32,
    pub frame_p95: f32,
    pub under30_share: f32,
    pub hitches_per_min: f32,
}

/// Sums `day`'s seconds into `telemetry_daily`, replacing what it held for that day.
pub async fn roll_up_day(db: &PgPool, day: Date) -> Result<u64, sqlx::Error> {
    let from = midnight(day);
    let to = midnight(day.next_day().expect("a day of this era has a next one"));
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM telemetry_daily WHERE day = $1")
        .bind(day)
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query(&format!(
        "INSERT INTO telemetry_daily (day, build_commit, gpu, kind, hours, sessions, players, \
             frame_p50, frame_p95, under30_share, hitches_per_min) {DAILY_SELECT}"
    ))
    .bind(day)
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(rows)
}

/// The seconds from `from` to `to` summed as a day's rows are (their `day` is `from`'s), from
/// the seconds themselves: within the 30 days they are kept.
pub async fn rows_between(
    db: &PgPool,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<DailyRow>, sqlx::Error> {
    sqlx::query_as(DAILY_SELECT)
        .bind(from.date())
        .bind(from)
        .bind(to)
        .fetch_all(db)
        .await
}

/// The rows of the days from `first` to `now`'s: those rolled up, and today's summed now.
pub async fn daily_rows(
    db: &PgPool,
    first: Date,
    now: OffsetDateTime,
) -> Result<Vec<DailyRow>, sqlx::Error> {
    let today = now.date();
    let mut rows: Vec<DailyRow> = sqlx::query_as(
        "SELECT day, build_commit, gpu, kind, hours, sessions, players, frame_p50, frame_p95, \
             under30_share, hitches_per_min \
         FROM telemetry_daily WHERE day >= $1 AND day < $2 ORDER BY day",
    )
    .bind(first)
    .bind(today)
    .fetch_all(db)
    .await?;
    let live: Vec<DailyRow> = sqlx::query_as(DAILY_SELECT)
        .bind(today)
        .bind(midnight(today))
        .bind(now + time::Duration::days(1))
        .fetch_all(db)
        .await?;
    rows.extend(live);
    Ok(rows)
}
