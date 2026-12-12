//! The account pages of the site (`web/site`, `/account`): a player logs in with the game's
//! username and password and sees their account and their worlds in the cloud (`crate::cloud`).
//! The session is a cookie of the hub, [`ACCOUNT_COOKIE`], of kind `account_web`, which neither
//! the game's routes nor the web admin's take.
//!
//! The site is another origin of the same site (`rustcraft.dev` and `hub.rustcraft.dev`): its
//! pages call these routes with `credentials: "include"`, which the CORS of [`routes`] allows to
//! the origins of `--web-origins` only. [`guard`] refuses a request from any other origin, and
//! any request but a GET or HEAD without `X-Rustcraft-Account: 1`, which a page cannot add
//! without a preflight that only those origins pass. The cookie is `SameSite=Strict`: a page of
//! another site never sends it.

use std::{fmt, sync::Arc};

use axum::{
    extract::{FromRequestParts, Path, Request, State},
    http::{
        header::{self, CACHE_CONTROL, SET_COOKIE, X_CONTENT_TYPE_OPTIONS},
        request::Parts,
        HeaderMap, HeaderName, HeaderValue, Method, StatusCode,
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use rustcraft_protocol::{api::ErrorCode, cloud::CloudWorldList};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use tower_http::cors::{AllowOrigin, CorsLayer};
use uuid::Uuid;

use crate::{
    accounts::{
        authenticate, bad_credentials, create_account, credentials_by_name, NewSession, Secret,
    },
    admin_web::{origin, ApiQuery},
    audit,
    cloud::{self, ArchiveQuery},
    error::AppError,
    password::check_username,
    ratelimit::ClientIp,
    routes::ApiJson,
    sessions::token_hash,
    web::{WebOrigins, PREFLIGHT_MAX_AGE},
    AppState,
};

/// The cookie of the account pages. `__Host-`: `Secure`, `Path=/`, no `Domain`.
pub const ACCOUNT_COOKIE: &str = "__Host-rustcraft-account";
/// The header every request but a GET or HEAD carries, with the value `1`.
pub const ACCOUNT_HEADER: &str = "x-rustcraft-account";
/// How long a session lives after its last use, in hours, and at most from its creation.
pub const IDLE_HOURS: i32 = 7 * 24;
pub const LIFETIME_HOURS: i32 = 30 * 24;

/// The origins the account routes take requests from: the hub's own, and the site's.
#[derive(Clone)]
struct Origins {
    own: Arc<str>,
    web: Arc<WebOrigins>,
}

impl Origins {
    fn allows(&self, given: &[u8]) -> bool {
        given.eq_ignore_ascii_case(self.own.as_bytes()) || self.web.allows(given)
    }
}

pub fn routes(state: &AppState) -> Router<AppState> {
    let origins = Origins {
        own: origin(&state.public_url).into(),
        web: state.web_origins.clone(),
    };
    let web = state.web_origins.clone();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin, _| {
            web.allows(origin.as_bytes())
        }))
        .allow_credentials(true)
        .allow_methods([Method::GET, Method::POST, Method::DELETE])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static(ACCOUNT_HEADER),
        ])
        .expose_headers([header::CONTENT_DISPOSITION, header::RETRY_AFTER])
        .max_age(PREFLIGHT_MAX_AGE);
    Router::new()
        .route("/v1/account/session", post(log_in).delete(log_out))
        .route("/v1/account/signup", post(sign_up))
        .route("/v1/account/me", get(me))
        .route("/v1/account/worlds", get(worlds))
        .route(
            "/v1/account/worlds/{id}",
            axum::routing::delete(delete_world),
        )
        .route("/v1/account/worlds/{id}/archive", get(download_world))
        .layer(middleware::from_fn_with_state(origins, guard))
        .layer(cors)
}

/// Refuses what may come from another site, then marks the response as not to be cached nor
/// sniffed.
async fn guard(State(origins): State<Origins>, request: Request, next: Next) -> Response {
    let mut response = match check_request(&origins, request.method(), request.headers()) {
        Ok(()) => next.run(request).await,
        Err(error) => error.into_response(),
    };
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

fn check_request(origins: &Origins, method: &Method, headers: &HeaderMap) -> Result<(), AppError> {
    let foreign = || {
        AppError::new(
            ErrorCode::Forbidden,
            "This request comes from another site.",
        )
    };
    if let Some(given) = headers.get("origin") {
        if !origins.allows(given.as_bytes()) {
            return Err(foreign());
        }
    }
    if let Some(site) = headers.get("sec-fetch-site") {
        if !matches!(site.as_bytes(), b"same-origin" | b"same-site" | b"none") {
            return Err(foreign());
        }
    }
    if method != Method::GET
        && method != Method::HEAD
        && headers.get(ACCOUNT_HEADER).map(HeaderValue::as_bytes) != Some(b"1")
    {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "This request lacks the X-Rustcraft-Account header.",
        ));
    }
    Ok(())
}

/// The token of the request's [`ACCOUNT_COOKIE`], when it has a well-formed one.
fn account_cookie(headers: &HeaderMap) -> Option<[u8; 32]> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == ACCOUNT_COOKIE)
        .and_then(|(_, token)| URL_SAFE_NO_PAD.decode(token.trim()).ok())
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
}

