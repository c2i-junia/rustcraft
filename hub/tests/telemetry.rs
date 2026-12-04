//! Performance telemetry: installations, batches, snapshots, server batches and their retention.

mod common;

use std::{collections::BTreeMap, net::SocketAddr};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rand::RngCore;
use rustcraft_agent_protocol::Request as AgentRequest;
use rustcraft_hub::{admin, config::RoleArg, telemetry};
use rustcraft_protocol::telemetry::{
    gzip, Build, ClientBatch, Culprit, Display, EventKind, EventSample, Machine, Measure,
    MinuteSample, Registered, SecondSample, ServerBatch, ServerHeader, ServerMinuteSample,
    ServerSecondSample, SessionHeader, SessionKind, SlowTickSample, TELEMETRY_HEADER,
    TELEMETRY_SCHEMA,
};
use serde_json::{json, Value};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// A request from [`PEER`] with these headers and this raw body.
async fn raw(
    hub: &TestHub,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    bytes: Vec<u8>,
) -> Response<Body> {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let mut request = request.body(Body::from(bytes)).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    hub.app.clone().oneshot(request).await.unwrap()
}

async fn register(hub: &TestHub) -> Registered {
    let response = raw(hub, "POST", "/v1/telemetry/installations", &[], Vec::new()).await;
    assert_eq!(response.status(), 201);
    serde_json::from_value(body(response).await).unwrap()
}

fn credentials(installation: &Registered) -> (&'static str, String) {
    (
        TELEMETRY_HEADER,
        format!("{}:{}", installation.id, installation.key),
    )
}

fn gzip_json(value: &impl serde::Serialize) -> Vec<u8> {
    gzip(&serde_json::to_vec(value).unwrap())
}

/// Sends a batch of the installation, with a game session's bearer when given.
async fn send_batch(
    hub: &TestHub,
    installation: &Registered,
    bearer: Option<&str>,
    batch: &ClientBatch,
) -> Response<Body> {
    send_gzip(hub, installation, bearer, gzip_json(batch)).await
}

async fn send_gzip(
    hub: &TestHub,
    installation: &Registered,
    bearer: Option<&str>,
    bytes: Vec<u8>,
) -> Response<Body> {
    let mut headers = vec![
        credentials(installation),
        (header::CONTENT_ENCODING.as_str(), "gzip".to_owned()),
        (header::CONTENT_TYPE.as_str(), "application/json".to_owned()),
    ];
    if let Some(bearer) = bearer {
        headers.push((header::AUTHORIZATION.as_str(), format!("Bearer {bearer}")));
    }
    raw(hub, "POST", "/v1/telemetry/batches", &headers, bytes).await
}

fn header_of() -> SessionHeader {
    SessionHeader {
        build: Build {
            version: "0.1.0".into(),
            commit: "556d3a91".into(),
            dirty: false,
            profile: "release".into(),
        },
        machine: Machine {
            os: "Arch Linux".into(),
            cpu: "AMD Ryzen 9 7950X".into(),
            cores: 32,
            ram_mib: 64_000,
            gpu: "NVIDIA GeForce RTX 4070".into(),
            driver: "570.86".into(),
            backend: "Vulkan".into(),
            display: Some(Display {
                width: 2560,
                height: 1440,
                refresh_hz: Some(144.),
                scale: 1.,
            }),
        },
        kind: SessionKind::Solo,
        realm: None,
        game: None,
        port: None,
        settings: BTreeMap::from([("render_distance".into(), "32".into())]),
    }
}

fn second(t: f32) -> SecondSample {
    SecondSample {
        t,
        frames: 60,
        frame_p50: 16.,
        frame_p95: 18.,
        frame_p99: 20.,
        frame_max: 24.,
        main_p50: 9.,
        main_p95: 12.,
        state: "Game".into(),
        ui: "none".into(),
        ..Default::default()
    }
}

/// A batch of `session` begun two minutes ago: `seconds` seconds, a minute and three events.
fn batch(session: Uuid, seq: u32, seconds: u32) -> ClientBatch {
    ClientBatch {
        schema: TELEMETRY_SCHEMA,
        session,
        seq,
        started_at_ms: (OffsetDateTime::now_utc().unix_timestamp() - 120) * 1000,
        header: (seq == 0).then(header_of),
        seconds: (1..=seconds).map(|t| second(t as f32)).collect(),
        minutes: vec![MinuteSample {
            t: 0.,
            systems: vec![Measure {
                name: "portal_image".into(),
                place: Some("Update".into()),
                total_ms: 420.,
                runs: 3600,
                max_ms: 61.,
            }],
            ..Default::default()
        }],
        events: vec![
            EventSample {
                t: 3.,
                kind: EventKind::Hitch {
                    frame_ms: 80.,
                    main_ms: 70.,
                    render_ms: 6.,
                    culprit: Culprit::System("portal_image".into()),
                    top: vec![("portal_image".into(), 61.)],
                },
            },
            EventSample {
                t: 4.,
                kind: EventKind::Mark,
            },
            EventSample {
                t: 5.,
                kind: EventKind::State { to: "Game".into() },
            },
        ],
        ended: false,
    }
}

