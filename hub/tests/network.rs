mod common;

use axum::{body::Body, http::Response};
use common::{TestHub, BASE_PORT, REALM_HOST};
use http_body_util::BodyExt;
use rustcraft_agent_protocol::Request;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    network,
    realms::{
        self,
        monitor::{self, Timings},
    },
};
use rustcraft_protocol::api::{RealmKind, RealmSettings};
use serde_json::{json, Value};
use time::OffsetDateTime;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn new_account(hub: &TestHub, username: &str) -> String {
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
    body(response).await["session"].as_str().unwrap().to_owned()
}

async fn network_status(hub: &TestHub, token: &str) -> (u16, Value) {
    let response = hub
        .send("GET", "/v1/network", PEER, Some(token), None)
        .await;
    let status = response.status().as_u16();
    (status, body(response).await)
}

/// The starts the agent was asked for: realm, kind and game.
fn starts(hub: &TestHub) -> Vec<(Uuid, RealmKind, Option<String>)> {
    hub.agent
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Start {
                realm, kind, game, ..
            } => Some((realm, kind, game)),
            _ => None,
        })
        .collect()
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

async fn slot_of(hub: &TestHub, id: Uuid) -> i16 {
    sqlx::query_scalar("SELECT slot FROM realms WHERE id = $1")
        .bind(id)
        .fetch_one(&hub.state.db)
        .await
        .unwrap()
}

