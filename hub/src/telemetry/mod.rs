//! Performance telemetry (README.md, "Performance telemetry"): the games with "Send performance
//! data" on register an anonymous installation and send a batch each minute, and full reports
//! (snapshots) when they struggle; the servers of the hub send theirs with their realm token.
//! The hub keeps the seconds 30 days in daily partitions, the minutes and events 90 days, the
//! snapshots 14 days, and a daily rollup forever ([`retention`]).

pub mod admin;
mod auth;
pub mod bridges;
pub mod digest;
mod ingest;
pub mod retention;
pub mod rollup;
pub mod stats;
pub mod tokens;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::Router;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::{ratelimit::TelemetryLimiter, AppState};

pub use auth::ServerRealm;
pub use ingest::{store_batch, store_server_batch};
pub use retention::run_retention;

/// New installations an address registers in an hour.
pub const REGISTRATIONS_PER_HOUR: usize = crate::ratelimit::TELEMETRY_REGISTRATIONS;
/// Batches an installation, or a realm, sends in a minute.
pub const BATCHES_PER_MINUTE: usize = crate::ratelimit::TELEMETRY_BATCHES;
/// The largest batch, decompressed.
pub const BATCH_LIMIT: usize = 512 * 1024;
/// The largest snapshot, compressed as sent.
pub const SNAPSHOT_LIMIT: usize = 8 * 1024 * 1024;
/// The largest snapshot once decompressed, past which it is refused as not a report.
pub const SNAPSHOT_JSON_LIMIT: u64 = 256 * 1024 * 1024;
/// Snapshots an installation sends in 24 hours.
pub const SNAPSHOTS_PER_DAY: i64 = 10;
/// How long the seconds are kept, in days.
pub const SECONDS_DAYS: i64 = 30;
/// How long the minutes, the events and the sessions are kept, in days.
pub const MINUTES_DAYS: i64 = 90;
/// How long the snapshots are kept, in days, and their most bytes in all.
pub const SNAPSHOT_DAYS: i64 = 14;
pub const SNAPSHOT_BUDGET: i64 = 5 * 1024 * 1024 * 1024;
/// The days ahead whose partitions are made.
pub const DAYS_AHEAD: i64 = 3;
/// The most seconds, minutes and events a batch holds: a minute's, with room for a late one.
/// A game keeps [`MAX_EVENTS`] events a batch at most.
pub const MAX_SECONDS: usize = 70;
pub const MAX_MINUTES: usize = 2;
pub const MAX_EVENTS: usize = 1000;

/// The snapshots read and checked at once, by all installations.
const SNAPSHOT_CHECKS: usize = 4;

/// The telemetry's share of the hub's state.
pub struct Telemetry {
    /// Where the snapshots are written (`HUB_TELEMETRY_DIR`); without it, none is taken.
    pub dir: Option<PathBuf>,
    pub limits: TelemetryLimiter,
    /// The partitions of the seconds known to exist, by table and day.
    partitions: Mutex<HashSet<(&'static str, Date)>>,
    snapshots: SnapshotGate,
}

impl Telemetry {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            limits: Default::default(),
            partitions: Default::default(),
            snapshots: SnapshotGate {
                in_flight: Default::default(),
                checks: tokio::sync::Semaphore::new(SNAPSHOT_CHECKS),
            },
        }
    }
}

/// The snapshots being received: one at a time per installation, so that parallel ones cannot
/// all pass its caps before one is stored, and [`SNAPSHOT_CHECKS`] read and checked at once.
struct SnapshotGate {
    in_flight: Mutex<HashSet<Uuid>>,
    checks: tokio::sync::Semaphore,
}

/// The snapshot an installation is sending; dropping it frees the installation.
struct SnapshotSlot<'a> {
    gate: &'a SnapshotGate,
    installation: Uuid,
}

impl SnapshotGate {
    /// The slot of `installation`, none while it sends another snapshot.
    fn enter(&self, installation: Uuid) -> Option<SnapshotSlot<'_>> {
        let entered = self.in_flight.lock().unwrap().insert(installation);
        // made only once entered: a slot dropped frees its installation
        entered.then(|| SnapshotSlot {
            gate: self,
            installation,
        })
    }
}

impl Drop for SnapshotSlot<'_> {
    fn drop(&mut self) {
        self.gate
            .in_flight
            .lock()
            .unwrap()
            .remove(&self.installation);
    }
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new(None)
    }
}

