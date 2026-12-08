//! The web admin: its API under `/v1/admin`, for an [`AdminSession`] cookie, and its static
//! files under `/admin` ([`files`]). The API does what [`crate::admin`] does for the command
//! line, as the admin of the session.
//!
//! Every API request goes through [`guard`]: a request from another site is refused, and any
//! request but a GET or HEAD must carry `X-Rustcraft-Admin: 1`, which a page of another origin
//! cannot add without a CORS preflight that the hub never answers.

pub mod files;
mod friends;
mod habitants;
mod invites;
mod machine;
mod network;
mod official;
mod players;
mod presence;
mod pulse;
mod realms;
mod releases;
mod staff;
mod today;

use std::{fmt, sync::Arc, time::Instant};

use axum::{
    extract::{
        rejection::QueryRejection, DefaultBodyLimit, FromRequestParts, Path, Query, Request, State,
    },
    http::{
        header::{CACHE_CONTROL, SET_COOKIE, X_CONTENT_TYPE_OPTIONS},
        request::Parts,
        HeaderMap, HeaderValue, Method, StatusCode, Uri,
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use rustcraft_protocol::api::ErrorCode;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    accounts::{authenticate, bad_credentials, credentials_by_name, Secret},
    admin::{self, Actor, AdminError, Target, MAX_REALM_QUOTA},
    audit,
    config::RoleArg,
    error::AppError,
    live::{self, Topic},
    network::moderation,
    password::check_username,
    ratelimit::ClientIp,
    routes::ApiJson,
    sessions::{
        self, admin_cookie, not_an_admin, AdminSession, StaffSession, ADMIN_COOKIE,
        ADMIN_LIFETIME_HOURS,
    },
    AppState,
};

/// The header every API request but a GET or HEAD carries, with the value `1`.
pub const ADMIN_HEADER: &str = "x-rustcraft-admin";
/// The most accounts a page of `GET /v1/admin/accounts` holds, and how many by default.
const MAX_ACCOUNTS: i64 = 100;
const DEFAULT_ACCOUNTS: i64 = 50;
/// The most audit rows a page of `GET /v1/admin/audit` holds, and how many by default.
const MAX_AUDIT: i64 = 200;
const DEFAULT_AUDIT: i64 = 50;
/// The sessions of an account's detail.
const ACCOUNT_SESSIONS: i64 = 100;
/// The audit rows of an account's detail.
const ACCOUNT_AUDIT: i64 = 50;
/// The most reports `GET /v1/admin/network/reports` lists.
const MAX_REPORTS: i64 = 200;
/// The longest search of accounts, and the longest action filter, in `char`s.
const FILTER_LENGTH: usize = 64;
/// The longest reason of a suspension, in `char`s.
const REASON_LENGTH: usize = 200;

pub fn routes(state: &AppState) -> Router<AppState> {
    let origin: Arc<str> = origin(&state.public_url).into();
    let api = Router::new()
        .route("/session", post(log_in).delete(log_out))
        .route("/me", get(me))
        .route("/overview", get(overview))
        .route("/pulse", get(pulse::pulse))
        .route("/today", get(today::today))
        .route("/stream", get(live::stream))
        .route("/accounts", get(accounts))
        .route("/accounts/{id}", get(account))
        .route(
            "/accounts/{id}/roles/{role}",
            put(grant_role).delete(revoke_role),
        )
        .route("/accounts/{id}/quota", put(set_quota))
        .route("/accounts/{id}/suspend", post(suspend))
        .route("/accounts/{id}/unsuspend", post(unsuspend))
        .route("/accounts/{id}/reset-password", post(reset_password))
        .route("/accounts/{id}/sessions", delete(end_sessions))
        .route("/realms/{id}/start", post(start_realm))
        .route("/realms/{id}/stop", post(stop_realm))
        .route("/audit", get(audit_log))
        .route("/audit/facets", get(audit_facets))
        .route("/network", get(network_instances))
        .route("/network/reports", get(network_reports))
        .route("/network/reports/{id}/resolve", post(resolve_report))
        .route("/network/mutes", get(network_mutes))
        .route("/network/mutes/{account}", put(mute).delete(unmute))
        .merge(network::routes())
        .merge(habitants::routes())
        .merge(official::routes())
        .merge(players::routes())
        .merge(machine::routes())
        .merge(presence::routes())
        .merge(invites::routes())
        .merge(staff::routes())
        .merge(realms::routes())
        .merge(releases::routes())
        .merge(crate::telemetry::admin::routes())
        .layer(DefaultBodyLimit::max(16 * 1024))
        // Inside the guard, so that an unknown path is checked and marked like the others.
        .fallback(|| async { AppError::new(ErrorCode::NotFound, "There is no such endpoint.") })
        .layer(middleware::from_fn_with_state(origin, guard));
    Router::new().nest("/v1/admin", api)
}

/// The origin of a URL, as a browser sends it in `Origin`: `scheme://host[:port]`, lowercase,
/// without the default port.
pub fn origin(url: &str) -> String {
    let Ok(uri) = url.parse::<Uri>() else {
        return url.to_ascii_lowercase();
    };
    let scheme = uri.scheme_str().unwrap_or("https").to_ascii_lowercase();
    let host = uri.host().unwrap_or_default().to_ascii_lowercase();
    match uri.port_u16() {
        Some(443) if scheme == "https" => format!("{scheme}://{host}"),
        Some(80) if scheme == "http" => format!("{scheme}://{host}"),
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    }
}

/// Refuses what may come from another site, then marks the response as not to be cached nor
/// sniffed.
async fn guard(State(origin): State<Arc<str>>, request: Request, next: Next) -> Response {
    let mut response = match check_request(&origin, request.method(), request.headers()) {
        Ok(()) => next.run(request).await,
        Err(error) => error.into_response(),
    };
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

fn check_request(origin: &str, method: &Method, headers: &HeaderMap) -> Result<(), AppError> {
    let foreign = || {
        AppError::new(
            ErrorCode::Forbidden,
            "This request comes from another site.",
        )
    };
    if let Some(given) = headers.get("origin") {
        if !given.as_bytes().eq_ignore_ascii_case(origin.as_bytes()) {
            return Err(foreign());
        }
    }
    if let Some(site) = headers.get("sec-fetch-site") {
        if !matches!(site.as_bytes(), b"same-origin" | b"none") {
            return Err(foreign());
        }
    }
    if method != Method::GET
        && method != Method::HEAD
        && headers.get(ADMIN_HEADER).map(HeaderValue::as_bytes) != Some(b"1")
    {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "This request lacks the X-Rustcraft-Admin header.",
        ));
    }
    Ok(())
}