/// Makes the realm `id` answer with `players`, and the monitor see it.
async fn answer(hub: &TestHub, id: Uuid, players: u32) {
    let slot = slot_of(hub, id).await;
    hub.probe.answer(slot as u16, Some(players));
    let now = OffsetDateTime::now_utc();
    monitor::check_starting(&hub.state, &Timings::default(), now)
        .await
        .unwrap();
    monitor::check_running(&hub.state, &Timings::default(), now)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_network_starts_a_lobby_and_sends_players_to_the_roomiest() {
    let hub = TestHub::start_with(|hosting| hosting.lobby_players = 2).await;
    let alex = new_account(&hub, "Alex").await;
    assert_eq!(hub.get("/v1/network").await.status(), 401);

    // No lobby: one starts, once, however many ask
    let (status, answer_body) = network_status(&hub, &alex).await;
    assert_eq!(status, 200);
    assert_eq!(answer_body, json!({"lobby": "starting", "games": []}));
    assert_eq!(network_status(&hub, &alex).await.1["lobby"], "starting");
    let started = starts(&hub);
    assert_eq!(started.len(), 1);
    let (first, kind, game) = started[0].clone();
    assert_eq!((kind, game), (RealmKind::Lobby, None));
    let Request::Start { settings, .. } = hub.agent.requests()[0].clone() else {
        panic!("not a start");
    };
    assert_eq!(settings, RealmSettings::default());
    let (owner, row_kind): (Option<Uuid>, String) =
        sqlx::query_as("SELECT owner_id, kind FROM realms WHERE id = $1")
            .bind(first)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!((owner, row_kind.as_str()), (None, "lobby"));

    // Once it answers, players are sent there
    answer(&hub, first, 0).await;
    let address = json!({"host": REALM_HOST, "port": BASE_PORT});
    assert_eq!(network_status(&hub, &alex).await.1["lobby"], address);

    // Full, it makes another start, and the next players go to the new one
    answer(&hub, first, 2).await;
    assert_eq!(network_status(&hub, &alex).await.1["lobby"], "starting");
    let second = starts(&hub)[1].0;
    assert_ne!(second, first);
    assert_eq!(network_status(&hub, &alex).await.1["lobby"], "starting");
    assert_eq!(starts(&hub).len(), 2);
    answer(&hub, second, 1).await;
    let second_port = BASE_PORT + 2 * slot_of(&hub, second).await as u16;
    assert_eq!(
        network_status(&hub, &alex).await.1["lobby"]["port"],
        second_port
    );
    // The fewest players win
    answer(&hub, first, 0).await;
    assert_eq!(
        network_status(&hub, &alex).await.1["lobby"]["port"],
        BASE_PORT
    );

    // A stopped lobby is started again rather than a new one made
    realms::stop(&hub.state, first, None).await.unwrap();
    realms::stop(&hub.state, second, None).await.unwrap();
    assert_eq!(network_status(&hub, &alex).await.1["lobby"], "starting");
    assert_eq!(starts(&hub).last().unwrap().0, first);
    let lobbies: i64 = sqlx::query_scalar("SELECT count(*) FROM realms WHERE kind = 'lobby'")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(lobbies, 2);

    // Games being played are listed with their players
    let (game, started) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    assert_eq!(started.host, REALM_HOST);
    assert_eq!(
        starts(&hub).last().unwrap(),
        &(game, RealmKind::Game, Some("floor".to_owned()))
    );
    answer(&hub, game, 3).await;
    assert_eq!(
        network_status(&hub, &alex).await.1["games"],
        json!([{"id": "floor", "players": 3, "instances": 1}])
    );
    assert!(network::start_instance(&hub.state, Some("../x"))
        .await
        .is_err());

    // A suspended account gets nothing: its sessions end
    admin::suspend(&hub.state.db, "Alex", "spam").await.unwrap();
    assert!([401, 403].contains(&network_status(&hub, &alex).await.0));
}

#[tokio::test]
async fn a_network_realm_s_config_is_public_with_the_admins_as_operators() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    for admin_name in ["Ada", "Sus"] {
        new_account(&hub, admin_name).await;
        admin::grant(&hub.state.db, admin_name, RoleArg::Admin, None)
            .await
            .unwrap();
    }
    admin::suspend(&hub.state.db, "Sus", "gone").await.unwrap();
    network_status(&hub, &alex).await;
    let (lobby, _, _) = starts(&hub)[0].clone();
    let (game, _) = network::start_instance(&hub.state, Some("arena"))
        .await
        .unwrap();

    let hub = &hub;
    let config = |id: Uuid| {
        let path = format!("/v1/realms/{id}/config");
        let token = token_of(hub, id);
        async move { hub.get_with(&path, &format!("Realm {token}")).await }
    };
    let response = config(lobby).await;
    assert_eq!(response.status(), 200);
    let lobby_config = body(response).await;
    let ada: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE username = 'Ada'")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(
        lobby_config,
        json!({
            "members": [{"id": ada, "username": "Ada", "role": "operator"}],
            "public": true,
            "kind": "lobby",
        })
    );
    let game_config = body(config(game).await).await;
    assert_eq!(game_config["public"], true);
    assert_eq!(game_config["kind"], "game");
    assert_eq!(game_config["game"], "arena");
    assert!(game_config.get("owner").is_none());

    // A wrong token is refused as for a hosted world
    let path = format!("/v1/realms/{lobby}/config");
    assert_eq!(
        hub.get_with(&path, &format!("Realm {}", token_of(hub, game)))
            .await
            .status(),
        401
    );
    // A network realm is nobody's world
    let realms = hub.send("GET", "/v1/realms", PEER, Some(&alex), None).await;
    assert_eq!(body(realms).await, json!([]));
    let start = hub
        .send(
            "POST",
            &format!("/v1/realms/{lobby}/start"),
            PEER,
            Some(&alex),
            None,
        )
        .await;
    assert_eq!(start.status(), 404);
}

