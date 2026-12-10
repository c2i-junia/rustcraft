//! The Official server page of the web admin: waking the lobby, when the network sleeps, the
//! versioned configuration of the network and the kill switch of its games.

mod common;

use std::net::SocketAddr;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_agent_protocol::Request as AgentRequest;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    network::{Catalogue, Game, Rewards},
    realms::monitor::{self, Timings},
};
use rustcraft_protocol::api::RealmKind;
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

/// An admin, logged in to the web admin: its `Cookie` header.
async fn admin_cookie(hub: &TestHub, username: &str) -> String {
    new_account(hub, username).await;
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
    set_cookie.split(';').next().unwrap().to_owned()
}

async fn call(
    hub: &TestHub,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    json: Option<Value>,
) -> Response<Body> {
    let mut request = Request::builder()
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

/// An admin's call: its status and body.
async fn admin(
    hub: &TestHub,
    cookie: &str,
    method: &str,
    path: &str,
    json: Option<Value>,
) -> (u16, Value) {
    let response = call(hub, method, path, Some(cookie), json).await;
    let status = response.status().as_u16();
    (status, body(response).await)
}

fn lobby_starts(hub: &TestHub) -> Vec<Uuid> {
    hub.agent
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            AgentRequest::Start {
                realm,
                kind: RealmKind::Lobby,
                ..
            } => Some(realm),
            _ => None,
        })
        .collect()
}

