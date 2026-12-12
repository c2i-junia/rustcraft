//! The worlds of the cloud (`/v1/cloud`) and the account pages of the site (`/v1/account`).

mod common;

use std::{io::Write, net::SocketAddr};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response},
};
use common::TestHub;
use flate2::{write::GzEncoder, Compression};
use http_body_util::BodyExt;
use rustcraft_hub::{admin, cloud::Limits, config::RoleArg};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";
const SITE: &str = "https://rustcraft.dev";

async fn bytes(response: Response<Body>) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

async fn body(response: Response<Body>) -> Value {
    serde_json::from_slice(&bytes(response).await).unwrap()
}

/// A request from [`PEER`] with these headers and this raw body.
async fn raw(
    hub: &TestHub,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    bytes: Vec<u8>,
) -> Response<Body> {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::from(bytes)).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    hub.app.clone().oneshot(request).await.unwrap()
}

/// Signs up and returns the account id and the game session.
async fn new_account(hub: &TestHub, username: &str) -> (Uuid, String) {
    let response = hub
        .send(
            "POST",
            "/v1/accounts",
            PEER,
            None,
            Some(json!({"username": username, "password": PASSWORD})),
        )
        .await;
    assert_eq!(response.status(), 201);
    let body = body(response).await;
    (
        body["account"]["id"].as_str().unwrap().parse().unwrap(),
        body["session"].as_str().unwrap().to_owned(),
    )
}

async fn new_admin(hub: &TestHub, username: &str) -> String {
    let (_, session) = new_account(hub, username).await;
    admin::grant(&hub.state.db, username, RoleArg::Admin, None)
        .await
        .unwrap();
    session
}

/// An archive of a world: gzip, as the game's are, of `content`.
fn archive(content: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(content).unwrap();
    encoder.finish().unwrap()
}

async fn upload(
    hub: &TestHub,
    session: &str,
    world: Uuid,
    query: &str,
    archive: Vec<u8>,
) -> Response<Body> {
    let bearer = format!("Bearer {session}");
    raw(
        hub,
        "PUT",
        &format!("/v1/cloud/worlds/{world}?name=My%20world{query}"),
        &[
            ("authorization", &bearer),
            ("content-type", "application/octet-stream"),
        ],
        archive,
    )
    .await
}

async fn list(hub: &TestHub, session: &str) -> Value {
    let response = hub
        .get_with("/v1/cloud/worlds", &format!("Bearer {session}"))
        .await;
    assert_eq!(response.status(), 200);
    body(response).await
}

async fn download(hub: &TestHub, session: &str, world: Uuid, backup: bool) -> Response<Body> {
    let query = if backup { "?backup=true" } else { "" };
    hub.get_with(
        &format!("/v1/cloud/worlds/{world}/archive{query}"),
        &format!("Bearer {session}"),
    )
    .await
}

#[tokio::test]
async fn an_account_that_is_not_an_admin_cannot_upload() {
    let hub = TestHub::start().await;
    let (_, session) = new_account(&hub, "Robin").await;
    let world = Uuid::new_v4();
    let response = upload(&hub, &session, world, "", archive(b"a world")).await;
    assert_eq!(response.status(), 403);
    assert_eq!(body(response).await["error"], "forbidden");
    let listed = list(&hub, &session).await;
    assert_eq!(listed["can_upload"], false);
    assert!(listed["worlds"].as_array().unwrap().is_empty());
    // and no session at all
    let response = raw(
        &hub,
        "PUT",
        &format!("/v1/cloud/worlds/{world}?name=w"),
        &[],
        archive(b"a world"),
    )
    .await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn a_world_goes_up_and_comes_back_and_its_last_archive_stays_as_a_backup() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    let world = Uuid::new_v4();
    let first = archive(b"the first state of the world");
    let response = upload(&hub, &session, world, "&device=desk", first.clone()).await;
    assert_eq!(response.status(), 201);
    let kept = body(response).await;
    assert_eq!(kept["revision"], 1);
    assert_eq!(kept["name"], "My world");
    assert_eq!(kept["device"], "desk");
    assert_eq!(kept["size"], first.len() as u64);
    assert!(kept["backup"].is_null());

    let listed = list(&hub, &session).await;
    assert_eq!(listed["can_upload"], true);
    assert_eq!(listed["worlds"][0]["id"], world.to_string());
    assert_eq!(listed["limits"]["used_bytes"], first.len() as u64);
    let response = download(&hub, &session, world, false).await;
    assert_eq!(response.status(), 200);
    assert_eq!(bytes(response).await, first);

    let second = archive(b"the world, played some more");
    let response = upload(&hub, &session, world, "&base=1", second.clone()).await;
    assert_eq!(response.status(), 200);
    let kept = body(response).await;
    assert_eq!(kept["revision"], 2);
    assert_eq!(kept["backup"]["revision"], 1);
    assert_eq!(
        bytes(download(&hub, &session, world, false).await).await,
        second
    );
    assert_eq!(
        bytes(download(&hub, &session, world, true).await).await,
        first
    );
    let listed = list(&hub, &session).await;
    assert_eq!(
        listed["limits"]["used_bytes"],
        (first.len() + second.len()) as u64,
        "the backup counts"
    );

    // the same archive again keeps the revision and the backup
    let response = upload(&hub, &session, world, "&base=2", second.clone()).await;
    assert_eq!(response.status(), 200);
    assert_eq!(body(response).await["revision"], 2);
    assert_eq!(
        bytes(download(&hub, &session, world, true).await).await,
        first
    );
}

