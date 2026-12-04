//! The admin's reads of the telemetry, under `/v1/admin/telemetry/`: the overview per day and
//! per commit, the sessions and one session's timeline, the causes of hitches across players,
//! the machines, the servers, and the snapshots for the perf viewer.

use std::{collections::HashMap, io::Read};

use axum::{
    body::Body,
    extract::{Path, State},
    http::{
        header::{ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_TYPE},
        HeaderMap, HeaderValue,
    },
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rustcraft_protocol::api::ErrorCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{
    rollup::daily_rows,
    stats::{by_commit, figures, CommitFigures, Figures},
    tokens::Reader,
};
use crate::{admin_web::ApiQuery, error::AppError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/telemetry/overview", get(overview))
        .route("/telemetry/sessions", get(sessions))
        .route("/telemetry/sessions/{id}", get(session))
        .route("/telemetry/sessions/{id}/minute", get(minute))
        .route("/telemetry/culprits", get(culprits))
        .route("/telemetry/machines", get(machines))
        .route("/telemetry/servers", get(servers))
        .route("/telemetry/servers/{id}", get(server))
        .route("/telemetry/snapshots/{id}", get(snapshot))
        .route("/telemetry/export", get(export))
        .route("/telemetry/digest", get(super::digest::digest))
        .merge(super::tokens::routes())
        .merge(super::bridges::routes())
}

/// The most days a page looks back.
pub const MAX_DAYS: i64 = 90;
/// The days a page looks back by default.
const DEFAULT_DAYS: i64 = 14;
/// The most sessions a list holds.
const MAX_SESSIONS: i64 = 200;
/// The frame of 60 FPS, the budget a hitch's time is counted above.
pub const BUDGET_MS: f64 = 1000. / 60.;

fn unix(at: OffsetDateTime) -> f64 {
    at.unix_timestamp_nanos() as f64 / 1e9
}

fn not_found() -> AppError {
    AppError::new(ErrorCode::NotFound, "No telemetry has that id.")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DaysQuery {
    days: Option<i64>,
}

/// The days asked for, within 1 and [`MAX_DAYS`], and the instant they begin.
fn period(days: Option<i64>, now: OffsetDateTime) -> Result<(i64, OffsetDateTime), AppError> {
    let days = days.unwrap_or(DEFAULT_DAYS);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("days is from 1 to {MAX_DAYS}."),
        ));
    }
    Ok((days, now - time::Duration::days(days)))
}

/// The first day of a period of `days` ending today.
fn first_day(days: i64, now: OffsetDateTime) -> Date {
    now.date() - time::Duration::days(days - 1)
}

#[derive(Serialize)]
struct DayFigures {
    day: String,
    sessions: i64,
    players: i64,
    #[serde(flatten)]
    figures: Figures,
}

/// When each commit was first seen in a session, in unix seconds.
pub async fn first_seen(db: &PgPool) -> Result<HashMap<String, i64>, sqlx::Error> {
    let rows: Vec<(String, OffsetDateTime)> = sqlx::query_as(
        "SELECT build_commit, min(started_at) FROM telemetry_sessions \
         WHERE build_profile <> 'debug' GROUP BY build_commit",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(commit, at)| (commit, at.unix_timestamp()))
        .collect())
}

/// The overview of the period: its totals, each day, and each commit with its regression.
pub async fn overview_of(
    db: &PgPool,
    days: i64,
    now: OffsetDateTime,
) -> Result<(Value, Vec<CommitFigures>), sqlx::Error> {
    let first = first_day(days, now);
    let rows = daily_rows(db, first, now).await?;
    let (sessions, players): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(DISTINCT installation_id) FROM telemetry_sessions \
         WHERE started_at >= $1",
    )
    .bind(super::midnight(first))
    .fetch_one(db)
    .await?;
    let per_day: Vec<(Date, i64, i64)> = sqlx::query_as(
        "SELECT (started_at AT TIME ZONE 'UTC')::date AS day, count(*), \
             count(DISTINCT installation_id) \
         FROM telemetry_sessions WHERE started_at >= $1 GROUP BY 1 ORDER BY 1",
    )
    .bind(super::midnight(first))
    .fetch_all(db)
    .await?;
    let counts: HashMap<Date, (i64, i64)> = per_day
        .into_iter()
        .map(|(day, sessions, players)| (day, (sessions, players)))
        .collect();
    let mut by_day = Vec::new();
    let mut day = first;
    while day <= now.date() {
        let (sessions, players) = counts.get(&day).copied().unwrap_or((0, 0));
        by_day.push(DayFigures {
            day: day.to_string(),
            sessions,
            players,
            figures: figures(rows.iter().filter(|row| row.day == day)),
        });
        day = day.next_day().expect("a day of this era has a next one");
    }
    let commits = by_commit(&rows, &first_seen(db).await?);
    let totals = figures(&rows);
    Ok((
        json!({
            "days": days,
            "totals": {
                "sessions": sessions,
                "players": players,
                "hours": totals.hours,
                "frame_p50": totals.frame_p50,
                "frame_p95": totals.frame_p95,
                "under30_share": totals.under30_share,
                "hitches_per_min": totals.hitches_per_min,
            },
            "by_day": by_day,
        }),
        commits,
    ))
}

