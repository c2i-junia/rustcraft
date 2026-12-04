//! The history of the hub's deployments, and the versions of the game the players run, for the
//! web admin's Releases page.
//!
//! The machine's updater tells each update and rollback in its `status.json`
//! ([`crate::update::UpdaterRecord`]); the hub writes it to `deployments` by the request's id
//! ([`sync`]) at its start and each time the status changes ([`crate::live::spawn_update_watch`]),
//! so that the hub that comes up at the end of an update writes its own deployment. Who asked
//! is read from the audit log, by the same id. At its start the hub also writes its commit and
//! its `PROTOCOL_ID` to `hub_versions` ([`init`]): the protocols of a rollback, which the updater
//! does not read, come from there.
//!
//! The game tells its version on each request ([`crate::sessions::GameVersion`]), kept on the
//! game session; an account's game is that of its game session used last ([`games`]).

use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use rustcraft_protocol::PROTOCOL_ID;
use serde::Serialize;
use sqlx::{types::Json, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    github::is_commit,
    update::{self, Request, StepTime, UpdaterRecord},
    HUB_COMMIT,
};

/// How long a player stays "active" for the count of the games by protocol, in days.
pub const ACTIVE_DAYS: i32 = 7;

/// When this hub started, Unix seconds, once [`init`] ran.
static STARTED_AT: OnceLock<i64> = OnceLock::new();

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// At the hub's start: notes when it started, and writes its commit and protocol to
/// `hub_versions` (not when its commit is not known, as in a build without
/// `RUSTCRAFT_HUB_COMMIT`).
pub async fn init(db: &PgPool) -> Result<(), sqlx::Error> {
    STARTED_AT.get_or_init(now);
    if !is_commit(HUB_COMMIT) {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO hub_versions (sha, protocol) VALUES ($1, $2) \
         ON CONFLICT (sha) DO UPDATE SET protocol = EXCLUDED.protocol, last_started_at = now()",
    )
    .bind(HUB_COMMIT.to_ascii_lowercase())
    .bind(PROTOCOL_ID as i64)
    .execute(db)
    .await?;
    Ok(())
}

/// When this hub started, Unix seconds; none before [`init`].
pub fn started_at() -> Option<i64> {
    STARTED_AT.get().copied()
}