#[tokio::test]
async fn an_upload_over_another_revision_is_a_conflict_until_the_player_chooses() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    let world = Uuid::new_v4();
    let cloud = archive(b"played on the laptop");
    assert_eq!(
        upload(&hub, &session, world, "", cloud.clone())
            .await
            .status(),
        201
    );
    assert_eq!(
        upload(&hub, &session, world, "&base=1", archive(b"laptop, later"))
            .await
            .status(),
        200
    );
    // a device that synced revision 1 and played since
    let mine = archive(b"played on the desktop");
    for query in ["&base=1", ""] {
        let response = upload(&hub, &session, world, query, mine.clone()).await;
        assert_eq!(response.status(), 409, "{query}");
        assert_eq!(body(response).await["error"], "cloud_conflict");
    }
    assert_ne!(
        bytes(download(&hub, &session, world, false).await).await,
        mine
    );
    // the player keeps this copy
    let response = upload(&hub, &session, world, "&base=1&force=true", mine.clone()).await;
    assert_eq!(response.status(), 200);
    assert_eq!(body(response).await["revision"], 3);
    assert_eq!(
        bytes(download(&hub, &session, world, false).await).await,
        mine
    );
}

#[tokio::test]
async fn the_cloud_refuses_what_passes_its_limits_and_what_is_no_archive() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    let small = archive(b"small");
    let room = small.len() as u64;
    hub.state.cloud.set_limits(Limits {
        max_world_bytes: room * 3,
        max_worlds: 2,
        max_total_bytes: room * 3,
        ..Limits::default()
    });
    // too large a world
    let big: Vec<u8> = archive(&(0..4096u32).flat_map(u32::to_le_bytes).collect::<Vec<_>>());
    assert!(big.len() as u64 > room * 3);
    let response = upload(&hub, &session, Uuid::new_v4(), "", big).await;
    assert_eq!(response.status(), 413);
    // not an archive
    let response = upload(&hub, &session, Uuid::new_v4(), "", b"plain text".to_vec()).await;
    assert_eq!(response.status(), 400);
    // too many worlds
    let first = Uuid::new_v4();
    assert_eq!(
        upload(&hub, &session, first, "", small.clone())
            .await
            .status(),
        201
    );
    let second = Uuid::new_v4();
    assert_eq!(
        upload(&hub, &session, second, "", small.clone())
            .await
            .status(),
        201
    );
    let response = upload(&hub, &session, Uuid::new_v4(), "", small.clone()).await;
    assert_eq!(response.status(), 403);
    assert_eq!(body(response).await["error"], "quota_reached");
    // too many bytes in all: a new revision keeps the one before as its backup
    let response = upload(&hub, &session, first, "&base=1", archive(b"bigger now")).await;
    assert_eq!(response.status(), 403);
    assert_eq!(body(response).await["error"], "quota_reached");
    // nothing refused was kept
    let listed = list(&hub, &session).await;
    assert_eq!(listed["worlds"].as_array().unwrap().len(), 2);
    assert_eq!(listed["limits"]["used_bytes"], room * 2);
}

