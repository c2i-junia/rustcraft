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

async fn text(response: Response<Body>) -> String {
    String::from_utf8(bytes(response).await).unwrap()
}

/// The lines of a section of the digest, from its `## ` title to the next.
fn section<'a>(digest: &'a str, title: &str) -> Vec<&'a str> {
    let mut lines = digest
        .lines()
        .skip_while(|line| !line.starts_with(&format!("## {title}")));
    lines
        .next()
        .unwrap_or_else(|| panic!("no section {title} in:\n{digest}"));
    lines.take_while(|line| !line.starts_with("## ")).collect()
}

/// The names of the levers of a list, in their order: the lines `<n>. <what>`.
fn levers(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| {
            line.split_once(". ").is_some_and(|(rank, _)| {
                !rank.is_empty() && rank.chars().all(|c| c.is_ascii_digit())
            })
        })
        .map(|line| line.to_string())
        .collect()
}

#[tokio::test]
async fn the_digest_ranks_the_seeded_culprits_first() {
    let hub = TestHub::start().await;
    seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let cookie = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let since = (time::OffsetDateTime::now_utc() - time::Duration::days(7))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let response = request(
        &hub,
        &format!(
            "/v1/admin/telemetry/digest?since={}",
            since.replace('+', "%2B")
        ),
        &[("cookie", &cookie)],
    )
    .await;
    assert_eq!(response.status(), 200);
    assert!(response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/plain"));
    let digest = text(response).await;
    assert!(digest.contains("How to read"), "{digest}");
    assert!(digest.contains("6 players"), "{digest}");

    // lever 1 of the game: the portals, 41 hitches over 3 players, new in the newer commit
    let game = levers(&section(&digest, "Levers in the game"));
    assert!(game[0].contains(PORTAL), "{digest}");
    let portal = section(&digest, "Levers in the game").join("\n");
    assert!(
        portal.contains(&format!("{PORTAL_HITCHES} hitches")),
        "{portal}"
    );
    assert!(portal.contains("3 players"), "{portal}");
    assert!(
        portal.contains(&format!("first seen in {NEW_COMMIT}")),
        "{portal}"
    );
    assert!(portal.contains("client/src/portal/camera.rs"), "{portal}");
    // lever 1 of the servers: collecting the chunks read
    let servers = levers(&section(&digest, "Levers on the servers"));
    assert!(servers[0].contains(COLLECT_READY), "{digest}");
    assert!(section(&digest, "Levers on the servers")
        .join("\n")
        .contains("server/src/world/simulation.rs"));

    // the newer commit is worse than the older, on the same GPUs
    let regressions = section(&digest, "Regressions").join("\n");
    assert!(
        regressions.contains(&format!("{NEW_COMMIT} is worse than {OLD_COMMIT}")),
        "{regressions}"
    );
    assert!(regressions.contains("hitches a minute"), "{regressions}");
    // the laptop is left behind
    let behind = section(&digest, "Machines left behind").join("\n");
    assert!(behind.contains("Intel(R) UHD Graphics 620"), "{behind}");
    assert!(!behind.contains("RTX 4070"), "{behind}");
    let servers = section(&digest, "Servers").join("\n");
    assert!(servers.contains("Lobby"), "{servers}");
    assert!(servers.contains("lobby.tick"), "{servers}");

    // by default, the last 24 hours; a since that is no time is refused
    let response = request(&hub, "/v1/admin/telemetry/digest", &[("cookie", &cookie)]).await;
    assert_eq!(response.status(), 200);
    assert!(text(response).await.contains("last 24 hours"));
    let response = request(
        &hub,
        "/v1/admin/telemetry/digest?since=yesterday",
        &[("cookie", &cookie)],
    )
    .await;
    assert_eq!(response.status(), 400);
}

/// A session of a debug build: slow by design, so its hitches would rank above every real cause.
fn debug_batch(started_at_ms: i64) -> rustcraft_protocol::telemetry::ClientBatch {
    use rustcraft_protocol::telemetry::*;
    let hitch = |t: f32| EventSample {
        t,
        kind: EventKind::Hitch {
            frame_ms: 400.,
            main_ms: 390.,
            render_ms: 5.,
            culprit: Culprit::System(DEBUG_ONLY.into()),
            top: vec![(DEBUG_ONLY.into(), 380.)],
        },
    };
    ClientBatch {
        schema: TELEMETRY_SCHEMA,
        session: uuid::Uuid::new_v4(),
        seq: 0,
        started_at_ms,
        header: Some(SessionHeader {
            build: Build {
                version: "0.1.0".into(),
                commit: "0debug00".into(),
                dirty: true,
                profile: "debug".into(),
            },
            machine: Machine {
                os: "Arch Linux".into(),
                cpu: "Ryzen".into(),
                cores: 32,
                ram_mib: 32_000,
                gpu: "NVIDIA GeForce RTX 5060 Ti".into(),
                driver: "620".into(),
                backend: "Vulkan".into(),
                display: None,
            },
            kind: SessionKind::Solo,
            realm: None,
            game: None,
            port: None,
            settings: Default::default(),
        }),
        seconds: (1..=60)
            .map(|t| SecondSample {
                t: t as f32,
                frames: 8,
                frame_p50: 120.,
                frame_p95: 300.,
                frame_p99: 400.,
                frame_max: 400.,
                state: "InGame".into(),
                ..Default::default()
            })
            .collect(),
        minutes: vec![],
        events: (0..20).map(|i| hitch(2. + i as f32)).collect(),
        ended: true,
    }
}

const DEBUG_ONLY: &str = "client::debug_only_system";

#[tokio::test]
async fn a_debug_build_stays_out_of_the_levers() {
    let hub = TestHub::start().await;
    seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let installation: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM telemetry_installations LIMIT 1")
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    let started =
        (time::OffsetDateTime::now_utc() - time::Duration::hours(2)).unix_timestamp() * 1000;
    rustcraft_hub::telemetry::store_batch(&hub.state, installation, None, &debug_batch(started))
        .await
        .unwrap();
    let cookie = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let digest =
        text(request(&hub, "/v1/admin/telemetry/digest", &[("cookie", &cookie)]).await).await;
    assert!(!digest.contains(DEBUG_ONLY), "{digest}");
    assert!(!digest.contains("0debug00"), "{digest}");
    assert!(
        digest.contains("Left out: 1 session of a debug build"),
        "{digest}"
    );
    let culprits = get(&hub, "/v1/admin/telemetry/culprits?days=7", &cookie).await;
    assert!(!culprits.to_string().contains(DEBUG_ONLY), "{culprits}");
}

#[tokio::test]
async fn the_export_holds_a_day_line_by_line() {
    let hub = TestHub::start().await;
    seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let cookie = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let day = time::OffsetDateTime::now_utc().date() - time::Duration::days(1);
    let response = request(
        &hub,
        &format!("/v1/admin/telemetry/export?day={day}"),
        &[("cookie", &cookie)],
    )
    .await;
    assert_eq!(response.status(), 200);
    let lines = text(response).await;
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for line in lines.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        *kinds
            .entry(row["type"].as_str().unwrap().to_owned())
            .or_default() += 1;
        assert!(row.get("account_id").is_none(), "{line}");
    }
    for kind in [
        "session",
        "second",
        "minute",
        "event",
        "server_session",
        "server_second",
    ] {
        assert!(kinds.get(kind).is_some_and(|n| *n > 0), "{kind}: {kinds:?}");
    }
    let response = request(
        &hub,
        "/v1/admin/telemetry/export?day=12/02",
        &[("cookie", &cookie)],
    )
    .await;
    assert_eq!(response.status(), 400);
}

