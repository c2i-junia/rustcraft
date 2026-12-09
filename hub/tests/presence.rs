//! Who is where (`GET /v1/admin/presence`), the stretches of presence, the history of the
//! friend invites and the metrics of each minute (`GET /v1/admin/metrics`).

mod common;

use std::{
    net::SocketAddr,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request as HttpRequest, Response},
};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    hosting::{history, ClosedSession},
    metrics::{self, Range, Recorder},
    network,
    presence::{self, Mode},
    realms::monitor::{self, Timings},
};
use rustcraft_protocol::relay::{Packet, PacketKind};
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

/// A new account of `role`, logged in to the web admin: the `Cookie` header to send.
async fn new_staff(hub: &TestHub, username: &str, role: RoleArg) -> String {
    new_account(hub, username).await;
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
    set_cookie.split(';').next().unwrap().to_owned()
}

async fn admin_get(hub: &TestHub, path: &str, cookie: Option<&str>) -> (u16, Value) {
    let mut request = HttpRequest::get(path);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = hub
        .app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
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

/// The server of `realm` told the hub that `account` is on it.
async fn on_network(hub: &TestHub, account: Uuid, realm: Uuid) {
    sqlx::query(
        "INSERT INTO network_presence (account_id, realm_id, seen_at) VALUES ($1, $2, now()) \
         ON CONFLICT (account_id) DO UPDATE SET realm_id = $2, seen_at = now()",
    )
    .bind(account)
    .bind(realm)
    .execute(&hub.state.db)
    .await
    .unwrap();
}

/// A realm of `owner` that runs with `players`, on slot 3.
async fn running_realm(hub: &TestHub, owner: Uuid, name: &str, players: i32) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO realms (id, owner_id, name, state, slot, players) \
         VALUES ($1, $2, $3, 'running', 3, $4)",
    )
    .bind(id)
    .bind(owner)
    .bind(name)
    .bind(players)
    .execute(&hub.state.db)
    .await
    .unwrap();
    id
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([203, 0, 113, 9], port))
}

/// `host` invites friends, and each of `guests` came (sent a packet).
fn invite(hub: &TestHub, host: Uuid, guests: &[Uuid]) {
    let relay = &hub.state.relay;
    let now = Instant::now();
    let (code, host_token) = relay
        .with_sessions(|s| s.open(host, &mut rand::rngs::OsRng, now, &mut Vec::new()))
        .unwrap();
    let hello = Packet::control(host_token, PacketKind::Hello)
        .encode()
        .unwrap();
    relay.with_sessions(|s| s.route(addr(1000), &hello, now));
    for (n, &guest) in guests.iter().enumerate() {
        let token = relay
            .with_sessions(|s| s.join(&code, guest, &mut rand::rngs::OsRng, now))
            .unwrap();
        let data = Packet::data(token, &[1, 2, 3]).encode().unwrap();
        let out = relay.with_sessions(|s| s.route(addr(2000 + n as u16), &data, now));
        assert_eq!(out.len(), 1, "forwarded to the host");
    }
}

fn end_invite(hub: &TestHub, host: Uuid) {
    hub.state
        .relay
        .with_sessions(|s| s.close(host, Instant::now(), &mut Vec::new()));
}