async fn count(hub: &TestHub, sql: &str, session: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(session)
        .fetch_one(&hub.state.db)
        .await
        .unwrap()
}

/// The rows of each table of the session: sessions, seconds, minutes, events, snapshots.
async fn rows(hub: &TestHub, session: Uuid) -> [i64; 5] {
    [
        count(
            hub,
            "SELECT count(*) FROM telemetry_sessions WHERE id = $1",
            session,
        )
        .await,
        count(
            hub,
            "SELECT count(*) FROM telemetry_seconds WHERE session_id = $1",
            session,
        )
        .await,
        count(
            hub,
            "SELECT count(*) FROM telemetry_minutes WHERE session_id = $1",
            session,
        )
        .await,
        count(
            hub,
            "SELECT count(*) FROM telemetry_events WHERE session_id = $1",
            session,
        )
        .await,
        count(
            hub,
            "SELECT count(*) FROM telemetry_snapshots WHERE session_id = $1",
            session,
        )
        .await,
    ]
}

/// Signs up and returns the account id and its game session.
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

async fn send_snapshot(
    hub: &TestHub,
    installation: &Registered,
    session: Uuid,
    bytes: Vec<u8>,
) -> Response<Body> {
    raw(
        hub,
        "POST",
        &format!("/v1/telemetry/snapshots?session={session}&t=12.5&reason=mark"),
        &[
            credentials(installation),
            (header::CONTENT_ENCODING.as_str(), "gzip".to_owned()),
        ],
        bytes,
    )
    .await
}

