//! The read-only tokens of the telemetry's API (`rct_...`), which an admin makes for an agent:
//! they read the telemetry's GET routes (`Reader`), and nothing else of the hub.

use axum::{
    extract::{FromRequestParts, Path, State},
    http::{header::AUTHORIZATION, request::Parts, Method, StatusCode},
    routing::{delete, get},
    Json, Router,
};
use rustcraft_protocol::api::ErrorCode;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use super::auth::new_key;
use crate::{admin::Actor, error::AppError, sessions::AdminSession, AppState};

/// What a token starts with, so that it is told from a game session's.
pub const PREFIX: &str = "rct_";
/// The longest name of a token.
const NAME_MAX: usize = 64;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/telemetry/tokens", get(list).post(create))
        .route("/telemetry/tokens/{id}", delete(revoke))
}

/// Who reads the telemetry: an admin by their session, or a token by `Authorization: Bearer
/// rct_...`, on a GET only.
pub enum Reader {
    Admin(AdminSession),
    Token(Uuid),
}

impl FromRequestParts<AppState> for Reader {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|token| token.starts_with(PREFIX));
        let Some(token) = token else {
            return AdminSession::from_request_parts(parts, state)
                .await
                .map(Reader::Admin);
        };
        let refused = || {
            AppError::new(
                ErrorCode::Unauthorized,
                "This telemetry token is not valid: revoked, or mistyped.",
            )
        };
        if parts.method != Method::GET && parts.method != Method::HEAD {
            return Err(refused());
        }
        let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let id: Option<Uuid> = sqlx::query_scalar(
            "UPDATE telemetry_api_tokens SET last_used = now() WHERE token_hash = $1 RETURNING id",
        )
        .bind(&hash[..])
        .fetch_optional(&state.db)
        .await?;
        id.map(Reader::Token).ok_or_else(refused)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewToken {
    name: String,
}

/// `POST /v1/admin/telemetry/tokens` `{"name"}`: a new token, shown this once. Audited
/// `telemetry_token_created`.
async fn create(
    State(state): State<AppState>,
    session: AdminSession,
    Json(body): Json<NewToken>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("A token's name has 1 to {NAME_MAX} characters."),
        ));
    }
    let (key, _) = new_key();
    let token = format!("{PREFIX}{key}");
    let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    let id = Uuid::new_v4();
    let mut tx = state.db.begin().await?;
    let created: OffsetDateTime = sqlx::query_scalar(
        "INSERT INTO telemetry_api_tokens (id, name, token_hash, created_by) \
         VALUES ($1, $2, $3, $4) RETURNING created_at",
    )
    .bind(id)
    .bind(name)
    .bind(&hash[..])
    .bind(session.account_id)
    .fetch_one(&mut *tx)
    .await?;
    Actor::web(session.account_id, &session.username)
        .record(
            &mut tx,
            "telemetry_token_created",
            None,
            json!({"token": id, "name": name}),
        )
        .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "name": name,
            "token": token,
            "created_at": created.unix_timestamp(),
        })),
    ))
}

/// `GET /v1/admin/telemetry/tokens`: the tokens, the latest first, without their secret.
async fn list(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<Value>, AppError> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        Uuid,
        String,
        Option<String>,
        OffsetDateTime,
        Option<OffsetDateTime>,
    )> = sqlx::query_as(
        "SELECT t.id, t.name, a.username::text, t.created_at, t.last_used \
             FROM telemetry_api_tokens t LEFT JOIN accounts a ON a.id = t.created_by \
             ORDER BY t.created_at DESC",
    )
    .fetch_all(&state.db)
    .await?;
    let tokens: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, by, created, used)| {
            json!({
                "id": id,
                "name": name,
                "created_by": by,
                "created_at": created.unix_timestamp(),
                "last_used": used.map(OffsetDateTime::unix_timestamp),
            })
        })
        .collect();
    Ok(Json(json!({ "tokens": tokens })))
}

/// `DELETE /v1/admin/telemetry/tokens/{id}`: the token reads nothing from now on. Audited
/// `telemetry_token_revoked`.
async fn revoke(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let mut tx = state.db.begin().await?;
    let name: Option<String> =
        sqlx::query_scalar("DELETE FROM telemetry_api_tokens WHERE id = $1 RETURNING name")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(name) = name else {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "There is no such token.",
        ));
    };
    Actor::web(session.account_id, &session.username)
        .record(
            &mut tx,
            "telemetry_token_revoked",
            None,
            json!({"token": id, "name": name}),
        )
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
