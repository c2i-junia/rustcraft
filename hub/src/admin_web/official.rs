//! The cards of the Official server page beside those of [`super::network`], for admins only:
//! the announcements told in the chat of the network's servers (`network::announcements`), the
//! Hall of Records with the removal of a suspect record (`network::hall`), and the economy of
//! the network (coins earned, held, spent in the Workshop), read from its tables.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use rustcraft_protocol::{api::HallView, cosmetics::cosmetic_of};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{actor, invalid};
use crate::{
    error::AppError,
    live::Topic,
    network::{
        self,
        announcements::{self, AnnouncementItem},
        hall::{self, Best},
    },
    routes::ApiJson,
    sessions::AdminSession,
    AppState,
};

/// The days of the economy's chart, today the last.
const ECONOMY_DAYS: i64 = 14;
/// The cosmetics bought the most that the economy lists.
const TOP_COSMETICS: i64 = 10;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/network/announcements",
            get(list_announcements).post(create_announcement),
        )
        .route("/network/announcements/{id}/stop", post(stop_announcement))
        .route("/network/hall", get(hall_of_records))
        .route("/network/hall/remove", post(remove_record))
        .route("/network/economy", get(economy))
}

// The announcements

#[derive(Debug, Serialize)]
struct AnnouncementPage {
    announcements: Vec<AnnouncementItem>,
}

