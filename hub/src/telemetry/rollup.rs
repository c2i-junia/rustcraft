//! `telemetry_daily`: a day of play per build, GPU and kind of session, kept forever once the
//! seconds it sums are gone.

use sqlx::PgPool;
use time::Date;

use super::midnight;

/// Sums `day`'s seconds into `telemetry_daily`, replacing what it held for that day.
pub async fn roll_up_day(db: &PgPool, day: Date) -> Result<u64, sqlx::Error> {
    let from = midnight(day);
    let to = midnight(day.next_day().expect("a day of this era has a next one"));
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM telemetry_daily WHERE day = $1")
        .bind(day)
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query(
        "INSERT INTO telemetry_daily (day, build_commit, gpu, kind, hours, sessions, players, \
             frame_p50, frame_p95, under30_share, hitches_per_min) \
         SELECT $1, s.build_commit, s.gpu, s.kind, count(*) / 3600.0, \
             count(DISTINCT s.id), count(DISTINCT s.installation_id), \
             percentile_cont(0.5) WITHIN GROUP (ORDER BY x.frame_p50), \
             percentile_cont(0.95) WITHIN GROUP (ORDER BY x.frame_p95), \
             avg((x.frames < 30)::int), sum(x.hitches) * 60.0 / count(*) \
         FROM telemetry_seconds x JOIN telemetry_sessions s ON s.id = x.session_id \
         WHERE x.at >= $2 AND x.at < $3 \
         GROUP BY s.build_commit, s.gpu, s.kind",
    )
    .bind(day)
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(rows)
}
