//! The Players page of the web admin: the inbox of reports and their chat, the file of a player,
//! the sanctions (warnings, mutes that end), and what a moderator may do, route by route.

mod common;

use std::net::SocketAddr;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request as HttpRequest, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_agent_protocol::Request;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    network,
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
    new_staff(hub, username, RoleArg::Admin).await
}

/// A new account of `role`, logged in to the web admin: its id and the `Cookie` header to send.
async fn new_staff(hub: &TestHub, username: &str, role: RoleArg) -> (Uuid, String) {
    let (id, _) = new_account(hub, username).await;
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

/// A report of `reporter` about `reported`, sent by the server of `realm`.
async fn send_report(hub: &TestHub, realm: Uuid, report: Value) -> u16 {
    realm_call(hub, "POST", "/v1/network/reports", realm, Some(report))
        .await
        .0
}

#[tokio::test]
async fn a_report_keeps_the_last_lines_of_chat_its_server_joined_cut_to_their_limits() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (alex, _) = new_account(&hub, "Alex").await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 2).await;

    // 30 lines, one of them far too long: the last 20 are kept, the long one cut
    let mut chat: Vec<Value> = (0..30)
        .map(|i| json!({"author": "Sam", "text": format!("line {i}"), "at_ms": 1_000 + i}))
        .collect();
    chat[29] = json!({"author": "Sam", "text": "x".repeat(5_000), "at_ms": 1_029});
    let report = json!({"reporter": alex, "reported": sam, "reason": "insults", "chat": chat});
    assert_eq!(send_report(&hub, lobby, report).await, 201);
    // an older server sends none
    let bare = json!({"reporter": alex, "reported": sam, "reason": "again"});
    assert_eq!(send_report(&hub, lobby, bare).await, 201);

    let (status, inbox) = admin_call(
        &hub,
        "GET",
        "/v1/admin/moderation/inbox",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let reports = inbox["cases"][0]["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["has_chat"], false);
    assert_eq!(reports[1]["has_chat"], true);
    let with_chat = reports[1]["id"].as_i64().unwrap();
    let (status, page) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/moderation/reports/{with_chat}/chat"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let lines = page["chat"].as_array().unwrap();
    assert_eq!(lines.len(), 20);
    assert_eq!(
        lines[0],
        json!({"author": "Sam", "text": "line 10", "at_ms": 1_010})
    );
    assert_eq!(lines[19]["text"].as_str().unwrap().chars().count(), 256);
    let without = reports[0]["id"].as_i64().unwrap();
    let (_, page) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/moderation/reports/{without}/chat"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(page["chat"], json!([]));
    let (status, _) = admin_call(
        &hub,
        "GET",
        "/v1/admin/moderation/reports/999999/chat",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn the_inbox_groups_the_open_reports_by_player_the_gravest_first() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (alex, _) = new_account(&hub, "Alex").await;
    let (bea, _) = new_account(&hub, "Bea").await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let (lou, _) = new_account(&hub, "Lou").await;
    let lobby = running_lobby(&hub, 4).await;
    let report =
        |by: Uuid, about: Uuid| json!({"reporter": by, "reported": about, "reason": "spam"});
    assert_eq!(send_report(&hub, lobby, report(alex, lou)).await, 201);
    assert_eq!(send_report(&hub, lobby, report(alex, sam)).await, 201);
    assert_eq!(send_report(&hub, lobby, report(bea, sam)).await, 201);

    let (_, inbox) = admin_call(
        &hub,
        "GET",
        "/v1/admin/moderation/inbox",
        Some(&cookie),
        None,
    )
    .await;
    let cases = inbox["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    assert_eq!(cases[0]["reported"]["username"], "Sam");
    assert_eq!(
        (
            &cases[0]["severity"],
            &cases[0]["reporters"],
            &cases[0]["week"]
        ),
        (&json!("medium"), &json!(2), &json!(2))
    );
    assert_eq!(cases[1]["reported"]["username"], "Lou");
    assert_eq!(cases[1]["severity"], "low");

    // Dismissed, Sam leaves the inbox; the reports stay in the file
    let (status, done) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/moderation/players/{sam}/resolve"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!((status, &done["resolved"]), (200, &json!(2)));
    let (_, inbox) = admin_call(
        &hub,
        "GET",
        "/v1/admin/moderation/inbox",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(inbox["cases"].as_array().unwrap().len(), 1);
    let (status, file) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/accounts/{sam}/file"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(file["reports_received"].as_array().unwrap().len(), 2);
    let kinds: Vec<&str> = file["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"report_received"), "{kinds:?}");
    assert!(file["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["action"] == "network_reports_resolved"));
    let (status, _) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/moderation/players/{sam}/resolve"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 404);
    // what Alex sent is in Alex's file
    let (_, file) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/accounts/{alex}/file"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(file["reports_sent"].as_array().unwrap().len(), 2);
    assert_eq!(file["profile"]["level"], 1);
}

#[tokio::test]
async fn a_mute_for_a_time_ends_by_itself_and_can_then_be_given_again() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 1).await;
    let path = format!("/v1/admin/network/mutes/{sam}");

    // Only an hour, a day or a week, or until unmuted
    let (status, _) =
        admin_call(&hub, "PUT", &path, Some(&cookie), Some(json!({"hours": 2}))).await;
    assert_eq!(status, 400);
    let (status, _) = admin_call(
        &hub,
        "PUT",
        &path,
        Some(&cookie),
        Some(json!({"hours": 1, "reason": "flood"})),
    )
    .await;
    assert_eq!(status, 204);
    assert_eq!(muted_in_config(&hub, lobby).await, json!([sam]));
    let (_, file) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/accounts/{sam}/file"),
        Some(&cookie),
        None,
    )
    .await;
    let ends = file["mute"]["expires_at"].as_i64().unwrap();
    let now = OffsetDateTime::now_utc().unix_timestamp();
    assert!((now + 3_500..=now + 3_700).contains(&ends), "{ends}");

    // Past its end, the servers no longer see it, nor the lists
    sqlx::query("UPDATE network_mutes SET expires_at = now() - interval '1 second'")
        .execute(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(muted_in_config(&hub, lobby).await, json!([]));
    let (_, list) = admin_call(&hub, "GET", "/v1/admin/network/mutes", Some(&cookie), None).await;
    assert_eq!(list["mutes"], json!([]));
    let (_, file) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/accounts/{sam}/file"),
        Some(&cookie),
        None,
    )
    .await;
    assert!(file["mute"].is_null());
    // nothing to unmute
    let (status, _) = admin_call(&hub, "DELETE", &path, Some(&cookie), None).await;
    assert_eq!(status, 404);

    // A new mute replaces it, here until unmuted
    let (status, _) = admin_call(&hub, "PUT", &path, Some(&cookie), Some(json!({}))).await;
    assert_eq!(status, 204);
    assert_eq!(muted_in_config(&hub, lobby).await, json!([sam]));
    let (_, list) = admin_call(&hub, "GET", "/v1/admin/network/mutes", Some(&cookie), None).await;
    assert!(list["mutes"][0]["expires_at"].is_null());
    assert!(list["mutes"][0]["reason"].is_null());
}

#[tokio::test]
async fn a_warning_is_kept_in_the_file_until_delivered_and_may_dismiss_the_reports() {
    let hub = TestHub::start().await;
    let (ada, cookie) = new_admin(&hub, "Ada").await;
    let (alex, _) = new_account(&hub, "Alex").await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 2).await;
    let report = json!({"reporter": alex, "reported": sam, "reason": "spam"});
    assert_eq!(send_report(&hub, lobby, report).await, 201);
    let warn = format!("/v1/admin/moderation/players/{sam}/warn");

    for wrong in [json!({"reason": "  "}), json!({"reason": "x".repeat(201)})] {
        let (status, _) = admin_call(&hub, "POST", &warn, Some(&cookie), Some(wrong)).await;
        assert_eq!(status, 400);
    }
    let (status, _) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/moderation/players/{ada}/warn"),
        Some(&cookie),
        Some(json!({"reason": "me"})),
    )
    .await;
    assert_eq!(status, 403, "nobody sanctions themselves");

    let (status, warned) = admin_call(
        &hub,
        "POST",
        &warn,
        Some(&cookie),
        Some(json!({"reason": " mind your words ", "resolve": true})),
    )
    .await;
    assert_eq!(status, 201);
    assert!(warned["id"].is_i64());
    let (actor, action, account): (String, String, Option<Uuid>) = sqlx::query_as(
        "SELECT actor, action, account_id FROM audit_log \
         WHERE action = 'network_warned' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert_eq!(
        (actor.as_str(), action.as_str(), account),
        ("admin:Ada", "network_warned", Some(sam))
    );
    let (_, file) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/accounts/{sam}/file"),
        Some(&cookie),
        None,
    )
    .await;
    let warnings = file["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["reason"], "mind your words");
    assert_eq!(warnings[0]["warned_by"], "admin:Ada");
    assert!(warnings[0]["delivered_at"].is_null());
    // the open report went with it
    let (_, inbox) = admin_call(
        &hub,
        "GET",
        "/v1/admin/moderation/inbox",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(inbox["cases"], json!([]));
}

#[tokio::test]
async fn a_moderator_deals_with_players_and_nothing_else() {
    let hub = TestHub::start().await;
    let (ada, _) = new_admin(&hub, "Ada").await;
    let (mo, cookie) = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let (other, _) = new_staff(&hub, "Max", RoleArg::Moderator).await;
    let (sam, _) = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 1).await;
    let world = Uuid::new_v4();

    let (status, me) = admin_call(&hub, "GET", "/v1/admin/me", Some(&cookie), None).await;
    assert_eq!((status, &me["role"]), (200, &json!("moderator")));

    // What it reads
    for path in [
        "/v1/admin/pulse".to_owned(),
        "/v1/admin/accounts".to_owned(),
        format!("/v1/admin/accounts/{sam}"),
        format!("/v1/admin/accounts/{sam}/file"),
        "/v1/admin/moderation/inbox".to_owned(),
        "/v1/admin/network".to_owned(),
        "/v1/admin/network/reports".to_owned(),
        "/v1/admin/network/mutes".to_owned(),
        "/v1/admin/network/overview".to_owned(),
        "/v1/admin/network/config".to_owned(),
        // their own actions only (tests/admin_web.rs)
        "/v1/admin/audit".to_owned(),
    ] {
        let (status, _) = admin_call(&hub, "GET", &path, Some(&cookie), None).await;
        assert_eq!(status, 200, "GET {path}");
    }
    // What only an admin reads
    for path in ["/v1/admin/overview", "/v1/admin/realms"] {
        let (status, body) = admin_call(&hub, "GET", path, Some(&cookie), None).await;
        assert_eq!(status, 403, "GET {path}");
        assert_eq!(body["message"], "Only an admin can do this.");
    }
    // What only an admin does
    for (method, path, json) in [
        (
            "PUT",
            format!("/v1/admin/accounts/{sam}/roles/host"),
            Some(json!({})),
        ),
        (
            "PUT",
            format!("/v1/admin/accounts/{sam}/roles/moderator"),
            Some(json!({})),
        ),
        (
            "DELETE",
            format!("/v1/admin/accounts/{other}/roles/moderator"),
            None,
        ),
        (
            "PUT",
            format!("/v1/admin/accounts/{sam}/quota"),
            Some(json!({"realm_quota": 2})),
        ),
        (
            "POST",
            format!("/v1/admin/accounts/{sam}/reset-password"),
            None,
        ),
        ("DELETE", format!("/v1/admin/accounts/{sam}/sessions"), None),
        ("POST", format!("/v1/admin/realms/{lobby}/stop"), None),
        ("DELETE", format!("/v1/admin/realms/{world}"), None),
        ("POST", "/v1/admin/network/lobby/wake".to_owned(), None),
        (
            "PUT",
            "/v1/admin/network/whim".to_owned(),
            Some(json!({"whim": null})),
        ),
    ] {
        let (status, _) = admin_call(&hub, method, &path, Some(&cookie), json).await;
        assert_eq!(status, 403, "{method} {path}");
    }

    // It sanctions a player
    let (status, _) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/moderation/players/{sam}/warn"),
        Some(&cookie),
        Some(json!({"reason": "calm down"})),
    )
    .await;
    assert_eq!(status, 201);
    let (status, _) = admin_call(
        &hub,
        "PUT",
        &format!("/v1/admin/network/mutes/{sam}"),
        Some(&cookie),
        Some(json!({"hours": 24})),
    )
    .await;
    assert_eq!(status, 204);
    let (_, list) = admin_call(&hub, "GET", "/v1/admin/network/mutes", Some(&cookie), None).await;
    assert_eq!(list["mutes"][0]["muted_by"], "moderator:Moe");
    let (status, _) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/accounts/{sam}/suspend"),
        Some(&cookie),
        Some(json!({"reason": "again and again"})),
    )
    .await;
    assert_eq!(status, 204);
    let (status, _) = admin_call(
        &hub,
        "POST",
        &format!("/v1/admin/accounts/{sam}/unsuspend"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 204);

    // ...but not an admin, another moderator, nor itself
    for target in [ada, other, mo] {
        for (method, path, json) in [
            (
                "POST",
                format!("/v1/admin/moderation/players/{target}/warn"),
                Some(json!({"reason": "x"})),
            ),
            (
                "PUT",
                format!("/v1/admin/network/mutes/{target}"),
                Some(json!({})),
            ),
            (
                "POST",
                format!("/v1/admin/accounts/{target}/suspend"),
                Some(json!({"reason": "x"})),
            ),
        ] {
            let (status, _) = admin_call(&hub, method, &path, Some(&cookie), json).await;
            assert_eq!(status, 403, "{method} {path}");
        }
    }

    // A moderator who loses the role is out at once; the command line gives and takes it
    admin::revoke(&hub.state.db, "Moe", RoleArg::Moderator)
        .await
        .unwrap();
    let (status, _) = admin_call(&hub, "GET", "/v1/admin/me", Some(&cookie), None).await;
    assert_eq!(status, 403);
    let users = admin::users(&hub.state.db).await.unwrap();
    assert!(
        users
            .lines()
            .any(|line| line.starts_with("Max") && line.contains("moderator")),
        "{users}"
    );
}

#[tokio::test]
async fn the_players_page_counts_its_tiles_and_lists_the_online_first() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (_, moderator) = new_staff(&hub, "Noe", RoleArg::Moderator).await;
    let (alex, _) = new_account(&hub, "Alex").await;
    let (bo, _) = new_account(&hub, "Bryn").await;
    let (sam, _) = new_account(&hub, "Sam").await;

    // Alex plays in the lobby; Sam's game is old; Bryn's never told its version; Bryn is muted
    let lobby = running_lobby(&hub, 1).await;
    let (status, _) = realm_call(
        &hub,
        "PUT",
        "/v1/network/parties",
        lobby,
        Some(json!({"accounts": [alex]})),
    )
    .await;
    assert_eq!(status, 200);
    let current = rustcraft_protocol::PROTOCOL_ID as i64;
    sqlx::query("UPDATE sessions SET game_protocol = $2 WHERE account_id = $1 AND kind = 'game'")
        .bind(sam)
        .bind(current - 1)
        .execute(&hub.state.db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE sessions SET game_protocol = $1 WHERE kind = 'game' AND account_id <> ALL($2)",
    )
    .bind(current)
    .bind(vec![sam, bo])
    .execute(&hub.state.db)
    .await
    .unwrap();
    let (status, _) = admin_call(
        &hub,
        "PUT",
        &format!("/v1/admin/network/mutes/{bo}"),
        Some(&cookie),
        Some(json!({"reason": "spam"})),
    )
    .await;
    assert_eq!(status, 204);
    sqlx::query(
        "INSERT INTO audit_log (actor, action, account_id, details) \
         VALUES ('anonymous', 'login_failed', $1, '{}')",
    )
    .bind(alex)
    .execute(&hub.state.db)
    .await
    .unwrap();

    let (status, summary) = admin_call(
        &hub,
        "GET",
        "/v1/admin/players/summary",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 200, "{summary}");
    assert_eq!(summary["accounts"]["total"], 5);
    assert_eq!(summary["accounts"]["new_week"], 5);
    assert_eq!(summary["accounts"]["suspended"], 0);
    assert_eq!(summary["online"]["official"], 1);
    assert_eq!(summary["online"]["invite_host"], 0);
    assert_eq!(summary["versions"]["current"], current);
    assert_eq!(summary["versions"]["old"], 1, "Sam");
    assert_eq!(
        summary["versions"]["unknown"], 1,
        "Bryn, not counted as old"
    );
    assert_eq!(
        summary["filters"],
        json!({"all": 5, "online": 1, "staff": 2, "muted": 1, "suspended": 0})
    );
    assert_eq!(summary["staff"]["admins"], json!(["Ada"]));
    assert_eq!(summary["staff"]["moderators"], json!(["Noe"]));
    assert_eq!(summary["door"]["signups"], 5);
    assert_eq!(summary["door"]["failed_logins"], 1);
    assert_eq!(summary["door"]["limited_now"], 0);

    // A moderator reads them too, without the friend invites
    let (status, summary) = admin_call(
        &hub,
        "GET",
        "/v1/admin/players/summary",
        Some(&moderator),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(summary["online"]["invite_host"], Value::Null);

    // The list: the online first, then the newest; and its filters
    let names = |page: &Value| -> Vec<String> {
        page["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|account| account["username"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, page) = admin_call(&hub, "GET", "/v1/admin/accounts", Some(&cookie), None).await;
    assert_eq!(names(&page), ["Alex", "Sam", "Bryn", "Noe", "Ada"]);
    let bo_row = &page["accounts"][2];
    assert_eq!(bo_row["muted"], true);
    assert_eq!(bo_row["realms_owned"], 0);
    for (show, expected) in [
        ("online", vec!["Alex"]),
        ("staff", vec!["Noe", "Ada"]),
        ("muted", vec!["Bryn"]),
    ] {
        let (status, page) = admin_call(
            &hub,
            "GET",
            &format!("/v1/admin/accounts?show={show}"),
            Some(&cookie),
            None,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(names(&page), expected, "{show}");
        assert_eq!(page["total"], expected.len());
    }
    let (status, _) = admin_call(
        &hub,
        "GET",
        "/v1/admin/accounts?show=gone",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn a_file_says_where_they_are_and_their_time_by_mode_without_invites_for_a_moderator() {
    let hub = TestHub::start().await;
    let (_, cookie) = new_admin(&hub, "Ada").await;
    let (_, moderator) = new_staff(&hub, "Noe", RoleArg::Moderator).await;
    let (alex, _) = new_account(&hub, "Alex").await;
    let lobby = running_lobby(&hub, 1).await;
    realm_call(
        &hub,
        "PUT",
        "/v1/network/parties",
        lobby,
        Some(json!({"accounts": [alex]})),
    )
    .await;
    // 50 minutes as a friend yesterday, and an invite an admin ended
    sqlx::query(
        "INSERT INTO presence_spans (account_id, mode, started_at, ended_at) \
         VALUES ($1, 'invite_guest', now() - interval '1 day', \
             now() - interval '1 day' + interval '50 minutes')",
    )
    .bind(alex)
    .execute(&hub.state.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO audit_log (actor, action, account_id, details) \
         VALUES ('admin:Ada', 'invite_ended', $1, '{\"friends\": 1}')",
    )
    .bind(alex)
    .execute(&hub.state.db)
    .await
    .unwrap();
    let path = format!("/v1/admin/accounts/{alex}/file");

    let (status, file) = admin_call(&hub, "GET", &path, Some(&cookie), None).await;
    assert_eq!(status, 200);
    assert_eq!(file["now"]["mode"], "official");
    assert_eq!(file["now"]["place"], "Lobby");
    assert_eq!(file["time"]["days"], 7);
    assert_eq!(file["time"]["invite_guest"], 3000);
    assert_eq!(file["access"]["failed_logins_24h"], 0);
    assert_eq!(file["member_of"], json!([]));
    let actions = |file: &Value| -> Vec<String> {
        file["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["action"].as_str().map(str::to_owned))
            .collect()
    };
    assert!(actions(&file).contains(&"invite_ended".to_owned()));
    // nothing in it names whom they played with
    assert!(!file.to_string().contains("host_id\":\""), "{file}");

    let (status, file) = admin_call(&hub, "GET", &path, Some(&moderator), None).await;
    assert_eq!(status, 200);
    assert_eq!(file["now"]["place"], "Lobby");
    assert_eq!(file["time"]["invite_guest"], Value::Null);
    assert_eq!(file["time"]["invite_host"], Value::Null);
    assert!(!actions(&file).contains(&"invite_ended".to_owned()));
    let (_, detail) = admin_call(
        &hub,
        "GET",
        &format!("/v1/admin/accounts/{alex}"),
        Some(&moderator),
        None,
    )
    .await;
    assert!(!detail["audit"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["action"] == "invite_ended"));
}
