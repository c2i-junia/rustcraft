//! The calls to the hub, free of Bevy. Each method of [`HubClient`] describes a call
//! ([`HubCall`]: its method, path, session and body), which goes once it is awaited or waited
//! for. On the desktop it goes through ureq, blocking, on a thread of the game (`InFlight`); in a
//! browser page, which has neither threads nor sockets, through the page's `fetch`. Either way its
//! answer is read the same, into the same [`HubError`]s.

use std::fmt;
use std::future::IntoFuture;
use std::sync::Mutex;
use web_time::Duration;

use bevy::tasks::BoxedFuture;
use rustcraft_protocol::api::{
    CertificateRequest, CertificateResponse, CreateRealmRequest, ErrorBody, ErrorCode,
    HostingGuest, HostingSession, JoinHostingRequest, LoginRequest, Me, MemberRole, NetworkProfile,
    NetworkStatus, Realm, RealmList, RecoveryRequest, SessionResponse, SessionWithRecovery,
    SetMemberRequest, SignUpRequest, StartRealmResponse, StartUpdateResponse, UpdateStatus,
    WellKnown, GAME_HEADER,
};
use rustcraft_protocol::cloud::{CloudUpload, CloudWorld, CloudWorldList};
use rustcraft_protocol::friends::{
    FriendRequestOutcome, FriendSettings, FriendsSync, FriendsView, JoinTicket, SendFriendRequest,
};
use rustcraft_protocol::identity::key_to_hex;
use serde::de::DeserializeOwned;
use serde::Serialize;
use uuid::Uuid;

use crate::network::status::InFlight;

/// How long a call to the hub may take in all.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long the start of a world may take: the hub waits up to 3 minutes for its agent to start
/// the container, so a slow start is not taken for a hub that cannot be reached.
pub const START_CALL_TIMEOUT: Duration = Duration::from_secs(200);
/// How long sending or taking a world of the cloud may take: tens of megabytes.
pub const CLOUD_CALL_TIMEOUT: Duration = Duration::from_secs(600);

/// Why a call to the hub failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubError {
    /// The hub refused: its error code and its message.
    Api { code: ErrorCode, message: String },
    /// No answer: the connection failed or timed out.
    Unreachable(String),
    /// An answer that is not what the API says.
    Malformed(String),
}

impl HubError {
    /// Whether the session token is not valid (any more): the player has to log in again.
    pub fn is_unauthorized(&self) -> bool {
        matches!(
            self,
            HubError::Api {
                code: ErrorCode::Unauthorized,
                ..
            }
        )
    }
}

impl fmt::Display for HubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HubError::Api { message, .. } => f.write_str(message),
            HubError::Unreachable(why) => write!(f, "The hub cannot be reached: {why}"),
            HubError::Malformed(why) => {
                write!(f, "The hub sent an answer that makes no sense: {why}")
            }
        }
    }
}

impl std::error::Error for HubError {}

/// What the player is told of a call the hub at `hub` refused or did not answer.
pub fn hub_message(error: &HubError, hub: &str) -> String {
    match error {
        HubError::Api { message, .. } => message.clone(),
        HubError::Unreachable(_) => {
            let host = hub.split_once("://").map_or(hub, |(_, rest)| rest);
            format!(
                "Cannot reach the Rustcraft account service at {}.",
                host.trim_end_matches('/')
            )
        }
        HubError::Malformed(_) => error.to_string(),
    }
}

/// How long a connection to a hub stays open, unused, for the next call: Caddy, in front of the
/// hub, keeps one for 5 minutes. ureq's default, 15 s, would lose the connection warmed at
/// launch (`warm_hub_connection`) before the player clicks anything.
#[cfg(not(target_arch = "wasm32"))]
const KEEP_ALIVE: Duration = Duration::from_secs(120);

/// The clients made so far, by base URL: one per hub for the whole process, whose connections
/// every call reuses.
static CLIENTS: Mutex<Vec<HubClient>> = Mutex::new(Vec::new());

/// A hub, by its base URL. Its clones share their connections (keep-alive); in a page, the
/// browser keeps them.
#[derive(Clone)]
pub struct HubClient {
    base: String,
    #[cfg(not(target_arch = "wasm32"))]
    agent: ureq::Agent,
}

/// The value of [`GAME_HEADER`]: the game's `PROTOCOL_ID`, and the commit the game's binary was
/// built from when it knows one (`perf_report::info::commit`; not `dev` nor `unknown`). Read at
/// run time, so that no environment variable of the build rebuilds the client.
pub fn game_version() -> String {
    let protocol = rustcraft_protocol::PROTOCOL_ID;
    let commit = crate::perf_report::info::commit();
    if !commit.is_empty() && commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("{protocol}/{commit}")
    } else {
        protocol.to_string()
    }
}

/// The method of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    #[cfg(target_arch = "wasm32")]
    fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        }
    }
}

/// A call to the hub as it goes, whatever sends it. No `Debug`: it holds the session.
struct HubRequest {
    method: Method,
    /// After the hub's base URL: `/v1/me`.
    path: String,
    /// The bearer token of the session, for the calls of an account.
    session: Option<String>,
    /// A body, JSON unless `binary`.
    body: Option<Vec<u8>>,
    /// Whether the body is bytes (`application/octet-stream`) rather than JSON.
    binary: bool,
    /// How long the call may take in all.
    timeout: Duration,
}

/// The hub's answer, read whole.
struct HubResponse {
    status: u16,
    body: Vec<u8>,
    /// Its `Retry-After` header.
    retry_after: Option<String>,
}

/// A call to the hub, described: it goes once it is awaited (`.await`, on the desktop and in a
/// page), waited for (`wait`, blocking, on a thread of the desktop), or spawned (`spawn`). Its
/// answer is read into `R`, a `Result` of what the hub sent and why it failed.
#[must_use = "a call to the hub goes once it is awaited, waited for or spawned"]
pub struct HubCall<R> {
    client: HubClient,
    request: HubRequest,
    read: fn(Result<HubResponse, HubError>) -> R,
}