#[tokio::test]
async fn far_off_days_are_answered_not_panicked_on() {
    let hub = TestHub::start().await;
    let cookie = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    // a session stored before its times were bounded, at the end of what a date holds
    let installation = uuid::Uuid::new_v4();
    let session = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO telemetry_installations (id, key_hash) VALUES ($1, $2)")
        .bind(installation)
        .bind(vec![0u8; 32])
        .execute(&hub.state.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO telemetry_sessions (id, installation_id, started_at, last_at) \
         VALUES ($1, $2, '9999-12-31 23:00:00+00', '9999-12-31 23:59:30+00')",
    )
    .bind(session)
    .bind(installation)
    .execute(&hub.state.db)
    .await
    .unwrap();
    get(
        &hub,
        &format!("/v1/admin/telemetry/sessions/{session}"),
        &cookie,
    )
    .await;
    let today = time::OffsetDateTime::now_utc().date();
    for day in [
        "9999-12-31".to_owned(),
        "1900-01-01".to_owned(),
        (today - time::Duration::days(200)).to_string(),
    ] {
        let response = request(
            &hub,
            &format!("/v1/admin/telemetry/export?day={day}"),
            &[("cookie", &cookie)],
        )
        .await;
        assert_eq!(response.status(), 400, "{day}");
    }
}

