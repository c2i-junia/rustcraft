//! `GET /v1/admin/presence`: who is where now ([`crate::presence`]), and `GET
//! /v1/admin/metrics?range=24h|7d|30d`: the series of the minutes ([`crate::metrics`]). A
//! moderator reads both without the friend invites, and the metrics without the machine.

use axum::{extract::State, routing::get, Json, Router};
use serde::Deserialize;
use time::OffsetDateTime;

use super::ApiQuery;
use crate::{
    error::AppError,
    metrics::{self, Range, Series},
    presence::{self, PresenceNow},
    sessions::StaffSession,
    AppState,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/presence", get(presence_now))
        .route("/metrics", get(metrics_series))
}

async fn presence_now(
    State(state): State<AppState>,
    session: StaffSession,
) -> Result<Json<PresenceNow>, AppError> {
    let now = presence::current(&state).await?;
    Ok(Json(if session.admin {
        now
    } else {
        now.for_moderator()
    }))
}

#[derive(Deserialize)]
struct MetricsQuery {
    range: Option<Range>,
}

async fn metrics_series(
    State(state): State<AppState>,
    session: StaffSession,
    ApiQuery(query): ApiQuery<MetricsQuery>,
) -> Result<Json<Series>, AppError> {
    let range = query.range.unwrap_or(Range::Day);
    Ok(Json(
        metrics::series(&state.db, range, session.admin, OffsetDateTime::now_utc()).await?,
    ))
}