async fn audited(hub: &TestHub, action: &str) -> Vec<Value> {
    sqlx::query_scalar("SELECT details FROM audit_log WHERE action = $1 ORDER BY id")
        .bind(action)
        .fetch_all(&hub.state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_admin_wakes_the_lobby_without_a_player_once() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    assert_eq!(overview["lobby"]["state"], "asleep");
    assert_eq!(overview["lobby"]["since"], Value::Null);

    // Two at once start one lobby: they wait for the same lock as the players
    let (first, second) = tokio::join!(
        admin(&hub, &cookie, "POST", "/v1/admin/network/lobby/wake", None),
        admin(&hub, &cookie, "POST", "/v1/admin/network/lobby/wake", None),
    );
    assert_eq!((first.0, second.0), (200, 200));
    let started = [&first.1, &second.1]
        .iter()
        .filter(|answer| answer["started"] == true)
        .count();
    assert_eq!(started, 1);
    let lobbies = lobby_starts(&hub);
    assert_eq!(lobbies.len(), 1);
    let woken = audited(&hub, "network_lobby_woken").await;
    assert_eq!(woken.len(), 1);
    assert_eq!(woken[0]["realm_id"], lobbies[0].to_string());

    // A player arriving now waits for it, and no other starts
    let (_, player) = new_account(&hub, "Alex").await;
    let response = hub
        .send("GET", "/v1/network", PEER, Some(&player), None)
        .await;
    assert_eq!(body(response).await["lobby"], "starting");
    assert_eq!(lobby_starts(&hub).len(), 1);
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    assert_eq!(overview["lobby"]["state"], "starting");
    assert_eq!(overview["slots_used"], 1);

    // Not for a player
    let response = call(
        &hub,
        "POST",
        "/v1/admin/network/lobby/wake",
        Some(&format!("rustcraft_admin={player}")),
        None,
    )
    .await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn the_monitor_puts_the_lobby_to_sleep_after_the_time_the_admins_set() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (status, sleep) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    assert_eq!(status, 200);
    assert_eq!(sleep["sleep"]["idle_seconds"], 600);
    assert_eq!(sleep["sleep"]["ending_grace_seconds"], 30);

    // Out of bounds, refused
    let set = |idle: i64, grace: i64| json!({"idle_seconds": idle, "ending_grace_seconds": grace});
    let path = "/v1/admin/network/settings";
    assert_eq!(
        admin(&hub, &cookie, "PUT", path, Some(set(30, 30))).await.0,
        400
    );
    assert_eq!(
        admin(&hub, &cookie, "PUT", path, Some(set(600, 0))).await.0,
        400
    );
    let (status, view) = admin(&hub, &cookie, "PUT", path, Some(set(120, 20))).await;
    assert_eq!(status, 200);
    assert_eq!(view["idle_seconds"], 120);
    assert_eq!(view["default_idle_seconds"], 600);
    assert_eq!(audited(&hub, "network_sleep_set").await.len(), 1);

    // A lobby without a player sleeps after 2 minutes, not 10
    admin(&hub, &cookie, "POST", "/v1/admin/network/lobby/wake", None).await;
    let lobby = lobby_starts(&hub)[0];
    let slot: i16 = sqlx::query_scalar("SELECT slot FROM realms WHERE id = $1")
        .bind(lobby)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    hub.probe.answer(slot as u16, Some(0));
    let timings = Timings::default();
    let empty = OffsetDateTime::now_utc();
    monitor::check_starting(&hub.state, &timings, empty)
        .await
        .unwrap();
    monitor::check_running(&hub.state, &timings, empty)
        .await
        .unwrap();
    let stopped = |hub: &TestHub| {
        hub.agent
            .requests()
            .contains(&AgentRequest::Stop { realm: lobby })
    };
    let later = |seconds| empty + time::Duration::seconds(seconds);
    monitor::check_running(&hub.state, &timings, later(119))
        .await
        .unwrap();
    assert!(!stopped(&hub));
    monitor::check_running(&hub.state, &timings, later(120))
        .await
        .unwrap();
    assert!(stopped(&hub));

    // The page tells why it sleeps
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    assert_eq!(overview["lobby"]["state"], "asleep");
    assert_eq!(overview["lobby"]["idle_stopped_after"], 120);
    assert!(overview["lobby"]["since"].is_i64());
}

/// The configuration of the network as JSON, from the page.
async fn config(hub: &TestHub, cookie: &str) -> Value {
    let (status, page) = admin(hub, cookie, "GET", "/v1/admin/network/config", None).await;
    assert_eq!(status, 200);
    page
}

#[tokio::test]
async fn a_draft_is_checked_published_and_rolled_back() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;

    // The first version is the file's
    let page = config(&hub, &cookie).await;
    assert_eq!(page["current"]["version"], 1);
    assert_eq!(page["current"]["author"], "hub");
    assert_eq!(page["draft"], Value::Null);
    assert_eq!(page["history"].as_array().unwrap().len(), 1);
    let first = page["current"]["config"].clone();
    assert_eq!(first["games"][2]["id"], "arena");
    assert_eq!(first["games"][2]["enabled"], true);

    // A bad draft is refused field by field, and not written
    let mut bad = first.clone();
    bad["games"][2]["max_players"] = json!(0);
    bad["games"][3]["id"] = json!("Bad Id");
    bad["seasons"] = json!([{"number": 1, "start": "2027-01-05"}]);
    let draft = "/v1/admin/network/config/draft";
    let (status, refusal) = admin(&hub, &cookie, "PUT", draft, Some(json!({"config": bad}))).await;
    assert_eq!(status, 400);
    assert_eq!(refusal["error"], "invalid_request");
    let fields: Vec<&str> = refusal["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| problem["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        ["games[2].min_players", "games[3].id", "seasons[0].start"]
    );
    assert_eq!(config(&hub, &cookie).await["draft"], Value::Null);
    let (status, _) = admin(
        &hub,
        &cookie,
        "PUT",
        draft,
        Some(json!({"toml": "[[games]]\nid = 3"})),
    )
    .await;
    assert_eq!(status, 400);

    // A good one shows its diff, and changes nothing until it is published
    let mut good = first.clone();
    good["games"][2]["name"] = json!("The Big Cage");
    good["seasons"] = json!([{"number": 1, "start": "2027-01-04"}]);
    let (status, saved) = admin(&hub, &cookie, "PUT", draft, Some(json!({"config": good}))).await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["base_version"], 1);
    assert_eq!(saved["stale"], false);
    let hunks = saved["diff"].as_array().unwrap();
    assert!(hunks.iter().any(|hunk| hunk["place"] == "games: arena"
        && hunk["lines"]
            .as_array()
            .unwrap()
            .contains(&json!({"op": "+", "text": "name = \"The Big Cage\""}))));
    assert_eq!(
        hub.state.realms.games.get().game("arena").unwrap().name,
        "The Cage"
    );

    // Published: in use at once, audited with its diff
    let publish = "/v1/admin/network/config/publish";
    let (status, published) = admin(
        &hub,
        &cookie,
        "POST",
        publish,
        Some(json!({"note": "A bigger cage, and season 1 in January"})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(published["version"], 2);
    assert_eq!(published["author"], "admin:Sam");
    let live = hub.state.realms.games.get();
    assert_eq!(live.game("arena").unwrap().name, "The Big Cage");
    assert_eq!(live.seasons.len(), 1);
    assert_eq!(hub.state.realms.games.version(), 2);
    let audit = audited(&hub, "network_config_published").await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0]["version"], 2);
    assert!(audit[0]["diff"]
        .as_str()
        .unwrap()
        .contains("+name = \"The Big Cage\""));
    let page = config(&hub, &cookie).await;
    assert_eq!(page["draft"], Value::Null);
    assert_eq!(
        page["history"][0]["note"],
        "A bigger cage, and season 1 in January"
    );
    // nothing left to publish
    assert_eq!(
        admin(&hub, &cookie, "POST", publish, Some(json!({})))
            .await
            .0,
        400
    );
    assert_eq!(admin(&hub, &cookie, "DELETE", draft, None).await.0, 404);

    // An old version tells what it changed, and going back publishes a copy of it
    let (_, two) = admin(
        &hub,
        &cookie,
        "GET",
        "/v1/admin/network/config/versions/2",
        None,
    )
    .await;
    assert!(!two["diff"].as_array().unwrap().is_empty());
    let (status, restored) = admin(
        &hub,
        &cookie,
        "POST",
        "/v1/admin/network/config/versions/1/restore",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(restored["version"], 3);
    assert_eq!(restored["note"], "Back to version 1");
    assert_eq!(restored["config"], first);
    assert_eq!(
        hub.state.realms.games.get().game("arena").unwrap().name,
        "The Cage"
    );
    assert_eq!(
        audited(&hub, "network_config_published").await[1]["restored_from"],
        1
    );
    // the version in use is not restored again
    let again = "/v1/admin/network/config/versions/3/restore";
    assert_eq!(
        admin(&hub, &cookie, "POST", again, Some(json!({}))).await.0,
        400
    );
    let missing = "/v1/admin/network/config/versions/9/restore";
    assert_eq!(
        admin(&hub, &cookie, "POST", missing, Some(json!({})))
            .await
            .0,
        404
    );

    // A draft can be thrown away
    admin(&hub, &cookie, "PUT", draft, Some(json!({"config": good}))).await;
    assert_eq!(admin(&hub, &cookie, "DELETE", draft, None).await.0, 204);
    assert_eq!(config(&hub, &cookie).await["draft"], Value::Null);
}