/// The query string, refused with an `invalid_request` error when it does not parse.
pub(crate) struct ApiQuery<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let query: Result<Query<T>, QueryRejection> = Query::from_request_parts(parts, state).await;
        match query {
            Ok(Query(value)) => Ok(Self(value)),
            Err(rejection) => Err(AppError::new(
                ErrorCode::InvalidRequest,
                rejection.body_text(),
            )),
        }
    }
}

impl From<AdminError> for AppError {
    fn from(error: AdminError) -> Self {
        match error {
            AdminError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
            AdminError::Invalid(message) => AppError::new(ErrorCode::InvalidRequest, message),
            AdminError::Refused(message) => AppError::new(ErrorCode::Forbidden, message),
            AdminError::Internal(error) => {
                tracing::error!(%error, "an admin operation failed");
                AppError::new(
                    ErrorCode::Internal,
                    "Something went wrong on Rustcraft's side.",
                )
            }
        }
    }
}

fn actor(session: &AdminSession) -> Actor {
    Actor::web(session.account_id, &session.username)
}

/// The actor of an admin or a moderator: `admin:<username>` or `moderator:<username>`.
fn staff_actor(session: &StaffSession) -> Actor {
    if session.admin {
        Actor::web(session.account_id, &session.username)
    } else {
        Actor::moderator(session.account_id, &session.username)
    }
}

fn unix(at: OffsetDateTime) -> i64 {
    at.unix_timestamp()
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidRequest, message)
}

fn account_id(text: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(text)
        .map_err(|_| AppError::new(ErrorCode::NotFound, "There is no such account."))
}

fn realm_id(text: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(text).map_err(|_| AppError::new(ErrorCode::NotFound, "There is no such world."))
}

fn parse_role(text: &str) -> Result<RoleArg, AppError> {
    match text {
        "admin" => Ok(RoleArg::Admin),
        "host" => Ok(RoleArg::Host),
        "moderator" => Ok(RoleArg::Moderator),
        _ => Err(AppError::new(ErrorCode::NotFound, "There is no such role.")),
    }
}

/// A page of `limit` rows, `default` when not given, refused beyond `1..=max`.
fn limit(given: Option<i64>, default: i64, max: i64) -> Result<i64, AppError> {
    let limit = given.unwrap_or(default);
    if !(1..=max).contains(&limit) {
        return Err(invalid(format!("The limit is 1 to {max}.")));
    }
    Ok(limit)
}

/// A filter of the query string: an empty one is no filter.
fn filter(given: Option<String>) -> Result<Option<String>, AppError> {
    let given = given.map(|text| text.trim().to_owned());
    match given {
        Some(text) if text.is_empty() => Ok(None),
        Some(text) if text.chars().count() > FILTER_LENGTH => Err(invalid(format!(
            "A filter has at most {FILTER_LENGTH} characters."
        ))),
        other => Ok(other),
    }
}

fn cookie(value: &str, max_age: i64) -> HeaderValue {
    HeaderValue::try_from(format!(
        "{ADMIN_COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={max_age}"
    ))
    .expect("a base64url token is a valid header value")
}

/// `POST /v1/admin/session`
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

/// Logs in an admin or a moderator with their password, through the limits on failed logins of
/// the game's login, and sets the session cookie. A correct password of an account with neither
/// role is refused, and written in the audit log as `admin_login_refused`.
async fn log_in(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<(HeaderMap, Json<LoginResponse>), AppError> {
    if check_username(&request.username).is_err() {
        return Err(bad_credentials());
    }
    // Before the costly hash, and before the game's limiter, which counts per address.
    let attempt = state
        .admin_logins
        .attempt(&request.username, Instant::now())?;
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
    state.admin_logins.forgive(attempt);
    let mut tx = state.db.begin().await?;
    let admin: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM account_roles \
         WHERE account_id = $1 AND role IN ('admin', 'moderator'))",
    )
    .bind(account.id)
    .fetch_one(&mut *tx)
    .await?;
    if !admin {
        audit::record(
            &mut tx,
            audit::SELF,
            "admin_login_refused",
            Some(account.id),
            json!({}),
        )
        .await?;
        tx.commit().await?;
        return Err(not_an_admin());
    }
    // The session the browser held before, if any, ends: a login always starts a new one.
    if let Some(old) = admin_cookie(&headers) {
        if let Some((id, username)) = sessions::delete_admin(&mut tx, &old).await? {
            Actor::web(id, &username)
                .record(&mut tx, "admin_logout", Some(id), json!({"replaced": true}))
                .await?;
        }
    }
    let token = sessions::create_admin(&mut tx, account.id).await?;
    Actor::web(account.id, &account.username)
        .record(&mut tx, "admin_login", Some(account.id), json!({}))
        .await?;
    tx.commit().await?;
    let mut response = HeaderMap::new();
    response.insert(
        SET_COOKIE,
        cookie(&token.0, i64::from(ADMIN_LIFETIME_HOURS) * 3600),
    );
    Ok((
        response,
        Json(LoginResponse {
            username: account.username,
        }),
    ))
}

