//! What the other pages of the web admin read of the performance telemetry, on seeded data
//! (`common::seed`): the health of the build for the Map, the ticks of the worlds that run, a
//! player's game for their file, and the verdict of each deployment for Releases. Admins only.

mod common;

use std::net::SocketAddr;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response},
};
use common::{
    seed::{self, Size, NEW_COMMIT, OLD_COMMIT},
    TestHub,
};
use http_body_util::BodyExt;
use rustcraft_hub::{admin, config::RoleArg};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn request(hub: &TestHub, path: &str, cookie: Option<&str>) -> Response<Body> {
    let mut request = Request::get(path);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    hub.app.clone().oneshot(request).await.unwrap()
}

async fn get(hub: &TestHub, path: &str, cookie: &str) -> Value {
    let response = request(hub, path, Some(cookie)).await;
    assert_eq!(response.status(), 200, "{path}");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// A new account with `role`, logged in to the web admin: its `Cookie` header.
async fn staff_cookie(hub: &TestHub, username: &str, role: RoleArg) -> String {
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
    admin::grant(&hub.state.db, username, role, None)
        .await
        .unwrap();
    let mut login = Request::post("/v1/admin/session")
        .header("x-rustcraft-admin", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"username": username, "password": PASSWORD}).to_string(),
        ))
        .unwrap();
    login
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    let response = hub.app.clone().oneshot(login).await.unwrap();
    assert_eq!(response.status(), 200);
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    set_cookie.split(';').next().unwrap().to_owned()
}

#[tokio::test]
async fn the_bridges_are_for_admins_only() {
    let hub = TestHub::start().await;
    let moderator = staff_cookie(&hub, "Moddy", RoleArg::Moderator).await;
    let id = Uuid::new_v4();
    for path in [
        "/v1/admin/telemetry/health".to_owned(),
        "/v1/admin/telemetry/ticks".to_owned(),
        format!("/v1/admin/telemetry/players/{id}"),
    ] {
        assert_eq!(request(&hub, &path, None).await.status(), 401, "{path}");
        let refused = request(&hub, &path, Some(&moderator)).await;
        assert_eq!(refused.status(), 403, "{path}");
    }
    let admin = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let path = format!("/v1/admin/telemetry/players/{id}");
    assert_eq!(request(&hub, &path, Some(&admin)).await.status(), 404);

    // without any telemetry: nothing to tell, and no error
    let health = get(&hub, "/v1/admin/telemetry/health", &admin).await;
    assert_eq!(health["week"], Value::Null);
    assert_eq!(health["build"], Value::Null);
    assert_eq!(health["snapshot_budget"], 5_i64 * 1024 * 1024 * 1024);
    let ticks = get(&hub, "/v1/admin/telemetry/ticks", &admin).await;
    assert_eq!(ticks["realms"], json!([]));
}

#[tokio::test]
async fn the_map_hears_of_the_worse_build_and_its_cause() {
    let hub = TestHub::start().await;
    seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let admin = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let health = get(&hub, "/v1/admin/telemetry/health", &admin).await;
    assert_eq!(health["days"], 7);
    let fps = health["week"]["fps"].as_f64().unwrap();
    assert!((20.0..200.0).contains(&fps), "{fps}");
    assert!(health["week"]["under30_share"].as_f64().unwrap() > 0.);
    // the tests' hub runs no known commit: the build is the latest played enough
    let build = &health["build"];
    assert_eq!(build["running"], false);
    assert_eq!(build["commit"], NEW_COMMIT);
    assert_eq!(build["state"], "worse");
    assert_eq!(build["against"], OLD_COMMIT);
    assert!(!build["changes"].as_array().unwrap().is_empty());
    assert_eq!(build["cause"]["name"], "portal_image");
    let (gpus, of) = (
        build["cause"]["gpus"].as_i64().unwrap(),
        build["cause"]["of_gpus"].as_i64().unwrap(),
    );
    assert!(gpus >= 1 && gpus <= of, "{gpus} of {of}");
}