async fn overview(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<DaysQuery>,
) -> Result<Json<Value>, AppError> {
    let now = OffsetDateTime::now_utc();
    let (days, _) = period(query.days, now)?;
    let (mut overview, commits) = overview_of(&state.db, days, now).await?;
    overview["by_commit"] = serde_json::to_value(commits).unwrap_or_default();
    Ok(Json(overview))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionsQuery {
    /// A username, or the start of an installation's id.
    player: Option<String>,
    gpu: Option<String>,
    commit: Option<String>,
    kind: Option<String>,
    days: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    installation: Uuid,
    player: Option<String>,
    kind: String,
    game: Option<String>,
    realm_id: Option<Uuid>,
    gpu: String,
    os: String,
    build_commit: String,
    build_dirty: bool,
    build_profile: String,
    #[serde(skip)]
    started: OffsetDateTime,
    #[serde(skip)]
    last: OffsetDateTime,
    ended: bool,
    seconds: i32,
    hitches: i32,
    marks: i32,
    snapshots: i64,
    frame_p50: Option<f64>,
    under30_share: Option<f64>,
}

const SESSION_ROW: &str = "\
    SELECT s.id, s.installation_id AS installation, a.username::text AS player, s.kind, s.game, \
        s.realm_id, s.gpu, s.os, s.build_commit, s.build_dirty, s.build_profile, \
        s.started_at AS started, s.last_at AS last, s.ended, s.seconds, s.hitches, s.marks, \
        (SELECT count(*) FROM telemetry_snapshots p WHERE p.session_id = s.id) AS snapshots, \
        f.frame_p50, f.under30_share \
    FROM telemetry_sessions s LEFT JOIN accounts a ON a.id = s.account_id \
    LEFT JOIN LATERAL (SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY x.frame_p50) \
            AS frame_p50, avg((x.frames < 30)::int)::float8 AS under30_share \
        FROM telemetry_seconds x WHERE x.session_id = s.id AND x.state = 'Game' \
            AND x.at >= s.started_at AND x.at <= s.last_at) f ON true";

fn session_json(row: &SessionRow) -> Value {
    let mut value = serde_json::to_value(row).unwrap_or_default();
    value["started_at"] = json!(unix(row.started));
    value["last_at"] = json!(unix(row.last));
    value
}

async fn sessions(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<SessionsQuery>,
) -> Result<Json<Value>, AppError> {
    let now = OffsetDateTime::now_utc();
    let (days, from) = period(query.days, now)?;
    let blank = |value: Option<String>| value.filter(|value| !value.trim().is_empty());
    let rows: Vec<SessionRow> = sqlx::query_as(&format!(
        "{SESSION_ROW} WHERE s.last_at >= $1 \
             AND ($2::text IS NULL OR a.username = $2::citext \
                 OR s.installation_id::text LIKE lower($2) || '%') \
             AND ($3::text IS NULL OR s.gpu = $3) \
             AND ($4::text IS NULL OR s.build_commit = $4) \
             AND ($5::text IS NULL OR s.kind = $5) \
         ORDER BY s.started_at DESC LIMIT $6"
    ))
    .bind(from)
    .bind(blank(query.player))
    .bind(blank(query.gpu))
    .bind(blank(query.commit))
    .bind(blank(query.kind))
    .bind(MAX_SESSIONS)
    .fetch_all(&state.db)
    .await?;
    let facet = |column: &str| {
        format!(
            "SELECT DISTINCT {column} FROM telemetry_sessions s \
             LEFT JOIN accounts a ON a.id = s.account_id \
             WHERE s.last_at >= $1 AND {column} IS NOT NULL ORDER BY 1"
        )
    };
    let mut facets = serde_json::Map::new();
    for (name, column) in [
        ("gpus", "s.gpu"),
        ("commits", "s.build_commit"),
        ("kinds", "s.kind"),
        ("players", "a.username::text"),
    ] {
        let values: Vec<String> = sqlx::query_scalar(&facet(column))
            .bind(from)
            .fetch_all(&state.db)
            .await?;
        facets.insert(name.into(), json!(values));
    }
    Ok(Json(json!({
        "days": days,
        "sessions": rows.iter().map(session_json).collect::<Vec<_>>(),
        "limit": MAX_SESSIONS,
        "facets": facets,
    })))
}

#[derive(sqlx::FromRow)]
struct Second {
    t: f32,
    frames: i32,
    frame_p50: f32,
    frame_p95: f32,
    frame_p99: f32,
    frame_max: f32,
    main_p95: f32,
    render: Option<f32>,
    gpu: Option<f32>,
    hitches: i32,
    chunks: i32,
    backlog: i32,
    rss_mib: f32,
    state: String,
    tick_p50: Option<f32>,
    tick_max: Option<f32>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Header {
    kind: String,
    realm_id: Option<Uuid>,
    realm_name: Option<String>,
    game: Option<String>,
    account_id: Option<Uuid>,
    build_version: String,
    os: String,
    cpu: String,
    cores: i32,
    ram_mib: i32,
    driver: String,
    backend: String,
    display: Option<Value>,
    settings: Value,
}

/// The spans of the session in each state, from its seconds.
fn state_spans(seconds: &[Second]) -> Vec<Value> {
    let mut spans: Vec<Value> = Vec::new();
    let mut current: Option<(&str, f32, f32)> = None;
    for second in seconds {
        match &mut current {
            Some((state, _, to)) if *state == second.state => *to = second.t,
            _ => {
                if let Some((state, from, to)) = current {
                    spans.push(json!({"state": state, "from": from - 1., "to": to}));
                }
                current = Some((&second.state, second.t, second.t));
            }
        }
    }
    if let Some((state, from, to)) = current {
        spans.push(json!({"state": state, "from": from - 1., "to": to}));
    }
    spans
}

async fn session(
    State(state): State<AppState>,
    _reader: Reader,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let db = &state.db;
    let row: SessionRow = sqlx::query_as(&format!("{SESSION_ROW} WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(not_found)?;
    let header: Header = sqlx::query_as(
        "SELECT s.kind, s.realm_id, r.name AS realm_name, s.game, s.account_id, \
             s.build_version, s.os, s.cpu, s.cores, s.ram_mib, s.driver, s.backend, s.display, \
             s.settings \
         FROM telemetry_sessions s LEFT JOIN realms r ON r.id = s.realm_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    let seconds: Vec<Second> = sqlx::query_as(
        "SELECT t, frames, frame_p50, frame_p95, frame_p99, frame_max, main_p95, render, gpu, \
             hitches, chunks, backlog, rss_mib, state, \
             (server->>'tick_p50')::real AS tick_p50, (server->>'tick_max')::real AS tick_max \
         FROM telemetry_seconds WHERE session_id = $1 AND at >= $2 AND at <= $3 ORDER BY t",
    )
    .bind(id)
    .bind(row.started)
    .bind(
        row.last
            .checked_add(time::Duration::minutes(1))
            .unwrap_or(row.last),
    )
    .fetch_all(db)
    .await?;
    let column = |f: &dyn Fn(&Second) -> Value| seconds.iter().map(f).collect::<Vec<_>>();
    let series = json!({
        "t": column(&|s| json!(s.t)),
        "frames": column(&|s| json!(s.frames)),
        "frame_p50": column(&|s| json!(s.frame_p50)),
        "frame_p95": column(&|s| json!(s.frame_p95)),
        "frame_p99": column(&|s| json!(s.frame_p99)),
        "frame_max": column(&|s| json!(s.frame_max)),
        "main_p95": column(&|s| json!(s.main_p95)),
        "render": column(&|s| json!(s.render)),
        "gpu": column(&|s| json!(s.gpu)),
        "hitches": column(&|s| json!(s.hitches)),
        "chunks": column(&|s| json!(s.chunks)),
        "backlog": column(&|s| json!(s.backlog)),
        "rss_mib": column(&|s| json!(s.rss_mib)),
        "tick_p50": column(&|s| json!(s.tick_p50)),
        "tick_max": column(&|s| json!(s.tick_max)),
    });
    #[allow(clippy::type_complexity)]
    let events: Vec<(f64, String, Option<f32>, Option<String>, Value)> = sqlx::query_as(
        "SELECT extract(epoch FROM e.at - s.started_at)::float8, e.kind, e.ms, e.culprit, \
             e.detail \
         FROM telemetry_events e JOIN telemetry_sessions s ON s.id = e.session_id \
         WHERE e.session_id = $1 ORDER BY e.at LIMIT 5000",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let minutes: Vec<f64> = sqlx::query_scalar(
        "SELECT extract(epoch FROM m.at - s.started_at)::float8 \
         FROM telemetry_minutes m JOIN telemetry_sessions s ON s.id = m.session_id \
         WHERE m.session_id = $1 ORDER BY m.at",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let snapshots: Vec<(Uuid, f64, String, i64)> = sqlx::query_as(
        "SELECT p.id, extract(epoch FROM p.at - s.started_at)::float8, p.reason, p.bytes \
         FROM telemetry_snapshots p JOIN telemetry_sessions s ON s.id = p.session_id \
         WHERE p.session_id = $1 ORDER BY p.at",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    // the runs of its realm's server that overlap it
    let servers: Vec<(Uuid, OffsetDateTime)> = match header.realm_id {
        Some(realm) => {
            sqlx::query_as(
                "SELECT id, started_at FROM server_telemetry_sessions \
                 WHERE realm_id = $1 AND started_at <= $3 AND last_at >= $2 ORDER BY started_at",
            )
            .bind(realm)
            .bind(row.started)
            .bind(row.last)
            .fetch_all(db)
            .await?
        }
        None => Vec::new(),
    };
    let mut paired = Vec::new();
    for (server, _) in servers {
        let ticks: Vec<(f64, f32, f32, i32)> = sqlx::query_as(
            "SELECT extract(epoch FROM x.at - $2)::float8, x.tick_p50, x.tick_max, x.slow_ticks \
             FROM server_telemetry_seconds x WHERE x.session_id = $1 AND x.at >= $2 \
                 AND x.at <= $3 ORDER BY x.at",
        )
        .bind(server)
        .bind(row.started)
        .bind(row.last)
        .fetch_all(db)
        .await?;
        paired.push(json!({
            "id": server,
            "t": ticks.iter().map(|tick| tick.0).collect::<Vec<_>>(),
            "tick_p50": ticks.iter().map(|tick| tick.1).collect::<Vec<_>>(),
            "tick_max": ticks.iter().map(|tick| tick.2).collect::<Vec<_>>(),
            "slow_ticks": ticks.iter().map(|tick| tick.3).collect::<Vec<_>>(),
        }));
    }
    let mut out = session_json(&row);
    out["header"] = serde_json::to_value(&header).unwrap_or_default();
    out["series"] = series;
    out["states"] = json!(state_spans(&seconds));
    out["events"] = json!(events
        .into_iter()
        .map(|(t, kind, ms, culprit, detail)| json!({
            "t": t, "kind": kind, "ms": ms, "culprit": culprit, "detail": detail,
        }))
        .collect::<Vec<_>>());
    out["minutes"] = json!(minutes);
    out["snapshots"] = json!(snapshots
        .into_iter()
        .map(|(id, t, reason, bytes)| json!({"id": id, "t": t, "reason": reason, "bytes": bytes}))
        .collect::<Vec<_>>());
    out["servers"] = json!(paired);
    Ok(Json(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MinuteQuery {
    /// Seconds since the session began: the minute holding it.
    at: f64,
}

/// The `count` longest of a minute's measures.
fn top(measures: &Value, count: usize) -> Value {
    let mut list: Vec<Value> = measures.as_array().cloned().unwrap_or_default();
    list.sort_by(|a, b| {
        let total = |v: &Value| v["total_ms"].as_f64().unwrap_or(0.);
        total(b).total_cmp(&total(a))
    });
    list.truncate(count);
    Value::Array(list)
}

async fn minute(
    State(state): State<AppState>,
    _reader: Reader,
    Path(id): Path<Uuid>,
    ApiQuery(query): ApiQuery<MinuteQuery>,
) -> Result<Json<Value>, AppError> {
    if !query.at.is_finite() {
        return Err(AppError::new(ErrorCode::InvalidRequest, "at is a number."));
    }
    let found: Option<(f64, Value, Value, Value, Value)> = sqlx::query_as(
        "SELECT extract(epoch FROM m.at - s.started_at)::float8, m.systems, m.zones, m.passes, \
             m.messages \
         FROM telemetry_minutes m JOIN telemetry_sessions s ON s.id = m.session_id \
         WHERE m.session_id = $1 AND m.at <= s.started_at + make_interval(secs => $2) \
         ORDER BY m.at DESC LIMIT 1",
    )
    .bind(id)
    .bind(query.at)
    .fetch_optional(&state.db)
    .await?;
    let (t, systems, zones, passes, messages) = found.ok_or_else(not_found)?;
    Ok(Json(json!({
        "t": t,
        "systems": top(&systems, 25),
        "zones": top(&zones, 15),
        "passes": top(&passes, 10),
        "messages": messages,
    })))
}

/// The causes of hitches across players, the costliest first: the time over the 60 FPS frame
/// summed over their hitches.
pub async fn culprit_rows(db: &PgPool, from: OffsetDateTime) -> Result<Vec<Value>, sqlx::Error> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        i64,
        i64,
        i64,
        f64,
        f64,
        f64,
        Vec<String>,
        String,
        OffsetDateTime,
        OffsetDateTime,
        Value,
    )> = sqlx::query_as(
        "SELECT e.culprit, count(*), count(DISTINCT s.installation_id), count(DISTINCT s.id), \
             sum(GREATEST(e.ms - $2, 0))::float8, \
             (percentile_cont(0.5) WITHIN GROUP (ORDER BY e.ms))::float8, max(e.ms)::float8, \
             array_agg(DISTINCT s.gpu), (array_agg(s.build_commit ORDER BY e.at))[1], \
             min(e.at), max(e.at), \
             jsonb_agg(jsonb_build_object('session', s.id, \
                 't', extract(epoch FROM e.at - s.started_at), 'ms', e.ms) ORDER BY e.ms DESC) \
         FROM telemetry_events e JOIN telemetry_sessions s ON s.id = e.session_id \
         WHERE e.kind = 'hitch' AND e.at >= $1 AND e.culprit IS NOT NULL \
             AND s.build_profile <> 'debug' \
         GROUP BY e.culprit ORDER BY 5 DESC",
    )
    .bind(from)
    .bind(BUDGET_MS)
    .fetch_all(db)
    .await?;
    let snapshots: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT ON (p.id) e.culprit, p.id \
         FROM telemetry_snapshots p JOIN telemetry_events e ON e.session_id = p.session_id \
             AND e.kind = 'hitch' AND e.at BETWEEN p.at - interval '30 seconds' \
                 AND p.at + interval '30 seconds' \
         WHERE p.received_at >= $1 ORDER BY p.id, abs(extract(epoch FROM e.at - p.at))",
    )
    .bind(from)
    .fetch_all(db)
    .await?;
    let commits = first_seen(db).await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                culprit,
                hitches,
                players,
                sessions,
                lost_ms,
                median_ms,
                max_ms,
                gpus,
                commit,
                first,
                last,
                worst,
            )| {
                let (by, name) = culprit
                    .split_once(':')
                    .map_or((culprit.as_str(), None), |(by, name)| (by, Some(name)));
                let examples: Vec<Value> = worst
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(5)
                    .cloned()
                    .collect();
                json!({
                    "culprit": culprit,
                    "by": by,
                    "name": name,
                    "hitches": hitches,
                    "players": players,
                    "sessions": sessions,
                    "lost_ms": lost_ms,
                    "median_ms": median_ms,
                    "max_ms": max_ms,
                    "gpus": gpus,
                    "first_commit": commit,
                    "first_commit_at": commits.get(&commit),
                    "first_at": unix(first),
                    "last_at": unix(last),
                    "worst": examples,
                    "snapshots": snapshots.iter()
                        .filter(|(of, _)| *of == culprit)
                        .map(|(_, id)| id)
                        .collect::<Vec<_>>(),
                })
            },
        )
        .collect())
}

async fn culprits(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<DaysQuery>,
) -> Result<Json<Value>, AppError> {
    let (days, from) = period(query.days, OffsetDateTime::now_utc())?;
    Ok(Json(json!({
        "days": days,
        "budget_ms": BUDGET_MS,
        "culprits": culprit_rows(&state.db, from).await?,
    })))
}

/// The machines of the period, from their seconds in game: their GPU, OS and backend, with the
/// CPUs and drivers seen on them, the slowest first.
pub async fn machine_rows(db: &PgPool, from: OffsetDateTime) -> Result<Vec<Value>, sqlx::Error> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        String,
        String,
        Vec<String>,
        Vec<String>,
        i64,
        i64,
        f64,
        f64,
        f64,
        f64,
        f64,
        i32,
        i32,
    )> = sqlx::query_as(
        "SELECT s.gpu, s.os, s.backend, array_agg(DISTINCT s.cpu), array_agg(DISTINCT s.driver), \
             count(DISTINCT s.installation_id), count(DISTINCT s.id), (count(*) / 3600.0)::float8, \
             (percentile_cont(0.5) WITHIN GROUP (ORDER BY x.frame_p50))::float8, \
             (percentile_cont(0.95) WITHIN GROUP (ORDER BY x.frame_p95))::float8, \
             avg((x.frames < 30)::int)::float8, (sum(x.hitches) * 60.0 / count(*))::float8, \
             max(s.cores), max(s.ram_mib) \
         FROM telemetry_seconds x JOIN telemetry_sessions s ON s.id = x.session_id \
         WHERE x.at >= $1 AND x.state = 'Game' AND s.build_profile <> 'debug' \
         GROUP BY s.gpu, s.os, s.backend ORDER BY 9 DESC",
    )
    .bind(from)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                gpu,
                os,
                backend,
                cpus,
                drivers,
                players,
                sessions,
                hours,
                frame_p50,
                frame_p95,
                under30,
                hitches,
                cores,
                ram,
            )| {
                json!({
                    "gpu": gpu,
                    "os": os,
                    "backend": backend,
                    "cpus": cpus,
                    "drivers": drivers,
                    "players": players,
                    "sessions": sessions,
                    "hours": hours,
                    "frame_p50": frame_p50,
                    "frame_p95": frame_p95,
                    "under30_share": under30,
                    "hitches_per_min": hitches,
                    "cores": cores,
                    "ram_mib": ram,
                    // under 30 FPS a fifth of the time, or typically under 45
                    "behind": under30 > 0.2 || frame_p50 > 1000. / 45.,
                })
            },
        )
        .collect())
}

