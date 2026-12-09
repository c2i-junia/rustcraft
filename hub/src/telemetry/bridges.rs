//! What the other pages of the web admin show of the performance telemetry, admins only (the
//! [`Reader`] of the telemetry): the health of the build for the Map and the sidebar
//! (`GET /v1/admin/telemetry/health`), the tick of each world that runs for the Official server
//! and Realms (`GET /v1/admin/telemetry/ticks`), a player's game for their file
//! (`GET /v1/admin/telemetry/players/{account}`), and the verdict of each deployed commit for
//! Releases ([`verdicts`]). Nothing new is collected: these read the rows the pages of the
//! telemetry read.

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use rustcraft_protocol::api::ErrorCode;
use serde::Serialize;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    admin::{first_seen, BUDGET_MS},
    midnight,
    rollup::daily_rows,
    stats::{by_commit, figures, Change, CommitFigures, MIN_HOURS},
    tokens::Reader,
    SNAPSHOT_BUDGET,
};
use crate::{error::AppError, AppState};

/// The days the band of the Map and a player's figures look back.
pub const WEEK_DAYS: i64 = 7;
/// The days the verdicts of commits look back: a deployment of last month still has one.
pub const VERDICT_DAYS: i64 = 60;
/// The minutes of a world's last seconds its tick is taken over.
pub const TICK_MINUTES: i64 = 10;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/telemetry/health", get(health))
        .route("/telemetry/ticks", get(ticks))
        .route("/telemetry/players/{account}", get(player))
}

/// Whether two commits are the same, one written short and the other long: one is the start of
/// the other, in any case, of 7 characters at least.
pub fn same_commit(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.len() >= 7 && long.starts_with(&short)
}

/// The commits of the last `days`, in the order they were first played, each with its figures
/// and its regression against the one before.
pub async fn commits(
    db: &PgPool,
    days: i64,
    now: OffsetDateTime,
) -> Result<Vec<CommitFigures>, sqlx::Error> {
    let first = now.date() - time::Duration::days(days - 1);
    let rows = daily_rows(db, first, now).await?;
    Ok(by_commit(&rows, &first_seen(db).await?))
}

/// What the telemetry says of a commit.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Verdict {
    /// `no_data` (nobody played it), `too_early` (less than [`MIN_HOURS`]), `worse` (a
    /// regression against `against`), or `ok`.
    pub state: &'static str,
    /// The commit as the telemetry writes it.
    pub commit: Option<String>,
    pub hours: f64,
    pub against: Option<String>,
    pub changes: Vec<Change>,
}

/// The verdict of `commit` among `commits`.
pub fn verdict(commits: &[CommitFigures], commit: &str) -> Verdict {
    let Some(found) = commits.iter().find(|c| same_commit(&c.commit, commit)) else {
        return Verdict {
            state: "no_data",
            commit: None,
            hours: 0.,
            against: None,
            changes: Vec::new(),
        };
    };
    let state = match &found.regression {
        _ if found.figures.hours < MIN_HOURS => "too_early",
        Some(_) => "worse",
        None => "ok",
    };
    Verdict {
        state,
        commit: Some(found.commit.clone()),
        hours: found.figures.hours,
        against: found.regression.as_ref().map(|r| r.against.clone()),
        changes: found
            .regression
            .as_ref()
            .map(|r| r.changes.clone())
            .unwrap_or_default(),
    }
}

/// The verdict of each of `shas` (deployed commits, short), by sha.
pub async fn verdicts(
    db: &PgPool,
    shas: &[&str],
    now: OffsetDateTime,
) -> Result<HashMap<String, Verdict>, sqlx::Error> {
    if shas.is_empty() {
        return Ok(HashMap::new());
    }
    let commits = commits(db, VERDICT_DAYS, now).await?;
    Ok(shas
        .iter()
        .map(|sha| (sha.to_string(), verdict(&commits, sha)))
        .collect())
}

/// The cause of most of a commit's hitches.
#[derive(Debug, Serialize)]
struct Cause {
    /// `client::portal::camera::portal_image`, as the game names it.
    culprit: String,
    /// Its last part: `portal_image`.
    name: String,
    /// The GPUs it hit, of those the commit was played on.
    gpus: i64,
    of_gpus: i64,
}

/// The play of a week.
#[derive(Debug, Serialize)]
struct Week {
    hours: f64,
    /// From the typical frame: 1000 / `frame_p50`.
    fps: f64,
    under30_share: f64,
}

/// The build the hub cares about: the one it runs when it was played enough, else the latest
/// played enough.
#[derive(Debug, Serialize)]
struct Build {
    /// Whether it is the commit the hub runs.
    running: bool,
    #[serde(flatten)]
    verdict: Verdict,
    /// When it is worse: where most of its hitches come from.
    cause: Option<Cause>,
}

#[derive(Debug, Serialize)]
struct Health {
    days: i64,
    /// None without an hour of play in the week.
    week: Option<Week>,
    /// None when no commit was played enough.
    build: Option<Build>,
    /// The cap of the snapshots' volume, in bytes, for the Machine page.
    snapshot_budget: i64,
}