/// The tables of seconds, partitioned by day.
pub const PARTITIONED: [&str; 2] = ["telemetry_seconds", "server_telemetry_seconds"];

/// `YYYYMMDD`, the suffix of a day's partition: `telemetry_seconds_p20261203`.
pub fn day_suffix(day: Date) -> String {
    format!(
        "{:04}{:02}{:02}",
        day.year(),
        u8::from(day.month()),
        day.day()
    )
}

/// The midnight, UTC, that begins `day`.
pub fn midnight(day: Date) -> OffsetDateTime {
    day.midnight().assume_utc()
}

/// Makes the partition of `table` for `day` when it does not exist.
pub async fn create_partition(
    db: &PgPool,
    table: &'static str,
    day: Date,
) -> Result<(), sqlx::Error> {
    let name = format!("{table}_p{}", day_suffix(day));
    let exists = || async {
        sqlx::query_scalar::<_, bool>("SELECT to_regclass($1) IS NOT NULL")
            .bind(&name)
            .fetch_one(db)
            .await
    };
    // checked first, so that a hub starting does not log a notice for each partition it has
    if exists().await? {
        return Ok(());
    }
    let next = day.next_day().expect("a day of this era has a next one");
    let sql = format!(
        "CREATE TABLE IF NOT EXISTS {name} PARTITION OF {table} \
         FOR VALUES FROM ('{day} 00:00:00+00') TO ('{next} 00:00:00+00')"
    );
    if let Err(error) = sqlx::query(&sql).execute(db).await {
        // two batches of a new day may make it together: one of them fails, and it is there
        if !exists().await? {
            return Err(error);
        }
    }
    Ok(())
}

impl Telemetry {
    /// Makes sure the partitions of `table` for `days` exist, once per process and day.
    async fn ensure_partitions(
        &self,
        db: &PgPool,
        table: &'static str,
        days: impl IntoIterator<Item = Date>,
    ) -> Result<(), sqlx::Error> {
        for day in days {
            if self.partitions.lock().unwrap().contains(&(table, day)) {
                continue;
            }
            create_partition(db, table, day).await?;
            self.partitions.lock().unwrap().insert((table, day));
        }
        Ok(())
    }
}

/// The span of time whose seconds are taken at `now`: from the oldest day kept to the last day
/// made ahead. A second outside it, from a clock far off, is left out.
pub fn window(now: OffsetDateTime) -> (OffsetDateTime, OffsetDateTime) {
    let today = now.date();
    (
        midnight(today - time::Duration::days(SECONDS_DAYS - 1)),
        midnight(today + time::Duration::days(DAYS_AHEAD + 1)),
    )
}

pub fn routes() -> Router<AppState> {
    ingest::routes()
}

/// Erases the telemetry linked to an account that is deleted, and unlinks its installations.
/// Returns the files of its snapshots, to remove once the transaction is committed.
pub async fn erase_account(
    conn: &mut PgConnection,
    account: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let files: Vec<String> = sqlx::query_scalar(
        "SELECT p.path FROM telemetry_snapshots p \
         JOIN telemetry_sessions s ON s.id = p.session_id WHERE s.account_id = $1",
    )
    .bind(account)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM telemetry_sessions WHERE account_id = $1")
        .bind(account)
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE telemetry_installations SET account_id = NULL WHERE account_id = $1")
        .bind(account)
        .execute(&mut *conn)
        .await?;
    Ok(files)
}

/// Removes snapshot files of `dir`, on a blocking thread; a file already gone is no error.
pub async fn remove_files(dir: Option<&Path>, files: Vec<String>) {
    let Some(dir) = dir else { return };
    if files.is_empty() {
        return;
    }
    let dir = dir.to_owned();
    let _ = tokio::task::spawn_blocking(move || {
        for file in files {
            // only plain names are written: anything else is not ours
            if file.contains(['/', '\\']) || file.starts_with('.') {
                continue;
            }
            match std::fs::remove_file(dir.join(&file)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => tracing::warn!(%error, file, "could not remove a snapshot"),
            }
        }
    })
    .await;
}

/// Runs [`run_retention`] every hour, the first at once.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            ticks.tick().await;
            state.telemetry.limits.prune(Instant::now());
            let dir = state.telemetry.dir.as_deref();
            if let Err(error) = run_retention(&state.db, dir, OffsetDateTime::now_utc()).await {
                tracing::warn!(%error, "the telemetry's retention failed");
            }
        }
    });
}