impl<R> HubCall<R> {
    fn new(
        client: &HubClient,
        method: Method,
        path: impl Into<String>,
        read: fn(Result<HubResponse, HubError>) -> R,
    ) -> Self {
        Self {
            client: client.clone(),
            request: HubRequest {
                method,
                path: path.into(),
                session: None,
                body: None,
                binary: false,
                timeout: TIMEOUT,
            },
            read,
        }
    }

    /// The call made as the account of `session`.
    fn session(mut self, session: &str) -> Self {
        self.request.session = Some(session.to_string());
        self
    }

    /// The call with `body` as JSON.
    fn json(mut self, body: &impl Serialize) -> Self {
        self.request.body =
            Some(serde_json::to_vec(body).expect("the requests of the hub's API are JSON"));
        self
    }

    /// The call with `bytes` as its body, `application/octet-stream`.
    fn bytes(mut self, bytes: Vec<u8>) -> Self {
        self.request.body = Some(bytes);
        self.request.binary = true;
        self
    }

    fn timeout(mut self, timeout: Duration) -> Self {
        self.request.timeout = timeout;
        self
    }

    /// Sends the call and waits for its answer, blocking: on a thread of the desktop. A page
    /// cannot block: there the call is awaited.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(self) -> R {
        (self.read)(self.client.send(&self.request))
    }

    /// Sends the call in the background (`InFlight::spawn_async`): its answer is taken once
    /// there.
    pub fn spawn(self) -> InFlight<R>
    where
        R: Send + 'static,
    {
        let lost = (self.read)(Err(HubError::Unreachable("no thread to ask on".into())));
        InFlight::spawn_async(lost, self.into_future())
    }
}

impl<R: Send + 'static> IntoFuture for HubCall<R> {
    type Output = R;
    type IntoFuture = BoxedFuture<'static, R>;

    /// On the desktop, the future blocks its thread for the call (ureq); in a page, it is a
    /// `fetch`.
    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            #[cfg(not(target_arch = "wasm32"))]
            return self.wait();
            #[cfg(target_arch = "wasm32")]
            return (self.read)(
                fetch::send(&self.client.url(&self.request.path), &self.request).await,
            );
        })
    }
}

impl HubClient {
    /// The client of the hub at `base`, the same for the whole process: a call reuses the
    /// connection, TLS and all, of the one before it when it is still open.
    pub fn new(base: &str) -> Self {
        let base = base.trim_end_matches('/');
        let mut clients = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = clients.iter().find(|client| client.base == base) {
            return client.clone();
        }
        let client = Self::fresh(base);
        clients.push(client.clone());
        client
    }

    /// A client of its own, with connections of its own.
    #[cfg(not(target_arch = "wasm32"))]
    fn fresh(base: &str) -> Self {
        let version = ureq::http::HeaderValue::from_str(&game_version())
            .expect("a protocol and a commit make a header value");
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .max_idle_age(KEEP_ALIVE)
            // The error status codes carry an `ErrorBody` that is read like any answer
            .http_status_as_error(false)
            // Every call tells the game's version, which the hub keeps on the session it uses
            .middleware(
                move |mut request: ureq::http::Request<ureq::SendBody>,
                      next: ureq::middleware::MiddlewareNext| {
                    request.headers_mut().insert(GAME_HEADER, version.clone());
                    next.handle(request)
                },
            )
            .build()
            .into();
        Self {
            base: base.to_string(),
            agent,
        }
    }

    /// A client of its own: in a page, the browser keeps the connections.
    #[cfg(target_arch = "wasm32")]
    fn fresh(base: &str) -> Self {
        Self {
            base: base.to_string(),
        }
    }

    /// Sends `request` with ureq and reads its answer whole, the connection going back to the
    /// pool.
    #[cfg(not(target_arch = "wasm32"))]
    fn send(&self, request: &HubRequest) -> Result<HubResponse, HubError> {
        fn with_body(
            builder: ureq::RequestBuilder<ureq::typestate::WithBody>,
            request: &HubRequest,
        ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
            match &request.body {
                Some(body) => builder
                    .content_type(content_type(request.binary))
                    .send(&body[..]),
                None => builder.send_empty(),
            }
        }
        let url = self.url(&request.path);
        let response = match request.method {
            Method::Get => prepare(self.agent.get(&url), request).call(),
            Method::Delete => prepare(self.agent.delete(&url), request).call(),
            Method::Post => with_body(prepare(self.agent.post(&url), request), request),
            Method::Put => with_body(prepare(self.agent.put(&url), request), request),
        };
        let mut response = response.map_err(|e| HubError::Unreachable(e.to_string()))?;
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Ok(HubResponse {
            status: response.status().as_u16(),
            // a body cut short reads as an answer that makes no sense; a world of the cloud may
            // be larger than ureq reads by default
            body: response
                .body_mut()
                .with_config()
                .limit(rustcraft_protocol::cloud::MAX_ARCHIVE_BYTES)
                .read_to_vec()
                .unwrap_or_default(),
            retry_after,
        })
    }

