//! The web admin's Releases page: the game's version kept on its session, the players' games by
//! protocol, the history of the deployments written from the updater's status, and who may see
//! and act there.

mod common;

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request as HttpRequest, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_hub::{admin, config::RoleArg, deployments, router, update::Updates};
use rustcraft_protocol::{api::GAME_HEADER, PROTOCOL_ID};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// A new account: its id and its game session's token.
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
    let account = body(response).await;
    (
        account["account"]["id"].as_str().unwrap().parse().unwrap(),
        account["session"].as_str().unwrap().to_owned(),
    )
}

/// The `Cookie` header of a web admin session of `username`, who holds `role`.
async fn staff(hub: &TestHub, username: &str, role: RoleArg) -> String {
    new_account(hub, username).await;
    admin::grant(&hub.state.db, username, role, None)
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

/// `GET /v1/me` with the game session `token`, telling `game` when given.
async fn play(hub: &TestHub, token: &str, game: Option<&str>) {
    let mut request =
        HttpRequest::get("/v1/me").header(header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some(game) = game {
        request = request.header(GAME_HEADER, game);
    }
    let response = hub
        .app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
}

async fn session_game(hub: &TestHub, account: Uuid) -> (Option<i64>, Option<String>) {
    sqlx::query_as(
        "SELECT game_protocol, game_commit FROM sessions WHERE account_id = $1 AND kind = 'game'",
    )
    .bind(account)
    .fetch_one(&hub.state.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_game_s_version_is_kept_on_its_session() {
    let hub = TestHub::start().await;
    let (alex, token) = new_account(&hub, "alex").await;
    assert_eq!(session_game(&hub, alex).await, (None, None));

    play(&hub, &token, Some("119/86A9B7D1")).await;
    assert_eq!(
        session_game(&hub, alex).await,
        (Some(119), Some("86a9b7d1".into()))
    );
    // absent, or a protocol that does not read: the session keeps what it had, and the request
    // is not refused
    play(&hub, &token, None).await;
    play(&hub, &token, Some("one-nineteen")).await;
    assert_eq!(
        session_game(&hub, alex).await,
        (Some(119), Some("86a9b7d1".into()))
    );
    // a new game without a commit, or with one that does not read
    play(&hub, &token, Some("120/not-a-commit")).await;
    assert_eq!(session_game(&hub, alex).await, (Some(120), None));

    let cookie = staff(&hub, "mira", RoleArg::Moderator).await;
    let list = body(
        call(
            &hub,
            "GET",
            "/v1/admin/accounts?q=alex",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    let game = &list["accounts"][0]["game"];
    assert_eq!(game["protocol"], 120);
    assert_eq!(game["current"], 120 == PROTOCOL_ID);
    assert!(game["seen_at"].as_i64().unwrap() > 0);
    let detail = body(
        call(
            &hub,
            "GET",
            &format!("/v1/admin/accounts/{alex}"),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(detail["game"]["protocol"], 120);
    assert_eq!(detail["sessions"][0]["game_protocol"], 120);
    // a game session that never told its version (a game older than the header)
    let list = body(
        call(
            &hub,
            "GET",
            "/v1/admin/accounts?q=mira",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(list["accounts"][0]["game"]["protocol"], Value::Null);
    assert_eq!(list["accounts"][0]["game"]["current"], false);
}

#[tokio::test]
async fn the_active_players_are_counted_by_the_protocol_of_their_last_game() {
    let hub = TestHub::start().await;
    let current = PROTOCOL_ID.to_string();
    let older = (PROTOCOL_ID - 5).to_string();
    for (name, game) in [
        ("ana", Some(current.as_str())),
        ("bob", Some(current.as_str())),
        ("cid", Some(older.as_str())),
        ("dan", None),
        ("gone", Some(older.as_str())),
    ] {
        let (_, token) = new_account(&hub, name).await;
        play(&hub, &token, game).await;
    }
    // an account with two devices counts once, by the one it used last
    let (_, second) = new_account(&hub, "two").await;
    play(&hub, &second, Some(&older)).await;
    let response = hub
        .send(
            "POST",
            "/v1/sessions",
            PEER,
            None,
            Some(json!({"username": "two", "password": PASSWORD})),
        )
        .await;
    let newer = body(response).await["session"].as_str().unwrap().to_owned();
    play(&hub, &newer, Some(&current)).await;
    // seen 10 days ago: not active
    sqlx::query(
        "UPDATE sessions SET last_used_at = now() - interval '10 days' \
         WHERE account_id = (SELECT id FROM accounts WHERE username = 'gone')",
    )
    .execute(&hub.state.db)
    .await
    .unwrap();

    // the admin's own account has a game session that told nothing: one more unknown
    let cookie = staff(&hub, "boss", RoleArg::Admin).await;
    let page = body(call(&hub, "GET", "/v1/admin/releases", Some(&cookie), None).await).await;
    let games: Vec<(Value, Value, Value)> = page["protocols"]["games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|game| {
            (
                game["protocol"].clone(),
                game["accounts"].clone(),
                game["current"].clone(),
            )
        })
        .collect();
    assert_eq!(
        games,
        vec![
            (json!(PROTOCOL_ID), json!(3), json!(true)),
            (json!(PROTOCOL_ID - 5), json!(1), json!(false)),
            (Value::Null, json!(2), json!(false)),
        ]
    );
    let chain = &page["chain"]["games"];
    // an unknown game is not an older one
    assert_eq!(
        (
            &chain["active"],
            &chain["current"],
            &chain["older"],
            &chain["unknown"]
        ),
        (&json!(6), &json!(3), &json!(1), &json!(2))
    );
    assert_eq!(page["protocols"]["hub"], PROTOCOL_ID);
    assert_eq!(page["protocols"]["servers"], PROTOCOL_ID);
    assert_eq!(page["chain"]["hub"]["protocol"], PROTOCOL_ID);
}

/// A folder of the test, removed with it.
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn hub_with_updates() -> (TestHub, Dir) {
    let mut hub = TestHub::start().await;
    let id = Uuid::new_v4().simple().to_string();
    let dir = Dir(std::env::temp_dir().join(format!("hub-releases-{}", &id[..12])));
    std::fs::create_dir_all(dir.0.join("request")).unwrap();
    hub.state.updates = Some(Arc::new(Updates::new(dir.0.clone())));
    hub.app = router(hub.state.clone());
    (hub, dir)
}

/// Writes `status` as the updater's `status.json`, and has the hub read it as its watch does.
async fn updater_writes(hub: &TestHub, dir: &Dir, status: Value) {
    std::fs::write(dir.0.join("status.json"), status.to_string()).unwrap();
    deployments::sync_from(&hub.state.db, hub.state.updates.as_deref().unwrap()).await;
}

#[tokio::test]
async fn the_machine_runs_the_commit_of_its_last_update_though_the_hub_is_older() {
    let (hub, dir) = hub_with_updates().await;
    let cookie = staff(&hub, "boss", RoleArg::Admin).await;
    // an update that changed none of the hub's files left this hub running
    let built = "b1".repeat(20);
    std::fs::write(dir.0.join("built"), format!("{built}\n")).unwrap();
    let page = body(call(&hub, "GET", "/v1/admin/releases", Some(&cookie), None).await).await;
    assert_eq!(page["chain"]["hub"]["commit"], built.as_str());
    let pulse = body(call(&hub, "GET", "/v1/admin/pulse", Some(&cookie), None).await).await;
    assert_eq!(pulse["hub"]["commit"], built.as_str());
}

#[tokio::test]
async fn a_deployment_is_written_from_the_updater_s_status_with_its_steps() {
    let (hub, dir) = hub_with_updates().await;
    let cookie = staff(&hub, "boss", RoleArg::Admin).await;
    let asked = call(
        &hub,
        "POST",
        "/v1/admin/releases/deploy",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(asked.status(), 202);
    let id = body(asked).await["id"].as_str().unwrap().to_owned();
    let (actor, action): (String, String) =
        sqlx::query_as("SELECT actor, action FROM audit_log ORDER BY id DESC LIMIT 1")
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(
        (actor.as_str(), action.as_str()),
        ("admin:boss", "hub_update_requested")
    );
    std::fs::remove_file(dir.0.join("request/update")).unwrap();

    // under way: the step that runs has no end yet
    updater_writes(
        &hub,
        &dir,
        json!({"state": "running", "id": id, "kind": "update", "step": "building",
            "started_at": 1000, "from": "0b76fd9a", "to": "86a9b7d1",
            "from_protocol": 118, "to_protocol": 119, "log": ["== building"],
            "steps": [{"step": "fetching", "started_at": 1000, "finished_at": 1008},
                {"step": "building", "started_at": 1008}]}),
    )
    .await;
    let page = body(call(&hub, "GET", "/v1/admin/releases", Some(&cookie), None).await).await;
    let last = &page["deployments"][0];
    // started long ago (1970): the updater died
    assert_eq!(last["result"], "stalled");
    assert_eq!(last["steps"][1]["finished_at"], Value::Null);

    // done: the last step ends with it
    updater_writes(
        &hub,
        &dir,
        json!({"state": "done", "id": id, "kind": "update", "started_at": 1000,
            "finished_at": 1600, "from": "0b76fd9a", "to": "86a9b7d1",
            "from_protocol": 118, "to_protocol": 119, "log": [],
            "steps": [{"step": "fetching", "started_at": 1000, "finished_at": 1008},
                {"step": "building", "started_at": 1008, "finished_at": 1590},
                {"step": "checking", "started_at": 1590}]}),
    )
    .await;
    let page = body(call(&hub, "GET", "/v1/admin/releases", Some(&cookie), None).await).await;
    assert_eq!(page["deployments"].as_array().unwrap().len(), 1);
    let last = &page["deployments"][0];
    assert_eq!(last["id"], id.as_str());
    assert_eq!(last["kind"], "update");
    assert_eq!(last["result"], "running");
    assert_eq!(last["requested_by"]["actor"], "admin:boss");
    assert_eq!(last["requested_by"]["username"], "boss");
    assert_eq!(
        (&last["from"], &last["to"]),
        (&json!("0b76fd9a"), &json!("86a9b7d1"))
    );
    assert_eq!(
        (&last["from_protocol"], &last["to_protocol"]),
        (&json!(118), &json!(119))
    );
    assert_eq!(last["duration_s"], 600);
    let took: Vec<(Value, Value)> = last["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| (step["step"].clone(), step["duration_s"].clone()))
        .collect();
    assert_eq!(
        took,
        vec![
            (json!("fetching"), json!(8)),
            (json!("building"), json!(582)),
            (json!("checking"), json!(10)),
        ]
    );
    assert_eq!(page["chain"]["hub"]["deployed_at"], 1600);
    assert_eq!(page["chain"]["hub"]["deployed_by"]["actor"], "admin:boss");
    assert_eq!(page["actions"]["updates"], true);
    assert_eq!(page["actions"]["busy"], false);
}

#[tokio::test]
async fn an_older_status_without_steps_still_makes_a_deployment() {
    let (hub, dir) = hub_with_updates().await;
    let cookie = staff(&hub, "boss", RoleArg::Admin).await;
    // the version of the hub that ran before, as its start wrote it
    sqlx::query("INSERT INTO hub_versions (sha, protocol) VALUES ($1, 117)")
        .bind("6c5e5a4f00000000000000000000000000000000")
        .execute(&hub.state.db)
        .await
        .unwrap();
    // a rollback asked from the page: the status of an older updater says neither its kind,
    // nor its protocols, nor its steps, and its step is one `UpdateStatus` does not know
    std::fs::write(
        dir.0.join("previous"),
        "6c5e5a4f00000000000000000000000000000000\n",
    )
    .unwrap();
    std::fs::write(
        dir.0.join("built"),
        "a81f518c00000000000000000000000000000000\n",
    )
    .unwrap();
    let asked = call(
        &hub,
        "POST",
        "/v1/admin/releases/rollback",
        Some(&cookie),
        Some(json!({"confirm": "rollback"})),
    )
    .await;
    assert_eq!(asked.status(), 202);
    let id = body(asked).await["id"].as_str().unwrap().to_owned();
    std::fs::remove_file(dir.0.join("request/rollback")).unwrap();
    updater_writes(
        &hub,
        &dir,
        json!({"state": "failed", "id": id, "step": "rolling_back", "started_at": 2000,
            "finished_at": 2030, "from": "a81f518c", "to": "6c5e5a4f",
            "error": "Going back to the previous version failed.", "log": []}),
    )
    .await;
    // and an update of an older updater that went fine, by hand (no request in the log)
    updater_writes(
        &hub,
        &dir,
        json!({"state": "done", "id": "0000000000000000", "started_at": 3000,
            "finished_at": 3500, "from": "a81f518c", "to": "a81f518c", "log": []}),
    )
    .await;
    // what is not a deployment writes nothing
    updater_writes(&hub, &dir, json!({"state": "idle", "log": []})).await;
    updater_writes(
        &hub,
        &dir,
        json!({"state": "done", "id": "../../x", "log": []}),
    )
    .await;

    let page = body(call(&hub, "GET", "/v1/admin/releases", Some(&cookie), None).await).await;
    let rows = page["deployments"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], "0000000000000000");
    assert_eq!(rows[0]["kind"], "update");
    assert_eq!(rows[0]["result"], "up_to_date");
    assert_eq!(rows[0]["requested_by"], Value::Null);
    assert_eq!(rows[0]["steps"], json!([]));
    assert_eq!(rows[1]["id"], id.as_str());
    assert_eq!(rows[1]["kind"], "rollback");
    assert_eq!(rows[1]["result"], "failed");
    assert_eq!(rows[1]["failed_step"], "rolling_back");
    assert_eq!(
        rows[1]["error"],
        "Going back to the previous version failed."
    );
    assert_eq!(rows[1]["requested_by"]["actor"], "admin:boss");
    // the protocol of the version it went back to, from the hub's own start
    assert_eq!(rows[1]["to_protocol"], 117);
    assert_eq!(rows[1]["from_protocol"], Value::Null);
}

#[tokio::test]
async fn an_update_that_failed_after_the_switch_went_back_by_itself() {
    let (hub, dir) = hub_with_updates().await;
    let cookie = staff(&hub, "boss", RoleArg::Admin).await;
    for (id, from, to, finished) in [
        ("1111111111111111", "0b76fd9a", "86a9b7d1", 1100),
        ("2222222222222222", "86a9b7d1", "9a1ab21f", 2100),
    ] {
        updater_writes(
            &hub,
            &dir,
            json!({"state": "done", "id": id, "kind": "update", "started_at": finished - 100,
                "finished_at": finished, "from": from, "to": to, "log": []}),
        )
        .await;
    }
    updater_writes(
        &hub,
        &dir,
        json!({"state": "failed", "id": "3333333333333333", "kind": "update",
            "step": "checking", "reverted": true, "started_at": 3000, "finished_at": 3200,
            "from": "9a1ab21f", "to": "c0ffee12", "error": "The new hub did not answer.",
            "log": []}),
    )
    .await;
    let page = body(call(&hub, "GET", "/v1/admin/releases", Some(&cookie), None).await).await;
    let results: Vec<&str> = page["deployments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["result"].as_str().unwrap())
        .collect();
    assert_eq!(results, ["went_back", "running", "replaced"]);
}

#[tokio::test]
async fn only_an_admin_sees_releases_and_deploys_from_there() {
    let (hub, dir) = hub_with_updates().await;
    let moderator = staff(&hub, "mira", RoleArg::Moderator).await;
    for (method, path, json) in [
        ("GET", "/v1/admin/releases", None),
        ("POST", "/v1/admin/releases/deploy", None),
        (
            "POST",
            "/v1/admin/releases/rollback",
            Some(json!({"confirm": "rollback"})),
        ),
    ] {
        let refused = call(&hub, method, path, Some(&moderator), json.clone()).await;
        assert_eq!(refused.status(), 403, "{path}");
        let anonymous = call(&hub, method, path, None, json).await;
        assert_eq!(anonymous.status(), 401, "{path}");
    }
    assert!(!dir.0.join("request/update").exists());
    // a game session is not a web admin session
    let (_, token) = new_account(&hub, "player").await;
    let response = hub
        .get_with("/v1/admin/releases", &format!("Bearer {token}"))
        .await;
    assert_eq!(response.status(), 401);
}