#[tokio::test]
async fn a_token_reads_the_telemetry_and_nothing_else() {
    let hub = TestHub::start().await;
    seed::seed(&hub.state, Size::TEST, None).await.unwrap();
    let cookie = staff_cookie(&hub, "Boss", RoleArg::Admin).await;
    let moderator = staff_cookie(&hub, "Moddy", RoleArg::Moderator).await;
    let send = |method: &'static str,
                path: &'static str,
                headers: Vec<(&'static str, String)>,
                body: Option<Value>| {
        let app = hub.app.clone();
        async move {
            let mut request = Request::builder().method(method).uri(path);
            for (name, value) in headers {
                request = request.header(name, value);
            }
            let mut request = match body {
                Some(body) => request
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string())),
                None => request.body(Body::empty()),
            }
            .unwrap();
            request
                .extensions_mut()
                .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
            app.oneshot(request).await.unwrap()
        }
    };
    let as_admin = || {
        vec![
            ("cookie", cookie.clone()),
            ("x-rustcraft-admin", "1".to_owned()),
        ]
    };

    // an admin makes one: shown once
    let made = send(
        "POST",
        "/v1/admin/telemetry/tokens",
        as_admin(),
        Some(json!({"name": "nightly agent"})),
    )
    .await;
    assert_eq!(made.status(), 201);
    let made = body(made).await;
    let token = made["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("rct_"), "{token}");
    let id = made["id"].as_str().unwrap().to_owned();
    // nameless, refused; a moderator cannot make one
    let nameless = send(
        "POST",
        "/v1/admin/telemetry/tokens",
        as_admin(),
        Some(json!({"name": " "})),
    )
    .await;
    assert_eq!(nameless.status(), 400);
    let refused = send(
        "POST",
        "/v1/admin/telemetry/tokens",
        vec![
            ("cookie", moderator.clone()),
            ("x-rustcraft-admin", "1".to_owned()),
        ],
        Some(json!({"name": "mine"})),
    )
    .await;
    assert_eq!(refused.status(), 403);

    // it reads the telemetry's GET routes
    let bearer = || vec![("authorization", format!("Bearer {token}"))];
    for path in [
        "/v1/admin/telemetry/digest",
        "/v1/admin/telemetry/overview",
        "/v1/admin/telemetry/culprits",
        "/v1/admin/telemetry/sessions",
        "/v1/admin/telemetry/export",
    ] {
        let response = send("GET", path, bearer(), None).await;
        assert_eq!(response.status(), 200, "{path}");
    }
    // and nothing else: not the tokens, not the rest of the admin, not as a game session
    for (method, path) in [
        ("GET", "/v1/admin/telemetry/tokens"),
        ("POST", "/v1/admin/telemetry/tokens"),
        ("GET", "/v1/admin/accounts"),
        ("GET", "/v1/admin/pulse"),
        ("GET", "/v1/me"),
    ] {
        let mut headers = bearer();
        headers.push(("x-rustcraft-admin", "1".to_owned()));
        let body = (method == "POST").then(|| json!({"name": "more"}));
        let response = send(method, path, headers, body).await;
        assert_eq!(response.status(), 401, "{method} {path}");
    }

    // the list says when it was last used, never the token
    let list = send("GET", "/v1/admin/telemetry/tokens", as_admin(), None).await;
    assert_eq!(list.status(), 200);
    let list = body(list).await;
    assert_eq!(list["tokens"][0]["name"], "nightly agent");
    assert!(list["tokens"][0]["last_used"].is_number());
    assert!(!list.to_string().contains(&token));

    // revoked, it reads nothing
    let path: &'static str = Box::leak(format!("/v1/admin/telemetry/tokens/{id}").into_boxed_str());
    let revoked = send("DELETE", path, as_admin(), None).await;
    assert_eq!(revoked.status(), 204);
    let response = send("GET", "/v1/admin/telemetry/digest", bearer(), None).await;
    assert_eq!(response.status(), 401);
    let again = send("DELETE", path, as_admin(), None).await;
    assert_eq!(again.status(), 404);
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
