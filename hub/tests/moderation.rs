//! The moderation of the official network: mutes in the realms' config, the players' reports,
//! and the web admin's Network page.

mod common;

use std::net::SocketAddr;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request as HttpRequest, Response},
};
use common::{TestHub, BASE_PORT};
use http_body_util::BodyExt;
use rustcraft_agent_protocol::Request;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    network::{self, moderation::REPORTS_PER_HOUR},
    realms::monitor::{self, Timings},
};
use serde_json::{json, Value};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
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

/// A request of the web admin, with its header and the cookie when given.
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
    let response = hub.app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    (status, body(response).await)
}

/// A new admin, logged in to the web admin: its id and the `Cookie` header to send.
async fn new_admin(hub: &TestHub, username: &str) -> (Uuid, String) {
    let (id, _) = new_account(hub, username).await;
    admin::grant(&hub.state.db, username, RoleArg::Admin, None)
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
    (id, set_cookie.split(';').next().unwrap().to_owned())
}

fn token_of(hub: &TestHub, id: Uuid) -> String {
    hub.agent
        .requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            Request::Start { realm, token, .. } if realm == id => Some(token),
            _ => None,
        })
        .expect("the realm was started")
}

/// A call of a realm's server, with the realm token of `realm`.
async fn realm_call(
    hub: &TestHub,
    method: &str,
    path: &str,
    realm: Uuid,
    json: Option<Value>,
) -> (u16, Value) {
    let request = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Realm {}", token_of(hub, realm)));
    let request = match json {
        Some(json) => request
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = hub.app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    (status, body(response).await)
}

/// Starts a lobby and makes it run with `players`.
async fn running_lobby(hub: &TestHub, players: u32) -> Uuid {
    let (lobby, _) = network::start_instance(&hub.state, None).await.unwrap();
    let slot: i16 = sqlx::query_scalar("SELECT slot FROM realms WHERE id = $1")
        .bind(lobby)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    hub.probe.answer(slot as u16, Some(players));
    let now = OffsetDateTime::now_utc();
    monitor::check_starting(&hub.state, &Timings::default(), now)
        .await
        .unwrap();
    monitor::check_running(&hub.state, &Timings::default(), now)
        .await
        .unwrap();
    lobby
}

async fn muted_in_config(hub: &TestHub, realm: Uuid) -> Value {
    let (status, config) = realm_call(
        hub,
        "GET",
        &format!("/v1/realms/{realm}/config"),
        realm,
        None,
    )
    .await;
    assert_eq!(status, 200);
    config.get("muted").cloned().unwrap_or(json!([]))
}

/// The last audit row: (actor, action, account).
async fn last_audit(hub: &TestHub) -> (String, String, Option<Uuid>) {
    sqlx::query_as("SELECT actor, action, account_id FROM audit_log ORDER BY id DESC LIMIT 1")
        .fetch_one(&hub.state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_muted_account_is_in_the_config_of_the_network_s_realms_until_unmuted() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 1).await;
    assert_eq!(muted_in_config(&hub, lobby).await, json!([]));

    // Muted by name, with a reason
    let (status, _) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/network/mutes/sam",
        Some(&cookie),
        Some(json!({"reason": "  spam  "})),
    )
    .await;
    assert_eq!(status, 204);
    assert_eq!(muted_in_config(&hub, lobby).await, json!([sam]));
    assert_eq!(
        last_audit(&hub).await,
        (
            "admin:Ada".to_owned(),
            "network_muted".to_owned(),
            Some(sam)
        )
    );
    let (_, list) = admin_call(&hub, "GET", "/v1/admin/network/mutes", Some(&cookie), None).await;
    let mutes = list["mutes"].as_array().unwrap();
    assert_eq!(mutes.len(), 1);
    assert_eq!(mutes[0]["account"], json!({"id": sam, "username": "Sam"}));
    assert_eq!(mutes[0]["reason"], "spam");
    assert_eq!(mutes[0]["muted_by"], "admin:Ada");

    // Twice is refused, as is an account that does not exist, and a reason too long
    let path = format!("/v1/admin/network/mutes/{sam}");
    let (status, _) = admin_call(&hub, "PUT", &path, Some(&cookie), Some(json!({}))).await;
    assert_eq!(status, 400);
    let (status, _) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/network/mutes/nobody",
        Some(&cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, 404);
    new_account(&hub, "Lee").await;
    let (status, _) = admin_call(
        &hub,
        "PUT",
        "/v1/admin/network/mutes/Lee",
        Some(&cookie),
        Some(json!({"reason": "x".repeat(201)})),
    )
    .await;
    assert_eq!(status, 400);

    // Without a session, nothing
    let (status, _) = admin_call(&hub, "GET", "/v1/admin/network/mutes", None, None).await;
    assert_eq!(status, 401);

    // Unmuted, the config lists nobody again
    let (status, _) = admin_call(&hub, "DELETE", &path, Some(&cookie), None).await;
    assert_eq!(status, 204);
    assert_eq!(muted_in_config(&hub, lobby).await, json!([]));
    assert_eq!(last_audit(&hub).await.1, "network_unmuted");
    let (status, _) = admin_call(&hub, "DELETE", &path, Some(&cookie), None).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_network_server_writes_reports_that_the_admins_read_and_resolve() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (alex, alex_session) = new_account(&hub, "Alex").await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 2).await;
    let report = |reason: &str| json!({"reporter": alex, "reported": sam, "reason": reason});

    let (status, _) = realm_call(
        &hub,
        "POST",
        "/v1/network/reports",
        lobby,
        Some(report("  insults in the chat ")),
    )
    .await;
    assert_eq!(status, 201);

    // Refused: no reason, a reason too long, oneself, an unknown account
    for wrong in [
        report("   "),
        report(&"x".repeat(201)),
        json!({"reporter": alex, "reported": alex, "reason": "me"}),
    ] {
        let (status, _) = realm_call(
            &hub,
            "POST",
            "/v1/network/reports",
            lobby,
            Some(wrong.clone()),
        )
        .await;
        assert_eq!(status, 400, "{wrong}");
    }
    let unknown = json!({"reporter": alex, "reported": Uuid::new_v4(), "reason": "who"});
    let (status, _) = realm_call(&hub, "POST", "/v1/network/reports", lobby, Some(unknown)).await;
    assert_eq!(status, 404);
    // Only a server of the network reports, with its token: not a game session
    let response = hub
        .send(
            "POST",
            "/v1/network/reports",
            PEER,
            Some(&alex_session),
            Some(report("again")),
        )
        .await;
    assert_eq!(response.status(), 401);

    // The admins read it, with the names and the place
    let (status, page) = admin_call(
        &hub,
        "GET",
        "/v1/admin/network/reports",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let reports = page["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 1);
    let first = &reports[0];
    assert_eq!(first["reporter"], json!({"id": alex, "username": "Alex"}));
    assert_eq!(first["reported"], json!({"id": sam, "username": "Sam"}));
    assert_eq!(first["reason"], "insults in the chat");
    assert_eq!(first["place"], "lobby");
    assert_eq!(first["realm_id"], json!(lobby));
    assert_eq!(first["reported_muted"], false);
    assert!(first["resolved_at"].is_null());

    // Resolved, it leaves the open ones but stays in all
    let id = first["id"].as_i64().unwrap();
    let resolve = format!("/v1/admin/network/reports/{id}/resolve");
    let (status, _) = admin_call(&hub, "POST", &resolve, Some(&cookie), None).await;
    assert_eq!(status, 204);
    assert_eq!(
        last_audit(&hub).await,
        (
            "admin:Ada".to_owned(),
            "network_report_resolved".to_owned(),
            Some(sam)
        )
    );
    let (_, open) = admin_call(
        &hub,
        "GET",
        "/v1/admin/network/reports",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(open["reports"], json!([]));
    let (_, all) = admin_call(
        &hub,
        "GET",
        "/v1/admin/network/reports?all=true",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(all["reports"][0]["resolved_by"], "admin:Ada");
    let (status, _) = admin_call(&hub, "POST", &resolve, Some(&cookie), None).await;
    assert_eq!(status, 404);

    // A reporter sends a few an hour at most
    for _ in 1..REPORTS_PER_HOUR {
        let (status, _) = realm_call(
            &hub,
            "POST",
            "/v1/network/reports",
            lobby,
            Some(report("more")),
        )
        .await;
        assert_eq!(status, 201);
    }
    let (status, refusal) = realm_call(
        &hub,
        "POST",
        "/v1/network/reports",
        lobby,
        Some(report("more")),
    )
    .await;
    assert_eq!(
        (status, refusal["error"].as_str()),
        (429, Some("rate_limited"))
    );
}

#[tokio::test]
async fn the_network_page_lists_the_instances_apart_from_the_hosted_worlds() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let lobby = running_lobby(&hub, 3).await;
    let (game, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();

    let (status, page) = admin_call(&hub, "GET", "/v1/admin/network", Some(&cookie), None).await;
    assert_eq!(status, 200);
    let instances = page["instances"].as_array().unwrap();
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[0]["id"], json!(lobby));
    assert_eq!(instances[0]["kind"], "lobby");
    assert_eq!(instances[0]["state"], "running");
    assert_eq!(instances[0]["players"], 3);
    assert_eq!(instances[0]["port"], BASE_PORT);
    assert_eq!(instances[1]["id"], json!(game));
    assert_eq!(instances[1]["kind"], "game");
    assert_eq!(instances[1]["game"], "floor");
    assert_eq!(instances[1]["state"], "starting");
    assert_eq!(page["running"], 2);
    assert_eq!(page["max_running"], hub.state.realms.network_max_running);

    // They are not hosted worlds: not on the Worlds page, nor in their budget
    let (_, worlds) = admin_call(&hub, "GET", "/v1/admin/realms", Some(&cookie), None).await;
    assert_eq!(worlds["realms"], json!([]));
    let (_, overview) = admin_call(&hub, "GET", "/v1/admin/overview", Some(&cookie), None).await;
    assert_eq!(overview["running"], 0);
    assert_eq!(overview["network_running"], 2);
    assert_eq!(overview["realms"]["running"], 0);

    // An admin stops one as a world
    let (status, _) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/realms/{lobby}/stop"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 202);
    assert_eq!(last_audit(&hub).await.1, "realm_stopped");
}