fn snapshot_bytes() -> Vec<u8> {
    gzip(br#"{"header":{"session":"test"},"frames":[]}"#)
}

/// Moves the snapshots of the installation `seconds` back in time, past the gap between two.
async fn age_snapshots(hub: &TestHub, installation: &Registered, seconds: f64) {
    sqlx::query(
        "UPDATE telemetry_snapshots p SET received_at = received_at - make_interval(secs => $2) \
         FROM telemetry_sessions s WHERE s.id = p.session_id AND s.installation_id = $1",
    )
    .bind(installation.id)
    .bind(seconds)
    .execute(&hub.state.db)
    .await
    .unwrap();
}

/// The files of the snapshots folder.
fn snapshot_files(hub: &TestHub) -> Vec<String> {
    let dir = hub.state.telemetry.dir.clone().unwrap();
    match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[tokio::test]
async fn an_installation_registers_and_its_batch_is_stored() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    assert!(installation.key.len() >= 40);
    let session = Uuid::new_v4();
    let sent = batch(session, 0, 30);
    let response = send_batch(&hub, &installation, None, &sent).await;
    assert_eq!(response.status(), 200);
    assert_eq!(body(response).await["stored"], true);
    assert_eq!(rows(&hub, session).await, [1, 30, 1, 3, 0]);
    let (kind, gpu, commit, hitches, marks, seconds): (String, String, String, i32, i32, i32) =
        sqlx::query_as(
            "SELECT kind, gpu, build_commit, hitches, marks, seconds FROM telemetry_sessions \
             WHERE id = $1",
        )
        .bind(session)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(
        (kind.as_str(), gpu.as_str(), commit.as_str()),
        ("solo", "NVIDIA GeForce RTX 4070", "556d3a91")
    );
    assert_eq!((hitches, marks, seconds), (1, 1, 30));
    let culprit: String = sqlx::query_scalar(
        "SELECT culprit FROM telemetry_events WHERE session_id = $1 AND kind = 'hitch'",
    )
    .bind(session)
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert_eq!(culprit, "system:portal_image");
    // the second t = 1 is at the start + 1 s
    let first: OffsetDateTime =
        sqlx::query_scalar("SELECT min(at) FROM telemetry_seconds WHERE session_id = $1")
            .bind(session)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(
        (first.unix_timestamp_nanos() / 1_000_000) as i64,
        sent.started_at_ms + 1000
    );
}

#[tokio::test]
async fn an_official_session_finds_its_realm_by_the_port_of_its_server() {
    let hub = TestHub::start().await;
    let (realm, _) = hosted_realm(&hub).await;
    let slot: i16 = sqlx::query_scalar("SELECT slot FROM realms WHERE id = $1")
        .bind(realm)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    let installation = register(&hub).await;
    let realm_of = |port: u16| {
        let hub = &hub;
        let installation = &installation;
        async move {
            let session = Uuid::new_v4();
            let mut sent = batch(session, 0, 1);
            let header = sent.header.as_mut().unwrap();
            header.kind = SessionKind::Official;
            header.port = Some(port);
            let response = send_batch(hub, installation, None, &sent).await;
            assert_eq!(response.status(), 200);
            let found: Option<Uuid> =
                sqlx::query_scalar("SELECT realm_id FROM telemetry_sessions WHERE id = $1")
                    .bind(session)
                    .fetch_one(&hub.state.db)
                    .await
                    .unwrap();
            found
        }
    };
    let port = common::BASE_PORT + 2 * slot as u16;
    assert_eq!(realm_of(port).await, Some(realm));
    // the query port of the slot, and a slot no world has
    assert_eq!(realm_of(port + 1).await, None);
    let other = (slot as u16 + 1) % common::SLOTS;
    assert_eq!(realm_of(common::BASE_PORT + 2 * other).await, None);
}

#[tokio::test]
async fn a_batch_sent_twice_is_stored_once() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    let first = batch(session, 0, 10);
    let response = send_batch(&hub, &installation, None, &first).await;
    assert_eq!(response.status(), 200);
    let response = send_batch(&hub, &installation, None, &first).await;
    assert_eq!(response.status(), 200);
    assert_eq!(body(response).await["stored"], false);
    assert_eq!(rows(&hub, session).await, [1, 10, 1, 3, 0]);
    // the next one adds to the session
    let mut next = batch(session, 1, 5);
    next.ended = true;
    assert_eq!(
        send_batch(&hub, &installation, None, &next).await.status(),
        200
    );
    assert_eq!(rows(&hub, session).await, [1, 15, 2, 6, 0]);
    let (ended, kind): (bool, String) =
        sqlx::query_as("SELECT ended, kind FROM telemetry_sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert!(ended);
    // the header of the first batch stays
    assert_eq!(kind, "solo");
}

#[tokio::test]
async fn wrong_keys_bad_schemas_and_big_batches_are_refused() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    let wrong = Registered {
        id: installation.id,
        key: "not-the-key".into(),
    };
    let response = send_batch(&hub, &wrong, None, &batch(session, 0, 3)).await;
    assert_eq!(response.status(), 401);
    let unknown = Registered {
        id: Uuid::new_v4(),
        key: installation.key.clone(),
    };
    assert_eq!(
        send_batch(&hub, &unknown, None, &batch(session, 0, 3))
            .await
            .status(),
        401
    );
    // no header at all
    let response = raw(
        &hub,
        "POST",
        "/v1/telemetry/batches",
        &[],
        gzip_json(&batch(session, 0, 3)),
    )
    .await;
    assert_eq!(response.status(), 401);

    let mut newer = batch(session, 0, 3);
    newer.schema = 2;
    let response = send_batch(&hub, &installation, None, &newer).await;
    assert_eq!(response.status(), 400);
    let message = body(response).await["message"].as_str().unwrap().to_owned();
    assert!(message.contains("schema"), "{message}");

    let response = send_gzip(&hub, &installation, None, gzip(b"{\"schema\": 1, \"nope\"")).await;
    assert_eq!(response.status(), 400);
    let response = send_gzip(&hub, &installation, None, b"not gzip".to_vec()).await;
    assert_eq!(response.status(), 400);

    // 600 KiB once decompressed
    let mut big = batch(session, 0, 3);
    big.events.push(EventSample {
        t: 9.,
        kind: EventKind::Log {
            level: "WARN".into(),
            target: "client".into(),
            message: "x".repeat(600 * 1024),
        },
    });
    let response = send_batch(&hub, &installation, None, &big).await;
    assert_eq!(response.status(), 413);
    assert_eq!(body(response).await["error"], "invalid_request");
    assert_eq!(rows(&hub, session).await, [0, 0, 0, 0, 0]);
}

#[tokio::test]
async fn an_installation_sends_four_batches_a_minute() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    for seq in 0..4 {
        let response = send_batch(&hub, &installation, None, &batch(session, seq, 2)).await;
        assert_eq!(response.status(), 200, "batch {seq}");
    }
    let response = send_batch(&hub, &installation, None, &batch(session, 4, 2)).await;
    assert_eq!(response.status(), 429);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    // another installation is not held back
    let other = register(&hub).await;
    assert_eq!(
        send_batch(&hub, &other, None, &batch(Uuid::new_v4(), 0, 2))
            .await
            .status(),
        200
    );
}

#[tokio::test]
async fn registrations_are_limited_per_address() {
    let hub = TestHub::start().await;
    for _ in 0..telemetry::REGISTRATIONS_PER_HOUR {
        register(&hub).await;
    }
    let response = raw(&hub, "POST", "/v1/telemetry/installations", &[], Vec::new()).await;
    assert_eq!(response.status(), 429);
}