fn places(presence: &Value) -> Vec<(String, String, String)> {
    presence["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["username"].as_str().unwrap().to_owned(),
                p["mode"].as_str().unwrap().to_owned(),
                p["place"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_presence_tells_who_is_where_and_hides_the_invites_from_a_moderator() {
    let hub = TestHub::start().await;
    let admin = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let moderator = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    assert_eq!(admin_get(&hub, "/v1/admin/presence", None).await.0, 401);

    let mira = new_account(&hub, "mira").await;
    let sol = new_account(&hub, "sol").await;
    let tob = new_account(&hub, "tob").await;
    let ines = new_account(&hub, "ines").await;
    let ravi = new_account(&hub, "ravi").await;
    let lobby = running_lobby(&hub, 1).await;
    on_network(&hub, mira, lobby).await;
    // a player its server has not told for long is gone
    let gone = new_account(&hub, "gone").await;
    on_network(&hub, gone, lobby).await;
    sqlx::query(
        "UPDATE network_presence SET seen_at = now() - interval '1 minute' WHERE account_id = $1",
    )
    .bind(gone)
    .execute(&hub.state.db)
    .await
    .unwrap();
    let castle = running_realm(&hub, sol, "Castle", 2).await;
    invite(&hub, tob, &[ines, ravi]);

    let (status, now) = admin_get(&hub, "/v1/admin/presence", Some(&admin)).await;
    assert_eq!(status, 200, "{now}");
    assert_eq!(
        places(&now),
        [
            ("mira".into(), "official".into(), "Lobby".into()),
            (
                "tob".into(),
                "invite_host".into(),
                "Inviting 2 friends".into()
            ),
            ("ines".into(), "invite_guest".into(), "Friend of tob".into()),
            ("ravi".into(), "invite_guest".into(), "Friend of tob".into()),
        ]
    );
    let players = now["players"].as_array().unwrap();
    assert_eq!(players[0]["realm_id"], json!(lobby));
    assert_eq!(players[0]["kind"], "lobby");
    assert_eq!(players[2]["host_id"], json!(tob));
    assert!(
        players[1]["since"].as_i64().is_some(),
        "the relay tells since when"
    );
    assert_eq!(now["realms"][0]["realm_id"], json!(castle));
    assert_eq!(now["realms"][0]["name"], "Castle");
    assert_eq!(now["realms"][0]["owner"], "sol");
    assert_eq!(now["realms"][0]["players"], 2);
    assert_eq!(now["realms"][0]["accounts"], json!([]));
    assert_eq!(
        now["totals"],
        json!({"official": 1, "realm": 2, "invite_host": 1, "invite_guest": 2, "total": 6})
    );
    // never a code in what the admin reads
    let code_like = now.to_string();
    assert!(!code_like.contains("code") && !code_like.contains("token"));

    let (status, seen) = admin_get(&hub, "/v1/admin/presence", Some(&moderator)).await;
    assert_eq!(status, 200);
    assert_eq!(
        places(&seen),
        [("mira".into(), "official".into(), "Lobby".into())]
    );
    assert_eq!(
        seen["totals"],
        json!({"official": 1, "realm": 2, "invite_host": null, "invite_guest": null, "total": 3})
    );
}

#[tokio::test]
async fn the_stretches_open_and_close_with_the_presence_and_give_the_time_by_mode() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let mira = new_account(&hub, "mira").await;
    let tob = new_account(&hub, "tob").await;
    let ines = new_account(&hub, "ines").await;
    let lobby = running_lobby(&hub, 1).await;
    on_network(&hub, mira, lobby).await;
    invite(&hub, tob, &[ines]);

    presence::tick(&hub.state).await.unwrap();
    let open: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT account_id, mode FROM presence_spans WHERE ended_at IS NULL ORDER BY mode",
    )
    .fetch_all(db)
    .await
    .unwrap();
    assert_eq!(
        open,
        [
            (ines, "invite_guest".to_owned()),
            (tob, "invite_host".to_owned()),
            (mira, "official".to_owned()),
        ]
    );
    // a second look changes nothing, and the API tells since when from the stretch
    presence::tick(&hub.state).await.unwrap();
    let spans: i64 = sqlx::query_scalar("SELECT count(*) FROM presence_spans")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(spans, 3);
    let now = presence::current(&hub.state).await.unwrap();
    assert!(now.players.iter().all(|p| p.since.is_some()));

    // the invite ends: its stretches close, and it is written down without a name
    end_invite(&hub, tob);
    presence::tick(&hub.state).await.unwrap();
    let open: Vec<Uuid> =
        sqlx::query_scalar("SELECT account_id FROM presence_spans WHERE ended_at IS NULL")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(open, [mira]);
    let invites: Vec<(i32, i64)> = sqlx::query_as("SELECT friends, bytes FROM relay_sessions")
        .fetch_all(db)
        .await
        .unwrap();
    assert_eq!(invites.len(), 1);
    assert_eq!(invites[0].0, 1);
    assert!(invites[0].1 > 0);

    // the time by mode counts what lies within the period, an open stretch until now
    let now = OffsetDateTime::now_utc();
    let hour = time::Duration::hours(1);
    sqlx::query("DELETE FROM presence_spans")
        .execute(db)
        .await
        .unwrap();
    for (mode, start, end) in [
        ("official", now - 3 * hour, Some(now - 2 * hour)),
        ("official", now - 30 * time::Duration::minutes(1), None),
        ("invite_guest", now - 5 * hour, Some(now - 4 * hour)),
        // before the period: only its last hour counts
        (
            "realm",
            now - time::Duration::days(7) - hour,
            Some(now - time::Duration::days(7) + hour),
        ),
    ] {
        sqlx::query(
            "INSERT INTO presence_spans (account_id, mode, started_at, ended_at) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(mira)
        .bind(mode)
        .bind(start)
        .bind(end)
        .execute(db)
        .await
        .unwrap();
    }
    let time = presence::time_by_mode(db, mira, 7, now).await.unwrap();
    assert_eq!(time.official, 3600 + 1800);
    assert_eq!(time.invite_guest, 3600);
    assert_eq!(time.realm, 3600);
    assert_eq!(time.invite_host, 0);
    assert_eq!(time.get(Mode::Official), 5400);
    let none = presence::time_by_mode(db, tob, 7, now).await.unwrap();
    assert_eq!(none, Default::default());
}

#[tokio::test]
async fn a_hub_that_starts_closes_the_stretches_left_open_at_its_last_minute() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let mira = new_account(&hub, "mira").await;
    let now = OffsetDateTime::now_utc();
    let minute = time::Duration::minutes(1);
    sqlx::query(
        "INSERT INTO presence_spans (account_id, mode, started_at) VALUES ($1, 'official', $2)",
    )
    .bind(mira)
    .bind(now - 30 * minute)
    .execute(db)
    .await
    .unwrap();
    // the last minute the old hub wrote
    sqlx::query(
        "INSERT INTO metrics_minute (at, official, realm, invite_host, invite_guest, \
             realms_running, network_running, relay_bytes, sessions) \
         VALUES ($1, 1, 0, 0, 0, 0, 1, 0, 1)",
    )
    .bind(now - minute * 10)
    .execute(db)
    .await
    .unwrap();
    assert_eq!(presence::close_left_open(db, now).await.unwrap(), 1);
    let ended: OffsetDateTime =
        sqlx::query_scalar("SELECT ended_at FROM presence_spans WHERE account_id = $1")
            .bind(mira)
            .fetch_one(db)
            .await
            .unwrap();
    let last: OffsetDateTime = now - minute * 10;
    assert_eq!(ended.unix_timestamp(), last.unix_timestamp());
    assert_eq!(presence::close_left_open(db, now).await.unwrap(), 0);
}

#[tokio::test]
async fn the_history_keeps_its_days_and_the_invites_their_totals_only() {
    let hub = TestHub::start().await;
    let db = &hub.state.db;
    let mira = new_account(&hub, "mira").await;
    let now = OffsetDateTime::now_utc();
    let day = time::Duration::days(1);
    let at = Instant::now();
    let closed = |opened_ago: u64, lasted: u64, friends, bytes| ClosedSession {
        opened: at - Duration::from_secs(opened_ago),
        closed: at - Duration::from_secs(opened_ago - lasted),
        friends,
        bytes,
    };
    history::record(
        db,
        &[
            closed(3000, 600, 2, 1000),
            closed(2000, 1200, 1, 500),
            closed(1500, 1500, 0, 0),
        ],
        now,
    )
    .await
    .unwrap();
    // one of 3 days ago, and one past the 90 days
    sqlx::query(
        "INSERT INTO relay_sessions (opened_at, closed_at, friends, bytes) \
         VALUES ($1, $1, 4, 9), ($2, $2, 1, 1)",
    )
    .bind(now - 3 * day)
    .bind(now - 91 * day)
    .execute(db)
    .await
    .unwrap();
    let week = history::summary(db, 7, now).await.unwrap();
    assert_eq!(week.invites, 4);
    assert_eq!(week.friends, 7);
    assert_eq!(week.bytes, 1509);
    // durations 0, 600, 1200, 1500
    assert_eq!(week.median_secs, Some(900));
    assert_eq!(week.by_day.len(), 7);
    assert_eq!(week.by_day[6].day, now.date());
    assert_eq!(week.by_day[6].invites + week.by_day[5].invites, 3);
    assert_eq!(week.by_day[3].invites, 1);
    let json = serde_json::to_value(&week).unwrap();
    assert_eq!(json["by_day"][6]["day"], now.date().to_string());

    // the retention: 90 days for the stretches and the invites, 30 for the metrics
    sqlx::query(
        "INSERT INTO presence_spans (account_id, mode, started_at, ended_at) VALUES \
             ($1, 'official', $2, $2), ($1, 'realm', $3, $3), ($1, 'invite_host', $2, NULL)",
    )
    .bind(mira)
    .bind(now - 91 * day)
    .bind(now - 89 * day)
    .execute(db)
    .await
    .unwrap();
    for ago in [31, 29] {
        sqlx::query(
            "INSERT INTO metrics_minute (at, official, realm, invite_host, invite_guest, \
                 realms_running, network_running, relay_bytes, sessions) \
             VALUES ($1, 0, 0, 0, 0, 0, 0, 0, 0)",
        )
        .bind(now - ago * day)
        .execute(db)
        .await
        .unwrap();
    }
    let mut conn = db.acquire().await.unwrap();
    assert_eq!(presence::purge(&mut conn, now).await.unwrap(), 1);
    assert_eq!(history::purge(&mut conn, now).await.unwrap(), 1);
    assert_eq!(metrics::purge(&mut conn, now).await.unwrap(), 1);
    let spans: i64 = sqlx::query_scalar("SELECT count(*) FROM presence_spans")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(spans, 2, "the recent one and the open one stay");
}

async fn minute_row(hub: &TestHub, at: OffsetDateTime, official: i32, invites: i32) {
    sqlx::query(
        "INSERT INTO metrics_minute (at, official, realm, invite_host, invite_guest, \
             realms_running, network_running, relay_bytes, memory_used, net_sent, sessions) \
         VALUES ($1, $2, 1, $3, $3, 1, 1, 600, 1000, 60, 5)",
    )
    .bind(at)
    .bind(official)
    .bind(invites)
    .execute(&hub.state.db)
    .await
    .unwrap();
}

#[tokio::test]
async fn the_metrics_are_written_each_minute_and_read_as_series() {
    let hub = TestHub::start().await;
    let admin = new_staff(&hub, "Ada", RoleArg::Admin).await;
    let moderator = new_staff(&hub, "Moe", RoleArg::Moderator).await;
    let mira = new_account(&hub, "mira").await;
    let tob = new_account(&hub, "tob").await;
    let lobby = running_lobby(&hub, 1).await;
    on_network(&hub, mira, lobby).await;
    invite(&hub, tob, &[]);

    // what the gateway of the browser game carried since the hub started
    let carried = &hub.state.gateway.totals;
    carried.up_bytes.fetch_add(300, Ordering::Relaxed);
    carried.down_bytes.fetch_add(4000, Ordering::Relaxed);

    // the minute under way, written once
    let mut recorder = Recorder::default();
    recorder.record(&hub.state).await.unwrap();
    recorder.record(&hub.state).await.unwrap();
    let row: (i32, i32, i32, i32, i32, i64, Option<i64>, Option<i64>, i32) = sqlx::query_as(
        "SELECT official, invite_host, invite_guest, network_running, realms_running, \
             relay_bytes, memory_used, net_sent, sessions FROM metrics_minute",
    )
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    // no probe: the machine is none; the hello of the host is not relayed
    assert_eq!(row, (1, 1, 0, 1, 0, 0, None, None, sessions as i32));
    // the first minute takes all the gateway carried, both ways
    let gateway: (Option<i32>, Option<i64>) =
        sqlx::query_as("SELECT gateway_open, gateway_bytes FROM metrics_minute")
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(gateway, (Some(0), Some(4300)));
    sqlx::query("DELETE FROM metrics_minute")
        .execute(&hub.state.db)
        .await
        .unwrap();

    // over a day each minute is a point; over a week, 5 minutes are averaged
    let now = OffsetDateTime::now_utc();
    let base =
        OffsetDateTime::from_unix_timestamp(now.unix_timestamp() / 300 * 300 - 3600).unwrap();
    let minute = time::Duration::minutes(1);
    minute_row(&hub, base, 2, 1).await;
    minute_row(&hub, base + minute, 4, 3).await;
    minute_row(&hub, base + 2 * minute, 6, 0).await;
    // out of the day, in the week
    minute_row(&hub, now - time::Duration::days(2), 1, 0).await;

    let (status, day) = admin_get(&hub, "/v1/admin/metrics?range=24h", Some(&admin)).await;
    assert_eq!(status, 200, "{day}");
    assert_eq!(day["range"], "24h");
    assert_eq!(day["step_secs"], 60);
    let points = day["points"].as_array().unwrap();
    assert_eq!(points.len(), 3);
    assert_eq!(points[0]["at"], base.unix_timestamp());
    assert_eq!(points[1]["players"], 4.0 + 1.0 + 3.0 + 3.0);
    assert_eq!(points[1]["invite_guest"], 3.0);
    assert_eq!(points[1]["memory_used"], 1000.0);
    assert_eq!(points[1]["relay_bytes"], 600.0);
    // 4 + 1 + 3 + 3
    assert_eq!(
        day["peak"],
        json!({"players": 11, "at": (base + minute).unix_timestamp()})
    );

    let (_, week) = admin_get(&hub, "/v1/admin/metrics?range=7d", Some(&admin)).await;
    assert_eq!(week["step_secs"], 300);
    let points = week["points"].as_array().unwrap();
    assert_eq!(points.len(), 2);
    assert_eq!(points[1]["at"], base.unix_timestamp());
    assert_eq!(points[1]["official"], 4.0);
    assert_eq!(points[1]["invite_host"], 4.0 / 3.0);

    // a moderator: no invites, no relay, no machine, in the points and the peak
    let (status, seen) = admin_get(&hub, "/v1/admin/metrics?range=24h", Some(&moderator)).await;
    assert_eq!(status, 200);
    let point = &seen["points"][1];
    assert_eq!(point["players"], 5.0);
    for hidden in [
        "invite_host",
        "invite_guest",
        "relay_bytes",
        "memory_used",
        "net_sent",
    ] {
        assert_eq!(point[hidden], Value::Null, "{hidden}");
    }
    assert_eq!(point["sessions"], 5.0);
    assert_eq!(
        seen["peak"],
        json!({"players": 7, "at": base.unix_timestamp() + 120})
    );

    let (status, _) = admin_get(&hub, "/v1/admin/metrics?range=1y", Some(&admin)).await;
    assert_eq!(status, 400);
    let (_, default) = admin_get(&hub, "/v1/admin/metrics", Some(&admin)).await;
    assert_eq!(default["range"], "24h");
    assert_eq!(admin_get(&hub, "/v1/admin/metrics", None).await.0, 401);
    let empty = metrics::series(
        &hub.state.db,
        Range::Month,
        true,
        now - time::Duration::days(60),
    )
    .await
    .unwrap();
    assert!(empty.points.is_empty() && empty.peak.is_none());
}