/// Ends the session of the cookie, whatever its account has become, and clears the cookie.
async fn log_out(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, HeaderMap), AppError> {
    if let Some(token) = admin_cookie(&headers) {
        let mut tx = state.db.begin().await?;
        if let Some((id, username)) = sessions::delete_admin(&mut tx, &token).await? {
            Actor::web(id, &username)
                .record(&mut tx, "admin_logout", Some(id), json!({}))
                .await?;
        }
        tx.commit().await?;
    }
    let mut response = HeaderMap::new();
    response.insert(SET_COOKIE, cookie("", 0));
    Ok((StatusCode::NO_CONTENT, response))
}

#[derive(Debug, Serialize)]
struct MeResponse {
    id: Uuid,
    username: String,
    /// `admin`, or `moderator`, whose pages are fewer.
    role: &'static str,
}

async fn me(session: StaffSession) -> Json<MeResponse> {
    Json(MeResponse {
        id: session.account_id,
        role: session.role(),
        username: session.username,
    })
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct AccountCounts {
    active: i64,
    suspended: i64,
    deleted: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct SessionCounts {
    game: i64,
    admin_web: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct SignupCounts {
    last_24h: i64,
    last_7d: i64,
}

#[derive(Debug, Default, Serialize)]
struct RealmCounts {
    stopped: i64,
    starting: i64,
    running: i64,
    stopping: i64,
    failed: i64,
    archived: i64,
}

#[derive(Debug, Serialize)]
struct Overview {
    accounts: AccountCounts,
    /// Accounts not deleted that hold the role.
    admins: i64,
    hosts: i64,
    /// Sessions not expired, by kind.
    sessions: SessionCounts,
    signups: SignupCounts,
    failed_logins_24h: i64,
    /// The hosted worlds, by state.
    realms: RealmCounts,
    /// The hosted worlds that hold a slot, which `max_running` bounds.
    running: i64,
    max_running: u16,
    /// The realms of the official network that hold a slot, which `network_max_running` bounds.
    network_running: i64,
    network_max_running: u16,
}

async fn overview(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<Overview>, AppError> {
    let db = &state.db;
    let accounts = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'active') AS active, \
             count(*) FILTER (WHERE status = 'suspended') AS suspended, \
             count(*) FILTER (WHERE status = 'deleted') AS deleted \
         FROM accounts",
    )
    .fetch_one(db)
    .await?;
    let (admins, hosts): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE r.role = 'admin'), count(*) FILTER (WHERE r.role = 'host') \
         FROM account_roles r JOIN accounts a ON a.id = r.account_id \
         WHERE a.status <> 'deleted'",
    )
    .fetch_one(db)
    .await?;
    let sessions = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE kind = 'game') AS game, \
             count(*) FILTER (WHERE kind = 'admin_web') AS admin_web \
         FROM sessions WHERE expires_at > now()",
    )
    .fetch_one(db)
    .await?;
    let signups = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE created_at > now() - interval '24 hours') AS last_24h, \
             count(*) AS last_7d \
         FROM accounts WHERE created_at > now() - interval '7 days'",
    )
    .fetch_one(db)
    .await?;
    let failed_logins_24h: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log \
         WHERE action = 'login_failed' AND at > now() - interval '24 hours'",
    )
    .fetch_one(db)
    .await?;
    let by_state: Vec<(String, i64)> =
        sqlx::query_as("SELECT state, count(*) FROM realms WHERE kind = 'hosted' GROUP BY state")
            .fetch_all(db)
            .await?;
    let mut realms = RealmCounts::default();
    for (name, count) in by_state {
        match name.as_str() {
            "stopped" => realms.stopped = count,
            "starting" => realms.starting = count,
            "running" => realms.running = count,
            "stopping" => realms.stopping = count,
            "failed" => realms.failed = count,
            "archived" => realms.archived = count,
            _ => {}
        }
    }
    let (running, network_running): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE kind = 'hosted'), count(*) FILTER (WHERE kind <> 'hosted') \
         FROM realms WHERE slot IS NOT NULL",
    )
    .fetch_one(db)
    .await?;
    Ok(Json(Overview {
        accounts,
        admins,
        hosts,
        sessions,
        signups,
        failed_logins_24h,
        realms,
        running,
        max_running: state.realms.max_running,
        network_running,
        network_max_running: state.realms.network_max_running,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AccountsQuery {
    q: Option<String>,
    status: Option<String>,
    role: Option<String>,
    /// `online` (in the presence now), `staff` (an admin or a moderator) or `muted`.
    show: Option<String>,
    offset: Option<i64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct AccountItem {
    id: Uuid,
    username: String,
    /// `active`, `suspended` or `deleted`.
    status: String,
    status_reason: Option<String>,
    /// `admin` and `host`, sorted.
    roles: Vec<String>,
    realm_quota: i32,
    /// The hosted worlds it owns, archived ones not counted: what its quota bounds.
    realms_owned: i64,
    /// Whether it is muted on the official network now.
    muted: bool,
    created_at: i64,
    /// The game of its game session used last; none when it has none.
    game: Option<GameItem>,
}

/// The game an account plays, as it tells the hub (`X-Rustcraft-Game`).
#[derive(Debug, Serialize)]
struct GameItem {
    /// Its `PROTOCOL_ID`; none for a game too old to tell.
    protocol: Option<i64>,
    /// The commit it was built from, when it tells it.
    commit: Option<String>,
    /// Whether it speaks the hub's protocol.
    current: bool,
    /// When that session was used last, Unix seconds.
    seen_at: i64,
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: Uuid,
    username: String,
    status: String,
    status_reason: Option<String>,
    roles: Vec<String>,
    realm_quota: i32,
    realms_owned: i64,
    muted: bool,
    created_at: OffsetDateTime,
    deleted_at: Option<OffsetDateTime>,
    game_protocol: Option<i64>,
    game_commit: Option<String>,
    game_seen_at: Option<OffsetDateTime>,
}

impl AccountRow {
    fn item(self) -> AccountItem {
        let game = self.game_seen_at.map(|seen_at| GameItem {
            current: self.game_protocol == Some(rustcraft_protocol::PROTOCOL_ID as i64),
            protocol: self.game_protocol,
            commit: self.game_commit,
            seen_at: unix(seen_at),
        });
        AccountItem {
            id: self.id,
            username: self.username,
            status: self.status,
            status_reason: self.status_reason,
            roles: self.roles,
            realm_quota: self.realm_quota,
            realms_owned: self.realms_owned,
            muted: self.muted,
            created_at: unix(self.created_at),
            game,
        }
    }
}

const ACCOUNT_ROW: &str = "SELECT a.id, a.username::text AS username, a.status, \
         a.status_reason, \
         ARRAY(SELECT r.role FROM account_roles r WHERE r.account_id = a.id ORDER BY r.role) \
             AS roles, \
         a.realm_quota, \
         (SELECT count(*) FROM realms o WHERE o.owner_id = a.id AND o.state <> 'archived') \
             AS realms_owned, \
         EXISTS (SELECT 1 FROM network_mutes m WHERE m.account_id = a.id \
             AND (m.expires_at IS NULL OR m.expires_at > now())) AS muted, \
         a.created_at, a.deleted_at, \
         g.game_protocol, g.game_commit, g.last_used_at AS game_seen_at \
     FROM accounts a \
     LEFT JOIN LATERAL (SELECT s.game_protocol, s.game_commit, s.last_used_at FROM sessions s \
         WHERE s.account_id = a.id AND s.kind = 'game' \
         ORDER BY s.last_used_at DESC LIMIT 1) g ON true";

/// The filter of [`accounts`]: `$1` a pattern of `ILIKE`, `$2` the status, `$3` the role, `$4`
/// what to show (`online`, `staff`, `muted`), `$5` the accounts online now.
const ACCOUNTS_FILTER: &str = "WHERE ($1::text IS NULL OR a.username::text ILIKE $1 ESCAPE '\\') \
     AND ($2::text IS NULL OR a.status = $2) \
     AND ($3::text IS NULL OR EXISTS (SELECT 1 FROM account_roles r \
         WHERE r.account_id = a.id AND r.role = $3)) \
     AND ($4::text IS NULL \
         OR ($4 = 'online' AND a.id = ANY($5)) \
         OR ($4 = 'staff' AND EXISTS (SELECT 1 FROM account_roles r \
             WHERE r.account_id = a.id AND r.role IN ('admin', 'moderator'))) \
         OR ($4 = 'muted' AND EXISTS (SELECT 1 FROM network_mutes m WHERE m.account_id = a.id \
             AND (m.expires_at IS NULL OR m.expires_at > now()))))";

#[derive(Debug, Serialize)]
struct AccountPage {
    /// The accounts that match, on every page.
    total: i64,
    accounts: Vec<AccountItem>,
}

/// A page of the accounts: those online now first (as the presence shows them to the session:
/// a moderator does not see who invites friends), then the newest.
async fn accounts(
    State(state): State<AppState>,
    session: StaffSession,
    ApiQuery(query): ApiQuery<AccountsQuery>,
) -> Result<Json<AccountPage>, AppError> {
    let pattern = filter(query.q)?.map(|q| {
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    let status = filter(query.status)?;
    if status
        .as_deref()
        .is_some_and(|status| !matches!(status, "active" | "suspended" | "deleted"))
    {
        return Err(invalid("The status is active, suspended or deleted."));
    }
    let role = filter(query.role)?;
    if role
        .as_deref()
        .is_some_and(|role| !matches!(role, "admin" | "host" | "moderator"))
    {
        return Err(invalid("The role is admin, host or moderator."));
    }
    let show = filter(query.show)?;
    if show
        .as_deref()
        .is_some_and(|show| !matches!(show, "online" | "staff" | "muted"))
    {
        return Err(invalid("Show is online, staff or muted."));
    }
    let limit = limit(query.limit, DEFAULT_ACCOUNTS, MAX_ACCOUNTS)?;
    let offset = query.offset.unwrap_or(0);
    if offset < 0 {
        return Err(invalid("The offset cannot be negative."));
    }
    let online = online_accounts(&state, session.admin).await?;
    let total: i64 = sqlx::query_scalar(&format!(
        "SELECT count(*) FROM accounts a {ACCOUNTS_FILTER}"
    ))
    .bind(&pattern)
    .bind(&status)
    .bind(&role)
    .bind(&show)
    .bind(&online)
    .fetch_one(&state.db)
    .await?;
    let rows: Vec<AccountRow> = sqlx::query_as(&format!(
        "{ACCOUNT_ROW} {ACCOUNTS_FILTER} \
         ORDER BY a.id = ANY($5) DESC, a.created_at DESC, a.id DESC \
         LIMIT $6 OFFSET $7"
    ))
    .bind(&pattern)
    .bind(&status)
    .bind(&role)
    .bind(&show)
    .bind(&online)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(AccountPage {
        total,
        accounts: rows.into_iter().map(AccountRow::item).collect(),
    }))
}

/// The accounts online now, as the presence shows them to an admin, or to a moderator (without
/// the friend invites).
async fn online_accounts(state: &AppState, admin: bool) -> Result<Vec<Uuid>, AppError> {
    let now = crate::presence::current(state).await?;
    let now = if admin { now } else { now.for_moderator() };
    let mut online: Vec<Uuid> = now
        .players
        .iter()
        .map(|present| present.account_id)
        .collect();
    online.sort_unstable();
    online.dedup();
    Ok(online)
}

#[derive(Debug, Serialize)]
struct SessionItem {
    id: Uuid,
    /// `game` or `admin_web`.
    kind: String,
    device_name: Option<String>,
    created_at: i64,
    last_used_at: i64,
    expires_at: i64,
    /// The `PROTOCOL_ID` of the game that used it last; none for an admin session or a game
    /// too old to tell.
    game_protocol: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Owner {
    id: Uuid,
    username: String,
}

#[derive(Debug, Serialize)]
struct RealmItem {
    id: Uuid,
    name: String,
    owner: Owner,
    /// `stopped`, `starting`, `running`, `stopping`, `failed` or `archived`.
    state: String,
    slot: Option<i16>,
    /// The game port of the slot.
    port: Option<u16>,
    players: i32,
    last_played_at: Option<i64>,
    failed_reason: Option<String>,
    created_at: i64,
    state_changed_at: i64,
}

#[derive(sqlx::FromRow)]
struct RealmRow {
    id: Uuid,
    name: String,
    owner_id: Uuid,
    owner_name: String,
    state: String,
    slot: Option<i16>,
    players: i32,
    last_played_at: Option<OffsetDateTime>,
    failed_reason: Option<String>,
    created_at: OffsetDateTime,
    state_changed_at: OffsetDateTime,
}

const REALM_ROW: &str = "SELECT r.id, r.name, r.owner_id, o.username::text AS owner_name, \
         r.state, r.slot, r.players, r.last_played_at, r.failed_reason, r.created_at, \
         r.state_changed_at \
     FROM realms r JOIN accounts o ON o.id = r.owner_id";

fn realm_items(state: &AppState, rows: Vec<RealmRow>) -> Vec<RealmItem> {
    rows.into_iter()
        .map(|row| RealmItem {
            id: row.id,
            name: row.name,
            owner: Owner {
                id: row.owner_id,
                username: row.owner_name,
            },
            state: row.state,
            slot: row.slot,
            port: row.slot.map(|slot| state.realms.game_port(slot)),
            players: row.players,
            last_played_at: row.last_played_at.map(unix),
            failed_reason: row.failed_reason,
            created_at: unix(row.created_at),
            state_changed_at: unix(row.state_changed_at),
        })
        .collect()
}

#[derive(Debug, Serialize)]
struct AuditItem {
    id: i64,
    at: i64,
    actor: String,
    action: String,
    account_id: Option<Uuid>,
    /// The username of `account_id`.
    username: Option<String>,
    details: Value,
    /// Where the Log files it (`audit::Area::name`); none for an action this hub does not know.
    area: Option<&'static str>,
}

#[derive(sqlx::FromRow)]
struct AuditRow {
    id: i64,
    at: OffsetDateTime,
    actor: String,
    action: String,
    account_id: Option<Uuid>,
    username: Option<String>,
    details: Value,
}

impl AuditRow {
    fn item(self) -> AuditItem {
        AuditItem {
            id: self.id,
            at: unix(self.at),
            actor: self.actor,
            account_id: self.account_id,
            username: self.username,
            details: self.details,
            area: audit::area(&self.action).map(audit::Area::name),
            action: self.action,
        }
    }
}

const AUDIT_ROW: &str = "SELECT l.id, l.at, l.actor, l.action, l.account_id, \
         a.username::text AS username, l.details \
     FROM audit_log l LEFT JOIN accounts a ON a.id = l.account_id";

/// The audit rows that are not about friend invites (`invite_ended`…), which a moderator does
/// not see.
const NOT_INVITES: &str = "l.action NOT LIKE 'invite\\_%'";

#[derive(Debug, Serialize)]
struct AccountDetail {
    #[serde(flatten)]
    account: AccountItem,
    deleted_at: Option<i64>,
    /// The sessions not expired, the [`ACCOUNT_SESSIONS`] most recently used at most.
    sessions: Vec<SessionItem>,
    /// All the sessions not expired.
    sessions_total: i64,
    /// The certificates neither revoked nor expired.
    active_certificates: i64,
    /// The worlds it owns, archived ones included, oldest first.
    realms: Vec<RealmItem>,
    /// Its last audit rows, newest first.
    audit: Vec<AuditItem>,
    /// Its friends, requests and blocks: counts, and the players by name for an admin.
    friends: friends::AccountFriends,
}

async fn account(
    State(state): State<AppState>,
    session: StaffSession,
    Path(id): Path<String>,
) -> Result<Json<AccountDetail>, AppError> {
    let id = account_id(&id)?;
    let db = &state.db;
    let row: AccountRow = sqlx::query_as(&format!("{ACCOUNT_ROW} WHERE a.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "There is no such account."))?;
    let deleted_at = row.deleted_at.map(unix);
    let sessions_total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE account_id = $1 AND expires_at > now()",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    // id, kind, device, created, last used, expires, game protocol
    type SessionRow = (
        Uuid,
        String,
        Option<String>,
        OffsetDateTime,
        OffsetDateTime,
        OffsetDateTime,
        Option<i64>,
    );
    let session_rows: Vec<SessionRow> = sqlx::query_as(
        "SELECT id, kind, device_name, created_at, last_used_at, expires_at, game_protocol \
             FROM sessions \
             WHERE account_id = $1 AND expires_at > now() \
             ORDER BY last_used_at DESC, id LIMIT $2",
    )
    .bind(id)
    .bind(ACCOUNT_SESSIONS)
    .fetch_all(db)
    .await?;
    let sessions = session_rows
        .into_iter()
        .map(
            |(id, kind, device_name, created_at, last_used_at, expires_at, game_protocol)| {
                SessionItem {
                    id,
                    kind,
                    device_name,
                    created_at: unix(created_at),
                    last_used_at: unix(last_used_at),
                    expires_at: unix(expires_at),
                    game_protocol,
                }
            },
        )
        .collect();
    let active_certificates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM certificates \
         WHERE account_id = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    let realms = sqlx::query_as(&format!(
        "{REALM_ROW} WHERE r.owner_id = $1 ORDER BY r.created_at, r.id"
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    let audit: Vec<AuditRow> = sqlx::query_as(&format!(
        "{AUDIT_ROW} WHERE l.account_id = $1 AND ($3 OR {NOT_INVITES}) \
         ORDER BY l.id DESC LIMIT $2"
    ))
    .bind(id)
    .bind(ACCOUNT_AUDIT)
    .bind(session.admin)
    .fetch_all(db)
    .await?;
    Ok(Json(AccountDetail {
        account: row.item(),
        deleted_at,
        sessions,
        sessions_total,
        active_certificates,
        realms: realm_items(&state, realms),
        audit: audit.into_iter().map(AuditRow::item).collect(),
        friends: friends::of(db, id, session.admin).await?,
    }))
}

/// `PUT /v1/admin/accounts/{id}/roles/{role}`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantRequest {
    /// Only with `host`: the quota of worlds, 1 when not given.
    #[serde(default)]
    realm_quota: Option<i32>,
}

async fn grant_role(
    State(state): State<AppState>,
    session: AdminSession,
    Path((id, role)): Path<(String, String)>,
    ApiJson(request): ApiJson<GrantRequest>,
) -> Result<StatusCode, AppError> {
    let target = Target::Id(account_id(&id)?);
    let role = parse_role(&role)?;
    // The cap of the quota endpoint; the command line has none.
    if request
        .realm_quota
        .is_some_and(|quota| !(0..=MAX_REALM_QUOTA).contains(&quota))
    {
        return Err(invalid(format!(
            "A quota of worlds is 0 to {MAX_REALM_QUOTA}."
        )));
    }
    admin::grant_role(
        &state.db,
        &actor(&session),
        target,
        role,
        request.realm_quota,
    )
    .await?;
    state.notify(Topic::Accounts);
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke_role(
    State(state): State<AppState>,
    session: AdminSession,
    Path((id, role)): Path<(String, String)>,
) -> Result<StatusCode, AppError> {
    let target = Target::Id(account_id(&id)?);
    let role = parse_role(&role)?;
    admin::revoke_role(&state.db, &actor(&session), target, role).await?;
    state.notify(Topic::Accounts);
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /v1/admin/accounts/{id}/quota`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QuotaRequest {
    realm_quota: i32,
}

async fn set_quota(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<QuotaRequest>,
) -> Result<StatusCode, AppError> {
    let target = Target::Id(account_id(&id)?);
    admin::set_realm_quota(&state.db, &actor(&session), target, request.realm_quota).await?;
    state.notify(Topic::Accounts);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/admin/accounts/{id}/suspend`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SuspendRequest {
    reason: String,
    /// Also marks the open reports about the account as dealt with.
    #[serde(default)]
    resolve: bool,
}

async fn suspend(
    State(state): State<AppState>,
    session: StaffSession,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<SuspendRequest>,
) -> Result<StatusCode, AppError> {
    let id = account_id(&id)?;
    players::moderator_may_sanction(&state.db, &session, id).await?;
    let target = Target::Id(id);
    let length = request.reason.trim().chars().count();
    if !(1..=REASON_LENGTH).contains(&length) {
        return Err(invalid(format!(
            "The reason has 1 to {REASON_LENGTH} characters."
        )));
    }
    let actor = staff_actor(&session);
    admin::suspend_account(&state.db, &actor, target, &request.reason).await?;
    if request.resolve {
        let mut tx = state.db.begin().await?;
        moderation::resolve_about(&mut tx, &actor, id).await?;
        tx.commit().await?;
    }
    state.notify(Topic::Accounts);
    state.notify(Topic::Reports);
    state.notify(Topic::Pulse);
    Ok(StatusCode::NO_CONTENT)
}

async fn unsuspend(
    State(state): State<AppState>,
    session: StaffSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = account_id(&id)?;
    players::moderator_may_sanction(&state.db, &session, id).await?;
    admin::unsuspend_account(&state.db, &staff_actor(&session), Target::Id(id)).await?;
    state.notify(Topic::Accounts);
    state.notify(Topic::Reports);
    Ok(StatusCode::NO_CONTENT)
}

/// The temporary password of a reset, shown once. Its `Debug` does not show it.
#[derive(Serialize)]
struct ResetResponse {
    password: String,
}

impl fmt::Debug for ResetResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResetResponse")
            .field("password", &"<redacted>")
            .finish()
    }
}

async fn reset_password(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<Json<ResetResponse>, AppError> {
    let target = Target::Id(account_id(&id)?);
    let reset =
        admin::reset_account_password(&state.db, &state.hasher, &actor(&session), target).await?;
    state.notify(Topic::Accounts);
    Ok(Json(ResetResponse {
        password: reset.password,
    }))
}

async fn end_sessions(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let target = Target::Id(account_id(&id)?);
    admin::end_sessions(&state.db, &actor(&session), target).await?;
    state.notify(Topic::Accounts);
    Ok(StatusCode::NO_CONTENT)
}

/// Starts a stopped or failed hosted world, as its owner would; audited as `realm_started`.
async fn start_realm(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    admin::start_realm(&state, &actor(&session), realm_id(&id)?).await?;
    state.notify(Topic::Realms);
    state.notify(Topic::Pulse);
    Ok(StatusCode::ACCEPTED)
}

async fn stop_realm(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    admin::stop_realm(&state, &actor(&session), realm_id(&id)?).await?;
    // a world or an instance of the network: the pages of both read again
    state.notify(Topic::Realms);
    state.notify(Topic::Network);
    Ok(StatusCode::ACCEPTED)
}

async fn archive_realm(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    admin::archive_realm(&state, &actor(&session), realm_id(&id)?).await?;
    state.notify(Topic::Realms);
    state.notify(Topic::Pulse);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NetworkQuery {
    /// Also the stopped instances, or the resolved reports.
    #[serde(default)]
    all: bool,
}

#[derive(Debug, Serialize)]
struct NetworkPage {
    instances: Vec<moderation::InstanceItem>,
    /// The memory of each instance's container in bytes, by its id, as the machine's probe tells
    /// it: an admin's only, and empty without the probe.
    memory: std::collections::HashMap<Uuid, u64>,
    /// The realms of the network that hold a slot, and how many may.
    running: i64,
    max_running: u16,
}

/// The lobbies and game instances of the official network: those not stopped, or all.
async fn network_instances(
    State(state): State<AppState>,
    session: StaffSession,
    ApiQuery(query): ApiQuery<NetworkQuery>,
) -> Result<Json<NetworkPage>, AppError> {
    let hosting = &state.realms;
    let instances =
        moderation::instances(&state.db, |slot| hosting.game_port(slot), query.all).await?;
    let running = instances.iter().filter(|item| item.slot.is_some()).count() as i64;
    let memory = if session.admin {
        let containers = state.probe.container_memory().await.unwrap_or_default();
        instances
            .iter()
            .filter_map(|item| {
                let bytes = containers.get(&format!("rustcraft-realm-{}", item.id))?;
                Some((item.id, *bytes))
            })
            .collect()
    } else {
        Default::default()
    };
    Ok(Json(NetworkPage {
        instances,
        memory,
        running,
        max_running: hosting.network_max_running,
    }))
}

#[derive(Debug, Serialize)]
struct ReportPage {
    reports: Vec<moderation::ReportItem>,
}

/// The reports of the network's players, newest first: the open ones, or all.
async fn network_reports(
    State(state): State<AppState>,
    _session: StaffSession,
    ApiQuery(query): ApiQuery<NetworkQuery>,
) -> Result<Json<ReportPage>, AppError> {
    Ok(Json(ReportPage {
        reports: moderation::reports(&state.db, query.all, MAX_REPORTS).await?,
    }))
}

async fn resolve_report(
    State(state): State<AppState>,
    session: StaffSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id: i64 = id
        .parse()
        .map_err(|_| AppError::new(ErrorCode::NotFound, "No open report has that id."))?;
    moderation::resolve_report(&state.db, &staff_actor(&session), id).await?;
    state.notify(Topic::Reports);
    state.notify(Topic::Pulse);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
struct MutePage {
    mutes: Vec<moderation::MuteItem>,
}

async fn network_mutes(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Result<Json<MutePage>, AppError> {
    Ok(Json(MutePage {
        mutes: moderation::mutes(&state.db).await?,
    }))
}

/// `PUT /v1/admin/network/mutes/{account}`
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct MuteRequest {
    #[serde(default)]
    reason: Option<String>,
    /// 1, 24 or 168; none until unmuted.
    #[serde(default)]
    hours: Option<i32>,
    /// Also marks the open reports about the account as dealt with.
    #[serde(default)]
    resolve: bool,
}

/// The account a path names, by id or by username.
async fn path_account(db: &PgPool, given: &str) -> Result<Uuid, AppError> {
    named_account(db, given)
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "No account has that name or id."))
}

/// Mutes an account, named by id or username, on the official network, for a time or until
/// unmuted.
async fn mute(
    State(state): State<AppState>,
    session: StaffSession,
    Path(account): Path<String>,
    ApiJson(request): ApiJson<MuteRequest>,
) -> Result<StatusCode, AppError> {
    let account = path_account(&state.db, &account).await?;
    players::may_sanction(&state.db, &session, account).await?;
    let sanction = moderation::Sanction {
        reason: request.reason.as_deref(),
        hours: request.hours,
        resolve: request.resolve,
    };
    moderation::mute(&state.db, &staff_actor(&session), account, sanction).await?;
    players::notify_sanction(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn unmute(
    State(state): State<AppState>,
    session: StaffSession,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    let account = path_account(&state.db, &account).await?;
    players::moderator_may_sanction(&state.db, &session, account).await?;
    moderation::unmute(&state.db, &staff_actor(&session), account).await?;
    players::notify_sanction(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditQuery {
    /// An account id, or a username.
    account: Option<String>,
    action: Option<String>,
    /// Who did it, as the log writes it: `admin:<username>`, `admin-cli`, `self`…
    actor: Option<String>,
    /// Only rows of a lower id.
    before: Option<i64>,
    limit: Option<i64>,
    /// Only the actions of an area: `official`, `realms`, `invites`, `players`, `moderation`,
    /// `staff`, `machine`.
    area: Option<String>,
}

#[derive(Debug, Serialize)]
struct AuditPage {
    entries: Vec<AuditItem>,
    /// The `before` of the next page, when this one is full.
    next_before: Option<i64>,
    /// The rows the filters match, on every page.
    matching: i64,
    /// Every row the session may read: the whole log for an admin, their own for a moderator.
    total: i64,
}

/// The account a filter names, by id or by username.
async fn named_account(db: &PgPool, given: &str) -> Result<Option<Uuid>, AppError> {
    if let Ok(id) = Uuid::parse_str(given) {
        return Ok(Some(id));
    }
    Ok(
        sqlx::query_scalar("SELECT id FROM accounts WHERE username = $1::citext")
            .bind(given)
            .fetch_optional(db)
            .await?,
    )
}

/// Audit rows, newest first, a page at a time by id.
async fn audit_log(
    State(state): State<AppState>,
    session: StaffSession,
    ApiQuery(query): ApiQuery<AuditQuery>,
) -> Result<Json<AuditPage>, AppError> {
    let limit = limit(query.limit, DEFAULT_AUDIT, MAX_AUDIT)?;
    // a moderator reads their own actions only: the actor is theirs, whatever was asked
    let own = (!session.admin).then(|| format!("moderator:{}", session.username));
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE ($1::text IS NULL OR actor = $1)")
            .bind(&own)
            .fetch_one(&state.db)
            .await?;
    let empty = || {
        Json(AuditPage {
            entries: Vec::new(),
            next_before: None,
            matching: 0,
            total,
        })
    };
    let account = match filter(query.account)? {
        Some(given) => match named_account(&state.db, &given).await? {
            Some(id) => Some(id),
            None => return Ok(empty()),
        },
        None => None,
    };
    let action = filter(query.action)?;
    let actor = own.clone().or(filter(query.actor)?);
    let area = match filter(query.area)? {
        Some(name) => Some(
            audit::Area::parse(&name)
                .ok_or_else(|| {
                    invalid(
                        "The area is official, realms, invites, players, moderation, staff \
                         or machine.",
                    )
                })?
                .actions(),
        ),
        None => None,
    };
    const AUDIT_FILTER: &str = "WHERE ($1::uuid IS NULL OR l.account_id = $1) \
             AND ($2::text IS NULL OR l.action = $2) \
             AND ($3::text IS NULL OR l.actor = $3) \
             AND ($4::text[] IS NULL OR l.action = ANY($4))";
    let matching: i64 =
        sqlx::query_scalar(&format!("SELECT count(*) FROM audit_log l {AUDIT_FILTER}"))
            .bind(account)
            .bind(&action)
            .bind(&actor)
            .bind(&area)
            .fetch_one(&state.db)
            .await?;
    let rows: Vec<AuditRow> = sqlx::query_as(&format!(
        "{AUDIT_ROW} {AUDIT_FILTER} AND ($5::bigint IS NULL OR l.id < $5) \
         ORDER BY l.id DESC LIMIT $6"
    ))
    .bind(account)
    .bind(&action)
    .bind(&actor)
    .bind(&area)
    .bind(query.before)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    let next_before = (rows.len() as i64 == limit)
        .then(|| rows.last().map(|row| row.id))
        .flatten();
    Ok(Json(AuditPage {
        entries: rows.into_iter().map(AuditRow::item).collect(),
        next_before,
        matching,
        total,
    }))
}

/// The most actors the filters of the log offer.
const AUDIT_ACTORS: i64 = 100;

#[derive(Debug, Serialize)]
struct AuditFacets {
    /// Every action the log holds, by name.
    actions: Vec<String>,
    /// The actors of the log, the latest to act first.
    actors: Vec<String>,
}

/// What the log's filters offer: its actions and its actors; a moderator's own only.
async fn audit_facets(
    State(state): State<AppState>,
    session: StaffSession,
) -> Result<Json<AuditFacets>, AppError> {
    let own = (!session.admin).then(|| format!("moderator:{}", session.username));
    let actions = sqlx::query_scalar(
        "SELECT DISTINCT action FROM audit_log WHERE ($1::text IS NULL OR actor = $1) \
         ORDER BY action",
    )
    .bind(&own)
    .fetch_all(&state.db)
    .await?;
    let actors = sqlx::query_scalar(
        "SELECT actor FROM audit_log WHERE ($2::text IS NULL OR actor = $2) \
         GROUP BY actor ORDER BY max(id) DESC LIMIT $1",
    )
    .bind(AUDIT_ACTORS)
    .bind(&own)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(AuditFacets { actions, actors }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origin_of_a_url_is_its_scheme_host_and_port() {
        assert_eq!(
            origin("https://hub.rustcraft.dev"),
            "https://hub.rustcraft.dev"
        );
        assert_eq!(origin("https://Hub.Example/"), "https://hub.example");
        assert_eq!(origin("https://hub.example:443/x"), "https://hub.example");
        assert_eq!(origin("http://localhost:8080"), "http://localhost:8080");
        assert_eq!(origin("http://localhost:80"), "http://localhost");
    }

    #[test]
    fn a_request_from_another_site_is_refused() {
        let origin = "https://hub.example";
        let headers = |pairs: &[(&'static str, &'static str)]| {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(*name, HeaderValue::from_static(value));
            }
            headers
        };
        assert!(check_request(origin, &Method::GET, &headers(&[])).is_ok());
        assert!(check_request(origin, &Method::POST, &headers(&[])).is_err());
        assert!(check_request(origin, &Method::POST, &headers(&[(ADMIN_HEADER, "1")])).is_ok());
        assert!(check_request(origin, &Method::POST, &headers(&[(ADMIN_HEADER, "yes")])).is_err());
        let same = [
            ("origin", "https://hub.example"),
            ("sec-fetch-site", "same-origin"),
        ];
        assert!(check_request(origin, &Method::GET, &headers(&same)).is_ok());
        let typed = [("sec-fetch-site", "none")];
        assert!(check_request(origin, &Method::GET, &headers(&typed)).is_ok());
        for foreign in [
            [("origin", "https://evil.example")],
            [("origin", "null")],
            [("sec-fetch-site", "cross-site")],
            [("sec-fetch-site", "same-site")],
        ] {
            assert!(check_request(origin, &Method::GET, &headers(&foreign)).is_err());
        }
    }
}