async fn machines(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<DaysQuery>,
) -> Result<Json<Value>, AppError> {
    let (days, from) = period(query.days, OffsetDateTime::now_utc())?;
    Ok(Json(json!({
        "days": days,
        "machines": machine_rows(&state.db, from).await?,
    })))
}

/// The work of the slow ticks of the servers since `from`, the costliest first: the ticks it
/// was in, its time, and its longest.
pub async fn slow_work(
    db: &PgPool,
    from: OffsetDateTime,
    session: Option<Uuid>,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<(String, i64, f64, f64, i64)> = sqlx::query_as(
        "SELECT w.item->>0, count(*), sum((w.item->>1)::float8), max((w.item->>1)::float8), \
             count(DISTINCT m.session_id) \
         FROM server_telemetry_minutes m, jsonb_array_elements(m.slow_ticks) st, \
             jsonb_array_elements(st->'work') AS w(item) \
         WHERE m.at >= $1 AND ($2::uuid IS NULL OR m.session_id = $2) \
         GROUP BY 1 ORDER BY 3 DESC LIMIT 30",
    )
    .bind(from)
    .bind(session)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, ticks, total, max, sessions)| {
            json!({"name": name, "ticks": ticks, "total_ms": total, "max_ms": max,
                   "sessions": sessions})
        })
        .collect())
}