/// The realm token the agent was given for `realm`.
fn token_of(hub: &TestHub, realm: Uuid) -> String {
    hub.agent
        .requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            AgentRequest::Start {
                realm: started,
                token,
                ..
            } if started == realm => Some(token),
            _ => None,
        })
        .unwrap()
}

/// A call of a network's server, with the realm token of `realm`.
async fn realm_call(
    hub: &TestHub,
    realm: Uuid,
    method: &str,
    path: &str,
    json: Option<Value>,
) -> (u16, Value) {
    let request = Request::builder()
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

#[tokio::test]
async fn a_game_turned_off_leaves_the_queue_and_its_rounds_end() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (alex, player) = new_account(&hub, "Alex").await;

    // A lobby, and an instance of The Cage, which Alex queued for
    hub.send("GET", "/v1/network", PEER, Some(&player), None)
        .await;
    let lobby = lobby_starts(&hub)[0];
    let queue = json!({"account": alex, "game": "arena"});
    let (status, _) = realm_call(
        &hub,
        lobby,
        "POST",
        "/v1/network/queue",
        Some(queue.clone()),
    )
    .await;
    assert_eq!(status, 202);
    let starts_before = hub.agent.requests().len();

    // A draft waits; the switch publishes at once, and turns the game off in the draft too
    let mut draft = config(&hub, &cookie).await["current"]["config"].clone();
    draft["games"][0]["name"] = json!("Collapse!");
    admin(
        &hub,
        &cookie,
        "PUT",
        "/v1/admin/network/config/draft",
        Some(json!({"config": draft})),
    )
    .await;
    let (status, version) = admin(
        &hub,
        &cookie,
        "PUT",
        "/v1/admin/network/games/arena/enabled",
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(version["version"], 2);
    assert_eq!(version["note"], "Turned off The Cage");
    let page = config(&hub, &cookie).await;
    assert_eq!(page["draft"]["config"]["games"][2]["enabled"], false);
    assert_eq!(page["draft"]["config"]["games"][0]["name"], "Collapse!");
    assert_eq!(page["draft"]["stale"], true);
    // turning it off again changes nothing
    let (_, same) = admin(
        &hub,
        &cookie,
        "PUT",
        "/v1/admin/network/games/arena/enabled",
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(same["version"], 2);
    let missing = "/v1/admin/network/games/nope/enabled";
    let off = Some(json!({"enabled": false}));
    assert_eq!(admin(&hub, &cookie, "PUT", missing, off).await.0, 404);

    // The queue takes nobody to it, and does not start it; the servers' list leaves it out
    let (status, refusal) = realm_call(&hub, lobby, "POST", "/v1/network/queue", Some(queue)).await;
    assert_eq!(status, 400);
    assert_eq!(
        refusal["message"],
        "The Cage is closed for now. Try another game."
    );
    assert_eq!(hub.agent.requests().len(), starts_before);
    let (_, games) = realm_call(&hub, lobby, "GET", "/v1/network/games", None).await;
    assert!(games
        .as_array()
        .unwrap()
        .iter()
        .all(|game| game["id"] != "arena"));
    // its instance is left to end its round
    let instance: String =
        sqlx::query_scalar("SELECT state FROM realms WHERE kind = 'game' AND game = 'arena'")
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(instance, "starting");

    // Turned on again, the queue takes players to it
    admin(
        &hub,
        &cookie,
        "PUT",
        "/v1/admin/network/games/arena/enabled",
        Some(json!({"enabled": true})),
    )
    .await;
    let queue = json!({"account": alex, "game": "arena"});
    let (status, _) = realm_call(&hub, lobby, "POST", "/v1/network/queue", Some(queue)).await;
    assert_eq!(status, 202);
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    let arena = &overview["games"][2];
    assert_eq!(
        (arena["id"].clone(), arena["enabled"].clone()),
        (json!("arena"), json!(true))
    );
}

#[tokio::test]
async fn an_announcement_reaches_the_config_of_the_network_while_it_runs() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (_, player) = new_account(&hub, "Alex").await;
    hub.send("GET", "/v1/network", PEER, Some(&player), None)
        .await;
    let lobby = lobby_starts(&hub)[0];
    let path = "/v1/admin/network/announcements";
    let now = OffsetDateTime::now_utc().unix_timestamp();

    for wrong in [
        json!({"text": "  "}),
        json!({"text": "x".repeat(201)}),
        json!({"text": "Two\nlines"}),
        json!({"text": "Soon", "starts_at": now + 3600, "ends_at": now + 60}),
        json!({"text": "Later", "starts_at": now + 40 * 86_400}),
    ] {
        let (status, _) = admin(&hub, &cookie, "POST", path, Some(wrong)).await;
        assert_eq!(status, 400);
    }
    let (status, running) = admin(
        &hub,
        &cookie,
        "POST",
        path,
        Some(json!({"text": " Maintenance at 21:00 "})),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(running["state"], "running");
    assert_eq!(running["ends_at"], Value::Null);
    let (status, later) = admin(
        &hub,
        &cookie,
        "POST",
        path,
        Some(
            json!({"text": "Tonight: Game Night", "starts_at": now + 3600, "ends_at": now + 7200}),
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(later["state"], "scheduled");

    // only the one running reaches the servers
    let (status, config) = realm_call(
        &hub,
        lobby,
        "GET",
        &format!("/v1/realms/{lobby}/config"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        config["announcements"],
        json!([{"id": running["id"], "text": "Maintenance at 21:00"}])
    );
    let (_, list) = admin(&hub, &cookie, "GET", path, None).await;
    assert_eq!(list["announcements"].as_array().unwrap().len(), 2);

    // stopped, it leaves the config, and is not stopped twice
    let stop = format!("{path}/{}/stop", running["id"]);
    let (status, _) = admin(&hub, &cookie, "POST", &stop, None).await;
    assert_eq!(status, 204);
    let (status, _) = admin(&hub, &cookie, "POST", &stop, None).await;
    assert_eq!(status, 404);
    let (_, config) = realm_call(
        &hub,
        lobby,
        "GET",
        &format!("/v1/realms/{lobby}/config"),
        None,
    )
    .await;
    assert_eq!(config.get("announcements"), None);
    // a scheduled one may be stopped before it starts
    let (status, _) = admin(
        &hub,
        &cookie,
        "POST",
        &format!("{path}/{}/stop", later["id"]),
        None,
    )
    .await;
    assert_eq!(status, 204);
    let (_, list) = admin(&hub, &cookie, "GET", path, None).await;
    assert!(list["announcements"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["state"] == "over" && item["stopped_by"] == "admin:Sam"));
    assert_eq!(audited(&hub, "network_announcement_created").await.len(), 2);
    assert_eq!(audited(&hub, "network_announcement_stopped").await.len(), 2);
}

#[tokio::test]
async fn a_warning_goes_to_the_server_of_its_player_until_it_is_delivered() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (alex, player) = new_account(&hub, "Alex").await;
    hub.send("GET", "/v1/network", PEER, Some(&player), None)
        .await;
    let lobby = lobby_starts(&hub)[0];
    let (status, warned) = admin(
        &hub,
        &cookie,
        "POST",
        &format!("/v1/admin/moderation/players/{alex}/warn"),
        Some(json!({"reason": "mind your words"})),
    )
    .await;
    assert_eq!(status, 201);
    let config_path = format!("/v1/realms/{lobby}/config");

    // not before the server says Alex is connected to it
    let (_, config) = realm_call(&hub, lobby, "GET", &config_path, None).await;
    assert_eq!(config.get("warnings"), None);
    let (status, _) = realm_call(
        &hub,
        lobby,
        "PUT",
        "/v1/network/parties",
        Some(json!({"accounts": [alex]})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, config) = realm_call(&hub, lobby, "GET", &config_path, None).await;
    assert_eq!(
        config["warnings"],
        json!([{"id": warned["id"], "account": alex, "reason": "mind your words"}])
    );

    let (status, _) = realm_call(
        &hub,
        lobby,
        "POST",
        "/v1/network/warnings/delivered",
        Some(json!({"ids": [warned["id"]]})),
    )
    .await;
    assert_eq!(status, 204);
    let (_, config) = realm_call(&hub, lobby, "GET", &config_path, None).await;
    assert_eq!(config.get("warnings"), None);
    let (_, file) = admin(
        &hub,
        &cookie,
        "GET",
        &format!("/v1/admin/accounts/{alex}/file"),
        None,
    )
    .await;
    assert!(file["warnings"][0]["delivered_at"].is_i64());
}

#[tokio::test]
async fn a_suspect_record_leaves_the_hall_with_its_ghosts() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (alex, _) = new_account(&hub, "Alex").await;
    let (bob, _) = new_account(&hub, "Bob").await;
    for (account, time) in [(alex, 50_000_i64), (bob, 60_000)] {
        sqlx::query(
            "INSERT INTO network_stats (account_id, game, played, wins, best_score, best_time_ms) \
             VALUES ($1, 'course', 1, 0, 3, $2)",
        )
        .bind(account)
        .bind(time)
        .execute(&hub.state.db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO network_ghosts (game, course, account_id, time_ms, data) \
         VALUES ('course', 'main', $1, 50000, '\\x00')",
    )
    .bind(alex)
    .execute(&hub.state.db)
    .await
    .unwrap();
    let record = |hall: &Value| {
        hall["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["game"] == "course")
            .cloned()
            .unwrap()
    };
    let (status, hall) = admin(&hub, &cookie, "GET", "/v1/admin/network/hall", None).await;
    assert_eq!(status, 200);
    assert_eq!(record(&hall)["holder"]["account"], json!(alex));
    assert_eq!(
        record(&hall)["value"],
        json!({"kind": "time", "value": 50000})
    );

    let path = "/v1/admin/network/hall/remove";
    let (status, _) = admin(
        &hub,
        &cookie,
        "POST",
        path,
        Some(json!({"game": "course", "account": alex, "kind": "wins"})),
    )
    .await;
    assert_eq!(status, 400);
    let remove = json!({"game": "course", "account": alex, "kind": "time"});
    let (status, removed) = admin(&hub, &cookie, "POST", path, Some(remove.clone())).await;
    assert_eq!(status, 200);
    assert_eq!(removed, json!({"value": 50000, "ghosts": 1}));
    let (status, _) = admin(&hub, &cookie, "POST", path, Some(remove)).await;
    assert_eq!(status, 404);

    // the next best holds it now
    let (_, hall) = admin(&hub, &cookie, "GET", "/v1/admin/network/hall", None).await;
    assert_eq!(record(&hall)["holder"]["account"], json!(bob));
    let ghosts: i64 = sqlx::query_scalar("SELECT count(*) FROM network_ghosts")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(ghosts, 0);
    let details = audited(&hub, "network_record_removed").await;
    assert_eq!(details.len(), 1);
    assert_eq!(details[0]["game"], "course");
    assert_eq!(details[0]["value"], 50000);
}

#[tokio::test]
async fn the_economy_counts_the_coins_held_and_the_cosmetics_bought() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (alex, _) = new_account(&hub, "Alex").await;
    sqlx::query("INSERT INTO network_profiles (account_id, coins) VALUES ($1, 120)")
        .bind(alex)
        .execute(&hub.state.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO network_cosmetics (account_id, cosmetic, price) \
         VALUES ($1, 'trail_embers', 150)",
    )
    .bind(alex)
    .execute(&hub.state.db)
    .await
    .unwrap();

    let (status, economy) = admin(&hub, &cookie, "GET", "/v1/admin/network/economy", None).await;
    assert_eq!(status, 200);
    let days = economy["days"].as_array().unwrap();
    assert_eq!(days.len(), 14);
    assert!(days.iter().all(|day| day["coins"] == 0));
    assert_eq!(
        (
            &economy["circulation"],
            &economy["holders"],
            &economy["bought"],
            &economy["spent"]
        ),
        (&json!(120), &json!(1), &json!(1), &json!(150))
    );
    assert_eq!(
        economy["top"],
        json!([{"cosmetic": "trail_embers", "kind": "trail", "bought": 1, "coins": 150}])
    );

    // the log offers its actions and actors to filter by
    let (status, facets) = admin(&hub, &cookie, "GET", "/v1/admin/audit/facets", None).await;
    assert_eq!(status, 200);
    assert!(facets["actions"]
        .as_array()
        .unwrap()
        .contains(&json!("admin_login")));
    assert!(facets["actors"]
        .as_array()
        .unwrap()
        .contains(&json!("admin:Sam")));
    let (_, log) = admin(
        &hub,
        &cookie,
        "GET",
        "/v1/admin/audit?actor=admin:Sam",
        None,
    )
    .await;
    let entries = log["entries"].as_array().unwrap();
    assert!(!entries.is_empty());
    assert!(entries.iter().all(|entry| entry["actor"] == "admin:Sam"));
}

/// The migration that takes Trapline out of a configuration already in the database, where it
/// stood among the games: a new version without it, the draft pruned too, once.
#[tokio::test]
async fn trapline_leaves_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0032_network_remove_trapline.sql");
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as the official hub had it: between The Pass and The Descent
    let mut before = Catalogue::default();
    let place = before
        .games
        .iter()
        .position(|game| game.id == "descent")
        .unwrap();
    before.games.insert(
        place,
        Game {
            id: "trapline".to_string(),
            name: "Trapline".to_string(),
            enabled: true,
            min_players: 2,
            max_players: 8,
            rewards: Rewards {
                participation: 2,
                win: 10,
                ..Rewards::default()
            },
        },
    );
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds nothing to take out
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(
        Catalogue::parse(&versions[1].1).unwrap(),
        Catalogue::default()
    );
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), Catalogue::default());
}

/// The migration that takes the removed games out of a configuration already in the database: a
/// new version without them, and the draft pruned too. A hub without them gets no version.
#[tokio::test]
async fn the_removed_games_leave_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0029_network_prune_games.sql");
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as a hub deployed before had it: the games among the others, one of them last
    let mut before = Catalogue::default();
    let removed = |id: &str| Game {
        id: id.to_string(),
        name: id.to_string(),
        enabled: true,
        min_players: 2,
        max_players: 8,
        rewards: Rewards {
            win: 10,
            ..Rewards::default()
        },
    };
    before.games.insert(5, removed("firebrand"));
    before.games.insert(6, removed("front"));
    before.games.push(removed("rail"));
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds nothing to take out
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    assert_eq!(
        Catalogue::parse(&versions[1].1).unwrap(),
        Catalogue::default()
    );
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), Catalogue::default());
}

