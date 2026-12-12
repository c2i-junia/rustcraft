//! Sessions: tokens of 32 random bytes, of which the hub keeps only the SHA-256. A session of
//! kind `game` is a bearer token of the game client; one of kind `admin_web` is the cookie of
//! the web admin. Neither is accepted in place of the other.

use std::fmt;

use axum::{
    extract::FromRequestParts,
    http::{
        header::{AUTHORIZATION, COOKIE},
        request::Parts,
        HeaderMap,
    },
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use rustcraft_protocol::api::{ErrorCode, GAME_HEADER};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{error::AppError, AppState};

/// How long a session lives after its last use, in days.
pub const SESSION_DAYS: i32 = 90;

/// How long a web admin session lives after its last use, in hours.
pub const ADMIN_IDLE_HOURS: i32 = 12;
/// How long a web admin session lives at most from its creation, in hours.
pub const ADMIN_LIFETIME_HOURS: i32 = 24;
/// The cookie of the web admin. `__Host-` makes browsers take it only when it is `Secure`, has
/// `Path=/` and no `Domain`, so that no other site, subdomains included, can set it.
pub const ADMIN_COOKIE: &str = "__Host-rustcraft-admin";

/// The game a request comes from, as its [`GAME_HEADER`] tells it: `<protocol>` or
/// `<protocol>/<commit>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameVersion {
    /// The game's `PROTOCOL_ID`.
    pub protocol: i64,
    /// The commit it was built from, lower case, when it told one that reads as a commit.
    pub commit: Option<String>,
}

/// The largest protocol the hub keeps: anything longer is not a `PROTOCOL_ID`.
const MAX_PROTOCOL: i64 = 999_999_999;

impl GameVersion {
    /// The version `headers` tell; none when the header is absent or its protocol does not read
    /// (then the session keeps what it had). A commit that does not read is dropped alone.
    pub fn from_headers(headers: &HeaderMap) -> Option<Self> {
        let value = headers.get(GAME_HEADER)?.to_str().ok()?.trim();
        let (protocol, commit) = match value.split_once('/') {
            Some((protocol, commit)) => (protocol, Some(commit.trim())),
            None => (value, None),
        };
        let protocol = protocol.trim();
        if protocol.is_empty()
            || protocol.len() > 9
            || !protocol.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let protocol: i64 = protocol.parse().ok()?;
        if !(1..=MAX_PROTOCOL).contains(&protocol) {
            return None;
        }
        let commit = commit
            .filter(|commit| crate::github::is_commit(commit))
            .map(str::to_ascii_lowercase);
        Some(Self { protocol, commit })
    }
}

/// The game session of a request, from its `Authorization: Bearer <token>` header. Using it
/// extends it by [`SESSION_DAYS`], and keeps the [`GameVersion`] the request tells on it.
#[derive(Clone, Copy, Debug, sqlx::FromRow)]
pub struct Session {
    pub id: Uuid,
    pub account_id: Uuid,
}

impl FromRequestParts<AppState> for Session {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(unauthorized)?;
        Self::from_token(&state.db, token, GameVersion::from_headers(&parts.headers)).await
    }
}

fn unauthorized() -> AppError {
    AppError::new(ErrorCode::Unauthorized, "Log in first.")
}

impl Session {
    /// The game session of `token`, as `Authorization: Bearer` carries it (base64url), checked
    /// and extended as the extractor does: the gateway of the browser game (`crate::gateway`)
    /// reads it from its first message.
    pub async fn from_token(
        db: &PgPool,
        token: &str,
        game: Option<GameVersion>,
    ) -> Result<Self, AppError> {
        let token = URL_SAFE_NO_PAD
            .decode(token.trim())
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(unauthorized)?;
        let session = sqlx::query_as(
            "UPDATE sessions s SET last_used_at = now(), \
                 expires_at = now() + make_interval(days => $2), \
                 game_protocol = COALESCE($3, s.game_protocol), \
                 game_commit = CASE WHEN $3::bigint IS NULL THEN s.game_commit ELSE $4 END \
             FROM accounts a \
             WHERE s.token_hash = $1 AND s.kind = 'game' AND s.expires_at > now() \
                 AND a.id = s.account_id AND a.status = 'active' \
             RETURNING s.id, s.account_id",
        )
        .bind(&token_hash(&token)[..])
        .bind(SESSION_DAYS)
        .bind(game.as_ref().map(|game| game.protocol))
        .bind(game.and_then(|game| game.commit))
        .fetch_optional(db)
        .await?;
        if let Some(session) = session {
            return Ok(session);
        }
        // Not extended, but a suspended account is told why instead of "log in first".
        let suspended: Option<Option<String>> = sqlx::query_scalar(
            "SELECT a.status_reason FROM sessions s JOIN accounts a ON a.id = s.account_id \
             WHERE s.token_hash = $1 AND s.kind = 'game' AND s.expires_at > now() \
                 AND a.status = 'suspended'",
        )
        .bind(&token_hash(&token)[..])
        .fetch_optional(db)
        .await?;
        Err(match suspended {
            Some(reason) => suspended_error(reason.as_deref()),
            None => unauthorized(),
        })
    }
}