async fn cause(
    db: &PgPool,
    commit: &str,
    from: OffsetDateTime,
) -> Result<Option<Cause>, sqlx::Error> {
    let top: Option<(String, i64)> = sqlx::query_as(
        "SELECT e.culprit, count(DISTINCT s.gpu) FROM telemetry_events e \
         JOIN telemetry_sessions s ON s.id = e.session_id \
         WHERE e.kind = 'hitch' AND e.culprit IS NOT NULL AND e.at >= $1 \
             AND s.build_commit = $2 AND s.build_profile <> 'debug' \
         GROUP BY e.culprit ORDER BY sum(GREATEST(e.ms - $3, 0)) DESC LIMIT 1",
    )
    .bind(from)
    .bind(commit)
    .bind(BUDGET_MS)
    .fetch_optional(db)
    .await?;
    let Some((culprit, gpus)) = top else {
        return Ok(None);
    };
    let of_gpus: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT gpu) FROM telemetry_sessions \
         WHERE build_commit = $1 AND started_at >= $2 AND build_profile <> 'debug'",
    )
    .bind(commit)
    .bind(from)
    .fetch_one(db)
    .await?;
    // `system:client::portal::camera::portal_image` → `portal_image`
    let path = culprit
        .split_once(':')
        .filter(|(by, _)| !by.is_empty() && !by.contains("::"))
        .map_or(culprit.as_str(), |(_, name)| name);
    let name = path.rsplit("::").next().unwrap_or(path).to_owned();
    Ok(Some(Cause {
        culprit,
        name,
        gpus,
        of_gpus,
    }))
}

/// `GET /v1/admin/telemetry/health`: the week's play and the health of the build.
async fn health(State(state): State<AppState>, _reader: Reader) -> Result<Json<Health>, AppError> {
    let db = &state.db;
    let now = OffsetDateTime::now_utc();
    let first = now.date() - time::Duration::days(WEEK_DAYS - 1);
    let rows = daily_rows(db, first, now).await?;
    let total = figures(&rows);
    let week = (total.hours > 0. && total.frame_p50 > 0.).then(|| Week {
        hours: total.hours,
        fps: 1000. / total.frame_p50,
        under30_share: total.under30_share,
    });
    let commits = commits(db, VERDICT_DAYS, now).await?;
    let deployed = state.deployed_commit();
    let running = commits
        .iter()
        .find(|c| same_commit(&c.commit, &deployed) && c.figures.hours >= MIN_HOURS);
    let chosen = running.or_else(|| commits.iter().rev().find(|c| c.figures.hours >= MIN_HOURS));
    let build = match chosen {
        Some(found) => {
            let verdict = verdict(&commits, &found.commit);
            let cause = if verdict.state == "worse" {
                cause(db, &found.commit, midnight(first)).await?
            } else {
                None
            };
            Some(Build {
                running: running.is_some(),
                verdict,
                cause,
            })
        }
        None => None,
    };
    Ok(Json(Health {
        days: WEEK_DAYS,
        week,
        build,
        snapshot_budget: SNAPSHOT_BUDGET,
    }))
}

/// The tick of a world that runs.
#[derive(Debug, Serialize, sqlx::FromRow)]
struct Tick {
    realm_id: Uuid,
    /// The session of its server, for `/performance/servers/<id>`.
    server_id: Uuid,
    /// The 95th percentile of its ticks over its last [`TICK_MINUTES`], in ms.
    tick_p95: f64,
    slow_ticks: i64,
}

#[derive(Debug, Serialize)]
struct Ticks {
    minutes: i64,
    realms: Vec<Tick>,
}

/// `GET /v1/admin/telemetry/ticks`: each world that runs (a realm, a lobby, a game), with the
/// tick of the latest session of its server over its last minutes. A world whose server sends
/// nothing is not listed.
async fn ticks(State(state): State<AppState>, _reader: Reader) -> Result<Json<Ticks>, AppError> {
    let realms: Vec<Tick> = sqlx::query_as(
        "SELECT DISTINCT ON (s.realm_id) s.realm_id, s.id AS server_id, f.tick_p95, f.slow_ticks \
         FROM server_telemetry_sessions s \
         JOIN realms r ON r.id = s.realm_id AND r.state IN ('starting', 'running') \
         JOIN LATERAL (SELECT \
                 (percentile_cont(0.95) WITHIN GROUP (ORDER BY x.tick_p95))::float8 AS tick_p95, \
                 COALESCE(sum(x.slow_ticks), 0)::bigint AS slow_ticks \
             FROM server_telemetry_seconds x WHERE x.session_id = s.id \
                 AND x.at >= s.last_at - $1 * interval '1 minute' AND x.at <= s.last_at \
             HAVING count(*) > 0) f ON true \
         WHERE NOT s.ended \
         ORDER BY s.realm_id, s.started_at DESC",
    )
    .bind(TICK_MINUTES as f64)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Ticks {
        minutes: TICK_MINUTES,
        realms,
    }))
}