/// The migration that adds The Skyway to a configuration already in the database: a new version
/// with it after the other games, and the draft too. A configuration that names it is left alone.
#[tokio::test]
async fn the_skyway_joins_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0031_skyway.sql");
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as the live hub had it: every game before The Skyway, which came last then (those added
    // after it are not there yet)
    let after = catalogue_up_to("skyway");
    let mut before = after.clone();
    assert_eq!(before.games.last().unwrap().id, "skyway");
    before.games.pop();
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds it there
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    assert_eq!(Catalogue::parse(&versions[1].1).unwrap(), after);
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), after);
}

/// The migration that adds Skyblock to a configuration already in the database: a new version
/// with it after the other games, and the draft too. A configuration that names it is left alone.
#[tokio::test]
async fn skyblock_joins_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0036_skyblock.sql");
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as the live hub had it: every game before Skyblock (those added after it are not there
    // yet)
    let after = catalogue_up_to("skyblock");
    let mut before = after.clone();
    assert_eq!(before.games.last().unwrap().id, "skyblock");
    before.games.pop();
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds it there
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    assert_eq!(Catalogue::parse(&versions[1].1).unwrap(), after);
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), after);
}

/// The catalogue of `network.example.toml` with Bed Wars taking `max_players`.
fn bed_wars_at(max_players: u32) -> Catalogue {
    let mut catalogue = Catalogue::default();
    let bedwars = catalogue
        .games
        .iter_mut()
        .find(|game| game.id == "bedwars")
        .expect("Bed Wars in the example");
    bedwars.max_players = max_players;
    catalogue
}