/// `GET /v1/admin/network/announcements`: those running or to come, then the latest over.
async fn list_announcements(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<AnnouncementPage>, AppError> {
    Ok(Json(AnnouncementPage {
        announcements: announcements::list(&state.db).await?,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnnouncementRequest {
    text: String,
    /// Unix seconds; now when left out.
    starts_at: Option<i64>,
    /// Unix seconds; until stopped when left out.
    ends_at: Option<i64>,
}

/// `POST /v1/admin/network/announcements`: the servers of the network tell it from its start,
/// within a minute (they read their config every minute).
async fn create_announcement(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<AnnouncementRequest>,
) -> Result<(StatusCode, Json<AnnouncementItem>), AppError> {
    let item = announcements::create(
        &state.db,
        &actor(&session),
        &request.text,
        request.starts_at,
        request.ends_at,
    )
    .await?;
    state.notify(Topic::Network);
    Ok((StatusCode::CREATED, Json(item)))
}

/// `POST /v1/admin/network/announcements/{id}/stop`: ends it now.
async fn stop_announcement(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id: i64 = id.parse().map_err(|_| {
        AppError::new(
            rustcraft_protocol::api::ErrorCode::NotFound,
            "There is no such announcement.",
        )
    })?;
    announcements::stop(&state.db, &actor(&session), id).await?;
    state.notify(Topic::Network);
    Ok(StatusCode::NO_CONTENT)
}

// The Hall of Records

/// `GET /v1/admin/network/hall`: the Hall as the servers of the network show it.
async fn hall_of_records(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<HallView>, AppError> {
    let games = network::catalogue_ids(&state);
    let mut conn = state.db.acquire().await?;
    Ok(Json(hall::hall(&mut conn, &games).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveRecordRequest {
    game: String,
    account: Uuid,
    /// `time` or `score`: a record of wins counts rounds won, which only a suspension takes
    /// out of the Hall.
    kind: String,
}

#[derive(Debug, Serialize)]
struct RemovedRecord {
    /// The time in milliseconds or the score taken.
    value: i64,
    /// The account's ghosts of the game thrown away, for a time.
    ghosts: u64,
}

/// `POST /v1/admin/network/hall/remove`: takes a suspect record out of the Hall, the account's
/// best of that kind in the game (and its ghosts, for a time); the next best takes its place.
/// Writes `network_record_removed`.
async fn remove_record(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<RemoveRecordRequest>,
) -> Result<Json<RemovedRecord>, AppError> {
    let best = match request.kind.as_str() {
        "time" => Best::Time,
        "score" => Best::Score,
        _ => {
            return Err(invalid("Only a record of time or of score is removed."));
        }
    };
    let actor = actor(&session);
    let mut tx = state.db.begin().await?;
    let removed = hall::remove_best(&mut tx, &request.game, request.account, best)
        .await?
        .ok_or_else(|| {
            AppError::new(
                rustcraft_protocol::api::ErrorCode::NotFound,
                "That player has no such record in that game.",
            )
        })?;
    actor
        .record(
            &mut tx,
            "network_record_removed",
            Some(request.account),
            json!({
                "game": request.game,
                "kind": request.kind,
                "value": removed.0,
                "ghosts": removed.1,
            }),
        )
        .await?;
    tx.commit().await?;
    state.notify(Topic::Network);
    state.notify(Topic::Accounts);
    Ok(Json(RemovedRecord {
        value: removed.0,
        ghosts: removed.1,
    }))
}

// The economy

#[derive(Debug, Serialize)]
struct EconomyDay {
    /// `YYYY-MM-DD`, of UTC.
    day: String,
    /// The coins the rounds reported that day credited.
    coins: i64,
}

#[derive(Debug, Serialize)]
struct CosmeticSales {
    cosmetic: String,
    /// `trail`, `aura`, `feather` or `title`; none for one the hub no longer knows.
    kind: Option<&'static str>,
    bought: i64,
    coins: i64,
}

#[derive(Debug, Serialize)]
struct Economy {
    /// The last [`ECONOMY_DAYS`] days, today the last.
    days: Vec<EconomyDay>,
    /// The coins the accounts hold now.
    circulation: i64,
    /// The accounts that hold some.
    holders: i64,
    /// The cosmetics bought in the Workshop, and the coins they took.
    bought: i64,
    spent: i64,
    /// The cosmetics bought the most, [`TOP_COSMETICS`] at most.
    top: Vec<CosmeticSales>,
}

/// `GET /v1/admin/network/economy`: what the network's players earn, hold and spend.
async fn economy(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<Economy>, AppError> {
    let days: Vec<(String, i64)> = sqlx::query_as(
        "SELECT to_char(d, 'YYYY-MM-DD'), COALESCE(sum(r.coins), 0)::bigint \
         FROM generate_series( \
             ((now() AT TIME ZONE 'UTC')::date - ($1::int - 1))::timestamp, \
             (now() AT TIME ZONE 'UTC')::date::timestamp, \
             interval '1 day') AS d \
         LEFT JOIN network_results r ON r.reported_at >= (d AT TIME ZONE 'UTC') \
             AND r.reported_at < ((d + interval '1 day') AT TIME ZONE 'UTC') \
         GROUP BY d ORDER BY d",
    )
    .bind(ECONOMY_DAYS as i32)
    .fetch_all(&state.db)
    .await?;
    let (circulation, holders): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(sum(coins), 0)::bigint, count(*) FILTER (WHERE coins > 0) \
         FROM network_profiles",
    )
    .fetch_one(&state.db)
    .await?;
    let (bought, spent): (i64, i64) =
        sqlx::query_as("SELECT count(*), COALESCE(sum(price), 0)::bigint FROM network_cosmetics")
            .fetch_one(&state.db)
            .await?;
    let top: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT cosmetic, count(*), COALESCE(sum(price), 0)::bigint FROM network_cosmetics \
         GROUP BY cosmetic ORDER BY count(*) DESC, cosmetic LIMIT $1",
    )
    .bind(TOP_COSMETICS)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Economy {
        days: days
            .into_iter()
            .map(|(day, coins)| EconomyDay { day, coins })
            .collect(),
        circulation,
        holders,
        bought,
        spent,
        top: top
            .into_iter()
            .map(|(cosmetic, bought, coins)| CosmeticSales {
                kind: cosmetic_of(&cosmetic).map(|known| known.kind.name()),
                cosmetic,
                bought,
                coins,
            })
            .collect(),
    }))
}
