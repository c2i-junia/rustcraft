//! The periodic tasks: forgetting old sign-ups, expired sessions and the names of deleted
//! accounts, the old lines of the admin's feed, the old stretches of presence (90 days), closed
//! invites (90 days), metrics (30 days) and the runs of the realms (90 days), and archiving and
//! purging hosted worlds.

use std::time::{Duration, Instant};

use sqlx::PgConnection;
use time::OffsetDateTime;

use crate::{
    feed, hosting::history, metrics, network, presence, ratelimit::purge_signups, realms, sessions,
    AppState,
};

/// How long a deleted account keeps its name.
pub const DELETED_NAME_HOLD: time::Duration = time::Duration::days(30);

/// Renames the accounts deleted [`DELETED_NAME_HOLD`] before `now` to `deleted-<id>`, username
/// and display name, which frees their names (`-` is not allowed in a username, so no one can
/// take that one).
pub async fn purge_deleted_accounts(
    conn: &mut PgConnection,
    now: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE accounts SET username = 'deleted-' || id::text, \
             display_name = 'deleted-' || id::text \
         WHERE status = 'deleted' AND deleted_at <= $1 AND username NOT LIKE 'deleted-%'",
    )
    .bind(now - DELETED_NAME_HOLD)
    .execute(conn)
    .await?;
    Ok(done.rows_affected())
}

async fn hourly(state: &AppState) -> Result<(), sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let signups = purge_signups(&mut conn, OffsetDateTime::now_utc()).await?;
    let sessions = sessions::purge_expired(&mut conn).await?;
    let invites = crate::friends::purge_expired_invites(&mut conn).await?;
    state.logins.prune(Instant::now());
    state.admin_logins.prune(Instant::now());
    state.certificates.prune(Instant::now());
    state.friends.prune(Instant::now());
    state.realms.starts.prune(Instant::now());
    tracing::info!(
        signups,
        sessions,
        invites,
        "purged old sign-ups, expired sessions and expired invites to play"
    );
    Ok(())
}

async fn daily(state: &AppState) -> Result<(), sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let names = purge_deleted_accounts(&mut conn, OffsetDateTime::now_utc()).await?;
    tracing::info!(names, "freed the names of deleted accounts");
    let lines = feed::purge(&mut conn, OffsetDateTime::now_utc()).await?;
    tracing::info!(lines, "forgot the old lines of the admin's feed");
    let now = OffsetDateTime::now_utc();
    let spans = presence::purge(&mut conn, now).await?;
    let invites = history::purge(&mut conn, now).await?;
    let minutes = metrics::purge(&mut conn, now).await?;
    let runs = realms::runs::purge(&mut conn, now).await?;
    let waits = network::waits::purge(&mut conn, now).await?;
    tracing::info!(waits, "forgot the old waits of the network's queue");
    tracing::info!(
        spans,
        invites,
        minutes,
        runs,
        "forgot the old presence, invites, metrics and runs of realms"
    );
    // Archives can take minutes: the pool gets its connection back before
    drop(conn);
    realms::daily(state).await
}

/// Runs the purges every hour and every day, the first ones at once.
pub fn spawn(state: AppState) {
    let hourly_state = state.clone();
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            ticks.tick().await;
            if let Err(error) = hourly(&hourly_state).await {
                tracing::warn!(%error, "the hourly purge failed");
            }
        }
    });
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
        loop {
            ticks.tick().await;
            if let Err(error) = daily(&state).await {
                tracing::warn!(%error, "the daily purge failed");
            }
        }
    });
}