#[tokio::test]
async fn a_session_belongs_to_its_installation() {
    let hub = TestHub::start().await;
    let mine = register(&hub).await;
    let theirs = register(&hub).await;
    let session = Uuid::new_v4();
    assert_eq!(
        send_batch(&hub, &mine, None, &batch(session, 0, 2))
            .await
            .status(),
        200
    );
    let response = send_batch(&hub, &theirs, None, &batch(session, 1, 2)).await;
    assert_eq!(response.status(), 403);
    assert_eq!(rows(&hub, session).await, [1, 2, 1, 3, 0]);
}

#[tokio::test]
async fn the_bearer_of_a_game_session_links_the_account() {
    let hub = TestHub::start().await;
    let (account, token) = new_account(&hub, "Steve").await;
    let installation = register(&hub).await;
    let anonymous = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(anonymous, 0, 2)).await;
    let linked = Uuid::new_v4();
    let response = send_batch(&hub, &installation, Some(&token), &batch(linked, 0, 2)).await;
    assert_eq!(response.status(), 200);
    // a bearer that is no session is ignored, the batch kept
    let response = send_batch(
        &hub,
        &installation,
        Some("AAAA"),
        &batch(Uuid::new_v4(), 0, 2),
    )
    .await;
    assert_eq!(response.status(), 200);
    let of = |session: Uuid| {
        let db = hub.state.db.clone();
        async move {
            sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT account_id FROM telemetry_sessions WHERE id = $1",
            )
            .bind(session)
            .fetch_one(&db)
            .await
            .unwrap()
        }
    };
    assert_eq!(of(anonymous).await, None);
    assert_eq!(of(linked).await, Some(account));
    let installation_account: Option<Uuid> =
        sqlx::query_scalar("SELECT account_id FROM telemetry_installations WHERE id = $1")
            .bind(installation.id)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(installation_account, Some(account));
}

#[tokio::test]
async fn snapshots_are_stored_on_disk_within_their_caps() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(session, 0, 2)).await;
    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 201);
    let id: Uuid = body(response).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (reason, bytes, path): (String, i64, String) =
        sqlx::query_as("SELECT reason, bytes, path FROM telemetry_snapshots WHERE id = $1")
            .bind(id)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(reason, "mark");
    assert_eq!(bytes, snapshot_bytes().len() as i64);
    assert_eq!(snapshot_files(&hub), std::slice::from_ref(&path));
    let stored = std::fs::read(hub.state.telemetry.dir.as_ref().unwrap().join(&path)).unwrap();
    assert_eq!(stored, snapshot_bytes());

    // a snapshot of a session not seen yet makes it, a minute after the last
    age_snapshots(&hub, &installation, 61.).await;
    let early = Uuid::new_v4();
    assert_eq!(
        send_snapshot(&hub, &installation, early, snapshot_bytes())
            .await
            .status(),
        201
    );
    assert_eq!(rows(&hub, early).await, [1, 0, 0, 0, 1]);
    age_snapshots(&hub, &installation, 61.).await;

    // 9 MiB is too much
    let mut noise = vec![0u8; 9 * 1024 * 1024];
    rand::thread_rng().fill_bytes(&mut noise);
    let response = send_snapshot(&hub, &installation, session, noise).await;
    assert_eq!(response.status(), 413);
    // not gzip
    let response = send_snapshot(&hub, &installation, session, b"plain".to_vec()).await;
    assert_eq!(response.status(), 400);

    for _ in 2..telemetry::SNAPSHOTS_PER_DAY {
        let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
        assert_eq!(response.status(), 201);
        age_snapshots(&hub, &installation, 61.).await;
    }
    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 429);
    assert_eq!(
        snapshot_files(&hub).len(),
        telemetry::SNAPSHOTS_PER_DAY as usize
    );
}