#[tokio::test]
async fn the_network_and_the_hosted_worlds_have_budgets_of_their_own() {
    let hub = TestHub::start_with(|hosting| hosting.network_max_running = 1).await;
    let alex = new_account(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    assert_eq!(starts(&hub).len(), 1);

    // The network's budget is spent though slots are free
    let refused = network::start_instance(&hub.state, Some("floor")).await;
    assert_eq!(
        refused.unwrap_err().code,
        rustcraft_protocol::api::ErrorCode::NoFreeSlot
    );
    // and a full lobby that cannot get a second one answers 503
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, rustcraft_hub::realms::LOBBY_PLAYERS).await;
    let (status, refusal) = network_status(&hub, &alex).await;
    assert_eq!(
        (status, refusal["error"].as_str()),
        (503, Some("no_free_slot"))
    );

    // The hosted worlds still have all of theirs: the lobby's slot is not counted
    admin::grant(
        &hub.state.db,
        "Alex",
        RoleArg::Host,
        Some(common::MAX_RUNNING as i32),
    )
    .await
    .unwrap();
    for n in 0..common::MAX_RUNNING {
        let created = hub
            .send(
                "POST",
                "/v1/realms",
                PEER,
                Some(&alex),
                Some(json!({"name": format!("World {n}")})),
            )
            .await;
        assert_eq!(created.status(), 201);
        let id = body(created).await["id"].as_str().unwrap().to_owned();
        let start = hub
            .send(
                "POST",
                &format!("/v1/realms/{id}/start"),
                PEER,
                Some(&alex),
                None,
            )
            .await;
        assert_eq!(start.status(), 200, "world {n}");
    }
}

async fn account_id(hub: &TestHub, username: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM accounts WHERE username = $1::citext")
        .bind(username)
        .fetch_one(&hub.state.db)
        .await
        .unwrap()
}

