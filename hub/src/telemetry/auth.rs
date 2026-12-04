//! Who sends telemetry: an installation by its key, the account logged in on it, or a server of
//! the hub by its realm token.

use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use rustcraft_protocol::{api::ErrorCode, telemetry::TELEMETRY_HEADER, REALM_AUTH_SCHEME};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{error::AppError, realms::token_hash, sessions::Session, AppState};

/// A new installation key: 32 random bytes, base64url, and the SHA-256 the hub keeps of it.
pub fn new_key() -> (String, [u8; 32]) {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let key = URL_SAFE_NO_PAD.encode(bytes);
    let hash = key_hash(&key);
    (key, hash)
}

fn key_hash(key: &str) -> [u8; 32] {
    Sha256::digest(key.as_bytes()).into()
}

/// The installation of a request, from its `x-rustcraft-telemetry: <id>:<key>` header.
pub struct Installation {
    pub id: Uuid,
}

impl FromRequestParts<AppState> for Installation {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let unauthorized = || {
            AppError::new(
                ErrorCode::Unauthorized,
                "This is not an installation's key: register again.",
            )
        };
        let (id, key) = parts
            .headers
            .get(TELEMETRY_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().split_once(':'))
            .and_then(|(id, key)| Some((Uuid::parse_str(id).ok()?, key)))
            .ok_or_else(unauthorized)?;
        let found: Option<Uuid> = sqlx::query_scalar(
            "UPDATE telemetry_installations SET last_seen = now() \
             WHERE id = $1 AND key_hash = $2 RETURNING id",
        )
        .bind(id)
        .bind(&key_hash(key)[..])
        .fetch_optional(&state.db)
        .await?;
        found.map(|id| Self { id }).ok_or_else(unauthorized)
    }
}

/// The account of the request's game session, when it carries a valid one: anything else is
/// no account, and never a refusal.
pub struct MaybeAccount(pub Option<Uuid>);

impl FromRequestParts<AppState> for MaybeAccount {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        if !parts.headers.contains_key(AUTHORIZATION) {
            return Ok(Self(None));
        }
        Ok(Self(
            Session::from_request_parts(parts, state)
                .await
                .ok()
                .map(|session| session.account_id),
        ))
    }
}

/// A server of the hub, by the token of its realm (`Authorization: Realm <token>`): any realm,
/// hosted or of the network, starting or running.
pub struct ServerRealm {
    pub id: Uuid,
    pub game: Option<String>,
}

impl FromRequestParts<AppState> for ServerRealm {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let unauthorized =
            || AppError::new(ErrorCode::Unauthorized, "This is not a realm's token.");
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix(REALM_AUTH_SCHEME))
            .and_then(|value| value.strip_prefix(' '))
            .and_then(|token| URL_SAFE_NO_PAD.decode(token.trim()).ok())
            .ok_or_else(unauthorized)?;
        let found: Option<(Uuid, Option<String>)> = sqlx::query_as(
            "SELECT id, game FROM realms \
             WHERE token_hash = $1 AND state IN ('starting', 'running')",
        )
        .bind(&token_hash(&token)[..])
        .fetch_optional(&state.db)
        .await?;
        let (id, game) = found.ok_or_else(unauthorized)?;
        Ok(Self { id, game })
    }
}