fn cookie(value: &str, max_age: i64) -> HeaderValue {
    HeaderValue::try_from(format!(
        "{ACCOUNT_COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={max_age}"
    ))
    .expect("a base64url token is a valid header value")
}

/// The session of the account pages, from its cookie, of an active account. Using it extends
/// it by [`IDLE_HOURS`], never beyond [`LIFETIME_HOURS`] after its creation.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct AccountWebSession {
    pub id: Uuid,
    pub account_id: Uuid,
    pub username: String,
}

impl FromRequestParts<AppState> for AccountWebSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let unauthorized = || AppError::new(ErrorCode::Unauthorized, "Log in first.");
        let token = account_cookie(&parts.headers).ok_or_else(unauthorized)?;
        sqlx::query_as(
            "UPDATE sessions s SET last_used_at = now(), \
                 expires_at = LEAST(now() + make_interval(hours => $2), \
                     s.created_at + make_interval(hours => $3)) \
             FROM accounts a \
             WHERE s.token_hash = $1 AND s.kind = 'account_web' AND s.expires_at > now() \
                 AND s.created_at + make_interval(hours => $3) > now() \
                 AND a.id = s.account_id AND a.status = 'active' \
             RETURNING s.id, s.account_id, a.username::text AS username",
        )
        .bind(&token_hash(&token)[..])
        .bind(IDLE_HOURS)
        .bind(LIFETIME_HOURS)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(unauthorized)
    }
}

pub(crate) async fn create_session(
    conn: &mut PgConnection,
    account_id: Uuid,
) -> Result<String, AppError> {
    let mut token = [0u8; 32];
    OsRng.fill_bytes(&mut token);
    sqlx::query(
        "INSERT INTO sessions (id, account_id, token_hash, kind, device_name, expires_at) \
         VALUES ($1, $2, $3, 'account_web', 'web', now() + make_interval(hours => $4))",
    )
    .bind(Uuid::new_v4())
    .bind(account_id)
    .bind(&token_hash(&token)[..])
    .bind(IDLE_HOURS)
    .execute(conn)
    .await?;
    Ok(URL_SAFE_NO_PAD.encode(token))
}

async fn delete_session(conn: &mut PgConnection, token: &[u8; 32]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1 AND kind = 'account_web'")
        .bind(&token_hash(token)[..])
        .execute(conn)
        .await?;
    Ok(())
}

/// `POST /v1/account/session`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    username: String,
    password: String,
}

impl fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginRequest")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Serialize)]
struct LoginResponse {
    username: String,
}