    /// `GET /healthz`: asks nothing of an account and changes nothing; called to open the
    /// connection to the hub before it is needed.
    pub fn healthz(&self) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Get, "/healthz", done)
    }

    /// `POST /v1/accounts`
    pub fn create_account(
        &self,
        username: &str,
        password: &str,
        device_name: Option<&str>,
    ) -> HubCall<Result<SessionWithRecovery, HubError>> {
        HubCall::new(self, Method::Post, "/v1/accounts", json).json(&SignUpRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_name: device_name.map(str::to_string),
        })
    }

    /// `POST /v1/sessions`
    pub fn log_in(
        &self,
        username: &str,
        password: &str,
        device_name: Option<&str>,
    ) -> HubCall<Result<SessionResponse, HubError>> {
        HubCall::new(self, Method::Post, "/v1/sessions", json).json(&LoginRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_name: device_name.map(str::to_string),
        })
    }

    /// `POST /v1/recovery`: sets a new password and gives a new recovery code.
    pub fn recover(
        &self,
        username: &str,
        recovery_code: &str,
        new_password: &str,
    ) -> HubCall<Result<SessionWithRecovery, HubError>> {
        HubCall::new(self, Method::Post, "/v1/recovery", json).json(&RecoveryRequest {
            username: username.to_string(),
            recovery_code: recovery_code.to_string(),
            new_password: new_password.to_string(),
        })
    }

    /// `DELETE /v1/sessions/current`
    pub fn log_out(&self, session: &str) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Delete, "/v1/sessions/current", done).session(session)
    }

    /// `GET /v1/me`
    pub fn me(&self, session: &str) -> HubCall<Result<Me, HubError>> {
        HubCall::new(self, Method::Get, "/v1/me", json).session(session)
    }

    /// `POST /v1/certificates`: a certificate of 7 days for the public `device_key`.
    pub fn certificate(
        &self,
        session: &str,
        device_key: &[u8; 32],
    ) -> HubCall<Result<CertificateResponse, HubError>> {
        HubCall::new(self, Method::Post, "/v1/certificates", json)
            .session(session)
            .json(&CertificateRequest {
                device_key: key_to_hex(device_key),
            })
    }

    /// `GET /v1/realms`: the hosted worlds the account owns or is a member of.
    pub fn realms(&self, session: &str) -> HubCall<Result<RealmList, HubError>> {
        HubCall::new(self, Method::Get, "/v1/realms", json).session(session)
    }

    /// `POST /v1/realms`: a new hosted world, stopped.
    pub fn create_realm(
        &self,
        session: &str,
        request: &CreateRealmRequest,
    ) -> HubCall<Result<Realm, HubError>> {
        HubCall::new(self, Method::Post, "/v1/realms", json)
            .session(session)
            .json(request)
    }

    /// `POST /v1/realms/{id}/start`: starts the world if it is stopped, and says where it runs.
    /// Waits for the hub up to `START_CALL_TIMEOUT`.
    pub fn start_realm(
        &self,
        session: &str,
        id: Uuid,
    ) -> HubCall<Result<StartRealmResponse, HubError>> {
        HubCall::new(self, Method::Post, format!("/v1/realms/{id}/start"), json)
            .session(session)
            .timeout(START_CALL_TIMEOUT)
    }

    /// `POST /v1/realms/{id}/stop`: the hub stops the world in the background.
    pub fn stop_realm(&self, session: &str, id: Uuid) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Post, format!("/v1/realms/{id}/stop"), done).session(session)
    }

    /// `DELETE /v1/realms/{id}`: archives the world.
    pub fn delete_realm(&self, session: &str, id: Uuid) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Delete, format!("/v1/realms/{id}"), done).session(session)
    }

    /// `PUT /v1/realms/{id}/members/{username}`: adds a member, or changes their role.
    pub fn set_member(
        &self,
        session: &str,
        id: Uuid,
        username: &str,
        role: MemberRole,
    ) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Put, member_path(id, username), done)
            .session(session)
            .json(&SetMemberRequest { role })
    }

    /// `DELETE /v1/realms/{id}/members/{username}`
    pub fn remove_member(
        &self,
        session: &str,
        id: Uuid,
        username: &str,
    ) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Delete, member_path(id, username), done).session(session)
    }

    /// `POST /v1/hosting`: opens the player's solo world to friends through the relay, ending
    /// the session it had.
    pub fn open_hosting(&self, session: &str) -> HubCall<Result<HostingSession, HubError>> {
        HubCall::new(self, Method::Post, "/v1/hosting", json).session(session)
    }

    /// `POST /v1/hosting/join`: a guest token for the world of a friend's code.
    pub fn join_hosting(
        &self,
        session: &str,
        code: &str,
    ) -> HubCall<Result<HostingGuest, HubError>> {
        HubCall::new(self, Method::Post, "/v1/hosting/join", json)
            .session(session)
            .json(&JoinHostingRequest {
                code: code.to_owned(),
            })
    }

    /// `DELETE /v1/hosting`: closes the player's world to friends.
    pub fn close_hosting(&self, session: &str) -> HubCall<Result<(), HubError>> {
        HubCall::new(self, Method::Delete, "/v1/hosting", done).session(session)
    }

    /// `GET /v1/network`: where the lobby of the official network is, or that it starts (ask
    /// again in a moment); the hub starts one when none runs.
    pub fn network(&self, session: &str) -> HubCall<Result<NetworkStatus, HubError>> {
        HubCall::new(self, Method::Get, "/v1/network", json).session(session)
    }

    /// `GET /v1/network/profile`: the coins and wins of the session's account on the official
    /// network.
    pub fn network_profile(&self, session: &str) -> HubCall<Result<NetworkProfile, HubError>> {
        HubCall::new(self, Method::Get, "/v1/network/profile", json).session(session)
    }

    /// `GET /.well-known/rustcraft-hub`: the hub's name, keys, and the protocol of its build.
    pub fn well_known(&self) -> HubCall<Result<WellKnown, HubError>> {
        HubCall::new(self, Method::Get, "/.well-known/rustcraft-hub", json)
    }

    /// `GET /v1/update`: where the last update of the hub stands. A hub that cannot update
    /// itself answers 404.
    pub fn update_status(&self) -> HubCall<Result<UpdateStatus, HubError>> {
        HubCall::new(self, Method::Get, "/v1/update", json)
    }

    /// `POST /v1/update`: asks the hub to update itself, which only an admin may.
    pub fn start_update(&self, session: &str) -> HubCall<Result<StartUpdateResponse, HubError>> {
        HubCall::new(self, Method::Post, "/v1/update", json).session(session)
    }

    /// `POST /v1/friends/sync`: tells the hub where the player is, as far as the game knows, and
    /// gets the friends, the requests and the invites; with how long the hub asks to wait before
    /// the next one, when it said (`Retry-After`, with `rate_limited`).
    pub fn sync_friends(
        &self,
        session: &str,
        sync: &FriendsSync,
    ) -> HubCall<(Result<FriendsView, HubError>, Option<Duration>)> {
        fn read(
            response: Result<HubResponse, HubError>,
        ) -> (Result<FriendsView, HubError>, Option<Duration>) {
            let wait = response
                .as_ref()
                .ok()
                .and_then(|response| response.retry_after.as_deref())
                .and_then(retry_after);
            (json(response), wait)
        }
        HubCall::new(self, Method::Post, "/v1/friends/sync", read)
            .session(session)
            .json(sync)
    }

    /// `POST /v1/friends/requests`: asks the player of this name to be friends.
    pub fn send_friend_request(
        &self,
        session: &str,
        name: &str,
    ) -> HubCall<Result<FriendRequestOutcome, HubError>> {
        HubCall::new(self, Method::Post, "/v1/friends/requests", json)
            .session(session)
            .json(&SendFriendRequest {
                name: name.to_string(),
            })
    }

    /// `POST /v1/friends/requests/{account}/accept`: accepts the request of `account`.
    pub fn accept_friend_request(
        &self,
        session: &str,
        account: Uuid,
    ) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/requests/{account}/accept");
        HubCall::new(self, Method::Post, path, done).session(session)
    }

    /// `DELETE /v1/friends/requests/{account}`: declines the request of `account`, or cancels
    /// the one sent to it.
    pub fn delete_friend_request(
        &self,
        session: &str,
        account: Uuid,
    ) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/requests/{account}");
        HubCall::new(self, Method::Delete, path, done).session(session)
    }

    /// `DELETE /v1/friends/{account}`: they are no longer friends.
    pub fn remove_friend(&self, session: &str, account: Uuid) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/{account}");
        HubCall::new(self, Method::Delete, path, done).session(session)
    }

    /// `PUT /v1/friends/blocks/{account}`: blocks `account`, which ends what they had.
    pub fn block_player(&self, session: &str, account: Uuid) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/blocks/{account}");
        HubCall::new(self, Method::Put, path, done).session(session)
    }

    /// `DELETE /v1/friends/blocks/{account}`
    pub fn unblock_player(&self, session: &str, account: Uuid) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/blocks/{account}");
        HubCall::new(self, Method::Delete, path, done).session(session)
    }

    /// `PUT /v1/friends/settings`
    pub fn set_friend_settings(
        &self,
        session: &str,
        settings: &FriendSettings,
    ) -> HubCall<Result<FriendSettings, HubError>> {
        HubCall::new(self, Method::Put, "/v1/friends/settings", json)
            .session(session)
            .json(settings)
    }

    /// `POST /v1/friends/{account}/invite`: asks the friend `account` to join the player where
    /// it is.
    pub fn invite_friend(&self, session: &str, account: Uuid) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/{account}/invite");
        HubCall::new(self, Method::Post, path, done).session(session)
    }

    /// `DELETE /v1/friends/invites/{account}`: declines the invite of the friend `account`.
    pub fn decline_invite(&self, session: &str, account: Uuid) -> HubCall<Result<(), HubError>> {
        let path = format!("/v1/friends/invites/{account}");
        HubCall::new(self, Method::Delete, path, done).session(session)
    }

    /// `POST /v1/friends/{account}/join`: how to join the friend `account` where it is, which
    /// also accepts its invite.
    pub fn join_friend(
        &self,
        session: &str,
        account: Uuid,
    ) -> HubCall<Result<JoinTicket, HubError>> {
        let path = format!("/v1/friends/{account}/join");
        HubCall::new(self, Method::Post, path, json).session(session)
    }

    /// `GET /v1/cloud/worlds`: the worlds the account keeps in the cloud.
    pub fn cloud_worlds(&self, session: &str) -> HubCall<Result<CloudWorldList, HubError>> {
        HubCall::new(self, Method::Get, "/v1/cloud/worlds", json).session(session)
    }

    /// `PUT /v1/cloud/worlds/{id}`: the archive of a world, over the revision `upload.base`.
    pub fn upload_world(
        &self,
        session: &str,
        id: Uuid,
        upload: &CloudUpload,
        archive: Vec<u8>,
    ) -> HubCall<Result<CloudWorld, HubError>> {
        let path = format!("/v1/cloud/worlds/{id}{}", upload.query());
        HubCall::new(self, Method::Put, path, json)
            .session(session)
            .bytes(archive)
            .timeout(CLOUD_CALL_TIMEOUT)
    }

    /// `GET /v1/cloud/worlds/{id}/archive`: the archive of a world.
    pub fn download_world(&self, session: &str, id: Uuid) -> HubCall<Result<Vec<u8>, HubError>> {
        let path = format!("/v1/cloud/worlds/{id}/archive");
        HubCall::new(self, Method::Get, path, raw_bytes)
            .session(session)
            .timeout(CLOUD_CALL_TIMEOUT)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

/// `builder` with what `request` adds to every call: its session, and its time when it is not
/// the client's.
#[cfg(not(target_arch = "wasm32"))]
fn prepare<B>(
    mut builder: ureq::RequestBuilder<B>,
    request: &HubRequest,
) -> ureq::RequestBuilder<B> {
    if request.timeout != TIMEOUT {
        builder = builder
            .config()
            .timeout_global(Some(request.timeout))
            .build();
    }
    match &request.session {
        Some(session) => builder.header("Authorization", bearer(session)),
        None => builder,
    }
}

/// The calls to the hub in a page: `fetch`, from the page's origin, which the hub lets call its
/// game's routes (CORS, `hub/README.md`, "The browser game"). No cookie goes: the session is the
/// `Authorization` header.
#[cfg(target_arch = "wasm32")]
mod fetch {
    use super::*;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    /// Sends `request` to `url`, the hub's base URL and the request's path, and reads its answer
    /// whole. A failure of the network, a refusal of CORS and a timeout are `Unreachable`, as on
    /// the desktop.
    pub(super) async fn send(url: &str, request: &HubRequest) -> Result<HubResponse, HubError> {
        let unreachable = |error: JsValue| HubError::Unreachable(describe(&error));
        let window = web_sys::window().ok_or_else(|| HubError::Unreachable("no window".into()))?;
        let headers = web_sys::Headers::new().map_err(unreachable)?;
        headers
            .set(GAME_HEADER, &game_version())
            .map_err(unreachable)?;
        if let Some(session) = &request.session {
            headers
                .set("Authorization", &bearer(session))
                .map_err(unreachable)?;
        }
        let init = web_sys::RequestInit::new();
        init.set_method(request.method.as_str());
        if let Some(body) = &request.body {
            headers
                .set("Content-Type", content_type(request.binary))
                .map_err(unreachable)?;
            if request.binary {
                init.set_body(&js_sys::Uint8Array::from(&body[..]));
            } else {
                init.set_body(&JsValue::from_str(&String::from_utf8_lossy(body)));
            }
        }
        init.set_headers(&headers);
        let millis = u32::try_from(request.timeout.as_millis()).unwrap_or(u32::MAX);
        init.set_signal(Some(&web_sys::AbortSignal::timeout_with_u32(millis)));
        let response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
            .await
            .map_err(unreachable)?;
        let response: web_sys::Response = response.dyn_into().map_err(unreachable)?;
        let retry_after = response.headers().get("retry-after").ok().flatten();
        let body = match response.array_buffer() {
            // a body cut short reads as an answer that makes no sense
            Ok(buffer) => JsFuture::from(buffer)
                .await
                .map(|buffer| js_sys::Uint8Array::new(&buffer).to_vec())
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        Ok(HubResponse {
            status: response.status(),
            body,
            retry_after,
        })
    }

    /// The message of what `fetch` threw: "Failed to fetch", "signal timed out".
    fn describe(error: &JsValue) -> String {
        match error.dyn_ref::<js_sys::Error>() {
            Some(error) => String::from(error.message()),
            None => format!("{error:?}"),
        }
    }
}

/// The type of a body: bytes, or JSON.
fn content_type(binary: bool) -> &'static str {
    if binary {
        "application/octet-stream"
    } else {
        "application/json; charset=utf-8"
    }
}

/// The body of a success, as bytes.
fn raw_bytes(response: Result<HubResponse, HubError>) -> Result<Vec<u8>, HubError> {
    checked(response).map(|response| response.body)
}

/// The answer when its status is a success, the hub's error otherwise.
fn checked(response: Result<HubResponse, HubError>) -> Result<HubResponse, HubError> {
    let response = response?;
    if (200..300).contains(&response.status) {
        return Ok(response);
    }
    Err(match serde_json::from_slice::<ErrorBody>(&response.body) {
        Ok(body) => HubError::Api {
            code: body.error,
            message: body.message,
        },
        // A proxy in front of the hub, for one
        Err(_) => HubError::Api {
            code: ErrorCode::Unknown,
            message: format!(
                "The hub answered with the status {}.",
                status_line(response.status)
            ),
        },
    })
}

/// A status as HTTP names it: `502 Bad Gateway`.
fn status_line(status: u16) -> String {
    match ureq::http::StatusCode::from_u16(status) {
        Ok(code) => code.to_string(),
        Err(_) => status.to_string(),
    }
}

/// The JSON of a success.
fn json<T: DeserializeOwned>(response: Result<HubResponse, HubError>) -> Result<T, HubError> {
    serde_json::from_slice(&checked(response)?.body).map_err(|e| HubError::Malformed(e.to_string()))
}

/// Success or the hub's error, the body of a success dropped.
fn done(response: Result<HubResponse, HubError>) -> Result<(), HubError> {
    checked(response).map(drop)
}

/// The wait a `Retry-After` header asks for, in seconds (the hub never sends a date).
fn retry_after(value: &str) -> Option<Duration> {
    value.trim().parse().ok().map(Duration::from_secs)
}

fn bearer(session: &str) -> String {
    format!("Bearer {session}")
}

/// The path of the member `username` of the world `id`, the name percent-encoded: it is typed by
/// the player.
fn member_path(id: Uuid, username: &str) -> String {
    let mut encoded = String::new();
    for byte in username.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("/v1/realms/{id}/members/{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::test_hub::{Canned, TestHub};
    use serde_json::{json, Value};

    const ACCOUNT: &str = r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Alex"}"#;

    #[test]
    fn logging_in_sends_the_credentials_and_reads_the_session() {
        let hub = TestHub::start(vec![Canned::ok(&format!(
            r#"{{"account":{ACCOUNT},"session":"tok"}}"#
        ))]);

        let session = HubClient::new(&hub.url)
            .log_in("Alex", "correct horse", Some("PC"))
            .wait()
            .unwrap();

        assert_eq!(session.session, "tok");
        assert_eq!(session.account.username, "Alex");
        let request = &hub.requests()[0];
        assert_eq!(
            (request.method.as_str(), request.path.as_str()),
            ("POST", "/v1/sessions")
        );
        let body: Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(
            body,
            json!({"username": "Alex", "password": "correct horse", "device_name": "PC"})
        );
    }

    #[test]
    fn a_trailing_slash_of_the_hub_url_is_harmless() {
        let hub = TestHub::start(vec![Canned::ok(&format!(
            r#"{{"account":{ACCOUNT},"session":"tok","recovery_code":"RCV-1"}}"#
        ))]);

        let created = HubClient::new(&format!("{}/", hub.url))
            .create_account("Alex", "pw", None)
            .wait()
            .unwrap();

        assert_eq!(created.recovery_code, "RCV-1");
        assert_eq!(hub.requests()[0].path, "/v1/accounts");
    }

    #[test]
    fn an_error_body_becomes_the_code_and_the_message() {
        let hub = TestHub::start(vec![Canned::error(
            409,
            "username_taken",
            "That name is taken.",
        )]);

        let error = HubClient::new(&hub.url)
            .create_account("Alex", "pw", None)
            .wait()
            .unwrap_err();

        assert_eq!(
            error,
            HubError::Api {
                code: ErrorCode::UsernameTaken,
                message: "That name is taken.".into()
            }
        );
        assert_eq!(error.to_string(), "That name is taken.");
        assert!(!error.is_unauthorized());
    }

    #[test]
    fn an_unknown_code_and_an_answer_that_is_no_error_body_still_give_a_message() {
        let hub = TestHub::start(vec![
            Canned::error(400, "from_the_future", "Hi."),
            Canned {
                status: 502,
                body: "<html>Bad gateway</html>".into(),
            },
        ]);
        let client = HubClient::new(&hub.url);

        assert_eq!(
            client.me("t").wait().unwrap_err(),
            HubError::Api {
                code: ErrorCode::Unknown,
                message: "Hi.".into()
            }
        );
        let HubError::Api { code, message } = client.me("t").wait().unwrap_err() else {
            panic!("not an API error");
        };
        assert_eq!(code, ErrorCode::Unknown);
        assert!(message.contains("502"), "{message}");
    }

    #[test]
    fn a_call_awaited_or_spawned_reads_its_answer_as_one_waited_for() {
        let hub = TestHub::start(vec![
            Canned::ok(
                r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Alex","roles":[],"realm_quota":0,"created_at":7}"#,
            ),
            Canned::error(401, "unauthorized", "Log in again."),
        ]);
        let client = HubClient::new(&hub.url);

        let me = bevy::tasks::block_on(async { client.me("tok").await }).unwrap();
        let spawned = client.me("tok").spawn();
        let started = web_time::Instant::now();
        let error = loop {
            if let Some(answer) = spawned.take() {
                break answer.unwrap_err();
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "never answered"
            );
            std::thread::sleep(Duration::from_millis(5));
        };

        assert_eq!(me.username, "Alex");
        assert!(error.is_unauthorized(), "{error:?}");
        let requests = hub.requests();
        assert_eq!(requests.len(), 2);
        for request in &requests {
            assert_eq!(request.path, "/v1/me");
            assert_eq!(request.header("authorization"), Some("Bearer tok"));
        }
    }

    #[test]
    fn a_session_that_is_no_longer_valid_is_unauthorized() {
        let hub = TestHub::start(vec![Canned::error(401, "unauthorized", "Log in again.")]);
        let error = HubClient::new(&hub.url).me("old").wait().unwrap_err();
        assert!(error.is_unauthorized());
    }

    #[test]
    fn every_call_tells_the_game_version() {
        let hub = TestHub::start(vec![
            Canned::ok(
                r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Alex","roles":["host"],"realm_quota":1,"created_at":7}"#,
            ),
            Canned::ok(r#"{"state":"idle","log":[]}"#),
        ]);
        let client = HubClient::new(&hub.url);
        client.me("tok").wait().unwrap();
        client.update_status().wait().unwrap();
        let requests = hub.requests();
        assert_eq!(requests.len(), 2);
        let version = rustcraft_protocol::PROTOCOL_ID.to_string();
        for request in &requests {
            let header = request.header(GAME_HEADER).unwrap();
            assert_eq!(header.split('/').next(), Some(version.as_str()));
        }
    }

    #[test]
    fn calls_with_a_session_carry_it_as_a_bearer_token() {
        let hub = TestHub::start(vec![
            Canned::ok(
                r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Alex","roles":["host"],"realm_quota":1,"created_at":7}"#,
            ),
            Canned {
                status: 204,
                body: String::new(),
            },
            Canned::ok(r#"{"certificate":"AQID","signature":"AQID","expires_at":9}"#),
        ]);
        let client = HubClient::new(&hub.url);

        let me = client.me("tok").wait().unwrap();
        client.log_out("tok").wait().unwrap();
        let certificate = client.certificate("tok", &[0xab; 32]).wait().unwrap();

        assert_eq!(me.username, "Alex");
        assert_eq!(certificate.expires_at, 9);
        let requests = hub.requests();
        assert_eq!(requests.len(), 3);
        for request in &requests {
            assert_eq!(request.header("authorization"), Some("Bearer tok"));
        }
        assert_eq!(
            (requests[1].method.as_str(), requests[1].path.as_str()),
            ("DELETE", "/v1/sessions/current")
        );
        let body: Value = serde_json::from_str(&requests[2].body).unwrap();
        assert_eq!(body, json!({"device_key": "ab".repeat(32)}));
    }

    #[test]
    fn recovery_sends_the_code_and_the_new_password() {
        let hub = TestHub::start(vec![Canned::ok(&format!(
            r#"{{"account":{ACCOUNT},"session":"tok","recovery_code":"RCV-2"}}"#
        ))]);

        HubClient::new(&hub.url)
            .recover("Alex", "RCV-1", "new password")
            .wait()
            .unwrap();

        let body: Value = serde_json::from_str(&hub.requests()[0].body).unwrap();
        assert_eq!(
            body,
            json!({"username": "Alex", "recovery_code": "RCV-1", "new_password": "new password"})
        );
    }

    const REALM: &str = r#"{"id":"00000000-0000-0000-0000-00000000000a","name":"Home","owner":{"id":"00000000-0000-0000-0000-000000000001","username":"Alex"},"state":"running","address":{"host":"play.example","port":25000},"members":[{"id":"00000000-0000-0000-0000-000000000002","username":"Steve","role":"operator"}]}"#;

    #[test]
    fn the_realms_are_listed_and_created_with_the_session() {
        let hub = TestHub::start(vec![
            Canned::ok(&format!("[{REALM}]")),
            Canned {
                status: 201,
                body: REALM.into(),
            },
        ]);
        let client = HubClient::new(&hub.url);

        let realms = client.realms("tok").wait().unwrap();
        let request = CreateRealmRequest {
            name: "Home".into(),
            settings: rustcraft_protocol::api::RealmSettings {
                seed: Some(7),
                game_mode: Some("creative".into()),
                ..Default::default()
            },
        };
        let created = client.create_realm("tok", &request).wait().unwrap();

        assert_eq!(realms.len(), 1);
        assert_eq!(realms[0].members[0].role, MemberRole::Operator);
        assert_eq!(realms[0].address.as_ref().unwrap().port, 25000);
        assert_eq!(created.name, "Home");
        let requests = hub.requests();
        assert_eq!(
            (requests[0].method.as_str(), requests[0].path.as_str()),
            ("GET", "/v1/realms")
        );
        assert_eq!(
            (requests[1].method.as_str(), requests[1].path.as_str()),
            ("POST", "/v1/realms")
        );
        for request in &requests {
            assert_eq!(request.header("authorization"), Some("Bearer tok"));
        }
        let body: Value = serde_json::from_str(&requests[1].body).unwrap();
        assert_eq!(
            body,
            json!({"name": "Home", "settings": {"seed": 7, "game_mode": "creative"}})
        );
    }

    #[test]
    fn a_realm_is_started_stopped_and_deleted_by_its_id() {
        let id = Uuid::from_u128(10);
        let hub = TestHub::start(vec![
            Canned::ok(r#"{"state":"starting","host":"play.example","port":25002}"#),
            Canned {
                status: 202,
                body: String::new(),
            },
            Canned {
                status: 204,
                body: String::new(),
            },
        ]);
        let client = HubClient::new(&hub.url);

        let started = client.start_realm("tok", id).wait().unwrap();
        client.stop_realm("tok", id).wait().unwrap();
        client.delete_realm("tok", id).wait().unwrap();

        assert_eq!(
            (started.host.as_str(), started.port),
            ("play.example", 25002)
        );
        let calls: Vec<(String, String)> = hub
            .requests()
            .into_iter()
            .map(|request| (request.method, request.path))
            .collect();
        let path = format!("/v1/realms/{id}");
        assert_eq!(
            calls,
            [
                ("POST".to_string(), format!("{path}/start")),
                ("POST".to_string(), format!("{path}/stop")),
                ("DELETE".to_string(), path),
            ]
        );
    }

    #[test]
    fn no_free_slot_is_an_api_error_with_its_message() {
        let hub = TestHub::start(vec![Canned::error(
            503,
            "no_free_slot",
            "All the realms that can run at once are running. Try again later.",
        )]);
        let error = HubClient::new(&hub.url)
            .start_realm("tok", Uuid::from_u128(10))
            .wait()
            .unwrap_err();
        assert_eq!(
            error,
            HubError::Api {
                code: ErrorCode::NoFreeSlot,
                message: "All the realms that can run at once are running. Try again later.".into()
            }
        );
    }

    #[test]
    fn members_are_set_and_removed_by_their_name_encoded() {
        let id = Uuid::from_u128(10);
        let no_content = || Canned {
            status: 204,
            body: String::new(),
        };
        let hub = TestHub::start(vec![no_content(), no_content()]);
        let client = HubClient::new(&hub.url);

        client
            .set_member("tok", id, "Steve", MemberRole::Operator)
            .wait()
            .unwrap();
        client.remove_member("tok", id, "a b/c").wait().unwrap();

        let requests = hub.requests();
        assert_eq!(requests[0].method, "PUT");
        assert_eq!(requests[0].path, format!("/v1/realms/{id}/members/Steve"));
        let body: Value = serde_json::from_str(&requests[0].body).unwrap();
        assert_eq!(body, json!({"role": "operator"}));
        assert_eq!(requests[1].method, "DELETE");
        assert_eq!(
            requests[1].path,
            format!("/v1/realms/{id}/members/a%20b%2Fc")
        );
    }

    #[test]
    fn the_well_known_document_and_the_update_status_need_no_session() {
        let hub = TestHub::start(vec![
            Canned::ok(
                r#"{"name":"Rustcraft","url":"https://hub.example","api_version":1,"keys":[],"protocol_id":44}"#,
            ),
            Canned::ok(r#"{"state":"running","id":"u1","step":"building","log":[]}"#),
        ]);
        let client = HubClient::new(&hub.url);

        let well_known = client.well_known().wait().unwrap();
        let status = client.update_status().wait().unwrap();

        assert_eq!(well_known.protocol_id, 44);
        assert_eq!(status.state, rustcraft_protocol::api::UpdateState::Running);
        assert_eq!(status.id.as_deref(), Some("u1"));
        assert_eq!(
            status.step,
            Some(rustcraft_protocol::api::UpdateStep::Building)
        );
        let requests = hub.requests();
        assert_eq!(
            (requests[0].method.as_str(), requests[0].path.as_str()),
            ("GET", "/.well-known/rustcraft-hub")
        );
        assert_eq!(
            (requests[1].method.as_str(), requests[1].path.as_str()),
            ("GET", "/v1/update")
        );
        for request in &requests {
            assert_eq!(request.header("authorization"), None);
        }
    }

    #[test]
    fn an_update_is_started_with_the_session_and_refused_with_its_reason() {
        let hub = TestHub::start(vec![
            Canned {
                status: 202,
                body: r#"{"id":"u2"}"#.into(),
            },
            Canned::error(
                409,
                "update_running",
                "An update of the hub is running already.",
            ),
            // a hub without an updater
            Canned::error(404, "not_found", "No such route."),
        ]);
        let client = HubClient::new(&hub.url);

        let started = client.start_update("tok").wait().unwrap();
        let running = client.start_update("tok").wait().unwrap_err();
        let missing = client.update_status().wait().unwrap_err();

        assert_eq!(started.id, "u2");
        assert_eq!(
            running,
            HubError::Api {
                code: ErrorCode::UpdateRunning,
                message: "An update of the hub is running already.".into()
            }
        );
        assert!(
            matches!(
                missing,
                HubError::Api {
                    code: ErrorCode::NotFound,
                    ..
                }
            ),
            "{missing:?}"
        );
        let requests = hub.requests();
        assert_eq!(
            (requests[0].method.as_str(), requests[0].path.as_str()),
            ("POST", "/v1/update")
        );
        assert_eq!(requests[0].header("authorization"), Some("Bearer tok"));
        assert_eq!(requests[0].body, "");
    }

    #[test]
    fn the_network_and_the_profile_are_asked_with_the_session() {
        let hub = TestHub::start(vec![
            Canned::ok(r#"{"lobby":"starting","games":[]}"#),
            Canned::ok(
                r#"{"lobby":{"host":"play.example","port":25000},"games":[{"id":"floor","players":3,"instances":1}]}"#,
            ),
            Canned::ok(
                r#"{"coins":42,"played":7,"wins":3,"games":[{"game":"floor","played":7,"wins":3}]}"#,
            ),
        ]);
        let client = HubClient::new(&hub.url);

        let starting = client.network("tok").wait().unwrap();
        let ready = client.network("tok").wait().unwrap();
        let profile = client.network_profile("tok").wait().unwrap();

        use rustcraft_protocol::api::{LobbyPending, NetworkLobby, RealmAddress};
        assert_eq!(
            starting.lobby,
            NetworkLobby::Pending(LobbyPending::Starting)
        );
        assert_eq!(
            ready.lobby,
            NetworkLobby::Address(RealmAddress {
                host: "play.example".into(),
                port: 25000,
                connect_token: None,
            })
        );
        assert_eq!(ready.games[0].players, 3);
        assert_eq!((profile.coins, profile.wins), (42, 3));
        let requests = hub.requests();
        assert_eq!(requests[0].path, "/v1/network");
        assert_eq!(requests[2].path, "/v1/network/profile");
        for request in &requests {
            assert_eq!(request.method, "GET");
            assert_eq!(request.header("authorization"), Some("Bearer tok"));
        }
    }

    #[test]
    fn a_retry_after_in_seconds_is_waited_and_a_date_is_not_understood() {
        assert_eq!(retry_after(" 42"), Some(Duration::from_secs(42)));
        assert_eq!(retry_after("Wed, 21 Oct 2026 07:28:00 GMT"), None);
    }

    #[test]
    fn the_friends_calls_go_to_their_routes_with_the_session() {
        let friend = Uuid::from_u128(7);
        let view = r#"{"friends":[{"account":"00000000-0000-0000-0000-000000000007","name":"Casey","presence":{"state":"hosting","guests":1,"max":4},"joinable":true}]}"#;
        let no_content = || Canned::empty(204);
        let hub = TestHub::start(vec![
            Canned::ok(view),
            Canned::ok(
                r#"{"outcome":"sent","player":{"account":"00000000-0000-0000-0000-000000000007","name":"Casey"}}"#,
            ),
            // an accept may answer with the friend: its body is not read
            Canned::ok(r#"{"account":"00000000-0000-0000-0000-000000000007"}"#),
            no_content(),
            no_content(),
            no_content(),
            no_content(),
            Canned::ok(r#"{"accept_requests":false,"appear_offline":true}"#),
            no_content(),
            no_content(),
            Canned::ok(r#"{"kind":"moving"}"#),
        ]);
        let client = HubClient::new(&hub.url);

        let (got, wait) = client
            .sync_friends(
                "tok",
                &FriendsSync {
                    activity: rustcraft_protocol::friends::Activity::Solo,
                },
            )
            .wait();
        let got = got.unwrap();
        assert_eq!(wait, None);
        assert_eq!(got.friends[0].name, "Casey");
        assert!(got.friends[0].joinable);
        assert_eq!(
            client.send_friend_request("tok", "casey").wait().unwrap(),
            FriendRequestOutcome::Sent {
                player: rustcraft_protocol::friends::Player {
                    account: friend,
                    name: "Casey".into()
                }
            }
        );
        client.accept_friend_request("tok", friend).wait().unwrap();
        client.delete_friend_request("tok", friend).wait().unwrap();
        client.remove_friend("tok", friend).wait().unwrap();
        client.block_player("tok", friend).wait().unwrap();
        client.unblock_player("tok", friend).wait().unwrap();
        let settings = FriendSettings {
            accept_requests: false,
            appear_offline: true,
        };
        assert_eq!(
            client.set_friend_settings("tok", &settings).wait().unwrap(),
            settings
        );
        client.invite_friend("tok", friend).wait().unwrap();
        client.decline_invite("tok", friend).wait().unwrap();
        assert_eq!(
            client.join_friend("tok", friend).wait().unwrap(),
            JoinTicket::Moving
        );

        let requests = hub.requests();
        let calls: Vec<(&str, &str)> = requests
            .iter()
            .map(|r| (r.method.as_str(), r.path.as_str()))
            .collect();
        let id = friend.to_string();
        assert_eq!(
            calls,
            [
                ("POST", "/v1/friends/sync".to_string()),
                ("POST", "/v1/friends/requests".to_string()),
                ("POST", format!("/v1/friends/requests/{id}/accept")),
                ("DELETE", format!("/v1/friends/requests/{id}")),
                ("DELETE", format!("/v1/friends/{id}")),
                ("PUT", format!("/v1/friends/blocks/{id}")),
                ("DELETE", format!("/v1/friends/blocks/{id}")),
                ("PUT", "/v1/friends/settings".to_string()),
                ("POST", format!("/v1/friends/{id}/invite")),
                ("DELETE", format!("/v1/friends/invites/{id}")),
                ("POST", format!("/v1/friends/{id}/join")),
            ]
            .iter()
            .map(|(method, path)| (*method, path.as_str()))
            .collect::<Vec<_>>()
        );
        let body = |at: usize| serde_json::from_str::<Value>(&requests[at].body).unwrap();
        assert_eq!(body(0), json!({"activity": "solo"}));
        assert_eq!(body(1), json!({"name": "casey"}));
        assert_eq!(
            body(7),
            json!({"accept_requests": false, "appear_offline": true})
        );
        assert!(requests
            .iter()
            .all(|r| r.header("authorization") == Some("Bearer tok")));
    }

    #[test]
    fn nothing_listening_is_unreachable() {
        // A port that was free a moment ago
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let error = HubClient::new(&format!("http://127.0.0.1:{port}"))
            .me("t")
            .wait()
            .unwrap_err();
        assert!(matches!(error, HubError::Unreachable(_)), "{error:?}");
    }

    #[test]
    fn an_answer_that_is_not_json_is_malformed() {
        let hub = TestHub::start(vec![Canned::ok("not json")]);
        let error = HubClient::new(&hub.url).me("t").wait().unwrap_err();
        assert!(matches!(error, HubError::Malformed(_)), "{error:?}");
    }
}