/// The time of each mod's hooks since `from`, the costliest first.
pub async fn mod_times(
    db: &PgPool,
    from: OffsetDateTime,
    session: Option<Uuid>,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<(String, f64, i64, f64)> = sqlx::query_as(
        "SELECT x.item->>'name', sum((x.item->>'total_ms')::float8), \
             sum((x.item->>'runs')::bigint)::bigint, max((x.item->>'max_ms')::float8) \
         FROM server_telemetry_minutes m, jsonb_array_elements(m.mods) AS x(item) \
         WHERE m.at >= $1 AND ($2::uuid IS NULL OR m.session_id = $2) \
         GROUP BY 1 ORDER BY 2 DESC LIMIT 30",
    )
    .bind(from)
    .bind(session)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, total, runs, max)| {
            json!({"name": name, "total_ms": total, "runs": runs, "max_ms": max})
        })
        .collect())
}

/// The runs of the servers since `from`, the latest first.
pub async fn server_rows(
    db: &PgPool,
    from: OffsetDateTime,
    only: Option<Uuid>,
) -> Result<Vec<Value>, sqlx::Error> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        Uuid,
        Uuid,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        OffsetDateTime,
        OffsetDateTime,
        bool,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<i64>,
        Option<i32>,
        Option<f64>,
    )> = sqlx::query_as(
        "SELECT s.id, s.realm_id, r.name, r.kind, s.game, s.build_commit, s.cpu, s.started_at, \
             s.last_at, s.ended, f.tick_p50, f.tick_p95, f.tick_max, f.slow_ticks, f.players, \
             f.hours \
         FROM server_telemetry_sessions s LEFT JOIN realms r ON r.id = s.realm_id \
         LEFT JOIN LATERAL (SELECT \
                 (percentile_cont(0.5) WITHIN GROUP (ORDER BY x.tick_p50))::float8 AS tick_p50, \
                 (percentile_cont(0.95) WITHIN GROUP (ORDER BY x.tick_p95))::float8 AS tick_p95, \
                 max(x.tick_max)::float8 AS tick_max, sum(x.slow_ticks) AS slow_ticks, \
                 max(x.players) AS players, (count(*) / 3600.0)::float8 AS hours \
             FROM server_telemetry_seconds x WHERE x.session_id = s.id \
                 AND x.at >= s.started_at AND x.at <= s.last_at) f ON true \
         WHERE s.last_at >= $1 AND ($2::uuid IS NULL OR s.id = $2) \
         ORDER BY s.started_at DESC LIMIT 200",
    )
    .bind(from)
    .bind(only)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                realm,
                name,
                kind,
                game,
                commit,
                cpu,
                started,
                last,
                ended,
                tick_p50,
                tick_p95,
                tick_max,
                slow,
                players,
                hours,
            )| {
                json!({
                    "id": id,
                    "realm_id": realm,
                    "realm_name": name,
                    "realm_kind": kind,
                    "game": game,
                    "build_commit": commit,
                    "cpu": cpu,
                    "started_at": unix(started),
                    "last_at": unix(last),
                    "ended": ended,
                    "tick_p50": tick_p50,
                    "tick_p95": tick_p95,
                    "tick_max": tick_max,
                    "slow_ticks": slow.unwrap_or(0),
                    "players": players.unwrap_or(0),
                    "hours": hours.unwrap_or(0.),
                })
            },
        )
        .collect())
}

