//! The public status of the official server, the web admin's Pulse and its live stream.

mod common;

use std::{net::SocketAddr, time::Duration};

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
    live::{Topic, Watch},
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
async fn new_admin(hub: &TestHub, username: &str) -> String {
    new_account(hub, username).await;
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
    set_cookie.split(';').next().unwrap().to_owned()
}

async fn admin_get(hub: &TestHub, path: &str, cookie: Option<&str>) -> Response<Body> {
    let mut request = HttpRequest::get(path);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    hub.app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn status_from(hub: &TestHub, origin: Option<&str>) -> Response<Body> {
    let mut request = HttpRequest::get("/v1/status");
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    hub.app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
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

/// A report sent by the server of `realm`, with its realm token.
async fn report(hub: &TestHub, realm: Uuid, reporter: Uuid, reported: Uuid) {
    let token = hub
        .agent
        .requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            Request::Start {
                realm: id, token, ..
            } if id == realm => Some(token),
            _ => None,
        })
        .unwrap();
    let request = HttpRequest::post("/v1/network/reports")
        .header("authorization", format!("Realm {token}"))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"reporter": reporter, "reported": reported, "reason": "spam"}).to_string(),
        ))
        .unwrap();
    let response = hub.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 201);
}

#[tokio::test]
async fn the_status_wakes_nothing_and_only_the_site_reads_it_from_a_page() {
    let hub = TestHub::start().await;
    let response = status_from(&hub, Some("https://rustcraft.dev")).await;
    assert_eq!(response.status(), 200);
    let headers = response.headers().clone();
    assert_eq!(
        headers[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "https://rustcraft.dev"
    );
    assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=30");
    assert_eq!(headers[header::VARY], "Origin");
    let status = body(response).await;
    assert_eq!(
        status["network"],
        json!({"lobby": "asleep", "players": 0, "games": 0})
    );
    // the test hub has no season, and the status says nothing else than these
    assert_eq!(status["season"], Value::Null);
    let mut keys: Vec<&str> = status
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, ["network", "season", "version"]);
    // the protocol the launcher matches a build to, as the build prints it
    let protocol = &status["version"]["protocol"];
    assert_eq!(protocol["id"], rustcraft_protocol::PROTOCOL_ID);
    assert_eq!(
        protocol["hash"],
        format!("{:#018x}", rustcraft_protocol::PROTOCOL_HASH)
    );
    assert!(status["version"]["commit"].is_string());

    // nothing started: no lobby asked of the agent, no realm made
    assert!(hub.agent.requests().is_empty());
    let realms: i64 = sqlx::query_scalar("SELECT count(*) FROM realms")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(realms, 0);

    // another site's page, or none, gets no CORS header
    for origin in [Some("https://evil.example"), None] {
        let response = status_from(&hub, origin).await;
        assert_eq!(response.status(), 200);
        assert!(response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
    }

    // kept 30 s: a lobby started since does not show yet
    running_lobby(&hub, 3).await;
    let status = body(status_from(&hub, None).await).await;
    assert_eq!(status["network"]["lobby"], "asleep");
}

#[tokio::test]
async fn the_status_tells_the_open_lobby_and_its_players() {
    let hub = TestHub::start().await;
    running_lobby(&hub, 3).await;
    network::start_instance(&hub.state, Some("arena"))
        .await
        .unwrap();
    let status = body(status_from(&hub, None).await).await;
    assert_eq!(
        status["network"],
        json!({"lobby": "open", "players": 3, "games": 1})
    );
}

#[tokio::test]
async fn the_pulse_shows_the_bricks_what_needs_attention_and_the_feed() {
    let hub = TestHub::start().await;
    let response = admin_get(&hub, "/v1/admin/pulse", None).await;
    assert_eq!(response.status(), 401);
    let cookie = new_admin(&hub, "Ada").await;

    let pulse = body(admin_get(&hub, "/v1/admin/pulse", Some(&cookie)).await).await;
    assert!(pulse["hub"]["commit"].is_string());
    // GitHub is never asked in the tests
    assert_eq!(pulse["hub"]["ci"], Value::Null);
    assert_eq!(pulse["network"]["lobby"], "asleep");
    assert_eq!(pulse["network"]["slots_used"], 0);
    assert_eq!(pulse["attention"], json!([]));
    assert_eq!(pulse["feed"], json!([]));

    let alex = new_account(&hub, "Alex").await;
    let sam = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 2).await;
    report(&hub, lobby, alex, sam).await;
    // a hosted world that failed
    sqlx::query(
        "INSERT INTO realms (id, kind, name, owner_id, state, failed_reason) \
         VALUES ($1, 'hosted', 'Broken', $2, 'failed', 'The server is gone.')",
    )
    .bind(Uuid::new_v4())
    .bind(alex)
    .execute(&hub.state.db)
    .await
    .unwrap();
    // the watch records the peak of the day, one line of the feed however often it rises
    let mut watch = Watch::default();
    watch.look(&hub.state).await.unwrap();
    hub.probe.answer(0, Some(5));
    monitor::check_running(&hub.state, &Timings::default(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    watch.look(&hub.state).await.unwrap();

    let pulse = body(admin_get(&hub, "/v1/admin/pulse", Some(&cookie)).await).await;
    let network = &pulse["network"];
    assert_eq!(network["lobby"], "open");
    assert_eq!(network["players"], 5);
    assert_eq!(network["peak_today"], 5);
    assert_eq!(network["slots_used"], 1);
    assert_eq!(pulse["worlds"]["failed"], 1);
    let attention: Vec<(&str, &str, &str)> = pulse["attention"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().unwrap(),
                item["severity"].as_str().unwrap(),
                item["href"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        attention,
        [
            ("reports", "warning", "/accounts"),
            ("worlds_failed", "warning", "/worlds?state=failed"),
        ]
    );
    assert_eq!(pulse["attention"][0]["title"], "1 open report to read");
    let feed = pulse["feed"].as_array().unwrap();
    assert_eq!(feed.len(), 1, "{feed:?}");
    assert_eq!(feed[0]["kind"], "peak");
    assert_eq!(feed[0]["text"], "New peak of the day: 5 players online");
}

/// The next event of a stream, as its `event:` name.
async fn next_event(body: &mut Body) -> String {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("an event within 5 s")
            .unwrap()
            .unwrap();
        let Ok(data) = frame.into_data() else {
            continue;
        };
        let text = String::from_utf8(data.to_vec()).unwrap();
        if let Some(name) = text.lines().find_map(|line| line.strip_prefix("event: ")) {
            assert!(text.contains("data: {}"), "{text}");
            return name.to_owned();
        }
    }
}

#[tokio::test]
async fn the_stream_tells_an_admin_what_to_read_again() {
    let hub = TestHub::start().await;
    let response = admin_get(&hub, "/v1/admin/stream", None).await;
    assert_eq!(response.status(), 401);
    let cookie = new_admin(&hub, "Ada").await;
    let response = admin_get(&hub, "/v1/admin/stream", Some(&cookie)).await;
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let mut stream = response.into_body();

    hub.state.notify(Topic::Accounts);
    assert_eq!(next_event(&mut stream).await, "accounts");

    // a report sent by a server of the network, seen at once
    let alex = new_account(&hub, "Alex").await;
    let sam = new_account(&hub, "Sam").await;
    let lobby = running_lobby(&hub, 1).await;
    report(&hub, lobby, alex, sam).await;
    assert_eq!(next_event(&mut stream).await, "reports");
    assert_eq!(next_event(&mut stream).await, "pulse");

    // what the realm monitor changes, seen by its watch
    let mut watch = Watch::default();
    watch.look(&hub.state).await.unwrap();
    // its first look records the peak of the day, of the lobby's player
    assert_eq!(next_event(&mut stream).await, "pulse");
    hub.probe.answer(0, Some(4));
    monitor::check_running(&hub.state, &Timings::default(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    watch.look(&hub.state).await.unwrap();
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(next_event(&mut stream).await);
    }
    seen.sort();
    // the new peak of the day, then the network's players and the Pulse that shows them
    assert_eq!(seen, ["network", "pulse", "pulse"]);
}

/// A moderator's `Cookie` header.
async fn new_moderator(hub: &TestHub, username: &str) -> String {
    let cookie = new_admin(hub, username).await;
    admin::revoke(&hub.state.db, username, RoleArg::Admin)
        .await
        .unwrap();
    admin::grant(&hub.state.db, username, RoleArg::Moderator, None)
        .await
        .unwrap();
    cookie
}

#[tokio::test]
async fn the_map_tells_an_admin_the_machine_relay_and_day_and_a_moderator_less() {
    let hub = TestHub::start().await;
    let admin_cookie = new_admin(&hub, "boss").await;
    let moderator = new_moderator(&hub, "mira").await;
    let owner = new_account(&hub, "sol").await;
    running_lobby(&hub, 2).await;
    // a realm that failed to start, and one started by its owner and stopped since: the day
    // tells both from their runs
    for (name, run) in [
        (
            "Harbor",
            "now() - interval '30 minutes', NULL, now() - interval '29 minutes', 'failed'",
        ),
        (
            "Castle",
            "now() - interval '2 hours', now() - interval '119 minutes', now() - interval '1 hour', 'stopped'",
        ),
    ] {
        let realm = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO realms (id, kind, name, owner_id, state) VALUES ($1, 'hosted', $2, $3, 'stopped')",
        )
        .bind(realm)
        .bind(name)
        .bind(owner)
        .execute(&hub.state.db)
        .await
        .unwrap();
        sqlx::query(&format!(
            "INSERT INTO realm_runs (realm_id, started_by, started_at, running_at, ended_at, outcome) \
             VALUES ($1, $2, {run})"
        ))
        .bind(realm)
        .bind(owner)
        .execute(&hub.state.db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO relay_sessions (opened_at, closed_at, friends, bytes) \
         VALUES (now() - interval '1 hour', now() - interval '20 minutes', 2, 1000)",
    )
    .execute(&hub.state.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO presence_spans (account_id, mode, started_at) \
         VALUES ($1, 'invite_host', now() - interval '5 minutes')",
    )
    .bind(owner)
    .execute(&hub.state.db)
    .await
    .unwrap();

    let pulse = body(admin_get(&hub, "/v1/admin/pulse", Some(&admin_cookie)).await).await;
    assert_eq!(pulse["accounts"]["accounts"], 3);
    assert!(pulse["accounts"]["sessions"].as_i64().unwrap() >= 3);
    assert_eq!(pulse["relay"]["enabled"], false);
    assert_eq!(pulse["relay"]["open"], 0);
    // no probe in the tests
    assert_eq!(pulse["machine"], Value::Null);
    let pulse = body(admin_get(&hub, "/v1/admin/pulse", Some(&moderator)).await).await;
    assert_eq!(
        (&pulse["accounts"], &pulse["relay"], &pulse["machine"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );

    let kinds = |today: &Value| -> Vec<String> {
        today["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line["kind"].as_str().unwrap().to_owned())
            .collect()
    };
    let today = body(admin_get(&hub, "/v1/admin/today", Some(&admin_cookie)).await).await;
    let all = kinds(&today);
    for kind in ["lobby_woke", "realm_failed", "invite_open", "invites_over"] {
        assert!(all.iter().any(|k| k == kind), "{kind} in {all:?}");
    }
    let texts: Vec<&str> = today["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap())
        .collect();
    assert!(texts.contains(&"Harbor failed to start"));
    assert!(texts.contains(&"Harbor started by sol"));
    assert!(texts.contains(&"Castle started by sol"));
    assert!(texts.contains(&"Castle stopped"));
    assert!(texts.contains(&"sol started inviting friends"));
    assert!(texts.contains(&"1 invitation of friends over today, 2 friends in all"));
    // the latest first
    let ats: Vec<i64> = today["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["at"].as_i64().unwrap())
        .collect();
    assert!(ats.windows(2).all(|pair| pair[0] >= pair[1]));

    let today = body(admin_get(&hub, "/v1/admin/today", Some(&moderator)).await).await;
    assert!(
        kinds(&today)
            .iter()
            .all(|kind| ["record", "night", "peak", "lobby_woke"].contains(&kind.as_str())),
        "{:?}",
        kinds(&today)
    );
    assert_eq!(admin_get(&hub, "/v1/admin/today", None).await.status(), 401);
}
