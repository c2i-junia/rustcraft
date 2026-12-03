//! When the realms of the official network go to sleep: how long a lobby or a game runs without
//! a player, and how long a game whose round ended waits for its last players. The admins set
//! them on the web admin; they are kept in `hub_settings`, and the realm monitor reads them at
//! each of its checks. A value never set is the monitor's own (`realms::monitor::Timings`: 10
//! minutes, 30 seconds).

use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};

use crate::realms::monitor::Timings;

/// The keys of `hub_settings`.
const IDLE_KEY: &str = "network.idle_seconds";
const GRACE_KEY: &str = "network.ending_grace_seconds";

/// The bounds of the idle timeout, in seconds: a minute to four hours.
pub const IDLE_SECONDS: (i64, i64) = (60, 4 * 3600);
/// The bounds of the ending grace, in seconds.
pub const GRACE_SECONDS: (i64, i64) = (5, 600);

/// When the realms of the network sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sleep {
    /// How long a lobby or a game may have no player.
    pub idle: time::Duration,
    /// How long a game in its `ending` phase may have no player.
    pub ending_grace: time::Duration,
}

/// The settings as the web admin shows them, in seconds, with their defaults and bounds.
#[derive(Clone, Debug, Serialize)]
pub struct SleepView {
    pub idle_seconds: i64,
    pub ending_grace_seconds: i64,
    pub default_idle_seconds: i64,
    pub default_ending_grace_seconds: i64,
    pub idle_bounds: (i64, i64),
    pub ending_grace_bounds: (i64, i64),
}

async fn value(db: &PgPool, key: &str) -> Result<Option<i64>, sqlx::Error> {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM hub_settings WHERE key = $1")
            .bind(key)
            .fetch_optional(db)
            .await?;
    Ok(value.and_then(|value| value.as_i64()))
}

/// When the realms of the network sleep: the admins' settings, or `timings`'.
pub async fn sleep(db: &PgPool, timings: &Timings) -> Result<Sleep, sqlx::Error> {
    let seconds = |given: Option<i64>, default| given.map_or(default, time::Duration::seconds);
    Ok(Sleep {
        idle: seconds(value(db, IDLE_KEY).await?, timings.idle_timeout),
        ending_grace: seconds(value(db, GRACE_KEY).await?, timings.ending_grace),
    })
}

/// The settings for the web admin.
pub async fn view(db: &PgPool) -> Result<SleepView, sqlx::Error> {
    let defaults = Timings::default();
    let now = sleep(db, &defaults).await?;
    Ok(SleepView {
        idle_seconds: now.idle.whole_seconds(),
        ending_grace_seconds: now.ending_grace.whole_seconds(),
        default_idle_seconds: defaults.idle_timeout.whole_seconds(),
        default_ending_grace_seconds: defaults.ending_grace.whole_seconds(),
        idle_bounds: IDLE_SECONDS,
        ending_grace_bounds: GRACE_SECONDS,
    })
}

/// Why a value is refused, or nothing.
pub fn check(idle_seconds: i64, ending_grace_seconds: i64) -> Result<(), String> {
    let (min, max) = IDLE_SECONDS;
    if !(min..=max).contains(&idle_seconds) {
        return Err(format!(
            "The time without a player is {} to {} minutes.",
            min / 60,
            max / 60
        ));
    }
    let (min, max) = GRACE_SECONDS;
    if !(min..=max).contains(&ending_grace_seconds) {
        return Err(format!(
            "The grace of a game that ended is {min} to {max} seconds."
        ));
    }
    Ok(())
}

/// Sets both, as `actor`, in the transaction of its audit row.
pub async fn set(
    conn: &mut PgConnection,
    actor: &str,
    idle_seconds: i64,
    ending_grace_seconds: i64,
) -> Result<(), sqlx::Error> {
    for (key, seconds) in [(IDLE_KEY, idle_seconds), (GRACE_KEY, ending_grace_seconds)] {
        sqlx::query(
            "INSERT INTO hub_settings (key, value, updated_by) VALUES ($1, $2, $3) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
                 updated_by = EXCLUDED.updated_by, updated_at = now()",
        )
        .bind(key)
        .bind(json!(seconds))
        .bind(actor)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_stay_within_their_bounds() {
        assert!(check(600, 30).is_ok());
        assert!(check(60, 5).is_ok());
        assert!(check(4 * 3600, 600).is_ok());
        assert!(check(59, 30).is_err());
        assert!(check(4 * 3600 + 1, 30).is_err());
        assert!(check(600, 4).is_err());
        assert!(check(600, 601).is_err());
    }
}