/// A call of a network's server, with the realm token of `realm`.
async fn realm_call(
    hub: &TestHub,
    method: &str,
    path: &str,
    realm: Uuid,
    body: Option<Value>,
) -> (u16, Value) {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Realm {}", token_of(hub, realm)));
    let request = match body {
        Some(body) => request
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = tower::ServiceExt::oneshot(hub.app.clone(), request)
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// The game instances of `game` the agent was asked to start, without repeats, in order.
fn game_starts(hub: &TestHub, game: &str) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for (id, _, started) in starts(hub) {
        if started.as_deref() == Some(game) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

#[tokio::test]
async fn the_queue_sends_players_to_a_waiting_game_or_starts_one() {
    let hub = TestHub::start_with(|hosting| hosting.network_max_running = 3).await;
    let alex = new_account(&hub, "Alex").await;
    let account = account_id(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 1).await;
    let queue = |game: &str| json!({"account": account, "game": game});

    // No instance: one starts, once, however many ask
    let starting = json!({"state": "starting"});
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("floor")),
    )
    .await;
    assert_eq!((status, &place), (202, &starting));
    assert_eq!(
        realm_call(
            &hub,
            "POST",
            "/v1/network/queue",
            lobby,
            Some(queue("floor"))
        )
        .await,
        (202, starting.clone())
    );
    let first = game_starts(&hub, "floor");
    assert_eq!(first.len(), 1);
    let first = first[0];

    // Once it runs, players are sent there, and counted at once
    answer(&hub, first, 0).await;
    let first_port = BASE_PORT + 2 * slot_of(&hub, first).await as u16;
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("floor")),
    )
    .await;
    assert_eq!(
        (status, place),
        (200, json!({"host": REALM_HOST, "port": first_port}))
    );
    let players: i32 = sqlx::query_scalar("SELECT players FROM realms WHERE id = $1")
        .bind(first)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(players, 1);

    // A game that plays takes no one: another instance starts
    let playing = json!({"phase": "playing", "players": 2});
    assert_eq!(
        realm_call(&hub, "PUT", "/v1/network/phase", first, Some(playing))
            .await
            .0,
        204
    );
    assert_eq!(
        realm_call(
            &hub,
            "POST",
            "/v1/network/queue",
            lobby,
            Some(queue("floor"))
        )
        .await,
        (202, starting.clone())
    );
    let second = game_starts(&hub, "floor")[1];
    answer(&hub, second, 0).await;
    let second_port = BASE_PORT + 2 * slot_of(&hub, second).await as u16;

    // Of the games waiting, the one with the most players but full ones
    for (id, players) in [(first, 3), (second, 5)] {
        let waiting = json!({"phase": "waiting", "players": players});
        realm_call(&hub, "PUT", "/v1/network/phase", id, Some(waiting)).await;
    }
    let (_, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("floor")),
    )
    .await;
    assert_eq!(place["port"], second_port);
    let full = json!({"phase": "waiting", "players": 12});
    realm_call(&hub, "PUT", "/v1/network/phase", second, Some(full)).await;
    let (_, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("floor")),
    )
    .await;
    assert_eq!(place["port"], first_port);

    // All playing or full, and the budget spent: 503 full
    let ending = json!({"phase": "ending", "players": 3});
    realm_call(&hub, "PUT", "/v1/network/phase", first, Some(ending)).await;
    let (status, refusal) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("floor")),
    )
    .await;
    assert_eq!((status, refusal["error"].as_str()), (503, Some("full")));

    // Back to the lobby from a game
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/lobby",
        first,
        Some(json!({"account": account})),
    )
    .await;
    assert_eq!(
        (status, place),
        (200, json!({"host": REALM_HOST, "port": BASE_PORT}))
    );

    // What the queue refuses
    let (status, _) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("chess")),
    )
    .await;
    assert_eq!(status, 400);
    let stranger = json!({"account": Uuid::new_v4(), "game": "floor"});
    let (status, _) = realm_call(&hub, "POST", "/v1/network/queue", lobby, Some(stranger)).await;
    assert_eq!(status, 404);
    let waiting = json!({"phase": "waiting", "players": 0});
    let (status, _) = realm_call(&hub, "PUT", "/v1/network/phase", lobby, Some(waiting)).await;
    assert_eq!(status, 403, "a lobby has no phase");
    let anonymous = hub
        .send(
            "POST",
            "/v1/network/queue",
            PEER,
            None,
            Some(queue("floor")),
        )
        .await;
    assert_eq!(anonymous.status(), 401);
    // a session is not a realm token
    let session = hub
        .send(
            "POST",
            "/v1/network/queue",
            PEER,
            Some(&alex),
            Some(queue("floor")),
        )
        .await;
    assert_eq!(session.status(), 401);

    // The servers read the catalogue, with the instances now
    let (status, games) = realm_call(&hub, "GET", "/v1/network/games", lobby, None).await;
    assert_eq!(status, 200);
    assert_eq!(
        games[0],
        json!({"id": "floor", "name": "Breaking Ground", "min_players": 2, "max_players": 12,
               "players": 15, "instances": 2})
    );
    assert_eq!(games[1]["id"], "course");
    assert_eq!(games[1]["instances"], 0);
}

#[tokio::test]
async fn an_empty_game_that_ends_stops_after_a_short_grace() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    let account = account_id(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 1).await;
    let queue = json!({"account": account, "game": "floor"});
    realm_call(&hub, "POST", "/v1/network/queue", lobby, Some(queue)).await;
    let game = game_starts(&hub, "floor")[0];
    answer(&hub, game, 2).await;
    let slot = slot_of(&hub, game).await;
    let timings = Timings::default();
    let stopped = |hub: &TestHub| {
        hub.agent
            .requests()
            .contains(&Request::Stop { realm: game })
    };

    // Its players gone back to the lobby: the time it is empty counts from the first probe
    hub.probe.answer(slot as u16, Some(0));
    let empty = OffsetDateTime::now_utc();
    monitor::check_running(&hub.state, &timings, empty)
        .await
        .unwrap();

    // Waiting or playing, an empty game waits for the idle timeout
    for phase in ["waiting", "playing"] {
        let body = json!({"phase": phase, "players": 0});
        realm_call(&hub, "PUT", "/v1/network/phase", game, Some(body)).await;
        let later = empty + time::Duration::minutes(1);
        monitor::check_running(&hub.state, &timings, later)
            .await
            .unwrap();
        assert!(!stopped(&hub), "{phase}");
    }

    // Ending, it stops once the grace is over, and frees its place
    let ending = json!({"phase": "ending", "players": 0});
    realm_call(&hub, "PUT", "/v1/network/phase", game, Some(ending)).await;
    let soon = empty + timings.ending_grace - time::Duration::seconds(1);
    monitor::check_running(&hub.state, &timings, soon)
        .await
        .unwrap();
    assert!(!stopped(&hub), "within the grace");
    monitor::check_running(&hub.state, &timings, empty + timings.ending_grace)
        .await
        .unwrap();
    assert!(stopped(&hub), "after the grace");
    let state: String = sqlx::query_scalar("SELECT state FROM realms WHERE id = $1")
        .bind(game)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_ne!(state, "running");
}