#[tokio::test]
async fn deleting_an_installation_erases_everything_it_sent() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let other = register(&hub).await;
    let session = Uuid::new_v4();
    let kept = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(session, 0, 20)).await;
    send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    send_batch(&hub, &other, None, &batch(kept, 0, 20)).await;
    send_snapshot(&hub, &other, kept, snapshot_bytes()).await;
    assert_eq!(rows(&hub, session).await, [1, 20, 1, 3, 1]);

    // only with its own key
    let response = raw(
        &hub,
        "DELETE",
        &format!("/v1/telemetry/installations/{}", installation.id),
        &[credentials(&other)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 401);

    let response = raw(
        &hub,
        "DELETE",
        &format!("/v1/telemetry/installations/{}", installation.id),
        &[credentials(&installation)],
        Vec::new(),
    )
    .await;
    assert_eq!(response.status(), 204);
    assert_eq!(rows(&hub, session).await, [0, 0, 0, 0, 0]);
    assert_eq!(rows(&hub, kept).await, [1, 20, 1, 3, 1]);
    assert_eq!(snapshot_files(&hub).len(), 1);
    // the key no longer works
    let response = send_batch(&hub, &installation, None, &batch(Uuid::new_v4(), 0, 2)).await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn deleting_the_account_erases_its_telemetry() {
    let hub = TestHub::start().await;
    let (_, token) = new_account(&hub, "Alex").await;
    let installation = register(&hub).await;
    let linked = Uuid::new_v4();
    let anonymous = Uuid::new_v4();
    send_batch(&hub, &installation, Some(&token), &batch(linked, 0, 10)).await;
    send_snapshot(&hub, &installation, linked, snapshot_bytes()).await;
    send_batch(&hub, &installation, None, &batch(anonymous, 0, 10)).await;
    let response = hub
        .send(
            "DELETE",
            "/v1/me",
            PEER,
            Some(&token),
            Some(json!({"password": PASSWORD})),
        )
        .await;
    assert_eq!(response.status(), 204);
    assert_eq!(rows(&hub, linked).await, [0, 0, 0, 0, 0]);
    assert!(snapshot_files(&hub).is_empty());
    // what the installation sent logged out stays, no longer linked
    assert_eq!(rows(&hub, anonymous).await, [1, 10, 1, 3, 0]);
    let installation_account: Option<Uuid> =
        sqlx::query_scalar("SELECT account_id FROM telemetry_installations WHERE id = $1")
            .bind(installation.id)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(installation_account, None);
}

fn server_batch(session: Uuid, seq: u32) -> ServerBatch {
    ServerBatch {
        schema: TELEMETRY_SCHEMA,
        session,
        seq,
        started_at_ms: (OffsetDateTime::now_utc().unix_timestamp() - 120) * 1000,
        header: (seq == 0).then(|| ServerHeader {
            build: Build {
                version: "0.1.0".into(),
                commit: "556d3a91".into(),
                dirty: false,
                profile: "release".into(),
            },
            game: None,
            os: "Debian 12".into(),
            cpu: "AMD EPYC".into(),
            cores: 8,
            ram_mib: 16_000,
        }),
        seconds: (1..=20)
            .map(|t| ServerSecondSample {
                t: t as f32,
                ticks: 20,
                tick_p50: 8.,
                tick_p95: 14.,
                tick_max: 30.,
                players: 2,
                ..Default::default()
            })
            .collect(),
        minutes: vec![ServerMinuteSample {
            t: 0.,
            slow_ticks: vec![SlowTickSample {
                t: 4.,
                ms: 68.,
                work: vec![("collect_ready".into(), 60.)],
            }],
            ..Default::default()
        }],
        ended: false,
    }
}

/// A hosted world, started: its id and realm token.
async fn hosted_realm(hub: &TestHub) -> (Uuid, String) {
    let (_, token) = new_account(hub, "Host").await;
    admin::grant(&hub.state.db, "Host", RoleArg::Host, Some(1))
        .await
        .unwrap();
    let response = hub
        .send(
            "POST",
            "/v1/realms",
            PEER,
            Some(&token),
            Some(json!({"name": "Home"})),
        )
        .await;
    assert_eq!(response.status(), 201);
    let id: Uuid = body(response).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let response = hub
        .send(
            "POST",
            &format!("/v1/realms/{id}/start"),
            PEER,
            Some(&token),
            None,
        )
        .await;
    assert_eq!(response.status(), 200);
    let realm_token = hub
        .agent
        .requests()
        .into_iter()
        .find_map(|request| match request {
            AgentRequest::Start { realm, token, .. } if realm == id => Some(token),
            _ => None,
        })
        .unwrap();
    (id, realm_token)
}

async fn send_server_batch(hub: &TestHub, token: &str, batch: &ServerBatch) -> Response<Body> {
    raw(
        hub,
        "POST",
        "/v1/telemetry/server-batches",
        &[
            (header::AUTHORIZATION.as_str(), format!("Realm {token}")),
            (header::CONTENT_ENCODING.as_str(), "gzip".to_owned()),
        ],
        gzip_json(batch),
    )
    .await
}

#[tokio::test]
async fn a_hosted_world_sends_its_server_batches() {
    let hub = TestHub::start().await;
    let (realm, token) = hosted_realm(&hub).await;
    let session = Uuid::new_v4();
    let response = send_server_batch(&hub, &token, &server_batch(session, 0)).await;
    assert_eq!(response.status(), 200);
    // twice: stored once
    let response = send_server_batch(&hub, &token, &server_batch(session, 0)).await;
    assert_eq!(response.status(), 200);
    let (realm_id, cpu): (Uuid, String) =
        sqlx::query_as("SELECT realm_id, cpu FROM server_telemetry_sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!((realm_id, cpu.as_str()), (realm, "AMD EPYC"));
    assert_eq!(
        count(
            &hub,
            "SELECT count(*) FROM server_telemetry_seconds WHERE session_id = $1",
            session
        )
        .await,
        20
    );
    assert_eq!(
        count(
            &hub,
            "SELECT count(*) FROM server_telemetry_minutes WHERE session_id = $1",
            session
        )
        .await,
        1
    );
    let unknown =
        send_server_batch(&hub, "bm90LWEtdG9rZW4", &server_batch(Uuid::new_v4(), 0)).await;
    assert_eq!(unknown.status(), 401);
}

#[tokio::test]
async fn retention_drops_old_partitions_and_snapshots_and_keeps_the_daily_rollup() {
    let hub = TestHub::start().await;
    let dir = hub.state.telemetry.dir.clone().unwrap();
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(session, 0, 2)).await;
    let now = OffsetDateTime::now_utc();
    // at noon, so that its two minutes stay in the day
    let old =
        (now - time::Duration::days(31)).replace_time(time::Time::from_hms(12, 0, 0).unwrap());
    // a month ago, the partitions of then
    telemetry::run_retention(&hub.state.db, Some(&dir), old)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO telemetry_seconds (session_id, at, t, frames, frame_p50, frame_p95, \
             frame_p99, frame_max, main_p50, main_p95, phases, outside, hitches, chunks, \
             backlog, entities, visible_meshes, visible_triangles, rss_mib, cpu_busy, cpu_game, \
             render_distance, state, ui, speed, flying) \
         SELECT $1, $2 + make_interval(secs => g), g, 25, 40, 60, 70, 80, 30, 50, \
             '{0,0,0,0,0}', '{0,0,0}', 0, 0, 0, 0, 0, 0, 0, 0, 0, 16, 'Game', 'none', 0, false \
         FROM generate_series(1, 120) g",
    )
    .bind(session)
    .bind(old)
    .execute(&hub.state.db)
    .await
    .unwrap();
    let partition = format!("telemetry_seconds_p{}", telemetry::day_suffix(old.date()));
    let exists = |name: String| {
        let db = hub.state.db.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT to_regclass($1) IS NOT NULL")
                .bind(name)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    assert!(exists(partition.clone()).await);
    // a snapshot of 15 days ago, and one of today
    for (age, reason) in [(15, "old"), (0, "new")] {
        let id = Uuid::new_v4();
        let path = format!("{id}.json.gz");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(&path), snapshot_bytes()).unwrap();
        sqlx::query(
            "INSERT INTO telemetry_snapshots (id, session_id, at, reason, bytes, path, received_at) \
             VALUES ($1, $2, $3, $4, 10, $5, $3)",
        )
        .bind(id)
        .bind(session)
        .bind(now - time::Duration::days(age))
        .bind(reason)
        .bind(&path)
        .execute(&hub.state.db)
        .await
        .unwrap();
    }
    // the day after that month-old day: it is rolled up
    telemetry::run_retention(&hub.state.db, Some(&dir), old + time::Duration::days(1))
        .await
        .unwrap();
    telemetry::run_retention(&hub.state.db, Some(&dir), now)
        .await
        .unwrap();
    assert!(!exists(partition).await);
    assert!(
        exists(format!(
            "telemetry_seconds_p{}",
            telemetry::day_suffix(now.date())
        ))
        .await
    );
    assert!(
        exists(format!(
            "telemetry_seconds_p{}",
            telemetry::day_suffix(now.date() + time::Duration::days(3))
        ))
        .await
    );
    let reasons: Vec<String> = sqlx::query_scalar("SELECT reason FROM telemetry_snapshots")
        .fetch_all(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(reasons, ["new"]);
    assert_eq!(snapshot_files(&hub).len(), 1);
    let (hours, frame_p50, under30): (f32, f32, f32) = sqlx::query_as(
        "SELECT hours, frame_p50, under30_share FROM telemetry_daily WHERE day = $1",
    )
    .bind(old.date())
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert!((hours - 120. / 3600.).abs() < 1e-4, "{hours}");
    assert_eq!(frame_p50, 40.);
    assert_eq!(under30, 1.);
    // today's seconds are still there
    assert_eq!(rows(&hub, session).await[1], 2);
}

#[tokio::test]
async fn an_installation_sends_one_snapshot_at_a_time_a_minute_apart() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(session, 0, 2)).await;
    // sent together, they cannot all pass the count before one is stored
    let sent = futures::future::join_all(
        (0..5).map(|_| send_snapshot(&hub, &installation, session, snapshot_bytes())),
    )
    .await;
    let mut statuses: Vec<u16> = sent.iter().map(|r| r.status().as_u16()).collect();
    statuses.sort();
    assert_eq!(statuses, [201, 429, 429, 429, 429]);
    assert_eq!(rows(&hub, session).await[4], 1);
    assert_eq!(snapshot_files(&hub).len(), 1);

    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 429);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    age_snapshots(&hub, &installation, 61.).await;
    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 201);
    // another installation is not held back
    let other = register(&hub).await;
    let response = send_snapshot(&hub, &other, Uuid::new_v4(), snapshot_bytes()).await;
    assert_eq!(response.status(), 201);
}

