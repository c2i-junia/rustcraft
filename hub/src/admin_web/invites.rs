//! The Friend invites page, an admin's only (a moderator gets 403): `GET /v1/admin/invites`
//! reads the relay's sessions with their host and friends (never a code), its tiles, the last 7
//! days without names, its limits and its refusals; `PUT /v1/admin/invites/limits` changes the
//! limits while it runs (audited `relay_limits_set`, or `relay_paused` / `relay_resumed` when
//! only the pause changes); `POST /v1/admin/invites/{host}/end` ends an invite as its host
//! would (audited `invite_ended`).

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    routing::{get, post, put},
    Json, Router,
};
use rustcraft_protocol::api::ErrorCode;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{actor, invalid};
use crate::{
    error::AppError,
    hosting::{
        history::{self, InviteSummary},
        limits::{self, LimitsView},
        Limits, Refusals,
    },
    live::Topic,
    routes::ApiJson,
    sessions::AdminSession,
    AppState,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/invites", get(invites))
        .route("/invites/limits", put(set_limits))
        .route("/invites/{host}/end", post(end))
}

/// A friend of an invite.
#[derive(Debug, Serialize)]
struct Friend {
    account_id: Uuid,
    username: String,
    /// When its token was handed out (Unix seconds).
    invited_at: i64,
    /// When it sent its first packet; none while it has not come.
    arrived_at: Option<i64>,
}

/// An invite open: identified by its host and when it opened, never by its code.
#[derive(Debug, Serialize)]
struct Invite {
    host_id: Uuid,
    host: String,
    opened_at: i64,
    /// The host's last `Hello`; none before its first.
    heard_at: Option<i64>,
    /// Bytes per second, both ways, over the last 10 s.
    rate: f64,
    /// Forwarded since it opened, both ways.
    bytes: u64,
    /// Packets dropped over its rate.
    throttled: u64,
    /// Those arrived first, by arrival.
    friends: Vec<Friend>,
}

#[derive(Debug, Serialize)]
struct PeakRate {
    /// Bytes per second, over the minute.
    rate: f64,
    at: i64,
}

#[derive(Debug, Serialize)]
struct Tiles {
    open: u32,
    max_sessions: u32,
    /// Bytes per second, every invite together.
    rate_now: f64,
    /// Since midnight UTC, from the metrics of each minute (a minute late at most).
    relayed_today: i64,
    peak_today: Option<PeakRate>,
    /// The hosts and the friends that came, now.
    hosts: u32,
    friends: u32,
}

#[derive(Debug, Serialize)]
struct Refused {
    /// Since `since`: the hub's start.
    since: i64,
    #[serde(flatten)]
    counts: Refusals,
}

#[derive(Debug, Serialize)]
struct InvitesPage {
    /// Whether the hub runs a relay (`--relay-public`).
    enabled: bool,
    /// Its public address, `host:port`, as the game is given it.
    address: Option<String>,
    started_at: i64,
    tiles: Tiles,
    /// The oldest first.
    invites: Vec<Invite>,
    week: InviteSummary,
    limits: LimitsView,
    refused: Refused,
    /// Since the hub started.
    relayed_since_start: u64,
    opened_since_start: u64,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The bytes the relay forwarded since midnight UTC, and the minute it forwarded the most.
async fn today(db: &PgPool, now: OffsetDateTime) -> Result<(i64, Option<PeakRate>), sqlx::Error> {
    let midnight = now.date().midnight().assume_utc();
    let total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(relay_bytes), 0)::bigint FROM metrics_minute WHERE at >= $1",
    )
    .bind(midnight)
    .fetch_one(db)
    .await?;
    let peak: Option<(OffsetDateTime, i64)> = sqlx::query_as(
        "SELECT at, relay_bytes FROM metrics_minute WHERE at >= $1 AND relay_bytes > 0 \
         ORDER BY relay_bytes DESC, at DESC LIMIT 1",
    )
    .bind(midnight)
    .fetch_optional(db)
    .await?;
    Ok((
        total,
        peak.map(|(at, bytes)| PeakRate {
            rate: bytes as f64 / 60.0,
            at: at.unix_timestamp(),
        }),
    ))
}

