//! The web admin's Machine page: the machine's probe (missing, or a fake one on a socket), the
//! deploy and the rollback asked of the updater, and the start of a world by an admin.

mod common;

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    body::Body,
    extract::{ConnectInfo, Path},
    http::{header, Request as HttpRequest, Response},
    routing::get,
    Json, Router,
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_agent_protocol::Request;
use rustcraft_hub::{admin, config::RoleArg, machine::Probe, router, update::Updates};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

async fn new_account(hub: &TestHub, username: &str) -> Uuid {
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
    body(response).await["account"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// An admin's account, and the `Cookie` header of its session.
async fn new_admin(hub: &TestHub, username: &str) -> (Uuid, String) {
    let id = new_account(hub, username).await;
    admin::grant(&hub.state.db, username, RoleArg::Admin, None)
        .await
        .unwrap();
    let response = call(
        hub,
        "POST",
        "/v1/admin/session",
        None,
        Some(json!({"username": username, "password": PASSWORD})),
    )
    .await;
    assert_eq!(response.status(), 200);
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    (id, set_cookie.split(';').next().unwrap().to_owned())
}

async fn call(
    hub: &TestHub,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    json: Option<Value>,
) -> Response<Body> {
    let mut request = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header("x-rustcraft-admin", "1");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let mut request = match json {
        Some(json) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    hub.app.clone().oneshot(request).await.unwrap()
}

async fn last_audit(hub: &TestHub) -> (String, String, Option<Uuid>, Value) {
    sqlx::query_as("SELECT actor, action, account_id, details FROM audit_log ORDER BY id DESC")
        .fetch_one(&hub.state.db)
        .await
        .unwrap()
}

/// A folder of the test, removed with it.
struct Dir(PathBuf);

impl Dir {
    fn new(prefix: &str) -> Self {
        // short: a socket's path has 108 bytes at most
        let id = Uuid::new_v4().simple().to_string();
        let path = std::env::temp_dir().join(format!("{prefix}-{}", &id[..12]));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn without_its_probe_the_machine_page_says_it_is_not_installed() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "boss").await;
    assert_eq!(
        call(&hub, "GET", "/v1/admin/machine", None, None)
            .await
            .status(),
        401
    );
    let page = body(call(&hub, "GET", "/v1/admin/machine", Some(&cookie), None).await).await;
    assert_eq!(page["probe"]["installed"], false);
    assert_eq!(page["probe"]["overview"], Value::Null);
    assert_eq!(page["hub"]["updates"], false);
    assert_eq!(page["workflows"], json!([]));
    let volumes = body(
        call(
            &hub,
            "GET",
            "/v1/admin/machine/volumes",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(volumes["installed"], false);
    let logs = call(
        &hub,
        "GET",
        "/v1/admin/machine/logs/rustcraft-hub-hub-1",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(logs.status(), 404);
    assert!(body(logs).await["message"]
        .as_str()
        .unwrap()
        .contains("not installed"));
    // the Pulse has nothing of the machine to say
    let pulse = body(call(&hub, "GET", "/v1/admin/pulse", Some(&cookie), None).await).await;
    assert!(pulse["attention"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["kind"] != "disk_full" && item["kind"] != "backup_old"));
}

/// A probe on a socket of `dir`: a disk 90 % full, a daily dump 2 days old, and logs that tell
/// which container and query they were asked with.
async fn fake_probe(dir: &Dir) -> PathBuf {
    let socket = dir.0.join("probe.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let old = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - 48 * 3600;
    let app = Router::new()
        .route(
            "/v1/overview",
            get(move || async move {
                Json(json!({
                    "host": {"disk": {"path": "/var/lib/docker", "total": 100, "available": 10}},
                    "containers": [{"name": "rustcraft-hub-hub-1"}],
                    "backups": {"dir": "/b", "files": [{"name": "hub-2026-12-01.dump",
                        "kind": "daily", "size": 9, "modified": old}], "error": null},
                }))
            }),
        )
        .route(
            "/v1/logs/{name}",
            get(
                |Path(name): Path<String>, query: axum::extract::RawQuery| async move {
                    Json(json!({"container": name, "query": query.0, "lines": []}))
                },
            ),
        );
    tokio::spawn(async move { axum::serve(listener, app).await });
    socket
}

#[tokio::test]
async fn the_probe_s_answers_reach_the_page_and_the_pulse() {
    let mut hub = TestHub::start().await;
    let dir = Dir::new("hp");
    let socket = fake_probe(&dir).await;
    hub.state.probe = Arc::new(Probe::new(Some(socket)));
    hub.app = router(hub.state.clone());
    let (_, cookie) = new_admin(&hub, "boss").await;

    let page = body(call(&hub, "GET", "/v1/admin/machine", Some(&cookie), None).await).await;
    assert_eq!(page["probe"]["installed"], true);
    assert_eq!(
        page["probe"]["overview"]["containers"][0]["name"],
        "rustcraft-hub-hub-1"
    );

    // the query goes through encoded; a name outside the project never reaches the probe
    let logs = body(
        call(
            &hub,
            "GET",
            "/v1/admin/machine/logs/rustcraft-hub-hub-1?tail=50&level=warn&q=a%20b%26c",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(logs["container"], "rustcraft-hub-hub-1");
    assert_eq!(logs["query"], "tail=50&level=warn&q=a+b%26c");
    for name in ["caddy", "rustcraft-hub-..", "rustcraft-other"] {
        let refused = call(
            &hub,
            "GET",
            &format!("/v1/admin/machine/logs/{name}"),
            Some(&cookie),
            None,
        )
        .await;
        assert_eq!(refused.status(), 404, "{name}");
    }
    let unknown = call(
        &hub,
        "GET",
        "/v1/admin/machine/logs/rustcraft-hub-hub-1?follow=1",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(unknown.status(), 400);

    let pulse = body(call(&hub, "GET", "/v1/admin/pulse", Some(&cookie), None).await).await;
    let kinds: Vec<&str> = pulse["attention"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"disk_full"), "{kinds:?}");
    assert!(kinds.contains(&"backup_old"), "{kinds:?}");
}

/// A test hub with an update folder of its own, its `request/` made as the machine makes it.
async fn hub_with_updates() -> (TestHub, Dir) {
    let mut hub = TestHub::start().await;
    let dir = Dir::new("hub-update");
    std::fs::create_dir(dir.0.join("request")).unwrap();
    hub.state.updates = Some(Arc::new(Updates::new(dir.0.clone())));
    hub.app = router(hub.state.clone());
    (hub, dir)
}

#[tokio::test]
async fn an_admin_deploys_main_from_the_page() {
    let (hub, dir) = hub_with_updates().await;
    let (boss, cookie) = new_admin(&hub, "boss").await;
    let response = call(
        &hub,
        "POST",
        "/v1/admin/machine/update",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(response.status(), 202);
    let id = body(response).await["id"].as_str().unwrap().to_owned();
    let request: Value =
        serde_json::from_slice(&std::fs::read(dir.0.join("request/update")).unwrap()).unwrap();
    assert_eq!(request, json!({"id": id}));
    let (actor, action, account, details) = last_audit(&hub).await;
    assert_eq!(
        (actor.as_str(), action.as_str(), account),
        ("admin:boss", "hub_update_requested", Some(boss))
    );
    assert_eq!(details["id"], id);
    let page = body(call(&hub, "GET", "/v1/admin/machine", Some(&cookie), None).await).await;
    assert_eq!(page["hub"]["busy"], true);
    // one at a time, the rollback too
    let again = call(
        &hub,
        "POST",
        "/v1/admin/machine/update",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(again.status(), 409);
}

#[tokio::test]
async fn a_rollback_is_asked_by_an_admin_who_types_the_word() {
    let (hub, dir) = hub_with_updates().await;
    let (boss, cookie) = new_admin(&hub, "boss").await;
    let rollback = |cookie: Option<String>, word: &'static str| {
        let hub = &hub;
        async move {
            call(
                hub,
                "POST",
                "/v1/admin/machine/rollback",
                cookie.as_deref(),
                Some(json!({"confirm": word})),
            )
            .await
        }
    };
    let rollback_file = dir.0.join("request/rollback");

    // a player is no admin: no session of the web admin, and no rollback
    new_account(&hub, "player").await;
    let player = call(
        &hub,
        "POST",
        "/v1/admin/session",
        None,
        Some(json!({"username": "player", "password": PASSWORD})),
    )
    .await;
    assert_eq!(player.status(), 403);
    assert_eq!(rollback(None, "rollback").await.status(), 401);

    // nothing kept to go back to
    let none = rollback(Some(cookie.clone()), "rollback").await;
    assert_eq!(none.status(), 400);
    assert!(body(none).await["message"]
        .as_str()
        .unwrap()
        .contains("No previous version"));

    let previous = "ab".repeat(20);
    let built = "cd".repeat(20);
    std::fs::write(dir.0.join("previous"), format!("{previous}\n")).unwrap();
    std::fs::write(dir.0.join("built"), format!("{built}\n")).unwrap();
    let page = body(call(&hub, "GET", "/v1/admin/machine", Some(&cookie), None).await).await;
    assert_eq!(page["hub"]["previous"], previous.as_str());

    // the word, or nothing
    let wrong = rollback(Some(cookie.clone()), "yes").await;
    assert_eq!(wrong.status(), 400);
    assert!(!rollback_file.exists());

    let response = rollback(Some(cookie.clone()), "rollback").await;
    assert_eq!(response.status(), 202);
    let id = body(response).await["id"].as_str().unwrap().to_owned();
    let request: Value = serde_json::from_slice(&std::fs::read(&rollback_file).unwrap()).unwrap();
    assert_eq!(request, json!({"id": id}));
    assert!(!dir.0.join("request/update").exists());
    let (actor, action, account, details) = last_audit(&hub).await;
    assert_eq!(
        (actor.as_str(), action.as_str(), account),
        ("admin:boss", "hub_rollback_requested", Some(boss))
    );
    assert_eq!(details["id"], id);
    assert_eq!(details["to"], previous.as_str());
    assert_eq!(details["from"], built.as_str());

    // asked and not picked up: the hub is busy, and its worlds wait
    assert!(hub.state.updates.as_deref().unwrap().busy());
    assert_eq!(
        rollback(Some(cookie.clone()), "rollback").await.status(),
        409
    );
    let deploy = call(
        &hub,
        "POST",
        "/v1/admin/machine/update",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(deploy.status(), 409);
}

/// A world of `owner`, or an instance of the official server (which has no owner).
async fn world(hub: &TestHub, owner: Uuid, kind: &str, state: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO realms (id, kind, name, owner_id, state, game) \
         VALUES ($1, $2, 'Home', CASE WHEN $2 = 'hosted' THEN $3 END, $4, \
             CASE WHEN $2 = 'game' THEN 'floor' END)",
    )
    .bind(id)
    .bind(kind)
    .bind(owner)
    .bind(state)
    .execute(&hub.state.db)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn an_admin_starts_a_stopped_world_and_it_is_audited() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "boss").await;
    let alex = new_account(&hub, "alex").await;
    let home = world(&hub, alex, "hosted", "stopped").await;

    let start = |id: Uuid| {
        let hub = &hub;
        let cookie = cookie.clone();
        async move {
            call(
                hub,
                "POST",
                &format!("/v1/admin/realms/{id}/start"),
                Some(&cookie),
                None,
            )
            .await
        }
    };
    assert_eq!(
        call(
            &hub,
            "POST",
            &format!("/v1/admin/realms/{home}/start"),
            None,
            None
        )
        .await
        .status(),
        401
    );

    assert_eq!(start(home).await.status(), 202);
    assert!(hub
        .agent
        .requests()
        .iter()
        .any(|request| matches!(request, Request::Start { realm, .. } if *realm == home)));
    let state: String = sqlx::query_scalar("SELECT state FROM realms WHERE id = $1")
        .bind(home)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(state, "starting");
    let (actor, action, account, details) = last_audit(&hub).await;
    assert_eq!(
        (actor.as_str(), action.as_str(), account),
        ("admin:boss", "realm_started", Some(alex))
    );
    assert_eq!(details["realm_id"], home.to_string());

    // a world that runs already, an instance of the official server, an unknown world
    assert_eq!(start(home).await.status(), 400);
    let instance = world(&hub, alex, "game", "stopped").await;
    assert_eq!(start(instance).await.status(), 400);
    assert_eq!(start(Uuid::new_v4()).await.status(), 404);
}

#[tokio::test]
async fn the_machine_page_tells_its_worlds_slots_and_what_it_sent_today() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "boss").await;
    let alex = new_account(&hub, "alex").await;
    let home = world(&hub, alex, "hosted", "stopped").await;
    let gone = world(&hub, alex, "hosted", "archived").await;

    // before the probe tells the network: nothing sent is known
    let page = body(call(&hub, "GET", "/v1/admin/machine", Some(&cookie), None).await).await;
    assert_eq!(page["traffic"]["sent"], Value::Null);
    assert!(page["traffic"]["since"].as_i64().unwrap() > 0);
    assert_eq!(
        page["slots"],
        json!({"realms": hub.state.realms.max_running, "official": hub.state.realms.network_max_running})
    );
    let worlds = page["worlds"].as_array().unwrap();
    assert_eq!(worlds.len(), 1, "an archived world runs no container");
    assert_eq!(worlds[0]["container"], format!("rustcraft-realm-{home}"));
    assert_eq!(worlds[0]["kind"], "hosted");
    assert_eq!(worlds[0]["name"], "Home");
    assert_ne!(worlds[0]["id"], gone.to_string());

    // two minutes of today, and one of yesterday that does not count
    for (at, sent, relayed, gateway) in [
        ("0 minutes", 1000_i64, 10_i64, 20_i64),
        ("1 minute", 500, 5, 2),
        ("-1 minute", 7000, 70, 700),
    ] {
        sqlx::query(
            "INSERT INTO metrics_minute (at, official, realm, invite_host, invite_guest, \
                 realms_running, network_running, relay_bytes, memory_used, net_sent, sessions, \
                 gateway_open, gateway_bytes) \
             VALUES (date_trunc('day', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' \
                 + $1::interval, 0, 0, 0, 0, 0, 0, $3, NULL, $2, 0, 1, $4)",
        )
        .bind(at)
        .bind(sent)
        .bind(relayed)
        .bind(gateway)
        .execute(&hub.state.db)
        .await
        .unwrap();
    }
    let page = body(call(&hub, "GET", "/v1/admin/machine", Some(&cookie), None).await).await;
    assert_eq!(page["traffic"]["sent"], 1500);
    assert_eq!(page["traffic"]["relayed"], 15);
    assert_eq!(page["traffic"]["gateway"], 22);
}