/// The refusal of a suspended account, with the reason the admin gave.
pub fn suspended_error(reason: Option<&str>) -> AppError {
    AppError::new(
        ErrorCode::Forbidden,
        match reason {
            Some(reason) => format!("This account is suspended: {reason}"),
            None => "This account is suspended.".to_owned(),
        },
    )
}

pub(crate) fn token_hash(token: &[u8; 32]) -> [u8; 32] {
    Sha256::digest(token).into()
}

/// The session of the web admin, from its [`ADMIN_COOKIE`], of an active account that holds
/// the `admin` or the `moderator` role at the time of the request. Using it extends it by
/// [`ADMIN_IDLE_HOURS`], never beyond [`ADMIN_LIFETIME_HOURS`] after its creation. The routes a
/// moderator may use take it; the others take [`AdminSession`].
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct StaffSession {
    pub id: Uuid,
    pub account_id: Uuid,
    pub username: String,
    /// Whether the account holds `admin`; else it is a moderator only.
    pub admin: bool,
}

impl StaffSession {
    /// `admin` or `moderator`, as `GET /v1/admin/me` tells the page.
    pub fn role(&self) -> &'static str {
        if self.admin {
            "admin"
        } else {
            "moderator"
        }
    }
}

impl FromRequestParts<AppState> for StaffSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let unauthorized = || AppError::new(ErrorCode::Unauthorized, "Log in first.");
        let token = admin_cookie(&parts.headers).ok_or_else(unauthorized)?;
        let hash = token_hash(&token);
        let session = sqlx::query_as(
            "UPDATE sessions s SET last_used_at = now(), \
                 expires_at = LEAST(now() + make_interval(hours => $2), \
                     s.created_at + make_interval(hours => $3)) \
             FROM accounts a \
             WHERE s.token_hash = $1 AND s.kind = 'admin_web' AND s.expires_at > now() \
                 AND s.created_at + make_interval(hours => $3) > now() \
                 AND a.id = s.account_id AND a.status = 'active' \
                 AND EXISTS (SELECT 1 FROM account_roles r \
                     WHERE r.account_id = a.id AND r.role IN ('admin', 'moderator')) \
             RETURNING s.id, s.account_id, a.username::text AS username, \
                 EXISTS (SELECT 1 FROM account_roles r \
                     WHERE r.account_id = a.id AND r.role = 'admin') AS admin",
        )
        .bind(&hash[..])
        .bind(ADMIN_IDLE_HOURS)
        .bind(ADMIN_LIFETIME_HOURS)
        .fetch_optional(&state.db)
        .await?;
        if let Some(session) = session {
            return Ok(session);
        }
        // A live session whose account lost the role is told so, and is not extended.
        let demoted: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sessions s JOIN accounts a ON a.id = s.account_id \
             WHERE s.token_hash = $1 AND s.kind = 'admin_web' AND s.expires_at > now() \
                 AND s.created_at + make_interval(hours => $2) > now() \
                 AND a.status = 'active')",
        )
        .bind(&hash[..])
        .bind(ADMIN_LIFETIME_HOURS)
        .fetch_one(&state.db)
        .await?;
        Err(if demoted {
            not_an_admin()
        } else {
            unauthorized()
        })
    }
}

/// A [`StaffSession`] of an account that holds the `admin` role: a moderator gets 403
/// `forbidden`.
#[derive(Clone, Debug)]
pub struct AdminSession {
    pub id: Uuid,
    pub account_id: Uuid,
    pub username: String,
}

impl FromRequestParts<AppState> for AdminSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let staff = StaffSession::from_request_parts(parts, state).await?;
        if !staff.admin {
            return Err(admins_only());
        }
        Ok(Self {
            id: staff.id,
            account_id: staff.account_id,
            username: staff.username,
        })
    }
}

