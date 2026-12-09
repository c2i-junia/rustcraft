//! The metrics of each minute (`metrics_minute`), which the presence task writes
//! ([`Recorder::record`]): the players by mode, the realms and the network's instances that run,
//! the bytes the relay forwarded during the minute, the connections of the browser game's
//! gateway and the bytes it carried, the machine's memory in use and the bytes it sent (none when
//! its probe does not answer), and the sessions of accounts. Kept
//! [`METRICS_DAYS`]. `GET /v1/admin/metrics?range=24h|7d|30d` reads them as series ([`series`]).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;

use crate::{presence, AppState};

/// How often a row is written.
pub const EVERY: Duration = Duration::from_secs(60);
/// How long the rows are kept.
pub const METRICS_DAYS: i64 = 30;

/// What the last minute left: the counters that the next one takes its difference from.
#[derive(Debug, Default)]
pub struct Recorder {
    relay_bytes: Option<u64>,
    gateway_bytes: Option<u64>,
    net_sent: Option<u64>,
}

/// The growth of a counter since `last`, which it becomes; none at the first reading or after
/// the counter went back (a restart of the machine).
fn delta(last: &mut Option<u64>, now: Option<u64>) -> Option<u64> {
    let before = std::mem::replace(last, now);
    match (before, now) {
        (Some(before), Some(now)) if now >= before => Some(now - before),
        _ => None,
    }
}

impl Recorder {
    /// Writes the row of the minute under way (once: a second write in the same minute is
    /// dropped).
    pub async fn record(&mut self, state: &AppState) -> Result<(), sqlx::Error> {
        let relay = state.relay.snapshot();
        let presence = presence::current_with(state, &relay).await?;
        // the relay's total starts at 0 with the hub: the first minute takes it whole
        let relayed = relay.totals.relayed.bytes;
        let relay_bytes = delta(&mut self.relay_bytes, Some(relayed)).unwrap_or(relayed);
        // the gateway's too
        let carried = state.gateway.totals.bytes();
        let gateway_bytes = delta(&mut self.gateway_bytes, Some(carried)).unwrap_or(carried);
        let host = state.probe.host().await.unwrap_or_default();
        let net_sent = delta(&mut self.net_sent, host.net_sent);
        let big = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        let small = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        sqlx::query(
            "INSERT INTO metrics_minute (at, official, realm, invite_host, invite_guest, \
                 realms_running, network_running, relay_bytes, memory_used, net_sent, sessions, \
                 gateway_open, gateway_bytes) \
             SELECT date_trunc('minute', now()), $1, $2, $3, $4, \
                 (SELECT count(*) FROM realms WHERE kind = 'hosted' AND state = 'running'), \
                 (SELECT count(*) FROM realms WHERE kind <> 'hosted' AND state = 'running'), \
                 $5, $6, $7, (SELECT count(*) FROM sessions WHERE expires_at > now()), $8, $9 \
             ON CONFLICT (at) DO NOTHING",
        )
        .bind(small(presence.totals.official))
        .bind(small(presence.totals.realm))
        .bind(small(presence.totals.invite_host.unwrap_or(0)))
        .bind(small(presence.totals.invite_guest.unwrap_or(0)))
        .bind(big(relay_bytes))
        .bind(host.memory_used.map(big))
        .bind(net_sent.map(big))
        .bind(i32::try_from(state.gateway.open()).unwrap_or(i32::MAX))
        .bind(big(gateway_bytes))
        .execute(&state.db)
        .await?;
        Ok(())
    }
}

