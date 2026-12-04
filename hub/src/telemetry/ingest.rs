//! The routes the games and servers send to: installations, batches, snapshots, erasure and the
//! servers' batches.

use std::{
    io::Read,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{
        header::{CONTENT_ENCODING, CONTENT_LENGTH},
        HeaderMap, StatusCode,
    },
    routing::{delete, post},
    Json, Router,
};
use rustcraft_protocol::{
    api::ErrorCode,
    telemetry::{
        gunzip_limited, ClientBatch, Culprit, EventKind, Gunzip, Registered, ServerBatch,
        TELEMETRY_SCHEMA,
    },
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{
    auth::{new_key, Installation, MaybeAccount, ServerRealm},
    remove_files, window, BATCH_LIMIT, MAX_EVENTS, MAX_MINUTES, MAX_SECONDS, MINUTES_DAYS,
    SNAPSHOTS_PER_DAY, SNAPSHOT_BUDGET, SNAPSHOT_JSON_LIMIT, SNAPSHOT_LIMIT,
};
use crate::{error::AppError, ratelimit::ClientIp, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/telemetry/installations", post(register))
        .route("/v1/telemetry/installations/{id}", delete(erase))
        .route("/v1/telemetry/batches", post(batch))
        .route("/v1/telemetry/snapshots", post(snapshot))
        .route("/v1/telemetry/server-batches", post(server_batch))
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidRequest, message)
}

/// How far back a game's session may have begun: a stay in a world is shorter.
const GAME_SESSION_DAYS: i64 = 31;
/// How far back a server's session may have begun: a server runs for longer.
const SERVER_SESSION_DAYS: i64 = MINUTES_DAYS;
/// The least time between two snapshots of an installation.
const SNAPSHOT_GAP: f64 = 60.;
/// How long a snapshot waits for its turn to be read, and how long it may take to come.
const SNAPSHOT_TURN: Duration = Duration::from_secs(10);
const SNAPSHOT_READ: Duration = Duration::from_secs(60);

/// The body, refused with 413 past `limit` bytes as sent.
async fn read_body(headers: &HeaderMap, body: Body, limit: usize) -> Result<Vec<u8>, AppError> {
    let too_large = || AppError::too_large(format!("The body is larger than {limit} bytes."));
    let announced = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());
    if announced.is_some_and(|length| length > limit) {
        return Err(too_large());
    }
    // the only error of a body read from memory or a socket that matters here is its length
    let bytes = axum::body::to_bytes(body, limit)
        .await
        .map_err(|_| too_large())?;
    Ok(bytes.to_vec())
}

fn gzipped(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("gzip"))
}

/// The path of the first number of `value` the hub cannot store, from its end: past what 32
/// bits hold (64 for `started_at_ms` and `visible_triangles`), or infinite once read as an
/// `f32`.
fn out_of_range(value: &Value, wide: bool) -> Option<String> {
    match value {
        Value::Number(number) => {
            let fits = match number.as_i64() {
                Some(n) => wide || i32::try_from(n).is_ok(),
                None => number
                    .as_f64()
                    .is_some_and(|x| x.abs() <= f64::from(i32::MAX)),
            };
            (!fits).then(String::new)
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, item)| out_of_range(item, wide).map(|rest| format!("[{i}]{rest}"))),
        Value::Object(fields) => fields.iter().find_map(|(name, item)| {
            let wide = matches!(name.as_str(), "started_at_ms" | "visible_triangles");
            out_of_range(item, wide).map(|rest| format!(".{name}{rest}"))
        }),
        _ => None,
    }
}