/// A machine a player's game ran on.
#[derive(Debug, Serialize, sqlx::FromRow)]
struct Machine {
    gpu: String,
    os: String,
    ram_mib: i32,
    sessions: i64,
}

/// What a player's game sent.
#[derive(Debug, Serialize)]
struct PlayerGame {
    /// Whether the account has sessions of telemetry: none of the rest otherwise.
    sends: bool,
    /// Their first session (Unix seconds).
    since: Option<i64>,
    /// The latest first.
    machines: Vec<Machine>,
    days: i64,
    /// Over `days`, from the seconds in game: the median of their typical frames as FPS, and
    /// the share of the seconds under 30 frames.
    fps: Option<f64>,
    under30_share: Option<f64>,
    sessions: i64,
    sessions_total: i64,
    /// The username, for the link to their sessions.
    username: String,
}

/// `GET /v1/admin/telemetry/players/{account}`: what the game of a linked account sent. An
/// anonymous installation is never here: only sessions linked to the account.
async fn player(
    State(state): State<AppState>,
    _reader: Reader,
    Path(account): Path<String>,
) -> Result<Json<PlayerGame>, AppError> {
    let none = || AppError::new(ErrorCode::NotFound, "There is no such account.");
    let account = Uuid::parse_str(&account).map_err(|_| none())?;
    let db = &state.db;
    let username: String = sqlx::query_scalar("SELECT username::text FROM accounts WHERE id = $1")
        .bind(account)
        .fetch_optional(db)
        .await?
        .ok_or_else(none)?;
    let from = OffsetDateTime::now_utc() - time::Duration::days(WEEK_DAYS);
    let (since, sessions, sessions_total): (Option<OffsetDateTime>, i64, i64) = sqlx::query_as(
        "SELECT min(started_at), count(*) FILTER (WHERE last_at >= $2), count(*) \
         FROM telemetry_sessions WHERE account_id = $1",
    )
    .bind(account)
    .bind(from)
    .fetch_one(db)
    .await?;
    if sessions_total == 0 {
        return Ok(Json(PlayerGame {
            sends: false,
            since: None,
            machines: Vec::new(),
            days: WEEK_DAYS,
            fps: None,
            under30_share: None,
            sessions: 0,
            sessions_total: 0,
            username,
        }));
    }
    let machines: Vec<Machine> = sqlx::query_as(
        "SELECT gpu, os, max(ram_mib) AS ram_mib, count(*) AS sessions \
         FROM telemetry_sessions WHERE account_id = $1 \
         GROUP BY gpu, os ORDER BY max(last_at) DESC LIMIT 5",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    let (frame, under30): (Option<f64>, Option<f64>) = sqlx::query_as(
        "SELECT (percentile_cont(0.5) WITHIN GROUP (ORDER BY x.frame_p50))::float8, \
             avg((x.frames < 30)::int)::float8 \
         FROM telemetry_seconds x JOIN telemetry_sessions s ON s.id = x.session_id \
         WHERE s.account_id = $1 AND x.state = 'Game' AND x.at >= $2",
    )
    .bind(account)
    .bind(from)
    .fetch_one(db)
    .await?;
    Ok(Json(PlayerGame {
        sends: true,
        since: since.map(OffsetDateTime::unix_timestamp),
        machines,
        days: WEEK_DAYS,
        fps: frame.filter(|ms| *ms > 0.).map(|ms| 1000. / ms),
        under30_share: under30,
        sessions,
        sessions_total,
        username,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::stats::{Figures, Regression};

    #[test]
    fn a_short_commit_is_the_start_of_a_long_one() {
        assert!(same_commit("86a9b7d", "86a9b7df0c1e"));
        assert!(same_commit("86A9B7DF0C1E", "86a9b7d"));
        assert!(!same_commit("86a9b7d", "86a9b7e"));
        assert!(!same_commit("86a9", "86a9b7df"), "too short to tell");
        assert!(!same_commit("unknown", "86a9b7df"));
    }

    fn commit(name: &str, hours: f64, worse: bool) -> CommitFigures {
        CommitFigures {
            commit: name.into(),
            first_day: String::new(),
            last_day: String::new(),
            figures: Figures {
                hours,
                ..Figures::default()
            },
            regression: worse.then(|| Regression {
                against: "older00".into(),
                changes: vec![Change {
                    metric: "frame_p95",
                    before: 10.,
                    after: 12.6,
                    worse: 0.26,
                }],
            }),
        }
    }

    #[test]
    fn a_verdict_is_too_early_worse_or_ok() {
        let commits = [
            commit("aaaaaaa1", 3., false),
            commit("bbbbbbb2", 3., true),
            commit("ccccccc3", 0.2, true),
        ];
        assert_eq!(verdict(&commits, "aaaaaaa").state, "ok");
        let worse = verdict(&commits, "bbbbbbb2ffff");
        assert_eq!(worse.state, "worse");
        assert_eq!(worse.against.as_deref(), Some("older00"));
        assert_eq!(worse.changes[0].metric, "frame_p95");
        assert_eq!(verdict(&commits, "ccccccc").state, "too_early");
        assert_eq!(verdict(&commits, "ddddddd").state, "no_data");
    }
}