/// Forgets the rows older than [`METRICS_DAYS`] before `now`.
pub async fn purge(conn: &mut PgConnection, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM metrics_minute WHERE at < $1")
        .bind(now - time::Duration::days(METRICS_DAYS))
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

/// How far back the series go, and their step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Range {
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Range {
    pub fn duration(self) -> time::Duration {
        match self {
            Range::Day => time::Duration::hours(24),
            Range::Week => time::Duration::days(7),
            Range::Month => time::Duration::days(30),
        }
    }

    /// The seconds each point averages: the minute itself over a day, 5 minutes over a week,
    /// an hour over a month.
    pub fn step_secs(self) -> i64 {
        match self {
            Range::Day => 60,
            Range::Week => 300,
            Range::Month => 3600,
        }
    }
}

/// A point of the series: the average of the minutes of its step. The friend invites and the
/// machine are none for a moderator, and none where no minute had them.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Point {
    /// The start of its step, Unix seconds.
    pub at: i64,
    /// All the players a reader may see: the invites left out for a moderator.
    pub players: f64,
    pub official: f64,
    pub realm: f64,
    pub invite_host: Option<f64>,
    pub invite_guest: Option<f64>,
    pub realms_running: f64,
    pub network_running: f64,
    /// Bytes per minute.
    pub relay_bytes: Option<f64>,
    pub memory_used: Option<f64>,
    /// Bytes per minute.
    pub net_sent: Option<f64>,
    pub sessions: f64,
}

/// The most players of the period, of a single minute, and when (the latest of equal ones).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Peak {
    pub players: i64,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Series {
    pub range: Range,
    pub step_secs: i64,
    /// The oldest first; a step without a row has no point.
    pub points: Vec<Point>,
    /// None without a row.
    pub peak: Option<Peak>,
}

/// The series of `range` up to `now`. `admin` false (a moderator) leaves out the friend
/// invites and the machine.
pub async fn series(
    db: &PgPool,
    range: Range,
    admin: bool,
    now: OffsetDateTime,
) -> Result<Series, sqlx::Error> {
    let from = now - range.duration();
    let step = range.step_secs();
    let mut points: Vec<Point> = sqlx::query_as(
        "SELECT (floor(extract(epoch FROM at) / $1) * $1)::bigint AS at, \
             avg(official + realm + CASE WHEN $4 THEN invite_host + invite_guest ELSE 0 END) \
                 ::float8 AS players, \
             avg(official)::float8 AS official, avg(realm)::float8 AS realm, \
             avg(invite_host)::float8 AS invite_host, avg(invite_guest)::float8 AS invite_guest, \
             avg(realms_running)::float8 AS realms_running, \
             avg(network_running)::float8 AS network_running, \
             avg(relay_bytes)::float8 AS relay_bytes, avg(memory_used)::float8 AS memory_used, \
             avg(net_sent)::float8 AS net_sent, avg(sessions)::float8 AS sessions \
         FROM metrics_minute WHERE at > $2 AND at <= $3 \
         GROUP BY 1 ORDER BY 1",
    )
    .bind(step)
    .bind(from)
    .bind(now)
    .bind(admin)
    .fetch_all(db)
    .await?;
    if !admin {
        for point in &mut points {
            point.invite_host = None;
            point.invite_guest = None;
            point.relay_bytes = None;
            point.memory_used = None;
            point.net_sent = None;
        }
    }
    let peak: Option<(OffsetDateTime, i64)> = sqlx::query_as(
        "SELECT at, (official + realm + CASE WHEN $3 THEN invite_host + invite_guest ELSE 0 END) \
             ::bigint AS players \
         FROM metrics_minute WHERE at > $1 AND at <= $2 \
         ORDER BY players DESC, at DESC LIMIT 1",
    )
    .bind(from)
    .bind(now)
    .bind(admin)
    .fetch_optional(db)
    .await?;
    Ok(Series {
        range,
        step_secs: step,
        points,
        peak: peak.map(|(at, players)| Peak {
            players,
            at: at.unix_timestamp(),
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counter_gives_its_growth_from_the_second_reading() {
        let mut last = None;
        assert_eq!(delta(&mut last, Some(100)), None);
        assert_eq!(delta(&mut last, Some(150)), Some(50));
        // the machine restarted
        assert_eq!(delta(&mut last, Some(10)), None);
        assert_eq!(delta(&mut last, None), None);
        assert_eq!(delta(&mut last, Some(20)), None);
        assert_eq!(delta(&mut last, Some(25)), Some(5));
    }

    #[test]
    fn the_ranges_and_their_steps() {
        let range: Range = serde_json::from_str("\"7d\"").unwrap();
        assert_eq!(range, Range::Week);
        assert_eq!(range.step_secs(), 300);
        assert_eq!(Range::Day.step_secs(), 60);
        assert_eq!(Range::Month.step_secs(), 3600);
        assert!(serde_json::from_str::<Range>("\"1y\"").is_err());
    }
}