async fn servers(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<DaysQuery>,
) -> Result<Json<Value>, AppError> {
    let (days, from) = period(query.days, OffsetDateTime::now_utc())?;
    Ok(Json(json!({
        "days": days,
        "servers": server_rows(&state.db, from, None).await?,
        "slow_work": slow_work(&state.db, from, None).await?,
        "mods": mod_times(&state.db, from, None).await?,
    })))
}

async fn server(
    State(state): State<AppState>,
    _reader: Reader,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let db = &state.db;
    let mut rows = server_rows(db, OffsetDateTime::UNIX_EPOCH, Some(id)).await?;
    let mut out = rows.pop().ok_or_else(not_found)?;
    #[allow(clippy::type_complexity)]
    let seconds: Vec<(f32, f32, f32, f32, f32, i32, i32, i32, i32, f32)> = sqlx::query_as(
        "SELECT x.t, x.tick_p50, x.tick_p95, x.tick_max, x.busy, x.slow_ticks, x.players, \
             x.mobs, x.generation_queue, x.read_s \
         FROM server_telemetry_seconds x JOIN server_telemetry_sessions s ON s.id = x.session_id \
         WHERE x.session_id = $1 AND x.at >= s.started_at AND x.at <= s.last_at ORDER BY x.t",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    out["series"] = json!({
        "t": seconds.iter().map(|s| s.0).collect::<Vec<_>>(),
        "tick_p50": seconds.iter().map(|s| s.1).collect::<Vec<_>>(),
        "tick_p95": seconds.iter().map(|s| s.2).collect::<Vec<_>>(),
        "tick_max": seconds.iter().map(|s| s.3).collect::<Vec<_>>(),
        "busy": seconds.iter().map(|s| s.4).collect::<Vec<_>>(),
        "slow_ticks": seconds.iter().map(|s| s.5).collect::<Vec<_>>(),
        "players": seconds.iter().map(|s| s.6).collect::<Vec<_>>(),
        "mobs": seconds.iter().map(|s| s.7).collect::<Vec<_>>(),
        "generation_queue": seconds.iter().map(|s| s.8).collect::<Vec<_>>(),
        "read_s": seconds.iter().map(|s| s.9).collect::<Vec<_>>(),
    });
    let slow: Vec<Value> = sqlx::query_scalar(
        "SELECT st FROM server_telemetry_minutes m, jsonb_array_elements(m.slow_ticks) st \
         WHERE m.session_id = $1 ORDER BY (st->>'ms')::float8 DESC LIMIT 100",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    out["slow_ticks_list"] = json!(slow);
    out["slow_work"] = json!(slow_work(db, OffsetDateTime::UNIX_EPOCH, Some(id)).await?);
    out["mods"] = json!(mod_times(db, OffsetDateTime::UNIX_EPOCH, Some(id)).await?);
    let work: Vec<(String, f64, i64, f64)> = sqlx::query_as(
        "SELECT x.item->>'name', sum((x.item->>'total_ms')::float8), \
             sum((x.item->>'runs')::bigint)::bigint, max((x.item->>'max_ms')::float8) \
         FROM server_telemetry_minutes m, jsonb_array_elements(m.work) AS x(item) \
         WHERE m.session_id = $1 GROUP BY 1 ORDER BY 2 DESC LIMIT 30",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    out["work"] = json!(work
        .into_iter()
        .map(|(name, total, runs, max)| json!({"name": name, "total_ms": total, "runs": runs, "max_ms": max}))
        .collect::<Vec<_>>());
    Ok(Json(out))
}

/// A snapshot's report: its gzip as stored when the client takes gzip, else decompressed.
async fn snapshot(
    State(state): State<AppState>,
    _reader: Reader,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let path: String = sqlx::query_scalar("SELECT path FROM telemetry_snapshots WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(not_found)?;
    let dir = state.telemetry.dir.clone().ok_or_else(not_found)?;
    if path.contains(['/', '\\']) || path.starts_with('.') {
        return Err(not_found());
    }
    let bytes = tokio::fs::read(dir.join(&path))
        .await
        .map_err(|_| not_found())?;
    let gzip = headers
        .get(ACCEPT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|v| v.trim().starts_with("gzip")));
    let json = HeaderValue::from_static("application/json");
    if gzip {
        return Ok((
            [
                (CONTENT_TYPE, json),
                (CONTENT_ENCODING, HeaderValue::from_static("gzip")),
            ],
            bytes,
        )
            .into_response());
    }
    let plain = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .take(super::SNAPSHOT_JSON_LIMIT)
            .read_to_end(&mut out)
            .map(|_| out)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| AppError::new(ErrorCode::Internal, "This snapshot could not be read."))?;
    Ok(([(CONTENT_TYPE, json)], Body::from(plain)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportQuery {
    day: Option<String>,
}

/// The rows of a day, each a JSON object with its `type`, as `export` writes them.
const EXPORT: [&str; 7] = [
    "SELECT (jsonb_build_object('type', 'session') || (to_jsonb(s) - 'account_id'))::text \
     FROM telemetry_sessions s WHERE s.started_at < $2 AND s.last_at >= $1 ORDER BY s.started_at",
    "SELECT (jsonb_build_object('type', 'second') || to_jsonb(x))::text \
     FROM telemetry_seconds x WHERE x.at >= $1 AND x.at < $2 ORDER BY x.session_id, x.at",
    "SELECT (jsonb_build_object('type', 'minute') || to_jsonb(x))::text \
     FROM telemetry_minutes x WHERE x.at >= $1 AND x.at < $2 ORDER BY x.session_id, x.at",
    "SELECT (jsonb_build_object('type', 'event') || to_jsonb(x))::text \
     FROM telemetry_events x WHERE x.at >= $1 AND x.at < $2 ORDER BY x.session_id, x.at",
    "SELECT (jsonb_build_object('type', 'server_session') || to_jsonb(s))::text \
     FROM server_telemetry_sessions s WHERE s.started_at < $2 AND s.last_at >= $1 \
     ORDER BY s.started_at",
    "SELECT (jsonb_build_object('type', 'server_second') || to_jsonb(x))::text \
     FROM server_telemetry_seconds x WHERE x.at >= $1 AND x.at < $2 ORDER BY x.session_id, x.at",
    "SELECT (jsonb_build_object('type', 'server_minute') || to_jsonb(x))::text \
     FROM server_telemetry_minutes x WHERE x.at >= $1 AND x.at < $2 ORDER BY x.session_id, x.at",
];

/// A day written `YYYY-MM-DD`.
pub fn parse_day(text: &str) -> Option<Date> {
    let mut parts = text.splitn(3, '-');
    let year = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    Date::from_calendar_date(year, time::Month::try_from(month).ok()?, day).ok()
}

/// `GET /v1/admin/telemetry/export?day=YYYY-MM-DD` (yesterday by default, UTC): the day's
/// sessions, seconds, minutes and events, of the games and of the servers, as JSON lines
/// (`type` says which), streamed. The sessions leave out the account.
async fn export(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<ExportQuery>,
) -> Result<Response, AppError> {
    let day = match query.day.as_deref() {
        None | Some("") => OffsetDateTime::now_utc()
            .date()
            .previous_day()
            .unwrap_or(Date::MIN),
        Some(text) => parse_day(text).ok_or_else(|| {
            AppError::new(ErrorCode::InvalidRequest, "day is a date: YYYY-MM-DD.")
        })?,
    };
    // nothing older is kept, nor newer taken
    let today = OffsetDateTime::now_utc().date();
    let kept = today - time::Duration::days(super::MINUTES_DAYS)
        ..=today + time::Duration::days(super::DAYS_AHEAD);
    let next = day
        .next_day()
        .filter(|_| kept.contains(&day))
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::InvalidRequest,
                format!("day is within the last {} days.", super::MINUTES_DAYS),
            )
        })?;
    let (from, to) = (super::midnight(day), super::midnight(next));
    let (sender, receiver) =
        tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(64);
    let db = state.db.clone();
    tokio::spawn(async move {
        use futures_util::StreamExt;
        for query in EXPORT {
            let mut rows = sqlx::query_scalar::<_, String>(query)
                .bind(from)
                .bind(to)
                .fetch(&db);
            while let Some(row) = rows.next().await {
                let line = row
                    .map(|line| axum::body::Bytes::from(line + "\n"))
                    .map_err(std::io::Error::other);
                let failed = line.is_err();
                if sender.send(line).await.is_err() || failed {
                    return;
                }
            }
        }
    });
    let lines = futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|line| (line, receiver))
    });
    Ok((
        [(CONTENT_TYPE, "application/x-ndjson")],
        Body::from_stream(lines),
    )
        .into_response())
}