async fn invites(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<InvitesPage>, AppError> {
    let now = OffsetDateTime::now_utc();
    let snapshot = state.relay.snapshot();
    let accounts: Vec<Uuid> = snapshot
        .sessions
        .iter()
        .flat_map(|s| std::iter::once(s.host).chain(s.guests.iter().map(|g| g.account)))
        .collect();
    let names: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, username::text FROM accounts WHERE id = ANY($1)",
    )
    .bind(&accounts)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .collect();
    let name = |id: &Uuid| names.get(id).cloned().unwrap_or_else(|| "unknown".into());
    let ago = |secs: u64| now.unix_timestamp() - i64::try_from(secs).unwrap_or(i64::MAX / 2);
    let invites: Vec<Invite> = snapshot
        .sessions
        .iter()
        .map(|session| Invite {
            host_id: session.host,
            host: name(&session.host),
            opened_at: ago(session.open_secs),
            heard_at: session.heard_secs.map(ago),
            rate: session.rate,
            bytes: session.to_host.bytes + session.to_guests.bytes,
            throttled: session.throttled,
            friends: session
                .guests
                .iter()
                .map(|guest| Friend {
                    account_id: guest.account,
                    username: name(&guest.account),
                    invited_at: ago(guest.joined_secs),
                    arrived_at: guest.arrived_secs.map(ago),
                })
                .collect(),
        })
        .collect();
    let friends = invites
        .iter()
        .flat_map(|invite| &invite.friends)
        .filter(|friend| friend.arrived_at.is_some())
        .count();
    let (relayed_today, peak_today) = today(&state.db, now).await?;
    Ok(Json(InvitesPage {
        enabled: snapshot.enabled,
        address: state.relay.public().map(str::to_owned),
        started_at: state.relay.started_at().unix_timestamp(),
        tiles: Tiles {
            open: count(invites.len()),
            max_sessions: count(snapshot.max_sessions),
            rate_now: invites.iter().map(|invite| invite.rate).sum(),
            relayed_today,
            peak_today,
            hosts: count(invites.len()),
            friends: count(friends),
        },
        week: history::summary(&state.db, 7, now).await?,
        limits: limits::view(&state.db, &state.relay).await?,
        refused: Refused {
            since: state.relay.started_at().unix_timestamp(),
            counts: snapshot.totals.refused,
        },
        relayed_since_start: snapshot.totals.relayed.bytes,
        opened_since_start: snapshot.totals.sessions_opened,
        invites,
    }))
}

/// `PUT /v1/admin/invites/limits`: the whole [`Limits`], within their bounds.
async fn set_limits(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(limits): ApiJson<Limits>,
) -> Result<Json<LimitsView>, AppError> {
    limits.check().map_err(invalid)?;
    let before = state.relay.with_sessions(|sessions| sessions.limits());
    let actor = actor(&session);
    let only_pause = Limits {
        paused: before.paused,
        ..limits
    } == before;
    let action = match (only_pause, before.paused, limits.paused) {
        (true, false, true) => "relay_paused",
        (true, true, false) => "relay_resumed",
        _ => "relay_limits_set",
    };
    let mut tx = state.db.begin().await?;
    limits::store(&mut tx, actor.name(), &limits).await?;
    actor
        .record(
            &mut tx,
            action,
            None,
            json!({"before": before, "after": limits}),
        )
        .await?;
    tx.commit().await?;
    limits::apply(&state.relay, limits);
    state.notify(Topic::Invites);
    Ok(Json(limits::view(&state.db, &state.relay).await?))
}

/// `POST /v1/admin/invites/{host}/end`: the invite of `host` ends, its friends are told, the
/// host plays on alone. 404 when it has none.
async fn end(
    State(state): State<AppState>,
    session: AdminSession,
    Path(host): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let none = || AppError::new(ErrorCode::NotFound, "This player is not inviting friends.");
    let host = Uuid::parse_str(&host).map_err(|_| none())?;
    let friends = state
        .relay
        .snapshot()
        .sessions
        .iter()
        .find(|s| s.host == host)
        .map(|s| s.guests.iter().filter(|g| g.arrived_secs.is_some()).count())
        .ok_or_else(none)?;
    if !state.relay.end(host) {
        return Err(none());
    }
    let actor = actor(&session);
    let mut tx = state.db.begin().await?;
    actor
        .record(
            &mut tx,
            "invite_ended",
            Some(host),
            json!({"friends": friends}),
        )
        .await?;
    tx.commit().await?;
    state.notify(Topic::Invites);
    Ok(Json(json!({"ended": true})))
}