#[tokio::test]
async fn uploads_are_limited_in_time() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    hub.state.cloud.set_limits(Limits {
        uploads: 1,
        ..Limits::default()
    });
    let world = Uuid::new_v4();
    assert_eq!(
        upload(&hub, &session, world, "", archive(b"once"))
            .await
            .status(),
        201
    );
    let response = upload(&hub, &session, world, "&base=1", archive(b"twice")).await;
    assert_eq!(response.status(), 429);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn an_account_reaches_its_own_worlds_only_and_deletes_them_whole() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    let (_, other) = new_account(&hub, "Robin").await;
    let world = Uuid::new_v4();
    assert_eq!(
        upload(&hub, &session, world, "", archive(b"mine"))
            .await
            .status(),
        201
    );
    assert_eq!(download(&hub, &other, world, false).await.status(), 404);
    let response = hub
        .send(
            "DELETE",
            &format!("/v1/cloud/worlds/{world}"),
            PEER,
            Some(&other),
            None,
        )
        .await;
    assert_eq!(response.status(), 404);
    assert_eq!(download(&hub, &session, world, false).await.status(), 200);

    let response = hub
        .send(
            "DELETE",
            &format!("/v1/cloud/worlds/{world}"),
            PEER,
            Some(&session),
            None,
        )
        .await;
    assert_eq!(response.status(), 204);
    assert_eq!(download(&hub, &session, world, false).await.status(), 404);
    assert!(list(&hub, &session).await["worlds"]
        .as_array()
        .unwrap()
        .is_empty());
}

/// Logs in on the account pages from the site and returns the `Cookie` header to send.
async fn account_cookie(hub: &TestHub, username: &str) -> String {
    let response = raw(
        hub,
        "POST",
        "/v1/account/session",
        &[
            ("origin", SITE),
            ("content-type", "application/json"),
            ("x-rustcraft-account", "1"),
        ],
        json!({"username": username, "password": PASSWORD})
            .to_string()
            .into_bytes(),
    )
    .await;
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_CREDENTIALS],
        "true"
    );
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("Secure"));
    set_cookie.split(';').next().unwrap().to_owned()
}