/// `network.example.toml` as an operator wrote it, with Bed Wars taking `max_players`.
fn example_with_bed_wars_at(max_players: u32) -> String {
    let example = include_str!("../network.example.toml");
    let at = example
        .find("id = \"bedwars\"")
        .expect("Bed Wars in the example");
    let line = at
        + example[at..]
            .find("max_players = ")
            .expect("its max_players");
    let end = line + example[line..].find('\n').unwrap();
    format!(
        "{}max_players = {max_players}{}",
        &example[..line],
        &example[end..]
    )
}

/// Runs the migration `migration` twice on a database whose last version and draft have Bed
/// Wars at `from`, and checks that it has a new version and a draft at `to`, the rest kept.
async fn bed_wars_migrates(migration: &str, from: u32, to: u32) {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(bed_wars_at(from).to_toml())
    .execute(db)
    .await
    .unwrap();
    // the draft as an operator wrote it, in the form of the example file
    let draft = example_with_bed_wars_at(from);
    assert_eq!(Catalogue::parse(&draft).unwrap(), bed_wars_at(from));
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(&draft)
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds it migrated
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    assert_eq!(Catalogue::parse(&versions[1].1).unwrap(), bed_wars_at(to));
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), bed_wars_at(to));
}

/// The migration that lets Bed Wars take 16 players in a configuration already in the database:
/// a new version with its `max_players` at 16, and the draft too. A configuration whose Bed Wars
/// takes another count is left alone.
#[tokio::test]
async fn bed_wars_takes_sixteen_in_the_configuration_of_the_database() {
    bed_wars_migrates(
        include_str!("../migrations/0037_bedwars_sixteen.sql"),
        8,
        16,
    )
    .await;
}