#[tokio::test]
async fn a_world_that_runs_shows_its_latest_tick() {
    let hub = TestHub::start().await;
    let seeded = seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let admin = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    // the lobby runs, its latest server is still on; the arena does not run
    sqlx::query("UPDATE realms SET state = 'running', slot = 5 WHERE id = $1")
        .bind(seeded.lobby)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let latest: Uuid = sqlx::query_scalar(
        "UPDATE server_telemetry_sessions SET ended = false WHERE id = (SELECT id \
             FROM server_telemetry_sessions WHERE realm_id = $1 ORDER BY started_at DESC LIMIT 1) \
         RETURNING id",
    )
    .bind(seeded.lobby)
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    let ticks = get(&hub, "/v1/admin/telemetry/ticks", &admin).await;
    let realms = ticks["realms"].as_array().unwrap();
    assert_eq!(realms.len(), 1, "{ticks}");
    assert_eq!(realms[0]["realm_id"], json!(seeded.lobby));
    assert_eq!(realms[0]["server_id"], json!(latest));
    assert!(realms[0]["tick_p95"].as_f64().unwrap() > 0.);
}

#[tokio::test]
async fn a_linked_player_shows_their_game_and_an_unlinked_one_nothing() {
    let hub = TestHub::start().await;
    let seeded = seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let admin = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    // Steve, the first player: an RTX 4070 on Arch, about 135 FPS
    let steve = seeded.installations[0].1.unwrap();
    let game = get(
        &hub,
        &format!("/v1/admin/telemetry/players/{steve}"),
        &admin,
    )
    .await;
    assert_eq!(game["sends"], true);
    assert_eq!(game["username"], "Steve");
    assert_eq!(game["machines"][0]["gpu"], "NVIDIA GeForce RTX 4070");
    assert_eq!(game["machines"][0]["os"], "Arch Linux");
    assert_eq!(game["machines"][0]["ram_mib"], 32_000);
    let fps = game["fps"].as_f64().unwrap();
    assert!((100.0..170.0).contains(&fps), "{fps}");
    assert!(game["sessions"].as_i64().unwrap() >= 1);
    assert!(game["since"].as_i64().is_some());

    // the admin themselves sends nothing
    let boss: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE username = 'Boss'")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    let game = get(&hub, &format!("/v1/admin/telemetry/players/{boss}"), &admin).await;
    assert_eq!(game["sends"], false);
    assert_eq!(game["machines"], json!([]));
}

#[tokio::test]
async fn each_deployment_has_the_verdict_of_its_commit() {
    let hub = TestHub::start().await;
    seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let admin = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    // short shas, as the updater writes them, against the telemetry's longer ones
    for (id, from, to) in [
        ("00000000000000a1", "1234567", &OLD_COMMIT[..7]),
        ("00000000000000a2", &OLD_COMMIT[..7], &NEW_COMMIT[..7]),
        ("00000000000000a3", &NEW_COMMIT[..7], "fedcba9"),
    ] {
        sqlx::query(
            "INSERT INTO deployments (id, kind, outcome, from_sha, to_sha, started_at, \
                 finished_at) VALUES ($1, 'update', 'done', $2, $3, now(), now())",
        )
        .bind(id)
        .bind(from)
        .bind(to)
        .execute(&hub.state.db)
        .await
        .unwrap();
    }
    let page = get(&hub, "/v1/admin/releases", &admin).await;
    let performance = &page["performance"];
    assert_eq!(performance["00000000000000a1"]["state"], "ok");
    assert_eq!(performance["00000000000000a2"]["state"], "worse");
    assert_eq!(performance["00000000000000a2"]["commit"], NEW_COMMIT);
    assert_eq!(performance["00000000000000a3"]["state"], "no_data");
}
