//! The calls to the hub. Blocking and free of Bevy: the game runs them on a thread (`InFlight`),
//! and a server may reuse them.

use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

use rustcraft_protocol::api::{
    CertificateRequest, CertificateResponse, CreateRealmRequest, ErrorBody, ErrorCode,
    HostingGuest, HostingSession, JoinHostingRequest, LoginRequest, Me, MemberRole, NetworkProfile,
    NetworkStatus, Realm, RealmList, RecoveryRequest, SessionResponse, SessionWithRecovery,
    SetMemberRequest, SignUpRequest, StartRealmResponse, StartUpdateResponse, UpdateStatus,
    WellKnown, GAME_HEADER,
};
use rustcraft_protocol::friends::{
    FriendRequestOutcome, FriendSettings, FriendsSync, FriendsView, JoinTicket, SendFriendRequest,
};
use rustcraft_protocol::identity::key_to_hex;
use serde::de::DeserializeOwned;
use uuid::Uuid;

/// How long a call to the hub may take in all.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long the start of a world may take: the hub waits up to 3 minutes for its agent to start
/// the container, so a slow start is not taken for a hub that cannot be reached.
pub const START_CALL_TIMEOUT: Duration = Duration::from_secs(200);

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
const KEEP_ALIVE: Duration = Duration::from_secs(120);

/// The clients made so far, by base URL: one per hub for the whole process, whose connections
/// every call reuses.
static CLIENTS: Mutex<Vec<HubClient>> = Mutex::new(Vec::new());

/// A hub, by its base URL. Its clones share their connections (keep-alive).
#[derive(Clone)]
pub struct HubClient {
    base: String,
    agent: ureq::Agent,
}