#[tokio::test]
async fn the_site_shows_a_player_their_account_and_worlds() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    let world = Uuid::new_v4();
    let kept = archive(b"a world");
    assert_eq!(
        upload(&hub, &session, world, "", kept.clone())
            .await
            .status(),
        201
    );
    let cookie = account_cookie(&hub, "Alex").await;
    let response = raw(
        &hub,
        "GET",
        "/v1/account/me",
        &[("origin", SITE), ("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 200);
    let me = body(response).await;
    assert_eq!(me["username"], "Alex");
    assert_eq!(me["staff"], true);
    assert!(me["admin_url"].as_str().unwrap().ends_with("/admin/"));
    assert_eq!(me["cloud"]["worlds"][0]["id"], world.to_string());

    let response = raw(
        &hub,
        "GET",
        &format!("/v1/account/worlds/{world}/archive"),
        &[("origin", SITE), ("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 200);
    assert!(response.headers().contains_key(header::CONTENT_DISPOSITION));
    assert_eq!(bytes(response).await, kept);

    // a deletion without the header is refused, as one from another site
    let path = format!("/v1/account/worlds/{world}");
    let response = raw(
        &hub,
        "DELETE",
        &path,
        &[("origin", SITE), ("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 403);
    let response = raw(
        &hub,
        "DELETE",
        &path,
        &[
            ("origin", "https://evil.example"),
            ("cookie", &cookie),
            ("x-rustcraft-account", "1"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 403);
    let response = raw(
        &hub,
        "DELETE",
        &path,
        &[
            ("origin", SITE),
            ("cookie", &cookie),
            ("x-rustcraft-account", "1"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 204);
    assert_eq!(download(&hub, &session, world, false).await.status(), 404);

    // logged out, the cookie is no longer taken
    let response = raw(
        &hub,
        "DELETE",
        "/v1/account/session",
        &[
            ("origin", SITE),
            ("cookie", &cookie),
            ("x-rustcraft-account", "1"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 204);
    let response = raw(
        &hub,
        "GET",
        "/v1/account/me",
        &[("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn the_account_cookie_and_the_game_session_are_not_interchangeable() {
    let hub = TestHub::start().await;
    let (_, session) = new_account(&hub, "Robin").await;
    let cookie = account_cookie(&hub, "Robin").await;
    // a player that is no admin logs in on the site, and is no staff there
    let response = raw(
        &hub,
        "GET",
        "/v1/account/me",
        &[("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    let me = body(response).await;
    assert_eq!(me["staff"], false);
    assert!(me["admin_url"].is_null());
    // the game's token on the account routes
    let bearer = format!("Bearer {session}");
    let response = raw(
        &hub,
        "GET",
        "/v1/account/me",
        &[("authorization", &bearer)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 401);
    // the account's cookie on the game's routes and on the web admin's
    let response = raw(
        &hub,
        "GET",
        "/v1/cloud/worlds",
        &[("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 401);
    let admin_cookie = cookie.replace("__Host-rustcraft-account", "__Host-rustcraft-admin");
    let response = raw(
        &hub,
        "GET",
        "/v1/admin/me",
        &[("cookie", &admin_cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn a_wrong_password_on_the_site_is_refused() {
    let hub = TestHub::start().await;
    new_account(&hub, "Robin").await;
    let response = raw(
        &hub,
        "POST",
        "/v1/account/session",
        &[
            ("origin", SITE),
            ("content-type", "application/json"),
            ("x-rustcraft-account", "1"),
        ],
        json!({"username": "Robin", "password": "not the password at all"})
            .to_string()
            .into_bytes(),
    )
    .await;
    assert_eq!(response.status(), 401);
    assert!(!response.headers().contains_key(header::SET_COOKIE));
}

#[tokio::test]
async fn deleting_an_account_deletes_its_worlds() {
    let hub = TestHub::start().await;
    let session = new_admin(&hub, "Alex").await;
    let account: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE username = 'Alex'")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    let world = Uuid::new_v4();
    assert_eq!(
        upload(&hub, &session, world, "", archive(b"a world"))
            .await
            .status(),
        201
    );
    let folder = hub
        .state
        .cloud
        .dir
        .as_ref()
        .unwrap()
        .join(account.to_string());
    assert!(folder.exists());
    let response = hub
        .send(
            "DELETE",
            "/v1/me",
            PEER,
            Some(&session),
            Some(json!({"password": PASSWORD})),
        )
        .await;
    assert_eq!(response.status(), 204);
    assert!(!folder.exists());
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM cloud_worlds WHERE account_id = $1")
        .bind(account)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

/// A sign-up on the site, from [`SITE`].
async fn site_sign_up(hub: &TestHub, username: &str, password: &str) -> Response<Body> {
    raw(
        hub,
        "POST",
        "/v1/account/signup",
        &[
            ("origin", SITE),
            ("content-type", "application/json"),
            ("x-rustcraft-account", "1"),
        ],
        json!({"username": username, "password": password})
            .to_string()
            .into_bytes(),
    )
    .await
}

#[tokio::test]
async fn an_account_made_on_the_site_is_logged_in_there_and_plays_in_the_game() {
    let hub = TestHub::start().await;
    let response = site_sign_up(&hub, "Robin", PASSWORD).await;
    assert_eq!(response.status(), 201);
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("Secure"));
    let cookie = set_cookie.split(';').next().unwrap().to_owned();
    let created = body(response).await;
    assert!(!created["recovery_code"].as_str().unwrap().is_empty());

    let response = raw(
        &hub,
        "GET",
        "/v1/account/me",
        &[("origin", SITE), ("cookie", &cookie)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 200);
    assert_eq!(body(response).await["username"], "Robin");
    // the same name and password log in to the game
    let response = hub
        .send(
            "POST",
            "/v1/sessions",
            PEER,
            None,
            Some(json!({"username": "Robin", "password": PASSWORD})),
        )
        .await;
    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn the_site_refuses_a_taken_name_or_a_weak_password_as_the_game_does() {
    let hub = TestHub::start().await;
    new_account(&hub, "Robin").await;
    for (username, password) in [("robin", PASSWORD), ("Sam", "short")] {
        let response = site_sign_up(&hub, username, password).await;
        assert!(response.status().is_client_error(), "{username}");
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        let game = hub
            .send(
                "POST",
                "/v1/accounts",
                PEER,
                None,
                Some(json!({"username": username, "password": password})),
            )
            .await;
        let (site, game) = (body(response).await, body(game).await);
        assert_eq!(site["error"], game["error"], "{username}");
    }
}

#[tokio::test]
async fn sign_ups_on_the_site_count_with_those_of_the_game() {
    let hub = TestHub::start().await;
    // the game signs up from the address of the site's requests until the hub refuses
    let mut refused = false;
    for i in 0..1000 {
        let response = hub
            .send(
                "POST",
                "/v1/accounts",
                PEER,
                None,
                Some(json!({"username": format!("player{i}"), "password": PASSWORD})),
            )
            .await;
        if response.status() == 429 {
            refused = true;
            break;
        }
        assert_eq!(response.status(), 201);
    }
    assert!(refused, "the game's sign-ups were never limited");
    let response = site_sign_up(&hub, "Latecomer", PASSWORD).await;
    assert_eq!(response.status(), 429);
    assert!(!response.headers().contains_key(header::SET_COOKIE));
}

#[tokio::test]
async fn a_sign_up_from_another_site_is_refused() {
    let hub = TestHub::start().await;
    let response = raw(
        &hub,
        "POST",
        "/v1/account/signup",
        &[
            ("origin", "https://evil.example"),
            ("content-type", "application/json"),
            ("x-rustcraft-account", "1"),
        ],
        json!({"username": "Robin", "password": PASSWORD})
            .to_string()
            .into_bytes(),
    )
    .await;
    assert_eq!(response.status(), 403);
}