#[tokio::test]
async fn snapshots_stop_at_their_budget() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(session, 0, 2)).await;
    // the snapshots kept fill the budget but for 10 bytes
    let kept = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO telemetry_snapshots (id, session_id, at, reason, bytes, path, received_at) \
         VALUES ($1, $2, now(), 'mark', $3, $4, now() - interval '1 hour')",
    )
    .bind(kept)
    .bind(session)
    .bind(telemetry::SNAPSHOT_BUDGET - 10)
    .bind(format!("{kept}.json.gz"))
    .execute(&hub.state.db)
    .await
    .unwrap();
    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 503);
    // full to the byte
    sqlx::query("UPDATE telemetry_snapshots SET bytes = $2 WHERE id = $1")
        .bind(kept)
        .bind(telemetry::SNAPSHOT_BUDGET)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 503);
    assert_eq!(rows(&hub, session).await[4], 1);
    assert!(snapshot_files(&hub).is_empty());
}

fn mark(t: f32) -> EventSample {
    EventSample {
        t,
        kind: EventKind::Mark,
    }
}

#[tokio::test]
async fn a_batch_holds_about_a_minute() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    let seconds = batch(session, 0, telemetry::MAX_SECONDS as u32 + 1);
    let mut minutes = batch(session, 0, 2);
    minutes.minutes = vec![MinuteSample::default(); telemetry::MAX_MINUTES + 1];
    let mut events = batch(session, 0, 2);
    events.events = (0..=telemetry::MAX_EVENTS).map(|_| mark(1.)).collect();
    for sent in [seconds, minutes, events] {
        let response = send_batch(&hub, &installation, None, &sent).await;
        assert_eq!(response.status(), 400);
    }
    assert_eq!(rows(&hub, session).await, [0, 0, 0, 0, 0]);
    let mut full = batch(session, 0, telemetry::MAX_SECONDS as u32);
    full.minutes = vec![MinuteSample::default(); telemetry::MAX_MINUTES];
    full.events = (0..telemetry::MAX_EVENTS).map(|_| mark(1.)).collect();
    let response = send_batch(&hub, &installation, None, &full).await;
    assert_eq!(response.status(), 200);

    let (_, token) = hosted_realm(&hub).await;
    let mut server = server_batch(Uuid::new_v4(), 0);
    server.seconds = (0..=telemetry::MAX_SECONDS)
        .map(|t| ServerSecondSample {
            t: t as f32,
            ..Default::default()
        })
        .collect();
    assert_eq!(send_server_batch(&hub, &token, &server).await.status(), 400);
    let mut server = server_batch(Uuid::new_v4(), 0);
    server.minutes = vec![ServerMinuteSample::default(); telemetry::MAX_MINUTES + 1];
    assert_eq!(send_server_batch(&hub, &token, &server).await.status(), 400);
}