/// The value of [`GAME_HEADER`]: the game's `PROTOCOL_ID`, and the commit it was built from when
/// the build was given one (`RUSTCRAFT_GAME_COMMIT`).
pub fn game_version() -> String {
    let protocol = rustcraft_protocol::PROTOCOL_ID;
    match option_env!("RUSTCRAFT_GAME_COMMIT") {
        Some(commit) if !commit.is_empty() => format!("{protocol}/{commit}"),
        _ => protocol.to_string(),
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

    /// `GET /healthz`: asks nothing of an account and changes nothing; called to open the
    /// connection to the hub before it is needed.
    pub fn healthz(&self) -> Result<(), HubError> {
        let mut response = self.check(self.agent.get(self.url("/healthz")).call())?;
        // read to its end, the connection goes back to the pool
        let _ = response.body_mut().read_to_vec();
        Ok(())
    }

    /// `POST /v1/accounts`
    pub fn create_account(
        &self,
        username: &str,
        password: &str,
        device_name: Option<&str>,
    ) -> Result<SessionWithRecovery, HubError> {
        let body = SignUpRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_name: device_name.map(str::to_string),
        };
        self.read(self.agent.post(self.url("/v1/accounts")).send_json(&body))
    }

    /// `POST /v1/sessions`
    pub fn log_in(
        &self,
        username: &str,
        password: &str,
        device_name: Option<&str>,
    ) -> Result<SessionResponse, HubError> {
        let body = LoginRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_name: device_name.map(str::to_string),
        };
        self.read(self.agent.post(self.url("/v1/sessions")).send_json(&body))
    }

    /// `POST /v1/recovery`: sets a new password and gives a new recovery code.
    pub fn recover(
        &self,
        username: &str,
        recovery_code: &str,
        new_password: &str,
    ) -> Result<SessionWithRecovery, HubError> {
        let body = RecoveryRequest {
            username: username.to_string(),
            recovery_code: recovery_code.to_string(),
            new_password: new_password.to_string(),
        };
        self.read(self.agent.post(self.url("/v1/recovery")).send_json(&body))
    }

    /// `DELETE /v1/sessions/current`
    pub fn log_out(&self, session: &str) -> Result<(), HubError> {
        let response = self
            .agent
            .delete(self.url("/v1/sessions/current"))
            .header("Authorization", bearer(session))
            .call();
        self.check(response).map(|_| ())
    }

    /// `GET /v1/me`
    pub fn me(&self, session: &str) -> Result<Me, HubError> {
        self.read(
            self.agent
                .get(self.url("/v1/me"))
                .header("Authorization", bearer(session))
                .call(),
        )
    }

    /// `POST /v1/certificates`: a certificate of 7 days for the public `device_key`.
    pub fn certificate(
        &self,
        session: &str,
        device_key: &[u8; 32],
    ) -> Result<CertificateResponse, HubError> {
        let body = CertificateRequest {
            device_key: key_to_hex(device_key),
        };
        self.read(
            self.agent
                .post(self.url("/v1/certificates"))
                .header("Authorization", bearer(session))
                .send_json(&body),
        )
    }

    /// `GET /v1/realms`: the hosted worlds the account owns or is a member of.
    pub fn realms(&self, session: &str) -> Result<RealmList, HubError> {
        self.read(
            self.agent
                .get(self.url("/v1/realms"))
                .header("Authorization", bearer(session))
                .call(),
        )
    }

    /// `POST /v1/realms`: a new hosted world, stopped.
    pub fn create_realm(
        &self,
        session: &str,
        request: &CreateRealmRequest,
    ) -> Result<Realm, HubError> {
        self.read(
            self.agent
                .post(self.url("/v1/realms"))
                .header("Authorization", bearer(session))
                .send_json(request),
        )
    }

    /// `POST /v1/realms/{id}/start`: starts the world if it is stopped, and says where it runs.
    /// Waits for the hub up to `START_CALL_TIMEOUT`.
    pub fn start_realm(&self, session: &str, id: Uuid) -> Result<StartRealmResponse, HubError> {
        self.read(
            self.agent
                .post(self.url(&format!("/v1/realms/{id}/start")))
                .config()
                .timeout_global(Some(START_CALL_TIMEOUT))
                .build()
                .header("Authorization", bearer(session))
                .send_empty(),
        )
    }

    /// `POST /v1/realms/{id}/stop`: the hub stops the world in the background.
    pub fn stop_realm(&self, session: &str, id: Uuid) -> Result<(), HubError> {
        let response = self
            .agent
            .post(self.url(&format!("/v1/realms/{id}/stop")))
            .header("Authorization", bearer(session))
            .send_empty();
        self.check(response).map(|_| ())
    }

    /// `DELETE /v1/realms/{id}`: archives the world.
    pub fn delete_realm(&self, session: &str, id: Uuid) -> Result<(), HubError> {
        let response = self
            .agent
            .delete(self.url(&format!("/v1/realms/{id}")))
            .header("Authorization", bearer(session))
            .call();
        self.check(response).map(|_| ())
    }

    /// `PUT /v1/realms/{id}/members/{username}`: adds a member, or changes their role.
    pub fn set_member(
        &self,
        session: &str,
        id: Uuid,
        username: &str,
        role: MemberRole,
    ) -> Result<(), HubError> {
        let response = self
            .agent
            .put(self.url(&member_path(id, username)))
            .header("Authorization", bearer(session))
            .send_json(SetMemberRequest { role });
        self.check(response).map(|_| ())
    }

    /// `DELETE /v1/realms/{id}/members/{username}`
    pub fn remove_member(&self, session: &str, id: Uuid, username: &str) -> Result<(), HubError> {
        let response = self
            .agent
            .delete(self.url(&member_path(id, username)))
            .header("Authorization", bearer(session))
            .call();
        self.check(response).map(|_| ())
    }

    /// `POST /v1/hosting`: opens the player's solo world to friends through the relay, ending
    /// the session it had.
    pub fn open_hosting(&self, session: &str) -> Result<HostingSession, HubError> {
        self.read(
            self.agent
                .post(self.url("/v1/hosting"))
                .header("Authorization", bearer(session))
                .send_empty(),
        )
    }

    /// `POST /v1/hosting/join`: a guest token for the world of a friend's code.
    pub fn join_hosting(&self, session: &str, code: &str) -> Result<HostingGuest, HubError> {
        self.read(
            self.agent
                .post(self.url("/v1/hosting/join"))
                .header("Authorization", bearer(session))
                .send_json(JoinHostingRequest {
                    code: code.to_owned(),
                }),
        )
    }

    /// `DELETE /v1/hosting`: closes the player's world to friends.
    pub fn close_hosting(&self, session: &str) -> Result<(), HubError> {
        let response = self
            .agent
            .delete(self.url("/v1/hosting"))
            .header("Authorization", bearer(session))
            .call();
        self.check(response).map(|_| ())
    }

    /// `GET /v1/network`: where the lobby of the official network is, or that it starts (ask
    /// again in a moment); the hub starts one when none runs.
    pub fn network(&self, session: &str) -> Result<NetworkStatus, HubError> {
        self.read(
            self.agent
                .get(self.url("/v1/network"))
                .header("Authorization", bearer(session))
                .call(),
        )
    }

    /// `GET /v1/network/profile`: the coins and wins of the session's account on the official
    /// network.
    pub fn network_profile(&self, session: &str) -> Result<NetworkProfile, HubError> {
        self.read(
            self.agent
                .get(self.url("/v1/network/profile"))
                .header("Authorization", bearer(session))
                .call(),
        )
    }

    /// `GET /.well-known/rustcraft-hub`: the hub's name, keys, and the protocol of its build.
    pub fn well_known(&self) -> Result<WellKnown, HubError> {
        self.read(
            self.agent
                .get(self.url("/.well-known/rustcraft-hub"))
                .call(),
        )
    }

    /// `GET /v1/update`: where the last update of the hub stands. A hub that cannot update
    /// itself answers 404.
    pub fn update_status(&self) -> Result<UpdateStatus, HubError> {
        self.read(self.agent.get(self.url("/v1/update")).call())
    }

    /// `POST /v1/update`: asks the hub to update itself, which only an admin may.
    pub fn start_update(&self, session: &str) -> Result<StartUpdateResponse, HubError> {
        self.read(
            self.agent
                .post(self.url("/v1/update"))
                .header("Authorization", bearer(session))
                .send_empty(),
        )
    }

    /// `POST /v1/friends/sync`: tells the hub where the player is, as far as the game knows, and
    /// gets the friends, the requests and the invites; with how long the hub asks to wait before
    /// the next one, when it said (`Retry-After`, with `rate_limited`).
    pub fn sync_friends(
        &self,
        session: &str,
        sync: &FriendsSync,
    ) -> (Result<FriendsView, HubError>, Option<Duration>) {
        let response = self
            .agent
            .post(self.url("/v1/friends/sync"))
            .header("Authorization", bearer(session))
            .send_json(sync);
        let wait = response
            .as_ref()
            .ok()
            .and_then(|response| response.headers().get("retry-after"))
            .and_then(|value| value.to_str().ok())
            .and_then(retry_after);
        (self.read(response), wait)
    }

    /// `POST /v1/friends/requests`: asks the player of this name to be friends.
    pub fn send_friend_request(
        &self,
        session: &str,
        name: &str,
    ) -> Result<FriendRequestOutcome, HubError> {
        self.read(
            self.agent
                .post(self.url("/v1/friends/requests"))
                .header("Authorization", bearer(session))
                .send_json(SendFriendRequest {
                    name: name.to_string(),
                }),
        )
    }

    /// `POST /v1/friends/requests/{account}/accept`: accepts the request of `account`.
    pub fn accept_friend_request(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        let response = self
            .agent
            .post(self.url(&format!("/v1/friends/requests/{account}/accept")))
            .header("Authorization", bearer(session))
            .send_empty();
        self.done(response)
    }

    /// `DELETE /v1/friends/requests/{account}`: declines the request of `account`, or cancels
    /// the one sent to it.
    pub fn delete_friend_request(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        self.delete_path(session, &format!("/v1/friends/requests/{account}"))
    }

    /// `DELETE /v1/friends/{account}`: they are no longer friends.
    pub fn remove_friend(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        self.delete_path(session, &format!("/v1/friends/{account}"))
    }

    /// `PUT /v1/friends/blocks/{account}`: blocks `account`, which ends what they had.
    pub fn block_player(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        let response = self
            .agent
            .put(self.url(&format!("/v1/friends/blocks/{account}")))
            .header("Authorization", bearer(session))
            .send_empty();
        self.done(response)
    }

    /// `DELETE /v1/friends/blocks/{account}`
    pub fn unblock_player(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        self.delete_path(session, &format!("/v1/friends/blocks/{account}"))
    }

    /// `PUT /v1/friends/settings`
    pub fn set_friend_settings(
        &self,
        session: &str,
        settings: &FriendSettings,
    ) -> Result<FriendSettings, HubError> {
        self.read(
            self.agent
                .put(self.url("/v1/friends/settings"))
                .header("Authorization", bearer(session))
                .send_json(settings),
        )
    }

    /// `POST /v1/friends/{account}/invite`: asks the friend `account` to join the player where
    /// it is.
    pub fn invite_friend(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        let response = self
            .agent
            .post(self.url(&format!("/v1/friends/{account}/invite")))
            .header("Authorization", bearer(session))
            .send_empty();
        self.done(response)
    }

    /// `DELETE /v1/friends/invites/{account}`: declines the invite of the friend `account`.
    pub fn decline_invite(&self, session: &str, account: Uuid) -> Result<(), HubError> {
        self.delete_path(session, &format!("/v1/friends/invites/{account}"))
    }

    /// `POST /v1/friends/{account}/join`: how to join the friend `account` where it is, which
    /// also accepts its invite.
    pub fn join_friend(&self, session: &str, account: Uuid) -> Result<JoinTicket, HubError> {
        self.read(
            self.agent
                .post(self.url(&format!("/v1/friends/{account}/join")))
                .header("Authorization", bearer(session))
                .send_empty(),
        )
    }

    /// A `DELETE` of `path` with the session, whose answer has no body that matters.
    fn delete_path(&self, session: &str, path: &str) -> Result<(), HubError> {
        let response = self
            .agent
            .delete(self.url(path))
            .header("Authorization", bearer(session))
            .call();
        self.done(response)
    }

    /// Success or the hub's error, the body of a success read to its end (the connection goes
    /// back to the pool) and dropped.
    fn done(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<(), HubError> {
        let mut response = self.check(response)?;
        let _ = response.body_mut().read_to_vec();
        Ok(())
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// The response when its status is a success, the hub's error otherwise.
    fn check(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<ureq::http::Response<ureq::Body>, HubError> {
        let mut response = response.map_err(|e| HubError::Unreachable(e.to_string()))?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Err(match serde_json::from_str::<ErrorBody>(&text) {
            Ok(body) => HubError::Api {
                code: body.error,
                message: body.message,
            },
            // A proxy in front of the hub, for one
            Err(_) => HubError::Api {
                code: ErrorCode::Unknown,
                message: format!("The hub answered with the status {status}."),
            },
        })
    }

    fn read<T: DeserializeOwned>(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<T, HubError> {
        self.check(response)?
            .body_mut()
            .read_json()
            .map_err(|e| HubError::Malformed(e.to_string()))
    }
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
            client.me("t").unwrap_err(),
            HubError::Api {
                code: ErrorCode::Unknown,
                message: "Hi.".into()
            }
        );
        let HubError::Api { code, message } = client.me("t").unwrap_err() else {
            panic!("not an API error");
        };
        assert_eq!(code, ErrorCode::Unknown);
        assert!(message.contains("502"), "{message}");
    }

    #[test]
    fn a_session_that_is_no_longer_valid_is_unauthorized() {
        let hub = TestHub::start(vec![Canned::error(401, "unauthorized", "Log in again.")]);
        let error = HubClient::new(&hub.url).me("old").unwrap_err();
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
        client.me("tok").unwrap();
        client.update_status().unwrap();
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

        let me = client.me("tok").unwrap();
        client.log_out("tok").unwrap();
        let certificate = client.certificate("tok", &[0xab; 32]).unwrap();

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

        let realms = client.realms("tok").unwrap();
        let request = CreateRealmRequest {
            name: "Home".into(),
            settings: rustcraft_protocol::api::RealmSettings {
                seed: Some(7),
                game_mode: Some("creative".into()),
                ..Default::default()
            },
        };
        let created = client.create_realm("tok", &request).unwrap();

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

        let started = client.start_realm("tok", id).unwrap();
        client.stop_realm("tok", id).unwrap();
        client.delete_realm("tok", id).unwrap();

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
            .unwrap();
        client.remove_member("tok", id, "a b/c").unwrap();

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

        let well_known = client.well_known().unwrap();
        let status = client.update_status().unwrap();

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

        let started = client.start_update("tok").unwrap();
        let running = client.start_update("tok").unwrap_err();
        let missing = client.update_status().unwrap_err();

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

        let starting = client.network("tok").unwrap();
        let ready = client.network("tok").unwrap();
        let profile = client.network_profile("tok").unwrap();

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

        let (got, wait) = client.sync_friends(
            "tok",
            &FriendsSync {
                activity: rustcraft_protocol::friends::Activity::Solo,
            },
        );
        let got = got.unwrap();
        assert_eq!(wait, None);
        assert_eq!(got.friends[0].name, "Casey");
        assert!(got.friends[0].joinable);
        assert_eq!(
            client.send_friend_request("tok", "casey").unwrap(),
            FriendRequestOutcome::Sent {
                player: rustcraft_protocol::friends::Player {
                    account: friend,
                    name: "Casey".into()
                }
            }
        );
        client.accept_friend_request("tok", friend).unwrap();
        client.delete_friend_request("tok", friend).unwrap();
        client.remove_friend("tok", friend).unwrap();
        client.block_player("tok", friend).unwrap();
        client.unblock_player("tok", friend).unwrap();
        let settings = FriendSettings {
            accept_requests: false,
            appear_offline: true,
        };
        assert_eq!(
            client.set_friend_settings("tok", &settings).unwrap(),
            settings
        );
        client.invite_friend("tok", friend).unwrap();
        client.decline_invite("tok", friend).unwrap();
        assert_eq!(
            client.join_friend("tok", friend).unwrap(),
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
            .unwrap_err();
        assert!(matches!(error, HubError::Unreachable(_)), "{error:?}");
    }

    #[test]
    fn an_answer_that_is_not_json_is_malformed() {
        let hub = TestHub::start(vec![Canned::ok("not json")]);
        let error = HubClient::new(&hub.url).me("t").unwrap_err();
        assert!(matches!(error, HubError::Malformed(_)), "{error:?}");
    }
}
