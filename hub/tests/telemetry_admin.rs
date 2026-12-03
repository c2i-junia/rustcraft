//! The admin's reads of the performance telemetry, on seeded data (`common::seed`).

mod common;

use std::{io::Read, net::SocketAddr};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response},
};
use common::{
    seed::{self, Size, CLOUDS, COLLECT_READY, NEW_COMMIT, OLD_COMMIT, PORTAL, PORTAL_HITCHES},
    TestHub,
};
use http_body_util::BodyExt;
use rustcraft_hub::{admin, config::RoleArg};
use serde_json::{json, Value};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn bytes(response: Response<Body>) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

async fn body(response: Response<Body>) -> Value {
    serde_json::from_slice(&bytes(response).await).unwrap()
}

async fn request(hub: &TestHub, path: &str, headers: &[(&str, &str)]) -> Response<Body> {
    let mut request = Request::get(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    hub.app.clone().oneshot(request).await.unwrap()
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

async fn get(hub: &TestHub, path: &str, cookie: &str) -> Value {
    let response = request(hub, path, &[("cookie", cookie)]).await;
    assert_eq!(response.status(), 200, "{path}");
    body(response).await
}

#[tokio::test]
async fn the_reads_are_for_admins_only() {
    let hub = TestHub::start().await;
    let moderator = staff_cookie(&hub, "Moddy", RoleArg::Moderator).await;
    let id = uuid::Uuid::new_v4();
    for path in [
        "/v1/admin/telemetry/overview".to_owned(),
        "/v1/admin/telemetry/sessions".to_owned(),
        format!("/v1/admin/telemetry/sessions/{id}"),
        format!("/v1/admin/telemetry/sessions/{id}/minute?at=1"),
        "/v1/admin/telemetry/culprits".to_owned(),
        "/v1/admin/telemetry/machines".to_owned(),
        "/v1/admin/telemetry/servers".to_owned(),
        format!("/v1/admin/telemetry/servers/{id}"),
        format!("/v1/admin/telemetry/snapshots/{id}"),
    ] {
        assert_eq!(request(&hub, &path, &[]).await.status(), 401, "{path}");
        let refused = request(&hub, &path, &[("cookie", &moderator)]).await;
        assert_eq!(refused.status(), 403, "{path}");
    }
    let admin = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let response = request(
        &hub,
        "/v1/admin/telemetry/overview?days=91",
        &[("cookie", &admin)],
    )
    .await;
    assert_eq!(response.status(), 400);
    let response = request(
        &hub,
        &format!("/v1/admin/telemetry/sessions/{id}"),
        &[("cookie", &admin)],
    )
    .await;
    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn the_pages_show_the_seeded_week() {
    let hub = TestHub::start().await;
    let seeded = seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let cookie = staff_cookie(&hub, "Boss", RoleArg::Admin).await;

    // the overview: each day of the period, each commit, the newer one worse
    let overview = get(&hub, "/v1/admin/telemetry/overview", &cookie).await;
    assert_eq!(overview["days"], 14);
    assert_eq!(overview["totals"]["players"], 6);
    assert!(overview["totals"]["hours"].as_f64().unwrap() > 1.);
    assert_eq!(overview["by_day"].as_array().unwrap().len(), 14);
    // the days rolled up and today's, summed live, make the whole
    let days = overview["by_day"].as_array().unwrap();
    let hours: f64 = days.iter().map(|d| d["hours"].as_f64().unwrap()).sum();
    assert!((hours - overview["totals"]["hours"].as_f64().unwrap()).abs() < 1e-6);
    assert!(days
        .iter()
        .rev()
        .take(2)
        .any(|d| d["hours"].as_f64().unwrap() > 0.));
    let commits = overview["by_commit"].as_array().unwrap();
    let names: Vec<&str> = commits
        .iter()
        .map(|c| c["commit"].as_str().unwrap())
        .collect();
    assert_eq!(names, [OLD_COMMIT, NEW_COMMIT]);
    assert_eq!(commits[0]["regression"], Value::Null);
    assert_eq!(commits[1]["regression"]["against"], OLD_COMMIT);
    let metrics: Vec<&str> = commits[1]["regression"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["metric"].as_str().unwrap())
        .collect();
    assert!(metrics.contains(&"hitches_per_min"), "{metrics:?}");

    // the sessions, filtered
    let all = get(&hub, "/v1/admin/telemetry/sessions", &cookie).await;
    let sessions = all["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), seeded.sessions.len());
    assert_eq!(all["facets"]["gpus"].as_array().unwrap().len(), 5);
    assert_eq!(all["facets"]["commits"], json!([NEW_COMMIT, OLD_COMMIT]));
    let steve = get(&hub, "/v1/admin/telemetry/sessions?player=Steve", &cookie).await;
    assert!(steve["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["player"] == "Steve"));
    let igpu = get(
        &hub,
        "/v1/admin/telemetry/sessions?gpu=Intel(R)%20UHD%20Graphics%20620",
        &cookie,
    )
    .await;
    let igpu = igpu["sessions"].as_array().unwrap();
    assert!(!igpu.is_empty());
    assert!(igpu.iter().all(|s| s["frame_p50"].as_f64().unwrap() > 33.));

    // a session of Kai on the official server: its timeline, paired with the lobby's
    let kai = get(
        &hub,
        "/v1/admin/telemetry/sessions?player=Kai&kind=official",
        &cookie,
    )
    .await;
    let id = kai["sessions"][0]["id"].as_str().unwrap().to_owned();
    let detail = get(&hub, &format!("/v1/admin/telemetry/sessions/{id}"), &cookie).await;
    assert_eq!(detail["header"]["realm_name"], "Lobby");
    assert_eq!(detail["series"]["t"].as_array().unwrap().len(), 600);
    assert_eq!(detail["series"]["frame_p95"].as_array().unwrap().len(), 600);
    assert_eq!(detail["states"][0]["state"], "PreGameLoading");
    assert_eq!(detail["states"][1]["state"], "Game");
    assert!(detail["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "hitch"));
    assert_eq!(detail["minutes"].as_array().unwrap().len(), 10);
    assert_eq!(detail["servers"].as_array().unwrap().len(), 1);
    assert_eq!(
        detail["servers"][0]["t"].as_array().unwrap().len(),
        detail["servers"][0]["tick_max"].as_array().unwrap().len()
    );
    let minute = get(
        &hub,
        &format!("/v1/admin/telemetry/sessions/{id}/minute?at=125"),
        &cookie,
    )
    .await;
    assert_eq!(minute["t"], 120.);
    let systems = minute["systems"].as_array().unwrap();
    assert!(systems.len() >= 4);
    assert!(systems
        .windows(2)
        .all(|w| w[0]["total_ms"].as_f64() >= w[1]["total_ms"].as_f64()));
    assert!(systems.iter().any(|s| s["name"] == CLOUDS));

    // the culprits: the portals first, 41 hitches over 3 players
    let culprits = get(&hub, "/v1/admin/telemetry/culprits", &cookie).await;
    let first = &culprits["culprits"][0];
    assert_eq!(first["culprit"], format!("system:{PORTAL}"));
    assert_eq!(first["by"], "system");
    assert_eq!(first["name"], PORTAL);
    assert_eq!(first["hitches"], PORTAL_HITCHES);
    assert_eq!(first["players"], 3);
    assert_eq!(first["first_commit"], NEW_COMMIT);
    assert!(!first["snapshots"].as_array().unwrap().is_empty());
    assert!(first["worst"].as_array().unwrap().len() <= 5);

    // the machines: the laptop is left behind
    let machines = get(&hub, "/v1/admin/telemetry/machines", &cookie).await;
    let machines = machines["machines"].as_array().unwrap();
    assert_eq!(machines[0]["gpu"], "Intel(R) UHD Graphics 620");
    assert_eq!(machines[0]["behind"], true);
    assert!(machines[1..].iter().all(|m| m["behind"] == false));

    // the servers: slow ticks spent collecting chunks read from disk
    let servers = get(&hub, "/v1/admin/telemetry/servers", &cookie).await;
    assert_eq!(
        servers["servers"].as_array().unwrap().len(),
        seeded.server_sessions.len()
    );
    assert_eq!(servers["slow_work"][0]["name"], COLLECT_READY);
    assert_eq!(servers["mods"][0]["name"], "lobby.tick");
    let lobby_run = servers["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["realm_kind"] == "lobby")
        .unwrap();
    let id = lobby_run["id"].as_str().unwrap();
    let server = get(&hub, &format!("/v1/admin/telemetry/servers/{id}"), &cookie).await;
    assert_eq!(server["realm_name"], "Lobby");
    assert!(server["series"]["tick_max"].as_array().unwrap().len() > 600);
    assert_eq!(server["slow_ticks_list"].as_array().unwrap().len(), 12 + 5);
    assert_eq!(server["work"][0]["name"], COLLECT_READY);

    // a snapshot, gzip as stored or decompressed
    let snapshot = seeded.snapshots[0];
    let path = format!("/v1/admin/telemetry/snapshots/{snapshot}");
    let response = request(
        &hub,
        &path,
        &[("cookie", &cookie), ("accept-encoding", "gzip, br")],
    )
    .await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "gzip");
    let mut json = String::new();
    flate2::read::GzDecoder::new(&bytes(response).await[..])
        .read_to_string(&mut json)
        .unwrap();
    let plain = request(&hub, &path, &[("cookie", &cookie)]).await;
    assert_eq!(plain.status(), 200);
    assert!(!plain.headers().contains_key(header::CONTENT_ENCODING));
    assert_eq!(
        body(plain).await,
        serde_json::from_str::<Value>(&json).unwrap()
    );
}

/// Seeds a week into a database kept as `telemetry_seed`, to look at the pages:
/// `scripts/seed-telemetry.sh`.
#[tokio::test]
#[ignore]
async fn seed_a_week_to_look_at() {
    let hub = TestHub::start().await;
    let report = std::env::var("TELEMETRY_SEED_REPORT")
        .ok()
        .map(|path| std::fs::read(path).unwrap());
    seed::seed(&hub.state, Size::WEEK, report.as_deref())
        .await
        .unwrap();
    let username = "Overseer";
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
    admin::grant(&hub.state.db, username, RoleArg::Admin, None)
        .await
        .unwrap();
    let dir = hub.keep_as("telemetry_seed").await;
    println!("seeded database: telemetry_seed");
    println!("snapshots: {}", dir.display());
    println!("admin: {username} / {PASSWORD}");
}