#[tokio::test]
async fn results_credit_coins_once_per_start_of_an_instance() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Bea").await;
    let (alex_id, bea_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Bea").await,
    );
    let (zero, status) = {
        let response = hub
            .send("GET", "/v1/network/profile", PEER, Some(&alex), None)
            .await;
        (response.status().as_u16(), body(response).await)
    };
    assert_eq!(
        (zero, status),
        (
            200,
            json!({"coins": 0, "played": 0, "wins": 0, "games": []})
        )
    );

    let (course, _) = network::start_instance(&hub.state, Some("course"))
        .await
        .unwrap();
    let round = json!({"results": [
        {"account": alex_id, "placement": 1, "won": true, "score": 3, "time_ms": 7000},
        {"account": bea_id, "placement": 2, "won": false, "score": 1, "time_ms": 9000},
        {"account": Uuid::new_v4(), "placement": 3, "won": false},
    ]});
    let (status, credited) = realm_call(
        &hub,
        "POST",
        "/v1/network/results",
        course,
        Some(round.clone()),
    )
    .await;
    assert_eq!(status, 200);
    // participation 2, finish 5, best time 10; an unknown account is dropped
    assert_eq!(
        credited,
        json!({"credited": [{"account": alex_id, "coins": 17}, {"account": bea_id, "coins": 7}]})
    );

    // A start reports once
    let (status, refusal) = realm_call(
        &hub,
        "POST",
        "/v1/network/results",
        course,
        Some(round.clone()),
    )
    .await;
    assert_eq!(
        (status, refusal["error"].as_str()),
        (409, Some("already_reported"))
    );

    let profile = hub
        .send("GET", "/v1/network/profile", PEER, Some(&alex), None)
        .await;
    assert_eq!(
        body(profile).await,
        json!({"coins": 17, "played": 1, "wins": 1, "games": [
            {"game": "course", "played": 1, "wins": 1, "best_score": 3, "best_time_ms": 7000}
        ]})
    );

    // A new start of the same instance reports its own round; the old token is gone
    let old_token = token_of(&hub, course);
    realms::stop(&hub.state, course, None).await.unwrap();
    let (again, _) = network::start_instance(&hub.state, Some("course"))
        .await
        .unwrap();
    assert_eq!(again, course);
    assert_ne!(token_of(&hub, course), old_token);
    let round = json!({"results": [
        {"account": alex_id, "placement": 2, "won": false, "score": 1, "time_ms": 8000},
        {"account": bea_id, "placement": 1, "won": true, "score": 4, "time_ms": 6000},
    ]});
    let (status, _) = realm_call(&hub, "POST", "/v1/network/results", course, Some(round)).await;
    assert_eq!(status, 200);
    // the floor's barème: participation 2, win 10
    let (floor, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    let round = json!({"results": [{"account": alex_id, "placement": 1, "won": true}]});
    let (_, credited) = realm_call(&hub, "POST", "/v1/network/results", floor, Some(round)).await;
    assert_eq!(credited["credited"][0]["coins"], 12);

    let lobby = network::start_instance(&hub.state, None).await.unwrap().0;
    let (status, alex_profile) = realm_call(
        &hub,
        "GET",
        &format!("/v1/network/profiles/{alex_id}"),
        lobby,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        alex_profile,
        json!({"coins": 17 + 7 + 12, "played": 3, "wins": 2, "games": [
            {"game": "course", "played": 2, "wins": 1, "best_score": 3, "best_time_ms": 7000},
            {"game": "floor", "played": 1, "wins": 1, "best_score": 0},
        ]})
    );

    // Only a game reports, and with results that hold
    let round = json!({"results": [{"account": alex_id, "placement": 1, "won": true}]});
    let (status, _) = realm_call(&hub, "POST", "/v1/network/results", lobby, Some(round)).await;
    assert_eq!(status, 403);
    let (arena, _) = network::start_instance(&hub.state, Some("arena"))
        .await
        .unwrap();
    for bad in [
        json!({"results": [
            {"account": alex_id, "placement": 1, "won": true},
            {"account": alex_id, "placement": 2, "won": false},
        ]}),
        json!({"results": [{"account": alex_id, "placement": 0, "won": true}]}),
    ] {
        let (status, _) = realm_call(&hub, "POST", "/v1/network/results", arena, Some(bad)).await;
        assert_eq!(status, 400);
    }
    // a refused report does not use the start's round up
    let round = json!({"results": [{"account": bea_id, "placement": 1, "won": true}]});
    let (status, _) = realm_call(&hub, "POST", "/v1/network/results", arena, Some(round)).await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn an_instance_that_plays_again_reports_each_round_and_takes_players_again() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Bea").await;
    let (alex_id, bea_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Bea").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 1).await;
    let (floor, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    answer(&hub, floor, 2).await;
    let results = |round: u32, winner: Uuid, loser: Uuid| {
        json!({"round": round, "results": [
            {"account": winner, "placement": 1, "won": true, "score": 40},
            {"account": loser, "placement": 2, "won": false, "score": 30},
        ]})
    };
    let call = |path: &'static str, method: &'static str, body: Value| {
        let hub = &hub;
        async move { realm_call(hub, method, path, floor, Some(body)).await }
    };

    // The first round, as an instance that never plays again reports it
    let first = json!({"results": [
        {"account": alex_id, "placement": 1, "won": true, "score": 40},
        {"account": bea_id, "placement": 2, "won": false, "score": 30},
    ]});
    assert_eq!(call("/v1/network/results", "POST", first).await.0, 200);
    let ending = json!({"phase": "ending", "players": 2});
    assert_eq!(call("/v1/network/phase", "PUT", ending).await.0, 204);
    // a round cannot be skipped
    let (status, refusal) = call("/v1/network/results", "POST", results(2, bea_id, alex_id)).await;
    assert_eq!(
        (status, refusal["error"].as_str()),
        (400, Some("invalid_request"))
    );

    // The players chose to play again: the instance waits, and the queue sends a player there
    let waiting = json!({"phase": "waiting", "players": 1});
    assert_eq!(call("/v1/network/phase", "PUT", waiting).await.0, 204);
    let port = BASE_PORT + 2 * slot_of(&hub, floor).await as u16;
    let queue = json!({"account": bea_id, "game": "floor"});
    let (status, place) = realm_call(&hub, "POST", "/v1/network/queue", lobby, Some(queue)).await;
    assert_eq!(
        (status, place),
        (200, json!({"host": REALM_HOST, "port": port}))
    );

    // The second round reports in turn, once
    let (status, credited) = call("/v1/network/results", "POST", results(1, bea_id, alex_id)).await;
    assert_eq!(status, 200);
    // the floor's barème: participation 2, win 10
    assert_eq!(
        credited,
        json!({"credited": [{"account": bea_id, "coins": 12}, {"account": alex_id, "coins": 2}]})
    );
    let (status, refusal) = call("/v1/network/results", "POST", results(1, bea_id, alex_id)).await;
    assert_eq!(
        (status, refusal["error"].as_str()),
        (409, Some("already_reported"))
    );
    let profile = hub
        .send("GET", "/v1/network/profile", PEER, Some(&alex), None)
        .await;
    assert_eq!(
        body(profile).await,
        json!({"coins": 12 + 2, "played": 2, "wins": 1, "games": [
            {"game": "floor", "played": 2, "wins": 1, "best_score": 40},
        ]})
    );
    let rounds: i64 = sqlx::query_scalar("SELECT count(*) FROM network_rounds WHERE realm_id = $1")
        .bind(floor)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(rounds, 2);
}

/// The connect token of a place the hub gave, read as bevy_renet reads it.
fn read_token(place: &Value) -> renetcode::ConnectToken {
    let text = place["connect_token"].as_str().expect("a connect token");
    let bytes = rustcraft_protocol::netcode::decode_token(text).unwrap();
    renetcode::ConnectToken::read(&mut &bytes[..]).unwrap()
}

#[tokio::test]
async fn the_servers_of_the_network_get_a_key_and_their_players_tokens_of_their_own() {
    use sha2::{Digest, Sha256};
    let hub = TestHub::start_with(|hosting| {
        hosting.ips = vec!["127.0.0.1".parse().unwrap()];
        hosting.network_max_running = 2;
    })
    .await;
    let alex = new_account(&hub, "Alex").await;
    let account = account_id(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 0).await;

    // The lobby's config holds the key of this start, and the address the tokens name
    let path = format!("/v1/realms/{lobby}/config");
    let config = body(
        hub.get_with(&path, &format!("Realm {}", token_of(&hub, lobby)))
            .await,
    )
    .await;
    let realm_token = rustcraft_protocol::netcode::decode_token(&token_of(&hub, lobby)).unwrap();
    let key = network::netcode::private_key(&Sha256::digest(&realm_token));
    assert_eq!(
        config["netcode"],
        json!({
            "private_key": rustcraft_protocol::identity::key_to_hex(&key),
            "addresses": [format!("127.0.0.1:{BASE_PORT}")],
        })
    );

    // A player is sent there with a token of its account for that address
    let (status, answer_body) = network_status(&hub, &alex).await;
    assert_eq!(status, 200);
    assert_eq!(answer_body["lobby"]["port"], BASE_PORT);
    let token = read_token(&answer_body["lobby"]);
    assert_eq!(
        token.client_id,
        rustcraft_protocol::identity::player_id(&account)
    );
    assert_eq!(token.protocol_id, rustcraft_protocol::PROTOCOL_ID);
    assert_eq!(
        token.server_addresses[0],
        Some(format!("127.0.0.1:{BASE_PORT}").parse().unwrap())
    );
    assert_eq!(token.server_addresses[1], None);
    assert_eq!(
        token.expire_timestamp - token.create_timestamp,
        rustcraft_protocol::netcode::TOKEN_EXPIRE_SECS
    );

    // So is a player the lobby queues for a game, to the game's address
    let (game, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    answer(&hub, game, 0).await;
    let game_port = BASE_PORT + 2 * slot_of(&hub, game).await as u16;
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(json!({"account": account, "game": "floor"})),
    )
    .await;
    assert_eq!(
        (status, place["port"].as_u64()),
        (200, Some(game_port.into()))
    );
    let token = read_token(&place);
    assert_eq!(
        token.client_id,
        rustcraft_protocol::identity::player_id(&account)
    );
    assert_eq!(
        token.server_addresses[0],
        Some(format!("127.0.0.1:{game_port}").parse().unwrap())
    );
    // and back to the lobby
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/lobby",
        game,
        Some(json!({"account": account})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        read_token(&place).server_addresses[0],
        Some(format!("127.0.0.1:{BASE_PORT}").parse().unwrap())
    );
}
