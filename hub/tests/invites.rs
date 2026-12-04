//! The Friend invites page of the web admin (`/v1/admin/invites`): what it reads, its limits
//! and ending an invite; and the routes of `/v1/hosting` as they count for it.

mod common;

use std::{net::SocketAddr, time::Instant};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request as HttpRequest, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    hosting::{limits, Limits, Relay, RelayConfig},
};
use rustcraft_protocol::relay::{Packet, RelayToken};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// Signs up: the account id and its game session.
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

async fn new_staff(hub: &TestHub, username: &str, role: RoleArg) -> String {
    new_account(hub, username).await;
    admin::grant(&hub.state.db, username, role, None)
        .await
        .unwrap();
    let mut request = HttpRequest::post("/v1/admin/session")
        .header("x-rustcraft-admin", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"username": username, "password": PASSWORD}).to_string(),
        ))
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    let response = hub.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    set_cookie.split(';').next().unwrap().to_owned()
}

async fn admin_call(
    hub: &TestHub,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    json: Option<Value>,
) -> (u16, Value) {
    let mut request = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header("x-rustcraft-admin", "1");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let request = match json {
        Some(json) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = hub.app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    (status, body(response).await)
}

/// `POST /v1/hosting` for the session `token`: its status and answer.
async fn open(hub: &TestHub, token: &str) -> (u16, Value) {
    let response = hub
        .send("POST", "/v1/hosting", PEER, Some(token), None)
        .await;
    let status = response.status().as_u16();
    (status, body(response).await)
}

async fn join(hub: &TestHub, token: &str, code: &str) -> (u16, Value) {
    let response = hub
        .send(
            "POST",
            "/v1/hosting/join",
            PEER,
            Some(token),
            Some(json!({"code": code})),
        )
        .await;
    let status = response.status().as_u16();
    (status, body(response).await)
}

/// The guest of `token` sends its first packet, from `port`.
fn arrive(hub: &TestHub, guest: &Value, port: u16) {
    let token: RelayToken = serde_json::from_value(guest["guest_token"].clone()).unwrap();
    let data = Packet::data(token, &[1, 2, 3]).encode().unwrap();
    hub.state.relay.with_sessions(|s| {
        s.route(
            SocketAddr::from(([203, 0, 113, 7], port)),
            &data,
            Instant::now(),
        )
    });
}

/// The host's `Hello`, so that its guests' packets go somewhere.
fn hello(hub: &TestHub, opened: &Value) {
    let token: RelayToken = serde_json::from_value(opened["host_token"].clone()).unwrap();
    let data = Packet::control(token, rustcraft_protocol::relay::PacketKind::Hello)
        .encode()
        .unwrap();
    hub.state.relay.with_sessions(|s| {
        s.route(
            SocketAddr::from(([203, 0, 113, 8], 1000)),
            &data,
            Instant::now(),
        )
    });
}

async fn audit(hub: &TestHub, action: &str) -> Vec<(String, Option<Uuid>, Value)> {
    sqlx::query_as("SELECT actor, account_id, details FROM audit_log WHERE action = $1 ORDER BY id")
        .bind(action)
        .fetch_all(&hub.state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_admin_reads_the_invites_with_their_friends_and_never_a_code() {
    let hub = TestHub::start_with_relay().await;
    let admin = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let moderator = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let (tob, tob_session) = new_account(&hub, "tob").await;
    let (ines, ines_session) = new_account(&hub, "ines").await;
    let (ravi, ravi_session) = new_account(&hub, "ravi").await;

    let (status, opened) = open(&hub, &tob_session).await;
    assert_eq!(status, 200, "{opened}");
    let code = opened["code"].as_str().unwrap().to_owned();
    hello(&hub, &opened);
    let (status, guest) = join(&hub, &ines_session, &code).await;
    assert_eq!(status, 200);
    arrive(&hub, &guest, 2000);
    // ravi has a token but has not come yet
    assert_eq!(join(&hub, &ravi_session, &code).await.0, 200);
    // a wrong code is counted
    assert_eq!(join(&hub, &ravi_session, "ZZZ-ZZZ").await.0, 404);

    assert_eq!(
        admin_call(&hub, "GET", "/v1/admin/invites", None, None)
            .await
            .0,
        401
    );
    assert_eq!(
        admin_call(&hub, "GET", "/v1/admin/invites", Some(&moderator), None)
            .await
            .0,
        403
    );
    let (status, page) = admin_call(&hub, "GET", "/v1/admin/invites", Some(&admin), None).await;
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["enabled"], true);
    assert_eq!(page["address"], common::RELAY_PUBLIC);
    let text = page.to_string();
    let bare = code.replace('-', "");
    // nor half of it, unless that half is digits only, which numbers of the page may hold
    for secret in [code.as_str(), bare.as_str(), &bare[..3], &bare[3..]] {
        if secret.bytes().any(|b| b.is_ascii_alphabetic()) {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
    let invite = &page["invites"][0];
    assert_eq!(invite["host_id"], json!(tob));
    assert_eq!(invite["host"], "tob");
    assert!(invite["heard_at"].as_i64().is_some());
    assert!(invite["bytes"].as_u64().unwrap() > 0);
    let friends = invite["friends"].as_array().unwrap();
    assert_eq!(friends.len(), 2);
    assert_eq!(friends[0]["account_id"], json!(ines));
    assert_eq!(friends[0]["username"], "ines");
    assert!(friends[0]["arrived_at"].as_i64().is_some());
    assert_eq!(friends[1]["account_id"], json!(ravi));
    assert_eq!(friends[1]["arrived_at"], Value::Null);
    assert_eq!(page["tiles"]["open"], 1);
    assert_eq!(page["tiles"]["max_sessions"], 50);
    assert_eq!(page["tiles"]["hosts"], 1);
    assert_eq!(page["tiles"]["friends"], 1);
    assert_eq!(page["tiles"]["relayed_today"], 0);
    assert_eq!(page["refused"]["unknown_code"], 1);
    assert_eq!(page["refused"]["session_full"], 0);
    assert_eq!(page["week"]["days"], 7);
    assert_eq!(page["week"]["by_day"].as_array().unwrap().len(), 7);
    assert_eq!(page["limits"]["current"]["max_guests"], 4);
    assert_eq!(page["limits"]["current"], page["limits"]["defaults"]);
    assert_eq!(page["limits"]["updated_by"], Value::Null);
    assert_eq!(page["limits"]["bounds"]["max_guests"], json!([1, 4]));
}

#[tokio::test]
async fn the_limits_change_while_the_relay_runs_and_a_pause_refuses_new_invites() {
    let hub = TestHub::start_with_relay().await;
    let admin = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let moderator = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let (_, tob_session) = new_account(&hub, "tob").await;
    let (_, ines_session) = new_account(&hub, "ines").await;
    let (_, ravi_session) = new_account(&hub, "ravi").await;
    let defaults = hub.state.relay.defaults();

    let wrong = json!({"paused": false, "max_sessions": 50, "max_guests": 5,
        "rate_kib": 1024, "idle_secs": 60});
    let (status, error) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/invites/limits",
        Some(&admin),
        Some(wrong),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(error["message"], "Friends per world are 1 to 4.");
    let one_friend = json!({"paused": false, "max_sessions": 10, "max_guests": 1,
        "rate_kib": 512, "idle_secs": 120});
    assert_eq!(
        admin_call(
            &hub,
            "PUT",
            "/v1/admin/invites/limits",
            Some(&moderator),
            Some(one_friend.clone())
        )
        .await
        .0,
        403
    );
    let (status, view) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/invites/limits",
        Some(&admin),
        Some(one_friend.clone()),
    )
    .await;
    assert_eq!(status, 200, "{view}");
    assert_eq!(view["current"], one_friend);
    assert_eq!(view["defaults"], serde_json::to_value(defaults).unwrap());
    assert_eq!(view["updated_by"], "admin:Ada");
    let set = audit(&hub, "relay_limits_set").await;
    assert_eq!(set.len(), 1);
    assert_eq!(set[0].0, "admin:Ada");
    assert_eq!(set[0].2["before"], serde_json::to_value(defaults).unwrap());
    assert_eq!(set[0].2["after"], one_friend);

    // in force at once: one friend per world
    let (_, opened) = open(&hub, &tob_session).await;
    let code = opened["code"].as_str().unwrap().to_owned();
    assert_eq!(join(&hub, &ines_session, &code).await.0, 200);
    let (status, full) = join(&hub, &ravi_session, &code).await;
    assert_eq!(status, 503, "{full}");

    // and kept: a hub that starts again takes them
    let restarted = Relay::new(Some(RelayConfig {
        public: "relay.example:24000".into(),
        max_sessions: 50,
    }));
    limits::load(&hub.state.db, &restarted).await.unwrap();
    assert_eq!(
        serde_json::to_value(restarted.with_sessions(|s| s.limits())).unwrap(),
        one_friend
    );

    // the pause: no new invite, the one open goes on
    let mut paused = one_friend.clone();
    paused["paused"] = json!(true);
    let (status, _) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/invites/limits",
        Some(&admin),
        Some(paused),
    )
    .await;
    assert_eq!(status, 200);
    let (status, refused) = open(&hub, &ravi_session).await;
    assert_eq!(status, 503);
    assert_eq!(refused["error"], "relay_unavailable");
    let (status, again) = open(&hub, &tob_session).await;
    assert_eq!(status, 503, "{again}");
    let (_, page) = admin_call(&hub, "GET", "/v1/admin/invites", Some(&admin), None).await;
    assert_eq!(page["tiles"]["open"], 1, "tob's invite goes on");
    assert_eq!(page["refused"]["paused"], 2);
    assert_eq!(page["refused"]["session_full"], 1);
    let (status, _) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/invites/limits",
        Some(&admin),
        Some(one_friend),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(open(&hub, &ravi_session).await.0, 200);
    assert_eq!(audit(&hub, "relay_paused").await.len(), 1);
    assert_eq!(audit(&hub, "relay_resumed").await.len(), 1);
    assert_eq!(audit(&hub, "relay_limits_set").await.len(), 1);
}

#[tokio::test]
async fn an_admin_ends_an_invite_and_the_host_plays_on_alone() {
    let hub = TestHub::start_with_relay().await;
    let admin = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let moderator = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let (tob, tob_session) = new_account(&hub, "tob").await;
    let (_, ines_session) = new_account(&hub, "ines").await;
    let (_, opened) = open(&hub, &tob_session).await;
    hello(&hub, &opened);
    let (_, guest) = join(&hub, &ines_session, opened["code"].as_str().unwrap()).await;
    arrive(&hub, &guest, 2000);

    let path = format!("/v1/admin/invites/{tob}/end");
    assert_eq!(
        admin_call(&hub, "POST", &path, Some(&moderator), None)
            .await
            .0,
        403
    );
    let (status, ended) = admin_call(&hub, "POST", &path, Some(&admin), None).await;
    assert_eq!(status, 200, "{ended}");
    assert!(!hub.state.relay.with_sessions(|s| s.is_open(tob)));
    let rows = audit(&hub, "invite_ended").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "admin:Ada");
    assert_eq!(rows[0].1, Some(tob));
    assert_eq!(rows[0].2["friends"], 1);
    // nothing left to end
    assert_eq!(
        admin_call(&hub, "POST", &path, Some(&admin), None).await.0,
        404
    );
    assert_eq!(
        admin_call(
            &hub,
            "POST",
            "/v1/admin/invites/nobody/end",
            Some(&admin),
            None
        )
        .await
        .0,
        404
    );
    // the host may invite again
    assert_eq!(open(&hub, &tob_session).await.0, 200);
    let limits: Limits = hub.state.relay.with_sessions(|s| s.limits());
    assert!(!limits.paused);
}