/// The refusal of a moderator on what only an admin does.
pub fn admins_only() -> AppError {
    AppError::new(ErrorCode::Forbidden, "Only an admin can do this.")
}

/// The refusal of an account with neither the `admin` nor the `moderator` role.
pub fn not_an_admin() -> AppError {
    AppError::new(ErrorCode::Forbidden, "This account is not an admin.")
}

/// The token of the request's [`ADMIN_COOKIE`], when it has a well-formed one.
pub fn admin_cookie(headers: &HeaderMap) -> Option<[u8; 32]> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == ADMIN_COOKIE)
        .and_then(|(_, token)| URL_SAFE_NO_PAD.decode(token.trim()).ok())
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
}

/// A session token, base64url without padding. Its `Debug` does not show it.
pub struct Token(pub String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// Opens a game session and returns its token, base64url without padding.
pub async fn create(
    conn: &mut PgConnection,
    account_id: Uuid,
    device_name: Option<&str>,
) -> Result<String, sqlx::Error> {
    let mut token = [0u8; 32];
    OsRng.fill_bytes(&mut token);
    sqlx::query(
        "INSERT INTO sessions (id, account_id, token_hash, device_name, expires_at) \
         VALUES ($1, $2, $3, $4, now() + make_interval(days => $5))",
    )
    .bind(Uuid::new_v4())
    .bind(account_id)
    .bind(&token_hash(&token)[..])
    .bind(device_name)
    .bind(SESSION_DAYS)
    .execute(conn)
    .await?;
    Ok(URL_SAFE_NO_PAD.encode(token))
}

/// Opens a web admin session of [`ADMIN_IDLE_HOURS`] and returns its token.
pub async fn create_admin(conn: &mut PgConnection, account_id: Uuid) -> Result<Token, sqlx::Error> {
    let mut token = [0u8; 32];
    OsRng.fill_bytes(&mut token);
    sqlx::query(
        "INSERT INTO sessions (id, account_id, token_hash, kind, expires_at) \
         VALUES ($1, $2, $3, 'admin_web', now() + make_interval(hours => $4))",
    )
    .bind(Uuid::new_v4())
    .bind(account_id)
    .bind(&token_hash(&token)[..])
    .bind(ADMIN_IDLE_HOURS)
    .execute(conn)
    .await?;
    Ok(Token(URL_SAFE_NO_PAD.encode(token)))
}

/// Deletes the web admin session of `token`, and returns its account id and username.
pub async fn delete_admin(
    conn: &mut PgConnection,
    token: &[u8; 32],
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "DELETE FROM sessions s USING accounts a \
         WHERE s.token_hash = $1 AND s.kind = 'admin_web' AND a.id = s.account_id \
         RETURNING s.account_id, a.username::text",
    )
    .bind(&token_hash(token)[..])
    .fetch_optional(conn)
    .await
}

/// Ends every session of the account but `keep`, and revokes all its certificates.
pub async fn revoke_access(
    conn: &mut PgConnection,
    account_id: Uuid,
    keep: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE account_id = $1 AND id IS DISTINCT FROM $2")
        .bind(account_id)
        .bind(keep)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE certificates SET revoked_at = now() WHERE account_id = $1 AND revoked_at IS NULL",
    )
    .bind(account_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Deletes the expired sessions.
pub async fn purge_expired(conn: &mut PgConnection) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn read(value: &str) -> Option<GameVersion> {
        let mut headers = HeaderMap::new();
        headers.insert(GAME_HEADER, HeaderValue::from_str(value).unwrap());
        GameVersion::from_headers(&headers)
    }

    #[test]
    fn the_game_header_reads_a_protocol_and_maybe_a_commit() {
        assert_eq!(GameVersion::from_headers(&HeaderMap::new()), None);
        assert_eq!(
            read("119"),
            Some(GameVersion {
                protocol: 119,
                commit: None
            })
        );
        assert_eq!(
            read(" 119/86A9B7D1 "),
            Some(GameVersion {
                protocol: 119,
                commit: Some("86a9b7d1".into())
            })
        );
        // a commit that does not read is dropped, the protocol kept
        assert_eq!(
            read("119/main"),
            Some(GameVersion {
                protocol: 119,
                commit: None
            })
        );
        for wrong in [
            "",
            "0",
            "-3",
            "+119",
            "1.19",
            "abc",
            "1234567890",
            "/86a9b7d1",
        ] {
            assert_eq!(read(wrong), None, "{wrong:?}");
        }
    }
}