/// A batch's JSON, decompressed when it says it is gzip, of the schema this hub reads, and its
/// length decompressed.
async fn read_batch<T: DeserializeOwned>(
    headers: &HeaderMap,
    body: Body,
) -> Result<(T, usize), AppError> {
    // gzip grows what does not compress by a few bytes per 16 KiB block
    let bytes = read_body(headers, body, BATCH_LIMIT + BATCH_LIMIT / 64).await?;
    let json = if gzipped(headers) {
        gunzip_limited(&bytes, BATCH_LIMIT).map_err(|error| match error {
            Gunzip::TooLarge => AppError::too_large(format!(
                "A batch is {BATCH_LIMIT} bytes at most once decompressed."
            )),
            Gunzip::Invalid => invalid("The batch is not valid gzip."),
        })?
    } else if bytes.len() > BATCH_LIMIT {
        return Err(AppError::too_large(format!(
            "A batch is {BATCH_LIMIT} bytes at most."
        )));
    } else {
        bytes
    };
    let value: Value = serde_json::from_slice(&json)
        .map_err(|error| invalid(format!("The batch is not JSON: {error}")))?;
    match value.get("schema").and_then(Value::as_u64) {
        Some(schema) if schema == u64::from(TELEMETRY_SCHEMA) => {}
        Some(schema) => {
            return Err(invalid(format!(
                "This hub reads the telemetry schema {TELEMETRY_SCHEMA}, not {schema}."
            )))
        }
        None => return Err(invalid("The batch has no schema.")),
    }
    if let Some(path) = out_of_range(&value, false) {
        return Err(invalid(format!(
            "{} is out of range.",
            path.trim_start_matches('.')
        )));
    }
    let batch = serde_json::from_value(value)
        .map_err(|error| invalid(format!("The batch is invalid: {error}")))?;
    Ok((batch, json.len()))
}

/// Refuses a batch of more than [`MAX_SECONDS`] seconds, [`MAX_MINUTES`] minutes or
/// [`MAX_EVENTS`] events.
fn check_caps(seconds: usize, minutes: usize, events: usize) -> Result<(), AppError> {
    if seconds > MAX_SECONDS || minutes > MAX_MINUTES || events > MAX_EVENTS {
        return Err(invalid(format!(
            "A batch holds {MAX_SECONDS} seconds, {MAX_MINUTES} minutes and {MAX_EVENTS} events \
             at most."
        )));
    }
    Ok(())
}

/// When a session sent at `now` began: within the last `days` days or the next one, or refused
/// as from a clock far off.
fn started_at(ms: i64, now: OffsetDateTime, days: i64) -> Result<OffsetDateTime, AppError> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .ok()
        .filter(|started| {
            *started >= now - time::Duration::days(days) && *started <= now + time::Duration::DAY
        })
        .ok_or_else(|| invalid(format!("started_at_ms is not within the last {days} days.")))
}

/// The instant `t` seconds after `started`, `t` taken within [0, 1e7] (115 days).
fn after(started: OffsetDateTime, t: f32) -> OffsetDateTime {
    let t = if t.is_finite() { t.clamp(0., 1e7) } else { 0. };
    started
        .checked_add(time::Duration::seconds_f32(t))
        .unwrap_or(started)
}

/// The days of the instants within the [`window`] of `now`.
fn days_of(times: impl Iterator<Item = OffsetDateTime>, now: OffsetDateTime) -> Vec<Date> {
    let (from, to) = window(now);
    let mut days: Vec<Date> = times
        .filter(|at| *at >= from && *at < to)
        .map(|at| at.date())
        .collect();
    days.sort();
    days.dedup();
    days
}

async fn register(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
) -> Result<(StatusCode, Json<Registered>), AppError> {
    state.telemetry.limits.register(ip, Instant::now())?;
    let id = Uuid::new_v4();
    let (key, hash) = new_key();
    sqlx::query("INSERT INTO telemetry_installations (id, key_hash) VALUES ($1, $2)")
        .bind(id)
        .bind(&hash[..])
        .execute(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(Registered { id, key })))
}

/// Erases everything the installation sent, and the installation.
async fn erase(
    State(state): State<AppState>,
    installation: Installation,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if installation.id != id {
        return Err(AppError::new(
            ErrorCode::Unauthorized,
            "This is not this installation's key.",
        ));
    }
    let mut tx = state.db.begin().await?;
    let files: Vec<String> = sqlx::query_scalar(
        "SELECT p.path FROM telemetry_snapshots p \
         JOIN telemetry_sessions s ON s.id = p.session_id WHERE s.installation_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM telemetry_installations WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    remove_files(state.telemetry.dir.as_deref(), files).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes the session of the installation when it is new, and refuses another's.
async fn own_session(
    conn: &mut PgConnection,
    session: Uuid,
    installation: Uuid,
    started: OffsetDateTime,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO telemetry_sessions (id, installation_id, started_at, last_at) \
         VALUES ($1, $2, $3, $3) ON CONFLICT (id) DO NOTHING",
    )
    .bind(session)
    .bind(installation)
    .bind(started)
    .execute(&mut *conn)
    .await?;
    let owner: Uuid = sqlx::query_scalar(
        "SELECT installation_id FROM telemetry_sessions WHERE id = $1 FOR UPDATE",
    )
    .bind(session)
    .fetch_one(&mut *conn)
    .await?;
    if owner != installation {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "This session belongs to another installation.",
        ));
    }
    Ok(())
}