#[tokio::test]
async fn minutes_and_events_out_of_the_window_are_left_out() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    let mut sent = batch(session, 0, 2);
    // 40 days before the session, and 100 days after it
    sent.minutes.push(MinuteSample {
        t: -40. * 86400.,
        ..Default::default()
    });
    sent.events.push(mark(100. * 86400.));
    let response = send_batch(&hub, &installation, None, &sent).await;
    assert_eq!(response.status(), 200);
    assert_eq!(rows(&hub, session).await, [1, 2, 1, 3, 0]);
    let last: OffsetDateTime =
        sqlx::query_scalar("SELECT last_at FROM telemetry_sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert!(
        last < OffsetDateTime::now_utc() + time::Duration::days(5),
        "{last}"
    );

    let (_, token) = hosted_realm(&hub).await;
    let server_session = Uuid::new_v4();
    let mut server = server_batch(server_session, 0);
    server.minutes.push(ServerMinuteSample {
        t: -40. * 86400.,
        ..Default::default()
    });
    assert_eq!(send_server_batch(&hub, &token, &server).await.status(), 200);
    assert_eq!(
        count(
            &hub,
            "SELECT count(*) FROM server_telemetry_minutes WHERE session_id = $1",
            server_session
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_session_begun_at_a_far_off_time_is_refused() {
    let hub = TestHub::start().await;
    let installation = register(&hub).await;
    let now_ms = OffsetDateTime::now_utc().unix_timestamp() * 1000;
    let day_ms = 86_400_000;
    for started in [
        now_ms - 32 * day_ms,
        now_ms + 2 * day_ms,
        i64::MAX,
        i64::MIN,
    ] {
        let session = Uuid::new_v4();
        let mut sent = batch(session, 0, 2);
        sent.started_at_ms = started;
        let response = send_batch(&hub, &installation, None, &sent).await;
        assert_eq!(response.status(), 400, "{started}");
        assert_eq!(rows(&hub, session).await, [0, 0, 0, 0, 0]);
    }
    // a server runs for longer than a game
    let (_, token) = hosted_realm(&hub).await;
    let mut server = server_batch(Uuid::new_v4(), 0);
    server.started_at_ms = now_ms - 60 * day_ms;
    assert_eq!(send_server_batch(&hub, &token, &server).await.status(), 200);
    let mut server = server_batch(Uuid::new_v4(), 0);
    server.started_at_ms = now_ms - 100 * day_ms;
    assert_eq!(send_server_batch(&hub, &token, &server).await.status(), 400);
}

#[tokio::test]
async fn numbers_out_of_range_are_refused() {
    let hub = TestHub::start().await;
    let installations = [register(&hub).await, register(&hub).await];
    let session = Uuid::new_v4();
    let sent = serde_json::to_value(batch(session, 0, 2)).unwrap();
    type Change = fn(&mut Value);
    let cases: [(&str, Change); 5] = [
        ("frames", |v| {
            v["seconds"][0]["frames"] = json!(3_000_000_000u64)
        }),
        ("visible_triangles", |v| {
            v["seconds"][0]["visible_triangles"] = json!(u64::MAX)
        }),
        // read as an f32, it is infinite
        ("frame_p50", |v| v["seconds"][0]["frame_p50"] = json!(1e39)),
        ("cores", |v| {
            v["header"]["machine"]["cores"] = json!(u32::MAX)
        }),
        ("seq", |v| v["seq"] = json!(u32::MAX)),
    ];
    for (i, (field, change)) in cases.into_iter().enumerate() {
        let mut value = sent.clone();
        change(&mut value);
        let response = send_gzip(&hub, &installations[i % 2], None, gzip_json(&value)).await;
        assert_eq!(response.status(), 400, "{field}");
        let message = body(response).await["message"].as_str().unwrap().to_owned();
        assert!(message.contains(field), "{field}: {message}");
    }
    assert_eq!(rows(&hub, session).await, [0, 0, 0, 0, 0]);
}

#[tokio::test]
async fn retention_removes_snapshot_files_with_no_row_and_stale_parts() {
    let hub = TestHub::start().await;
    let dir = hub.state.telemetry.dir.clone().unwrap();
    let installation = register(&hub).await;
    let session = Uuid::new_v4();
    send_batch(&hub, &installation, None, &batch(session, 0, 2)).await;
    let response = send_snapshot(&hub, &installation, session, snapshot_bytes()).await;
    assert_eq!(response.status(), 201);
    let stored = snapshot_files(&hub).pop().unwrap();
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
    let write = |name: &str, old: bool| {
        let path = dir.join(name);
        std::fs::write(&path, b"x").unwrap();
        if old {
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(two_hours_ago)
                .unwrap();
        }
    };
    // the stored one is old too, but has its row
    write(&stored, true);
    write(&format!("{}.json.gz", Uuid::new_v4()), true);
    write(&format!(".{}.json.gz.part", Uuid::new_v4()), true);
    // being written: a part, and a file whose row is not committed yet
    let fresh = format!("{}.json.gz", Uuid::new_v4());
    write(&fresh, false);
    let part = format!(".{}.json.gz.part", Uuid::new_v4());
    write(&part, false);
    // not one of ours
    write("notes.txt", true);
    telemetry::run_retention(&hub.state.db, Some(&dir), OffsetDateTime::now_utc())
        .await
        .unwrap();
    let mut files = snapshot_files(&hub);
    files.sort();
    let mut kept = vec![stored, fresh, part, "notes.txt".to_owned()];
    kept.sort();
    assert_eq!(files, kept);
}

#[tokio::test]
async fn retention_forgets_installations_long_unseen_with_nothing_kept() {
    let hub = TestHub::start().await;
    let idle = register(&hub).await;
    let busy = register(&hub).await;
    let recent = register(&hub).await;
    send_batch(&hub, &busy, None, &batch(Uuid::new_v4(), 0, 2)).await;
    sqlx::query(
        "UPDATE telemetry_installations SET last_seen = now() - interval '91 days' \
         WHERE id = ANY($1)",
    )
    .bind(vec![idle.id, busy.id])
    .execute(&hub.state.db)
    .await
    .unwrap();
    telemetry::run_retention(&hub.state.db, None, OffsetDateTime::now_utc())
        .await
        .unwrap();
    let mut left: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM telemetry_installations")
        .fetch_all(&hub.state.db)
        .await
        .unwrap();
    left.sort();
    let mut kept = vec![busy.id, recent.id];
    kept.sort();
    assert_eq!(left, kept);
}