/// A step's word, as the updater writes them (`fetching`, `rolling_back`…).
fn is_step(step: &str) -> bool {
    (1..=32).contains(&step.len()) && step.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// A protocol the hub keeps.
fn protocol(value: Option<u64>) -> Option<i64> {
    value
        .filter(|protocol| (1..=999_999_999).contains(protocol))
        .map(|protocol| protocol as i64)
}

fn seconds(value: Option<u64>) -> Option<i64> {
    value.and_then(|value| i64::try_from(value).ok())
}

/// The steps of `record`, each closed: a step ends when the next starts, and the last one when
/// the request ended.
fn closed_steps(record: &UpdaterRecord) -> Vec<StepTime> {
    let steps: Vec<&StepTime> = record
        .steps
        .iter()
        .filter(|step| is_step(&step.step))
        .collect();
    let end = (record.state != "running")
        .then_some(record.finished_at)
        .flatten();
    steps
        .iter()
        .enumerate()
        .map(|(i, step)| StepTime {
            step: step.step.clone(),
            started_at: step.started_at,
            finished_at: step.finished_at.or_else(|| match steps.get(i + 1) {
                Some(next) => Some(next.started_at),
                None => end,
            }),
        })
        .collect()
}

/// Writes the deployment `record` tells (by its id) to `deployments`, or updates it. A status
/// without a valid id, or `idle`, writes nothing. Returns whether it wrote.
pub async fn sync(db: &PgPool, record: &UpdaterRecord) -> Result<bool, sqlx::Error> {
    let Some(id) = record
        .id
        .as_deref()
        .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    else {
        return Ok(false);
    };
    let id = id.to_ascii_lowercase();
    let outcome = match record.state.as_str() {
        "running" => "in_progress",
        "done" => "done",
        "failed" if record.reverted => "reverted",
        "failed" => "failed",
        _ => return Ok(false),
    };
    let kind = match record.kind.as_deref() {
        Some(kind @ ("update" | "rollback")) => kind,
        // an older updater does not tell: the request in the audit log does
        _ => {
            let action: Option<String> = sqlx::query_scalar(
                "SELECT action FROM audit_log \
                 WHERE action IN ('hub_update_requested', 'hub_rollback_requested') \
                     AND details ->> 'id' = $1 \
                 ORDER BY id LIMIT 1",
            )
            .bind(&id)
            .fetch_optional(db)
            .await?;
            if action.as_deref() == Some(Request::Rollback.action())
                || record.step.as_deref() == Some("rolling_back")
            {
                "rollback"
            } else {
                "update"
            }
        }
    };
    let commit = |commit: &Option<String>| {
        commit
            .as_deref()
            .map(str::trim)
            .filter(|commit| is_commit(commit))
            .map(str::to_ascii_lowercase)
    };
    let failed = matches!(outcome, "failed" | "reverted");
    let failed_step = record
        .step
        .as_deref()
        .filter(|step| failed && is_step(step));
    let error = record.error.as_deref().filter(|_| failed);
    sqlx::query(
        "INSERT INTO deployments (id, kind, outcome, from_sha, to_sha, from_protocol, \
             to_protocol, started_at, finished_at, failed_step, error, steps) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, to_timestamp($8), to_timestamp($9), $10, $11, $12) \
         ON CONFLICT (id) DO UPDATE SET kind = EXCLUDED.kind, outcome = EXCLUDED.outcome, \
             from_sha = COALESCE(EXCLUDED.from_sha, deployments.from_sha), \
             to_sha = COALESCE(EXCLUDED.to_sha, deployments.to_sha), \
             from_protocol = COALESCE(EXCLUDED.from_protocol, deployments.from_protocol), \
             to_protocol = COALESCE(EXCLUDED.to_protocol, deployments.to_protocol), \
             started_at = COALESCE(EXCLUDED.started_at, deployments.started_at), \
             finished_at = EXCLUDED.finished_at, failed_step = EXCLUDED.failed_step, \
             error = EXCLUDED.error, \
             steps = CASE WHEN jsonb_array_length(EXCLUDED.steps) > 0 \
                 THEN EXCLUDED.steps ELSE deployments.steps END, \
             updated_at = now()",
    )
    .bind(&id)
    .bind(kind)
    .bind(outcome)
    .bind(commit(&record.from))
    .bind(commit(&record.to))
    .bind(protocol(record.from_protocol))
    .bind(protocol(record.to_protocol))
    .bind(seconds(record.started_at).map(|at| at as f64))
    .bind(seconds(record.finished_at).map(|at| at as f64))
    .bind(failed_step)
    .bind(error)
    .bind(Json(closed_steps(record)))
    .execute(db)
    .await?;
    Ok(true)
}

/// Reads the updater's status and writes its deployment; a status that does not read is
/// logged and skipped.
pub async fn sync_from(db: &PgPool, updates: &update::Updates) {
    match updates.record() {
        Ok(Some(record)) => {
            if let Err(error) = sync(db, &record).await {
                tracing::warn!(%error, "cannot write the deployment of the updater's status");
            }
        }
        Ok(None) => {}
        Err(error) => tracing::warn!(%error, "cannot read the updater's status"),
    }
}

/// Who asked for a deployment, from the audit log.
#[derive(Clone, Debug, Serialize)]
pub struct RequestedBy {
    /// As the audit log writes it: `admin:<username>`, or `self` from the game.
    pub actor: String,
    pub account_id: Option<Uuid>,
    pub username: Option<String>,
}

/// A step of a deployment.
#[derive(Clone, Debug, Serialize)]
pub struct StepItem {
    /// The updater's word: `fetching`, `saving_worlds`, `building`, `restarting`,
    /// `rolling_back`, `checking`.
    pub step: String,
    pub started_at: i64,
    /// None while it runs.
    pub finished_at: Option<i64>,
    pub duration_s: Option<i64>,
}

/// A deployment of the hub, as the Releases page lists them.
#[derive(Clone, Debug, Serialize)]
pub struct Deployment {
    /// The id of the request, that of `status.json` and of the audit log's `details.id`.
    pub id: String,
    /// `update` or `rollback`.
    pub kind: String,
    pub requested_by: Option<RequestedBy>,
    /// Short commits, as the updater writes them.
    pub from: Option<String>,
    pub to: Option<String>,
    pub from_protocol: Option<i64>,
    pub to_protocol: Option<i64>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub duration_s: Option<i64>,
    /// `in_progress`; `stalled` (still running after [`update::STALE_AFTER`]: the updater died);
    /// `running` (the hub runs it now); `replaced` (a later one replaced it); `up_to_date`
    /// (the images were already those of `main`); `went_back` (it failed once the new hub ran,
    /// and the hub went back by itself); `failed` (it failed before, nothing changed).
    pub result: String,
    pub failed_step: Option<String>,
    pub error: Option<String>,
    pub steps: Vec<StepItem>,
}

#[derive(sqlx::FromRow)]
struct DeploymentRow {
    id: String,
    kind: String,
    outcome: String,
    from_sha: Option<String>,
    to_sha: Option<String>,
    from_protocol: Option<i64>,
    to_protocol: Option<i64>,
    started_at: Option<OffsetDateTime>,
    finished_at: Option<OffsetDateTime>,
    failed_step: Option<String>,
    error: Option<String>,
    steps: Json<Vec<StepTime>>,
    actor: Option<String>,
    account_id: Option<Uuid>,
    username: Option<String>,
}

/// The `limit` latest deployments, the latest first.
pub async fn list(db: &PgPool, limit: i64) -> Result<Vec<Deployment>, sqlx::Error> {
    let rows: Vec<DeploymentRow> = sqlx::query_as(
        "SELECT d.id, d.kind, d.outcome, d.from_sha, d.to_sha, \
             COALESCE(d.from_protocol, (SELECT v.protocol FROM hub_versions v \
                 WHERE starts_with(v.sha, d.from_sha) \
                 ORDER BY v.last_started_at DESC LIMIT 1)) AS from_protocol, \
             COALESCE(d.to_protocol, (SELECT v.protocol FROM hub_versions v \
                 WHERE starts_with(v.sha, d.to_sha) \
                 ORDER BY v.last_started_at DESC LIMIT 1)) AS to_protocol, \
             d.started_at, d.finished_at, d.failed_step, d.error, d.steps, \
             l.actor, l.account_id, a.username::text AS username \
         FROM deployments d \
         LEFT JOIN LATERAL (SELECT l.actor, l.account_id FROM audit_log l \
             WHERE l.action IN ('hub_update_requested', 'hub_rollback_requested') \
                 AND l.details ->> 'id' = d.id \
             ORDER BY l.id LIMIT 1) l ON true \
         LEFT JOIN accounts a ON a.id = l.account_id \
         ORDER BY d.started_at DESC NULLS LAST, d.updated_at DESC \
         LIMIT $1",
    )
    .bind(limit)
    .fetch_all(db)
    .await?;
    let now = now();
    let mut running_seen = false;
    Ok(rows
        .into_iter()
        .map(|row| {
            let started_at = row.started_at.map(OffsetDateTime::unix_timestamp);
            let finished_at = row.finished_at.map(OffsetDateTime::unix_timestamp);
            let result = match row.outcome.as_str() {
                "in_progress"
                    if started_at.is_some_and(|started| {
                        now.saturating_sub(started) >= update::STALE_AFTER.as_secs() as i64
                    }) =>
                {
                    "stalled"
                }
                "in_progress" => "in_progress",
                "reverted" => "went_back",
                "failed" => "failed",
                _ if row.kind == "update" && row.from_sha == row.to_sha => "up_to_date",
                _ if !running_seen => {
                    running_seen = true;
                    "running"
                }
                _ => "replaced",
            };
            let steps = row
                .steps
                .0
                .into_iter()
                .map(|step| {
                    let started_at = step.started_at as i64;
                    let finished_at = step.finished_at.map(|at| at as i64);
                    StepItem {
                        step: step.step,
                        started_at,
                        finished_at,
                        duration_s: finished_at.map(|end| end.saturating_sub(started_at).max(0)),
                    }
                })
                .collect();
            Deployment {
                id: row.id,
                kind: row.kind,
                requested_by: row.actor.map(|actor| RequestedBy {
                    actor,
                    account_id: row.account_id,
                    username: row.username,
                }),
                from: row.from_sha,
                to: row.to_sha,
                from_protocol: row.from_protocol,
                to_protocol: row.to_protocol,
                started_at,
                finished_at,
                duration_s: started_at
                    .zip(finished_at)
                    .map(|(start, end)| end.saturating_sub(start).max(0)),
                result: result.to_owned(),
                failed_step: row.failed_step,
                error: row.error,
                steps,
            }
        })
        .collect())
}

/// The players' games of one protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct GameCount {
    /// None: games older than the header, which do not tell.
    pub protocol: Option<i64>,
    /// The accounts whose game session used last is of this protocol.
    pub accounts: i64,
    /// When the last of them was seen, Unix seconds.
    pub last_seen_at: i64,
}

/// The accounts seen in the last [`ACTIVE_DAYS`] days (any game session used), by the protocol
/// of the game session each used last, the highest protocol first, the unknown last.
pub async fn games(db: &PgPool) -> Result<Vec<GameCount>, sqlx::Error> {
    sqlx::query_as(
        "SELECT game_protocol AS protocol, count(*) AS accounts, \
             extract(epoch FROM max(last_used_at))::bigint AS last_seen_at \
         FROM (SELECT DISTINCT ON (s.account_id) s.account_id, s.game_protocol, s.last_used_at \
             FROM sessions s JOIN accounts a ON a.id = s.account_id \
             WHERE s.kind = 'game' AND a.status <> 'deleted' \
                 AND s.last_used_at > now() - make_interval(days => $1) \
             ORDER BY s.account_id, s.last_used_at DESC) latest \
         GROUP BY game_protocol \
         ORDER BY game_protocol DESC NULLS LAST",
    )
    .bind(ACTIVE_DAYS)
    .fetch_all(db)
    .await
}
