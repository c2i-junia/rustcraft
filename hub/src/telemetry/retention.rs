//! What the telemetry keeps: the partitions of the seconds made ahead and dropped after
//! [`SECONDS_DAYS`], the minutes, events and sessions deleted after [`MINUTES_DAYS`], the
//! installations unseen for as long with no session left, the snapshots after [`SNAPSHOT_DAYS`]
//! or past [`SNAPSHOT_BUDGET`] (and their files left behind), and the finished days rolled up.

use std::{collections::HashSet, path::Path};

use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::{
    create_partition, midnight, remove_files, rollup::roll_up_day, DAYS_AHEAD, MINUTES_DAYS,
    PARTITIONED, SECONDS_DAYS, SNAPSHOT_BUDGET, SNAPSHOT_DAYS,
};

/// The days, before `today`, rolled up again at each run: late batches still reach them.
const ROLLED_AGAIN: i64 = 3;

/// How old a file of the snapshots folder with no row, or a part never renamed, is left behind.
const STRAY_AFTER: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The day of a partition's name, `<table>_pYYYYMMDD`.
fn partition_day(table: &str, name: &str) -> Option<Date> {
    let digits = name.strip_prefix(table)?.strip_prefix("_p")?;
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year = digits[..4].parse().ok()?;
    let month = digits[4..6].parse::<u8>().ok()?.try_into().ok()?;
    let day = digits[6..].parse().ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

/// Makes the partitions from the oldest day kept to [`DAYS_AHEAD`] days after `now`, drops the
/// older ones, deletes what is past its time, and rolls the finished days up. Snapshot files are
/// removed from `dir`.
pub async fn run_retention(
    db: &PgPool,
    dir: Option<&Path>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let today = now.date();
    let oldest = today - Duration::days(SECONDS_DAYS - 1);
    for table in PARTITIONED {
        let mut day = oldest;
        while day <= today + Duration::days(DAYS_AHEAD) {
            create_partition(db, table, day).await?;
            day = day.next_day().expect("a day of this era has a next one");
        }
    }

    // the finished days, before their seconds go: the last ones again, the others when missed
    let mut day = oldest;
    while day < today {
        let missing = || async {
            sqlx::query_scalar::<_, bool>(
                "SELECT NOT EXISTS (SELECT 1 FROM telemetry_daily WHERE day = $1)",
            )
            .bind(day)
            .fetch_one(db)
            .await
        };
        if day >= today - Duration::days(ROLLED_AGAIN) || missing().await? {
            roll_up_day(db, day).await?;
        }
        day = day.next_day().expect("a day of this era has a next one");
    }

    let mut dropped = 0;
    for table in PARTITIONED {
        let partitions: Vec<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_inherits i \
             JOIN pg_class c ON c.oid = i.inhrelid JOIN pg_class p ON p.oid = i.inhparent \
             WHERE p.relname = $1",
        )
        .bind(table)
        .fetch_all(db)
        .await?;
        for name in partitions {
            if partition_day(table, &name).is_some_and(|day| day < oldest - Duration::days(1)) {
                sqlx::query(&format!("DROP TABLE IF EXISTS {name}"))
                    .execute(db)
                    .await?;
                dropped += 1;
            }
        }
    }

    let old = now - Duration::days(MINUTES_DAYS);
    let mut deleted = 0;
    for sql in [
        "DELETE FROM telemetry_minutes WHERE at < $1",
        "DELETE FROM telemetry_events WHERE at < $1",
        "DELETE FROM server_telemetry_minutes WHERE at < $1",
        "DELETE FROM server_telemetry_sessions WHERE last_at < $1",
    ] {
        deleted += sqlx::query(sql)
            .bind(old)
            .execute(db)
            .await?
            .rows_affected();
    }
    // a session's snapshots go with it: their files first
    let files: Vec<String> = sqlx::query_scalar(
        "DELETE FROM telemetry_snapshots p USING telemetry_sessions s \
         WHERE s.id = p.session_id AND s.last_at < $1 RETURNING p.path",
    )
    .bind(old)
    .fetch_all(db)
    .await?;
    remove_files(dir, files).await;
    deleted += sqlx::query("DELETE FROM telemetry_sessions WHERE last_at < $1")
        .bind(old)
        .execute(db)
        .await?
        .rows_affected();
    deleted += sqlx::query(
        "DELETE FROM telemetry_installations i WHERE i.last_seen < $1 \
         AND NOT EXISTS (SELECT 1 FROM telemetry_sessions s WHERE s.installation_id = i.id)",
    )
    .bind(old)
    .execute(db)
    .await?
    .rows_affected();

    let files: Vec<String> = sqlx::query_scalar(
        "WITH kept AS (SELECT id, sum(bytes) OVER (ORDER BY received_at DESC, id) AS total \
             FROM telemetry_snapshots) \
         DELETE FROM telemetry_snapshots p USING kept k \
         WHERE k.id = p.id AND (p.received_at < $1 OR k.total > $2) RETURNING p.path",
    )
    .bind(now - Duration::days(SNAPSHOT_DAYS))
    .bind(SNAPSHOT_BUDGET)
    .fetch_all(db)
    .await?;
    let snapshots = files.len();
    remove_files(dir, files).await;
    let strays = match dir {
        Some(dir) => remove_strays(db, dir).await?,
        None => 0,
    };

    tracing::info!(
        dropped,
        deleted,
        snapshots,
        strays,
        since = %midnight(oldest),
        "kept the telemetry within its time"
    );
    Ok(())
}

/// `<uuid>.json.gz`, the name of a snapshot's file.
fn is_snapshot_file(name: &str) -> bool {
    name.strip_suffix(".json.gz")
        .is_some_and(|id| Uuid::parse_str(id).is_ok())
}

/// Removes the files of `dir` left behind for [`STRAY_AFTER`]: snapshots with no row (the hub
/// stopped between the file and its row, or the installation was erased meanwhile), and parts
/// never renamed (`.<uuid>.json.gz.part`). Returns how many went.
async fn remove_strays(db: &PgPool, dir: &Path) -> Result<usize, sqlx::Error> {
    let kept: HashSet<String> = sqlx::query_scalar("SELECT path FROM telemetry_snapshots")
        .fetch_all(db)
        .await?
        .into_iter()
        .collect();
    let dir = dir.to_owned();
    let removed = tokio::task::spawn_blocking(move || {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return 0;
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stray = match name.strip_prefix('.').and_then(|n| n.strip_suffix(".part")) {
                Some(file) => is_snapshot_file(file),
                None => is_snapshot_file(&name) && !kept.contains(&name),
            };
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age >= STRAY_AFTER);
            if stray && old {
                match std::fs::remove_file(entry.path()) {
                    Ok(()) => removed += 1,
                    Err(error) => tracing::warn!(%error, name, "could not remove a stray file"),
                }
            }
        }
        removed
    })
    .await
    .unwrap_or(0);
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    #[test]
    fn a_partition_is_named_after_its_day() {
        assert_eq!(
            partition_day("telemetry_seconds", "telemetry_seconds_p20261203"),
            Some(Date::from_calendar_date(2026, Month::December, 3).unwrap())
        );
        assert_eq!(
            partition_day("telemetry_seconds", "server_telemetry_seconds_p20261203"),
            None
        );
        assert_eq!(
            partition_day("telemetry_seconds", "telemetry_seconds_p2026"),
            None
        );
        assert_eq!(
            partition_day("telemetry_seconds", "telemetry_seconds_p20261340"),
            None
        );
    }
}