/// The migration that lets Bed Wars take 18 players (six teams of three): as the one of 16.
#[tokio::test]
async fn bed_wars_takes_eighteen_in_the_configuration_of_the_database() {
    bed_wars_migrates(
        include_str!("../migrations/0039_bedwars_eighteen.sql"),
        16,
        18,
    )
    .await;
}

/// The migration that adds The Orb to a configuration already in the database: a new version
/// with it after the other games, and the draft too. A configuration that names it is left alone.
#[tokio::test]
async fn the_orb_joins_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0038_orb.sql");
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as the live hub had it: every game before The Orb, which came last then (those added after
    // it are not there yet)
    let after = catalogue_up_to("orb");
    let mut before = after.clone();
    assert_eq!(before.games.last().unwrap().id, "orb");
    before.games.pop();
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds it there
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    assert_eq!(Catalogue::parse(&versions[1].1).unwrap(), after);
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), after);
}

/// The migration that adds The Room Without Up to a configuration already in the database: a new
/// version with it after the other games, and the draft too. A configuration that names it is
/// left alone.
#[tokio::test]
async fn the_room_without_up_joins_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0041_weightless.sql");
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as the live hub had it: every game before The Room Without Up, which came last then
    let after = catalogue_up_to("weightless");
    let mut before = after.clone();
    assert_eq!(before.games.last().unwrap().id, "weightless");
    before.games.pop();
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds it there
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    assert_eq!(Catalogue::parse(&versions[1].1).unwrap(), after);
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(Catalogue::parse(&draft).unwrap(), after);
}