/// Logs a player in with the game's username and password, through the limits on failed logins
/// of the game's login, and sets the cookie.
async fn log_in(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<(HeaderMap, Json<LoginResponse>), AppError> {
    if check_username(&request.username).is_err() {
        return Err(bad_credentials());
    }
    let account = credentials_by_name(&state.db, &request.username).await?;
    let account = authenticate(
        &state,
        ip,
        &request.username,
        request.password,
        account,
        Secret::Password,
    )
    .await?;
    let mut tx = state.db.begin().await?;
    // a login always starts a new session: the one the browser held ends
    if let Some(old) = account_cookie(&headers) {
        delete_session(&mut tx, &old).await?;
    }
    let token = create_session(&mut tx, account.id).await?;
    audit::record(
        &mut tx,
        audit::SELF,
        "account_web_login",
        Some(account.id),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    let mut response = HeaderMap::new();
    response.insert(SET_COOKIE, cookie(&token, i64::from(LIFETIME_HOURS) * 3600));
    Ok((
        response,
        Json(LoginResponse {
            username: account.username,
        }),
    ))
}

/// `POST /v1/account/signup`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignUpRequest {
    username: String,
    password: String,
}

impl fmt::Debug for SignUpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignUpRequest")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Serialize)]
struct SignUpResponse {
    username: String,
    /// Shown once: the only way back into the account without its password.
    recovery_code: String,
}

/// Makes an account from the site, by the rules and limits of the game's sign-up
/// (`accounts::create_account`), and logs it in with the cookie. A session the browser held
/// ends.
async fn sign_up(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SignUpRequest>,
) -> Result<(StatusCode, HeaderMap, Json<SignUpResponse>), AppError> {
    let created = create_account(
        &state,
        ip,
        &request.username,
        request.password,
        NewSession::Web,
    )
    .await?;
    if let Some(old) = account_cookie(&headers) {
        delete_session(&mut *state.db.acquire().await?, &old).await?;
    }
    let mut response = HeaderMap::new();
    response.insert(
        SET_COOKIE,
        cookie(&created.session, i64::from(LIFETIME_HOURS) * 3600),
    );
    Ok((
        StatusCode::CREATED,
        response,
        Json(SignUpResponse {
            username: request.username,
            recovery_code: created.recovery_code,
        }),
    ))
}

/// Ends the session of the cookie and clears the cookie.
async fn log_out(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, HeaderMap), AppError> {
    if let Some(token) = account_cookie(&headers) {
        delete_session(&mut *state.db.acquire().await?, &token).await?;
    }
    let mut response = HeaderMap::new();
    response.insert(SET_COOKIE, cookie("", 0));
    Ok((StatusCode::NO_CONTENT, response))
}

/// `GET /v1/account/me`: what the account page shows.
#[derive(Debug, Serialize)]
pub struct AccountPage {
    pub id: Uuid,
    pub username: String,
    /// Unix seconds.
    pub created_at: i64,
    /// `admin`, `moderator`, `host`, sorted.
    pub roles: Vec<String>,
    /// Whether the account may open the web admin (`admin` or `moderator`).
    pub staff: bool,
    /// The web admin's address, for the staff.
    pub admin_url: Option<String>,
    /// The skin of the game it wore in its last round on the network, by name.
    pub skin: Option<String>,
    pub coins: i64,
    pub played: i64,
    pub wins: i64,
    /// Its friends' names, sorted.
    pub friends: Vec<String>,
    pub cloud: CloudWorldList,
}

async fn me(
    State(state): State<AppState>,
    session: AccountWebSession,
) -> Result<Json<AccountPage>, AppError> {
    let account = session.account_id;
    let created_at: OffsetDateTime =
        sqlx::query_scalar("SELECT created_at FROM accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&state.db)
            .await?;
    let roles: Vec<String> =
        sqlx::query_scalar("SELECT role FROM account_roles WHERE account_id = $1 ORDER BY role")
            .bind(account)
            .fetch_all(&state.db)
            .await?;
    let profile: Option<(Option<String>, i64, i32, i32)> = sqlx::query_as(
        "SELECT skin, coins, played, wins FROM network_profiles WHERE account_id = $1",
    )
    .bind(account)
    .fetch_optional(&state.db)
    .await?;
    let (skin, coins, played, wins) = profile.unwrap_or((None, 0, 0, 0));
    let friends: Vec<String> = sqlx::query_scalar(
        "SELECT a.username::text FROM friendships f \
         JOIN accounts a ON a.id = CASE WHEN f.account_a = $1 THEN f.account_b ELSE f.account_a END \
         WHERE (f.account_a = $1 OR f.account_b = $1) AND a.status = 'active' \
         ORDER BY a.username",
    )
    .bind(account)
    .fetch_all(&state.db)
    .await?;
    let staff = roles
        .iter()
        .any(|role| role == "admin" || role == "moderator");
    Ok(Json(AccountPage {
        id: account,
        username: session.username,
        created_at: created_at.unix_timestamp(),
        staff,
        admin_url: staff.then(|| format!("{}/admin/", state.public_url)),
        roles,
        skin,
        coins,
        played: played.into(),
        wins: wins.into(),
        friends,
        cloud: cloud::list(&state, account).await?,
    }))
}

async fn worlds(
    State(state): State<AppState>,
    session: AccountWebSession,
) -> Result<Json<CloudWorldList>, AppError> {
    Ok(Json(cloud::list(&state, session.account_id).await?))
}

fn world_id(text: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(text)
        .map_err(|_| AppError::new(ErrorCode::NotFound, "There is no such world in the cloud."))
}

async fn download_world(
    State(state): State<AppState>,
    session: AccountWebSession,
    Path(id): Path<String>,
    ApiQuery(query): ApiQuery<ArchiveQuery>,
    request: Request,
) -> Result<Response, AppError> {
    cloud::download(
        &state,
        session.account_id,
        world_id(&id)?,
        query.backup,
        request,
    )
    .await
}

async fn delete_world(
    State(state): State<AppState>,
    session: AccountWebSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    cloud::delete(&state, session.account_id, world_id(&id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origins() -> Origins {
        Origins {
            own: "https://hub.example".into(),
            web: Arc::new(WebOrigins::parse(["https://site.example"]).unwrap()),
        }
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_static(value));
        }
        headers
    }

    #[test]
    fn only_the_site_and_the_hub_reach_the_account_routes() {
        let origins = origins();
        let get = Method::GET;
        assert!(check_request(&origins, &get, &headers(&[])).is_ok());
        assert!(check_request(
            &origins,
            &get,
            &headers(&[("origin", "https://site.example")])
        )
        .is_ok());
        assert!(check_request(
            &origins,
            &get,
            &headers(&[("origin", "https://hub.example")])
        )
        .is_ok());
        assert!(check_request(
            &origins,
            &get,
            &headers(&[("origin", "https://evil.example")])
        )
        .is_err());
        assert!(check_request(
            &origins,
            &get,
            &headers(&[("sec-fetch-site", "cross-site")])
        )
        .is_err());
    }

    #[test]
    fn a_change_needs_the_account_header() {
        let origins = origins();
        let site = ("origin", "https://site.example");
        assert!(check_request(&origins, &Method::DELETE, &headers(&[site])).is_err());
        assert!(check_request(&origins, &Method::POST, &headers(&[site])).is_err());
        assert!(check_request(
            &origins,
            &Method::DELETE,
            &headers(&[site, (ACCOUNT_HEADER, "1")])
        )
        .is_ok());
    }
}
