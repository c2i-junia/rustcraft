//! The Moderation page (its overview, the history of a case, withdrawing a warning, a
//! suspension that closes the reports) and the Staff and rights page (who holds each role, the
//! realm creators, the sessions of the web admin and ending one).

mod common;

use std::net::SocketAddr;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request as HttpRequest, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_hub::{admin, config::RoleArg};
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

/// Logs `username` in to the web admin: the `Cookie` header.
async fn log_in(hub: &TestHub, username: &str) -> String {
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

async fn new_staff(hub: &TestHub, username: &str, role: RoleArg) -> (Uuid, String) {
    let id = new_account(hub, username).await;
    admin::grant(&hub.state.db, username, role, None)
        .await
        .unwrap();
    (id, log_in(hub, username).await)
}

async fn call(
    hub: &TestHub,
    method: &str,
    path: &str,
    cookie: &str,
    json: Option<Value>,
) -> (u16, Value) {
    let request = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header("x-rustcraft-admin", "1")
        .header(header::COOKIE, cookie);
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

async fn report(hub: &TestHub, reporter: Uuid, reported: Uuid, reason: &str) {
    sqlx::query(
        "INSERT INTO network_reports (reporter_id, reported_id, reason) VALUES ($1, $2, $3)",
    )
    .bind(reporter)
    .bind(reported)
    .bind(reason)
    .execute(&hub.state.db)
    .await
    .unwrap();
}

async fn audit(hub: &TestHub, action: &str) -> Vec<(String, Option<Uuid>, Value)> {
    sqlx::query_as("SELECT actor, account_id, details FROM audit_log WHERE action = $1 ORDER BY id")
        .bind(action)
        .fetch_all(&hub.state.db)
        .await
        .unwrap()
}

async fn open_reports(hub: &TestHub, about: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM network_reports WHERE reported_id = $1 AND resolved_at IS NULL",
    )
    .bind(about)
    .fetch_one(&hub.state.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_moderation_page_reads_the_cases_what_is_in_force_and_what_closed() {
    let hub = TestHub::start().await;
    let (_, moderator) = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let rex = new_account(&hub, "rex").await;
    let zed = new_account(&hub, "zed").await;
    let bao = new_account(&hub, "bao").await;
    let noe = new_account(&hub, "noe").await;
    report(&hub, noe, rex, "Insults in the lobby chat").await;
    report(&hub, zed, rex, "keeps spamming").await;
    report(&hub, noe, zed, "caps").await;
    report(&hub, noe, bao, "rude").await;

    // every choice closes the reports and is in the log: warn, mute, suspend
    let (status, _) = call(
        &hub,
        "POST",
        &format!("/v1/admin/moderation/players/{zed}/warn"),
        &moderator,
        Some(json!({"reason": "language in the lobby", "resolve": true})),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(open_reports(&hub, zed).await, 0);
    let (status, _) = call(
        &hub,
        "PUT",
        &format!("/v1/admin/network/mutes/{zed}"),
        &moderator,
        Some(json!({"hours": 1, "reason": "caps and spam", "resolve": true})),
    )
    .await;
    assert_eq!(status, 204);
    let (status, _) = call(
        &hub,
        "POST",
        &format!("/v1/admin/accounts/{bao}/suspend"),
        &moderator,
        Some(json!({"reason": "cheats", "resolve": true})),
    )
    .await;
    assert_eq!(status, 204);
    assert_eq!(open_reports(&hub, bao).await, 0);
    let resolved = audit(&hub, "network_reports_resolved").await;
    assert!(resolved
        .iter()
        .any(|(actor, account, _)| actor == "moderator:Moe" && *account == Some(bao)));

    // the case of rex: what they already got
    let (status, inbox) = call(&hub, "GET", "/v1/admin/moderation/inbox", &moderator, None).await;
    assert_eq!(status, 200);
    let cases = inbox["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 1, "{inbox}");
    let history = &cases[0]["history"];
    assert!(history["created_at"].as_i64().unwrap() > 0);
    assert_eq!(history["warnings_total"], 0);
    assert_eq!(history["mutes"], 0);
    assert_eq!(history["suspensions"], 0);
    assert_eq!(cases[0]["online"], Value::Null);

    // the overview: tiles, in force, closed
    let (status, overview) = call(
        &hub,
        "GET",
        "/v1/admin/moderation/overview",
        &moderator,
        None,
    )
    .await;
    assert_eq!(status, 200, "{overview}");
    assert_eq!(overview["open_cases"], 1);
    assert_eq!(overview["open_reports"], 2);
    assert_eq!(overview["mutes"][0]["account"]["username"], "zed");
    let warning = &overview["warnings"][0];
    assert_eq!(warning["account"]["username"], "zed");
    assert_eq!(warning["warned_by"], "moderator:Moe");
    assert_eq!(overview["suspended"][0]["account"]["username"], "bao");
    assert_eq!(overview["suspended"][0]["suspended_by"], "moderator:Moe");
    assert_eq!(overview["suspended"][0]["reason"], "cheats");
    let actions: Vec<&str> = overview["closed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["action"].as_str().unwrap())
        .collect();
    for action in [
        "network_warned",
        "network_muted",
        "suspended",
        "network_reports_resolved",
    ] {
        assert!(actions.contains(&action), "{action} in {actions:?}");
    }

    // a warning not seen yet is withdrawn, audited; then it is gone
    let id = warning["id"].as_i64().unwrap();
    let path = format!("/v1/admin/moderation/warnings/{id}");
    assert_eq!(call(&hub, "DELETE", &path, &moderator, None).await.0, 204);
    let withdrawn = audit(&hub, "network_warning_withdrawn").await;
    assert_eq!(withdrawn.len(), 1);
    assert_eq!(withdrawn[0].0, "moderator:Moe");
    assert_eq!(withdrawn[0].1, Some(zed));
    assert_eq!(withdrawn[0].2["reason"], "language in the lobby");
    assert_eq!(call(&hub, "DELETE", &path, &moderator, None).await.0, 404);

    // a warning shown already stays
    sqlx::query(
        "INSERT INTO network_warnings (account_id, reason, warned_by, delivered_at) \
         VALUES ($1, 'seen', 'admin:x', now())",
    )
    .bind(rex)
    .execute(&hub.state.db)
    .await
    .unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT id FROM network_warnings WHERE reason = 'seen'")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(
        call(
            &hub,
            "DELETE",
            &format!("/v1/admin/moderation/warnings/{seen}"),
            &moderator,
            None
        )
        .await
        .0,
        404
    );
}

#[tokio::test]
async fn a_moderator_withdraws_no_warning_of_a_staff_member() {
    let hub = TestHub::start().await;
    let (_, admin) = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let (moe, moderator) = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let (_, other) = new_staff(&hub, "Max", RoleArg::Moderator).await;
    let (status, warned) = call(
        &hub,
        "POST",
        &format!("/v1/admin/moderation/players/{moe}/warn"),
        &admin,
        Some(json!({"reason": "be kind"})),
    )
    .await;
    assert_eq!(status, 201);
    let path = format!("/v1/admin/moderation/warnings/{}", warned["id"]);
    assert_eq!(call(&hub, "DELETE", &path, &other, None).await.0, 403);
    assert_eq!(call(&hub, "DELETE", &path, &moderator, None).await.0, 403);
    assert_eq!(call(&hub, "DELETE", &path, &admin, None).await.0, 204);
}

#[tokio::test]
async fn the_staff_page_lists_the_roles_creators_and_sessions_and_ends_a_session() {
    let hub = TestHub::start().await;
    let (ada, admin) = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let (moe, moderator) = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    assert_eq!(
        call(&hub, "GET", "/v1/admin/staff", &moderator, None)
            .await
            .0,
        403
    );
    let sol = new_account(&hub, "sol").await;
    let (status, _) = call(
        &hub,
        "PUT",
        &format!("/v1/admin/accounts/{sol}/roles/host"),
        &admin,
        Some(json!({"realm_quota": 2})),
    )
    .await;
    assert_eq!(status, 204);
    sqlx::query("INSERT INTO realms (id, owner_id, name) VALUES ($1, $2, 'Castle')")
        .bind(Uuid::new_v4())
        .bind(sol)
        .execute(&hub.state.db)
        .await
        .unwrap();

    let (status, page) = call(&hub, "GET", "/v1/admin/staff", &admin, None).await;
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["roles"]["admin"][0]["account"]["id"], json!(ada));
    assert_eq!(page["roles"]["moderator"][0]["account"]["id"], json!(moe));
    let host = &page["roles"]["host"][0];
    assert_eq!(host["account"]["username"], "sol");
    assert_eq!(host["granted_by"], "admin:Ada");
    let creator = &page["creators"][0];
    assert_eq!(creator["used"], 1);
    assert_eq!(creator["quota"], 2);
    assert_eq!(creator["realms"][0]["name"], "Castle");
    assert_eq!(page["totals"]["realms"], 1);
    assert_eq!(page["totals"]["allowed"], 2);
    let sessions = page["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    let own = sessions.iter().find(|s| s["current"] == true).unwrap();
    assert_eq!(own["account"]["id"], json!(ada));
    assert_eq!(own["role"], "admin");
    let theirs = sessions.iter().find(|s| s["current"] == false).unwrap();
    assert_eq!(theirs["role"], "moderator");

    // not one's own; a moderator not at all
    let own_path = format!("/v1/admin/sessions/{}", own["id"].as_str().unwrap());
    let (status, refused) = call(&hub, "DELETE", &own_path, &admin, None).await;
    assert_eq!(status, 403);
    assert!(refused["message"].as_str().unwrap().contains("log out"));
    let their_path = format!("/v1/admin/sessions/{}", theirs["id"].as_str().unwrap());
    assert_eq!(
        call(&hub, "DELETE", &own_path, &moderator, None).await.0,
        403
    );
    assert_eq!(call(&hub, "DELETE", &their_path, &admin, None).await.0, 204);
    let ended = audit(&hub, "admin_session_ended").await;
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].0, "admin:Ada");
    assert_eq!(ended[0].1, Some(moe));
    // the moderator is signed out, the game session of nobody touched
    assert_eq!(
        call(&hub, "GET", "/v1/admin/me", &moderator, None).await.0,
        401
    );
    assert_eq!(call(&hub, "DELETE", &their_path, &admin, None).await.0, 404);
    assert_eq!(
        call(&hub, "DELETE", "/v1/admin/sessions/nope", &admin, None)
            .await
            .0,
        404
    );

    // an admin does not take their own admin right
    let (status, _) = call(
        &hub,
        "DELETE",
        &format!("/v1/admin/accounts/{ada}/roles/admin"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, 403);
}