/// `render`, `unknown`, `zone:<name>` or `system:<name>`.
fn culprit_text(culprit: &Culprit) -> String {
    match culprit {
        Culprit::Render => "render".into(),
        Culprit::Unknown => "unknown".into(),
        Culprit::Zone(name) => format!("zone:{name}"),
        Culprit::System(name) => format!("system:{name}"),
    }
}

async fn batch(
    State(state): State<AppState>,
    installation: Installation,
    MaybeAccount(account): MaybeAccount,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Value>, AppError> {
    let limits = &state.telemetry.limits;
    let now = OffsetDateTime::now_utc();
    limits.batch(installation.id, Instant::now())?;
    limits.daily(installation.id, now)?;
    let (batch, bytes): (ClientBatch, _) = read_batch(&headers, body).await?;
    check_caps(batch.seconds.len(), batch.minutes.len(), batch.events.len())?;
    let stored = store_batch(&state, installation.id, account, &batch).await?;
    if stored {
        limits.spend(installation.id, now, bytes as u64);
    }
    Ok(Json(json!({ "stored": stored })))
}

/// The slot whose game port is `port`: slot `n` is at `base + 2n` (`realms::Hosting`).
fn realm_slot(port: u16, base: u16, slots: u16) -> Option<i16> {
    let offset = port.checked_sub(base)?;
    let slot = offset / 2;
    (offset % 2 == 0 && slot < slots).then_some(slot as i16)
}

/// Stores a game's batch; false when it was stored before.
pub async fn store_batch(
    state: &AppState,
    installation: Uuid,
    account: Option<Uuid>,
    batch: &ClientBatch,
) -> Result<bool, AppError> {
    let now = OffsetDateTime::now_utc();
    let started = started_at(batch.started_at_ms, now, GAME_SESSION_DAYS)?;
    let (from, to) = window(now);
    let days = days_of(batch.seconds.iter().map(|s| after(started, s.t)), now);
    state
        .telemetry
        .ensure_partitions(&state.db, "telemetry_seconds", days)
        .await?;

    let mut tx = state.db.begin().await?;
    own_session(&mut tx, batch.session, installation, started).await?;
    let new = sqlx::query(
        "INSERT INTO telemetry_batches (session_id, seq) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(batch.session)
    .bind(batch.seq as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if new == 0 {
        return Ok(false);
    }
    if let Some(header) = &batch.header {
        let kind = serde_json::to_value(header.kind)
            .ok()
            .and_then(|kind| kind.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unknown".into());
        let machine = &header.machine;
        // the realm is the game's word for it, not checked: a session can name any realm
        sqlx::query(
            "UPDATE telemetry_sessions SET kind = $2, realm_id = $3, game = $4, \
                 build_version = $5, build_commit = $6, build_dirty = $7, build_profile = $8, \
                 os = $9, cpu = $10, cores = $11, ram_mib = $12, gpu = $13, driver = $14, \
                 backend = $15, display = $16, settings = $17, started_at = $18 \
             WHERE id = $1",
        )
        .bind(batch.session)
        .bind(kind)
        .bind(header.realm)
        .bind(&header.game)
        .bind(&header.build.version)
        .bind(&header.build.commit)
        .bind(header.build.dirty)
        .bind(&header.build.profile)
        .bind(&machine.os)
        .bind(&machine.cpu)
        .bind(machine.cores as i32)
        .bind(machine.ram_mib as i32)
        .bind(&machine.gpu)
        .bind(&machine.driver)
        .bind(&machine.backend)
        .bind(serde_json::to_value(&machine.display).unwrap_or(Value::Null))
        .bind(serde_json::to_value(&header.settings).unwrap_or_else(|_| json!({})))
        .bind(started)
        .execute(&mut *tx)
        .await?;
    }
    if let Some(slot) = batch
        .header
        .as_ref()
        .filter(|header| header.realm.is_none())
        .and_then(|header| header.port)
        .and_then(|port| realm_slot(port, state.realms.base_port, state.realms.slots))
    {
        // a server of the official network: the game knows its port, the hub its slot
        sqlx::query(
            "UPDATE telemetry_sessions s SET realm_id = r.id, game = COALESCE(s.game, r.game) \
             FROM realms r \
             WHERE s.id = $1 AND r.slot = $2 AND r.state IN ('starting', 'running')",
        )
        .bind(batch.session)
        .bind(slot)
        .execute(&mut *tx)
        .await?;
    }
    if let Some(account) = account {
        sqlx::query("UPDATE telemetry_sessions SET account_id = $2 WHERE id = $1")
            .bind(batch.session)
            .bind(account)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE telemetry_installations SET account_id = $2 WHERE id = $1")
            .bind(installation)
            .bind(account)
            .execute(&mut *tx)
            .await?;
    }
    let seconds = sqlx::query(
        "INSERT INTO telemetry_seconds (session_id, at, t, frames, frame_p50, frame_p95, \
             frame_p99, frame_max, main_p50, main_p95, phases, outside, render, gpu, hitches, \
             chunks, backlog, entities, visible_meshes, visible_triangles, rss_mib, cpu_busy, \
             cpu_game, render_distance, state, ui, position, speed, flying, rtt_ms, loss, \
             server) \
         SELECT $1, r.at, r.t, r.frames, r.frame_p50, r.frame_p95, r.frame_p99, r.frame_max, \
             r.main_p50, r.main_p95, r.phases, r.outside, r.render, r.gpu, r.hitches, r.chunks, \
             r.backlog, r.entities, r.visible_meshes, r.visible_triangles, r.rss_mib, \
             r.cpu_busy, r.cpu_game, r.render_distance, r.state, r.ui, r.position, r.speed, \
             r.flying, r.rtt_ms, r.loss, r.server \
         FROM (SELECT $2 + make_interval(secs => x.t) AS at, x.* \
             FROM jsonb_to_recordset($3) AS x (t real, frames integer, frame_p50 real, \
                 frame_p95 real, frame_p99 real, frame_max real, main_p50 real, main_p95 real, \
                 phases real[], outside real[], render real, gpu real, hitches integer, \
                 chunks integer, backlog integer, entities integer, visible_meshes integer, \
                 visible_triangles bigint, rss_mib real, cpu_busy real, cpu_game real, \
                 render_distance integer, state text, ui text, position real[], speed real, \
                 flying boolean, rtt_ms real, loss real, server jsonb)) r \
         WHERE r.at >= $4 AND r.at < $5",
    )
    .bind(batch.session)
    .bind(started)
    .bind(serde_json::to_value(&batch.seconds).unwrap_or_else(|_| json!([])))
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    sqlx::query(
        "INSERT INTO telemetry_minutes (session_id, at, systems, zones, passes, messages) \
         SELECT $1, r.at, r.systems, r.zones, r.passes, r.messages \
         FROM (SELECT $2 + make_interval(secs => x.t) AS at, x.* \
             FROM jsonb_to_recordset($3) AS x (t real, systems jsonb, zones jsonb, \
                 passes jsonb, messages jsonb)) r \
         WHERE r.at >= $4 AND r.at < $5",
    )
    .bind(batch.session)
    .bind(started)
    .bind(serde_json::to_value(&batch.minutes).unwrap_or_else(|_| json!([])))
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    let mut hitches = 0;
    let mut marks = 0;
    let events: Vec<Value> = batch
        .events
        .iter()
        .map(|event| {
            let detail = serde_json::to_value(event).unwrap_or(Value::Null);
            let (ms, culprit) = match &event.kind {
                EventKind::Hitch {
                    frame_ms, culprit, ..
                } => {
                    hitches += 1;
                    (Some(*frame_ms), Some(culprit_text(culprit)))
                }
                EventKind::Mark => {
                    marks += 1;
                    (None, None)
                }
                _ => (None, None),
            };
            json!({
                "t": event.t,
                "kind": detail["kind"],
                "ms": ms,
                "culprit": culprit,
                "detail": detail,
            })
        })
        .collect();
    sqlx::query(
        "INSERT INTO telemetry_events (session_id, at, kind, ms, culprit, detail) \
         SELECT $1, r.at, r.kind, r.ms, r.culprit, r.detail \
         FROM (SELECT $2 + make_interval(secs => x.t) AS at, x.* \
             FROM jsonb_to_recordset($3) AS x (t real, kind text, ms real, culprit text, \
                 detail jsonb)) r \
         WHERE r.at >= $4 AND r.at < $5",
    )
    .bind(batch.session)
    .bind(started)
    .bind(Value::Array(events))
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    let last = batch
        .seconds
        .iter()
        .map(|s| s.t)
        .chain(batch.events.iter().map(|e| e.t))
        .fold(0f32, f32::max);
    sqlx::query(
        "UPDATE telemetry_sessions SET seconds = seconds + $2, hitches = hitches + $3, \
             marks = marks + $4, last_at = GREATEST(last_at, $5), ended = ended OR $6 \
         WHERE id = $1",
    )
    .bind(batch.session)
    .bind(seconds as i32)
    .bind(hitches)
    .bind(marks)
    .bind(after(started, last).min(to))
    .bind(batch.ended)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

#[derive(Deserialize)]
struct SnapshotQuery {
    session: Uuid,
    t: f32,
    reason: String,
}

/// Whether `bytes` is gzip that decompresses to at most `limit` bytes; [`Gunzip`] otherwise.
fn check_gzip(bytes: &[u8], limit: u64) -> Result<(), Gunzip> {
    let mut decoder = flate2::read::GzDecoder::new(bytes).take(limit + 1);
    let read = std::io::copy(&mut decoder, &mut std::io::sink()).map_err(|_| Gunzip::Invalid)?;
    if read > limit {
        return Err(Gunzip::TooLarge);
    }
    Ok(())
}

async fn snapshot(
    State(state): State<AppState>,
    installation: Installation,
    query: Result<Query<SnapshotQuery>, axum::extract::rejection::QueryRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let Query(query) = query.map_err(|rejection| invalid(rejection.body_text()))?;
    let Some(dir) = state.telemetry.dir.clone() else {
        return Err(AppError::new(
            ErrorCode::Full,
            "This hub keeps no snapshots.",
        ));
    };
    let reason: String = query.reason.chars().take(64).collect();
    if reason.is_empty() || reason.chars().any(char::is_control) {
        return Err(invalid("A snapshot needs a reason."));
    }
    // held until the snapshot is stored or refused: the caps below are checked once at a time
    let Some(_slot) = state.telemetry.snapshots.enter(installation.id) else {
        return Err(AppError::new(
            ErrorCode::RateLimited,
            "This installation is already sending a snapshot.",
        )
        .retry_after(SNAPSHOT_GAP as u64));
    };
    let (sent, since): (i64, Option<f64>) = sqlx::query_as(
        "SELECT count(*), extract(epoch FROM now() - max(p.received_at))::float8 \
         FROM telemetry_snapshots p JOIN telemetry_sessions s ON s.id = p.session_id \
         WHERE s.installation_id = $1 AND p.received_at > now() - interval '1 day'",
    )
    .bind(installation.id)
    .fetch_one(&state.db)
    .await?;
    if sent >= SNAPSHOTS_PER_DAY {
        return Err(AppError::new(
            ErrorCode::RateLimited,
            format!("An installation sends {SNAPSHOTS_PER_DAY} snapshots a day at most."),
        )
        .retry_after(60 * 60));
    }
    if let Some(since) = since.filter(|since| *since < SNAPSHOT_GAP) {
        return Err(AppError::new(
            ErrorCode::RateLimited,
            format!("An installation sends a snapshot every {SNAPSHOT_GAP} seconds at most."),
        )
        .retry_after((SNAPSHOT_GAP - since).ceil().max(1.) as u64));
    }
    within_budget(&state.db, 1).await?;
    let busy =
        || AppError::new(ErrorCode::Full, "The hub is taking other snapshots.").retry_after(60);
    let _turn = tokio::time::timeout(SNAPSHOT_TURN, state.telemetry.snapshots.checks.acquire())
        .await
        .map_err(|_| busy())?
        .map_err(|_| busy())?;
    let bytes = tokio::time::timeout(SNAPSHOT_READ, read_body(&headers, body, SNAPSHOT_LIMIT))
        .await
        .map_err(|_| AppError {
            status: Some(StatusCode::REQUEST_TIMEOUT),
            ..invalid("The snapshot took too long to come.")
        })??;
    let (bytes, checked) = tokio::task::spawn_blocking(move || {
        let checked = check_gzip(&bytes, SNAPSHOT_JSON_LIMIT);
        (bytes, checked)
    })
    .await
    .map_err(|_| {
        AppError::new(
            ErrorCode::Internal,
            "Something went wrong on Rustcraft's side.",
        )
    })?;
    match checked {
        Ok(()) => {}
        Err(Gunzip::Invalid) => return Err(invalid("A snapshot is a gzip JSON report.")),
        Err(Gunzip::TooLarge) => {
            return Err(AppError::too_large(
                "This snapshot is too large once decompressed.",
            ))
        }
    }

    let id = Uuid::new_v4();
    let file = format!("{id}.json.gz");
    let length = bytes.len() as i64;
    within_budget(&state.db, length).await?;
    {
        let dir = dir.clone();
        let file = file.clone();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            let part = dir.join(format!(".{file}.part"));
            std::fs::write(&part, &bytes)?;
            std::fs::rename(&part, dir.join(&file))
        })
        .await
        .map_err(|_| {
            AppError::new(
                ErrorCode::Internal,
                "Something went wrong on Rustcraft's side.",
            )
        })?
        .map_err(|error| {
            tracing::error!(%error, "could not write a snapshot");
            AppError::new(
                ErrorCode::Internal,
                "Something went wrong on Rustcraft's side.",
            )
        })?;
    }
    let stored: Result<(), AppError> = async {
        let mut tx = state.db.begin().await?;
        own_session(
            &mut tx,
            query.session,
            installation.id,
            OffsetDateTime::now_utc(),
        )
        .await?;
        sqlx::query(
            "INSERT INTO telemetry_snapshots (id, session_id, at, reason, bytes, path) \
             SELECT $1, $2, s.started_at + make_interval(secs => $3), $4, $5, $6 \
             FROM telemetry_sessions s WHERE s.id = $2",
        )
        .bind(id)
        .bind(query.session)
        .bind(f64::from(if query.t.is_finite() {
            query.t.clamp(0., 1e7)
        } else {
            0.
        }))
        .bind(&reason)
        .bind(length)
        .bind(&file)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
    .await;
    if let Err(error) = stored {
        remove_files(Some(&dir), vec![file]).await;
        return Err(error);
    }
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// Refuses a snapshot of `length` bytes that would take the snapshots kept past
/// [`SNAPSHOT_BUDGET`].
async fn within_budget(db: &PgPool, length: i64) -> Result<(), AppError> {
    let kept: i64 =
        sqlx::query_scalar("SELECT coalesce(sum(bytes), 0)::bigint FROM telemetry_snapshots")
            .fetch_one(db)
            .await?;
    if kept.saturating_add(length) > SNAPSHOT_BUDGET {
        return Err(
            AppError::new(ErrorCode::Full, "The hub keeps no more snapshots for now.")
                .retry_after(60 * 60),
        );
    }
    Ok(())
}

async fn server_batch(
    State(state): State<AppState>,
    realm: ServerRealm,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Value>, AppError> {
    state.telemetry.limits.batch(realm.id, Instant::now())?;
    let (batch, _): (ServerBatch, _) = read_batch(&headers, body).await?;
    check_caps(batch.seconds.len(), batch.minutes.len(), 0)?;
    let stored = store_server_batch(&state, &realm, &batch).await?;
    Ok(Json(json!({ "stored": stored })))
}

/// Stores a server's batch; false when it was stored before.
pub async fn store_server_batch(
    state: &AppState,
    realm: &ServerRealm,
    batch: &ServerBatch,
) -> Result<bool, AppError> {
    let now = OffsetDateTime::now_utc();
    let started = started_at(batch.started_at_ms, now, SERVER_SESSION_DAYS)?;
    let (from, to) = window(now);
    let days = days_of(batch.seconds.iter().map(|s| after(started, s.t)), now);
    state
        .telemetry
        .ensure_partitions(&state.db, "server_telemetry_seconds", days)
        .await?;

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO server_telemetry_sessions (id, realm_id, game, started_at, last_at) \
         VALUES ($1, $2, $3, $4, $4) ON CONFLICT (id) DO NOTHING",
    )
    .bind(batch.session)
    .bind(realm.id)
    .bind(&realm.game)
    .bind(started)
    .execute(&mut *tx)
    .await?;
    let owner: Uuid = sqlx::query_scalar(
        "SELECT realm_id FROM server_telemetry_sessions WHERE id = $1 FOR UPDATE",
    )
    .bind(batch.session)
    .fetch_one(&mut *tx)
    .await?;
    if owner != realm.id {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "This session belongs to another realm.",
        ));
    }
    let new = sqlx::query(
        "INSERT INTO server_telemetry_batches (session_id, seq) VALUES ($1, $2) \
         ON CONFLICT DO NOTHING",
    )
    .bind(batch.session)
    .bind(batch.seq as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if new == 0 {
        return Ok(false);
    }
    if let Some(header) = &batch.header {
        sqlx::query(
            "UPDATE server_telemetry_sessions SET game = COALESCE($2, game), \
                 build_version = $3, build_commit = $4, build_dirty = $5, build_profile = $6, \
                 os = $7, cpu = $8, cores = $9, ram_mib = $10, started_at = $11 \
             WHERE id = $1",
        )
        .bind(batch.session)
        .bind(&header.game)
        .bind(&header.build.version)
        .bind(&header.build.commit)
        .bind(header.build.dirty)
        .bind(&header.build.profile)
        .bind(&header.os)
        .bind(&header.cpu)
        .bind(header.cores as i32)
        .bind(header.ram_mib as i32)
        .bind(started)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO server_telemetry_seconds (session_id, at, t, ticks, tick_p50, tick_p95, \
             tick_max, busy, slow_ticks, players, mobs, chunks_loaded, generation_queue, \
             generated_s, read_s, sent_kib_s) \
         SELECT $1, r.at, r.t, r.ticks, r.tick_p50, r.tick_p95, r.tick_max, r.busy, \
             r.slow_ticks, r.players, r.mobs, r.chunks_loaded, r.generation_queue, \
             r.generated_s, r.read_s, r.sent_kib_s \
         FROM (SELECT $2 + make_interval(secs => x.t) AS at, x.* \
             FROM jsonb_to_recordset($3) AS x (t real, ticks integer, tick_p50 real, \
                 tick_p95 real, tick_max real, busy real, slow_ticks integer, players integer, \
                 mobs integer, chunks_loaded integer, generation_queue integer, \
                 generated_s real, read_s real, sent_kib_s real)) r \
         WHERE r.at >= $4 AND r.at < $5",
    )
    .bind(batch.session)
    .bind(started)
    .bind(serde_json::to_value(&batch.seconds).unwrap_or_else(|_| json!([])))
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO server_telemetry_minutes (session_id, at, work, mods, slow_ticks) \
         SELECT $1, r.at, r.work, r.mods, r.slow_ticks \
         FROM (SELECT $2 + make_interval(secs => x.t) AS at, x.* \
             FROM jsonb_to_recordset($3) AS x (t real, work jsonb, mods jsonb, \
                 slow_ticks jsonb)) r \
         WHERE r.at >= $4 AND r.at < $5",
    )
    .bind(batch.session)
    .bind(started)
    .bind(serde_json::to_value(&batch.minutes).unwrap_or_else(|_| json!([])))
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    let last = batch.seconds.iter().map(|s| s.t).fold(0f32, f32::max);
    sqlx::query(
        "UPDATE server_telemetry_sessions SET last_at = GREATEST(last_at, $2), \
             ended = ended OR $3 WHERE id = $1",
    )
    .bind(batch.session)
    .bind(after(started, last).min(to))
    .bind(batch.ended)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::realm_slot;

    #[test]
    fn a_game_port_names_its_slot() {
        assert_eq!(realm_slot(25000, 25000, 20), Some(0));
        assert_eq!(realm_slot(25006, 25000, 20), Some(3));
        // the query port, a port below the range, and one past the last slot
        assert_eq!(realm_slot(25007, 25000, 20), None);
        assert_eq!(realm_slot(24998, 25000, 20), None);
        assert_eq!(realm_slot(25040, 25000, 20), None);
    }
}