/// The built-in catalogue as it was when `game` was the last added: its games up to `game`.
fn catalogue_up_to(game: &str) -> Catalogue {
    let mut catalogue = Catalogue::default();
    let last = catalogue
        .games
        .iter()
        .position(|g| g.id == game)
        .unwrap_or_else(|| panic!("{game} is no game of the built-in catalogue"));
    catalogue.games.truncate(last + 1);
    catalogue
}

/// The migration that adds the games of the outer ring of the lobby to a configuration already
/// in the database: a new version with those it lacks after the other games, and the draft too.
/// A configuration that names them all is left alone, and one already named stays as it was.
#[tokio::test]
async fn the_games_of_the_outer_ring_join_the_configuration_of_the_database() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let migration = include_str!("../migrations/0042_outer_ring_games.sql");
    let joining = [
        "bombercraft",
        "chambers",
        "overload",
        "vertigo",
        "pit",
        "redline",
    ];
    sqlx::query("DELETE FROM network_config_versions")
        .execute(db)
        .await
        .unwrap();
    // as the live hub had it: every game before them (The Room Without Up came last then), the
    // draft with The Pit already, turned off by an admin
    let before = catalogue_up_to("weightless");
    let mut drafted = before.clone();
    let mut pit = Catalogue::default().game("pit").unwrap().clone();
    pit.enabled = false;
    drafted.games.push(pit.clone());
    sqlx::query(
        "INSERT INTO network_config_versions (version, content, author) VALUES (1, $1, 'hub')",
    )
    .bind(before.to_toml())
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_config_draft (content, base_version, author) VALUES ($1, 1, 'hub')",
    )
    .bind(drafted.to_toml())
    .execute(db)
    .await
    .unwrap();

    // twice: the second finds them there
    for _ in 0..2 {
        sqlx::raw_sql(migration).execute(db).await.unwrap();
    }

    let versions: Vec<(i32, String)> =
        sqlx::query_as("SELECT version, content FROM network_config_versions ORDER BY version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(versions.len(), 2, "{versions:?}");
    assert_eq!(versions[1].0, 2);
    let published = Catalogue::parse(&versions[1].1).unwrap();
    for game in joining {
        assert_eq!(
            published.game(game),
            Catalogue::default().game(game),
            "{game}"
        );
    }
    assert_eq!(published.seasons, before.seasons);
    let draft: String = sqlx::query_scalar("SELECT content FROM network_config_draft")
        .fetch_one(db)
        .await
        .unwrap();
    let draft = Catalogue::parse(&draft).unwrap();
    for game in joining {
        assert_eq!(
            draft.games.iter().filter(|g| g.id == game).count(),
            1,
            "{game}"
        );
    }
    assert_eq!(draft.game("pit"), Some(&pit));
}
