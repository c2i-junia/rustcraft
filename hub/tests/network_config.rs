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
async fn an_admin_forces_the_whim_of_the_week() {
    let hub = TestHub::start().await;
    let cookie = admin_cookie(&hub, "Sam").await;
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    let whim = &overview["whim"];
    assert_eq!(whim["forced"], false);
    assert_eq!(whim["current"]["id"], whim["turn"]["id"]);
    let other = ["night", "swift", "leap"]
        .into_iter()
        .find(|id| whim["turn"]["id"] != *id)
        .unwrap();

    let path = "/v1/admin/network/whim";
    let (status, _) = admin(&hub, &cookie, "PUT", path, Some(json!({"whim": other}))).await;
    assert_eq!(status, 200);
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    assert_eq!(overview["whim"]["forced"], true);
    assert_eq!(overview["whim"]["current"]["id"], other);

    let (status, _) = admin(&hub, &cookie, "PUT", path, Some(json!({"whim": "none"}))).await;
    assert_eq!(status, 200);
    let (_, overview) = admin(&hub, &cookie, "GET", "/v1/admin/network/overview", None).await;
    assert_eq!(overview["whim"]["current"], Value::Null);
    let (status, refusal) = admin(&hub, &cookie, "PUT", path, Some(json!({"whim": "fog"}))).await;
    assert_eq!(status, 400);
    assert_eq!(refusal["problems"][0]["field"], "whims[0].whim");

    // back to the whim of its turn
    let (status, version) = admin(&hub, &cookie, "PUT", path, Some(json!({"whim": null}))).await;
    assert_eq!(status, 200);
    assert_eq!(version["version"], 4);
    assert_eq!(version["config"].get("whims"), None);
}
