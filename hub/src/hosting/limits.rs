//! The relay's limits as the admins set them on the web admin, kept in `hub_settings` under
//! [`KEY`]: whether new invites are paused, the invites at once, the friends per world, the rate
//! of an invite and how long it lasts without its host. A hub that starts takes them over the
//! command line's ([`load`]); without them, the command line's apply.

use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;

use super::{
    relay::{IDLE_SECS_BOUNDS, MAX_GUESTS_BOUNDS, MAX_SESSIONS_BOUNDS, RATE_KIB_BOUNDS},
    Limits, Relay,
};

/// The key of `hub_settings`: the whole [`Limits`], as JSON.
pub const KEY: &str = "relay.limits";

/// The bounds of each limit, as the web admin shows them.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Bounds {
    pub max_sessions: (usize, usize),
    pub max_guests: (usize, usize),
    pub rate_kib: (u32, u32),
    pub idle_secs: (u64, u64),
}

pub const BOUNDS: Bounds = Bounds {
    max_sessions: MAX_SESSIONS_BOUNDS,
    max_guests: MAX_GUESTS_BOUNDS,
    rate_kib: RATE_KIB_BOUNDS,
    idle_secs: IDLE_SECS_BOUNDS,
};

/// The limits for the web admin: those in force, the command line's, their bounds, and who set
/// them last.
#[derive(Clone, Debug, Serialize)]
pub struct LimitsView {
    pub current: Limits,
    pub defaults: Limits,
    pub bounds: Bounds,
    pub updated_by: Option<String>,
    /// Unix seconds.
    pub updated_at: Option<i64>,
}

/// The limits an admin set, when they still hold within their bounds.
async fn stored(db: &PgPool) -> Result<Option<(Limits, String, OffsetDateTime)>, sqlx::Error> {
    let row: Option<(Value, String, OffsetDateTime)> =
        sqlx::query_as("SELECT value, updated_by, updated_at FROM hub_settings WHERE key = $1")
            .bind(KEY)
            .fetch_optional(db)
            .await?;
    Ok(row.and_then(|(value, by, at)| {
        let limits: Limits = serde_json::from_value(value)
            .inspect_err(|error| tracing::warn!(%error, "the relay's limits do not read"))
            .ok()?;
        limits.check().ok()?;
        Some((limits, by, at))
    }))
}

/// Gives the relay the limits an admin set, if any.
pub async fn load(db: &PgPool, relay: &Relay) -> Result<(), sqlx::Error> {
    if let Some((limits, _, _)) = stored(db).await? {
        relay.with_sessions(|sessions| sessions.set_limits(limits));
    }
    Ok(())
}

pub async fn view(db: &PgPool, relay: &Relay) -> Result<LimitsView, sqlx::Error> {
    let stored = stored(db).await?;
    Ok(LimitsView {
        current: relay.with_sessions(|sessions| sessions.limits()),
        defaults: relay.defaults(),
        bounds: BOUNDS,
        updated_by: stored.as_ref().map(|(_, by, _)| by.clone()),
        updated_at: stored.map(|(_, _, at)| at.unix_timestamp()),
    })
}

/// Keeps `limits`, checked, as `actor`, in the transaction of its audit row; the relay takes
/// them once it is committed ([`apply`]).
pub async fn store(
    conn: &mut PgConnection,
    actor: &str,
    limits: &Limits,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO hub_settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
             updated_by = EXCLUDED.updated_by, updated_at = now()",
    )
    .bind(KEY)
    .bind(serde_json::to_value(limits).expect("limits are JSON"))
    .bind(actor)
    .execute(conn)
    .await?;
    Ok(())
}

pub fn apply(relay: &Relay, limits: Limits) {
    relay.with_sessions(|sessions| sessions.set_limits(limits));
}
