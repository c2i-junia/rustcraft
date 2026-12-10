mod common;

use axum::{body::Body, http::Response};
use common::{TestHub, BASE_PORT, REALM_HOST};
use http_body_util::BodyExt;
use rustcraft_agent_protocol::Request;
use rustcraft_hub::{
    admin,
    config::RoleArg,
    network::{self, progression},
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

/// A request for a place waits for the instance that starts, and sends the player there as soon
/// as it answers, without the monitor; one that does not answer in time is told it starts.
#[tokio::test]
async fn the_queue_waits_for_the_instance_it_starts_to_answer() {
    let hub = TestHub::start_with(|hosting| {
        hosting.network_max_running = 3;
        hosting.place_wait = std::time::Duration::from_millis(1500);
    })
    .await;
    let alex = new_account(&hub, "Alex").await;
    let account = account_id(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 1).await;
    let queue = json!({"account": account, "game": "floor"});

    // No one answers: told it starts once the wait is over
    let asked = std::time::Instant::now();
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue.clone()),
    )
    .await;
    assert_eq!((status, place), (202, json!({"state": "starting"})));
    assert!(asked.elapsed() >= std::time::Duration::from_millis(1300));
    let instance = game_starts(&hub, "floor")[0];

    // It answers while the next request waits: sent there at once
    let slot = slot_of(&hub, instance).await;
    let probe = hub.probe.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        probe.answer(slot as u16, Some(0));
    });
    let asked = std::time::Instant::now();
    let (status, place) = realm_call(&hub, "POST", "/v1/network/queue", lobby, Some(queue)).await;
    assert_eq!(
        (status, place),
        (
            200,
            json!({"host": REALM_HOST, "port": BASE_PORT + 2 * slot as u16})
        )
    );
    assert!(asked.elapsed() < std::time::Duration::from_millis(1000));
    let state: String = sqlx::query_scalar("SELECT state FROM realms WHERE id = $1")
        .bind(instance)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(state, "running");
    assert_eq!(game_starts(&hub, "floor").len(), 1);
}

/// The game asks `GET /v1/network` for the lobby when it joins the network: a lobby that starts
/// is waited for as an instance of a game is, and the player told where it is as soon as it
/// answers, where the game asked again every 2 s.
#[tokio::test]
async fn the_network_status_waits_for_the_lobby_it_starts_to_answer() {
    let hub = TestHub::start_with(|hosting| {
        hosting.place_wait = std::time::Duration::from_millis(1500);
    })
    .await;
    let alex = new_account(&hub, "Alex").await;

    // No one answers: told it starts once the wait is over
    let asked = std::time::Instant::now();
    let (status, network) = network_status(&hub, &alex).await;
    assert_eq!(status, 200);
    assert_eq!(network["lobby"], json!("starting"));
    assert!(asked.elapsed() >= std::time::Duration::from_millis(1300));
    let lobby = starts(&hub)[0].0;

    // It answers while the next request waits: told where it is at once
    let slot = slot_of(&hub, lobby).await;
    let probe = hub.probe.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        probe.answer(slot as u16, Some(0));
    });
    let asked = std::time::Instant::now();
    let (status, network) = network_status(&hub, &alex).await;
    assert_eq!(status, 200);
    assert_eq!(network["lobby"]["port"], json!(BASE_PORT + 2 * slot as u16));
    assert!(asked.elapsed() < std::time::Duration::from_millis(1000));
    assert_eq!(starts(&hub).len(), 1);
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
    // A round its server says takes fewer than the catalogue (an option of its waiting room)
    // is full at that: 5 there and 5 at most, the player goes to the other one
    let lowered = json!({"phase": "waiting", "players": 5, "max_players": 5});
    realm_call(&hub, "PUT", "/v1/network/phase", second, Some(lowered)).await;
    let told: Option<i32> = sqlx::query_scalar("SELECT max_players FROM realms WHERE id = $1")
        .bind(second)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(told, Some(5));
    let (_, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue("floor")),
    )
    .await;
    assert_eq!(place["port"], first_port);
    // a server that does not say (an older one) leaves the catalogue's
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
    // the bounds are the catalogue's (`network.example.toml`), the counts the queue's
    let floor = rustcraft_hub::network::catalogue::Catalogue::default()
        .game("floor")
        .cloned()
        .unwrap();
    assert_eq!(
        games[0],
        json!({"id": "floor", "name": floor.name, "min_players": floor.min_players,
               "max_players": floor.max_players, "players": 15, "instances": 2,
               "rounds_week": 0})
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

/// The shards of the challenges a round completed for the player of `credit`, which its coins
/// count.
fn challenge_shards(credit: &Value) -> u64 {
    credit["progress"]["challenges"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|challenge| challenge["done"] == json!(true))
        .map(|challenge| challenge["shards"].as_u64().unwrap())
        .sum()
}

/// The credits of a report with the coins of the round alone: the shards of the challenges it
/// completed taken out, and the progression left out. With those shards, all players together.
fn round_coins(credited: &Value) -> (Value, u64) {
    let mut shards = 0;
    let credits: Vec<Value> = credited["credited"]
        .as_array()
        .unwrap()
        .iter()
        .map(|credit| {
            let bonus = challenge_shards(credit);
            shards += bonus;
            json!({"account": credit["account"], "coins": credit["coins"].as_u64().unwrap() - bonus})
        })
        .collect();
    (json!({ "credited": credits }), shards)
}

/// The records of a profile: its coins less `shards` (of the challenges), its rounds and its
/// games.
fn records(profile: &Value, shards: u64) -> Value {
    json!({
        "coins": profile["coins"].as_u64().unwrap() - shards,
        "played": profile["played"],
        "wins": profile["wins"],
        "games": profile["games"],
    })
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
        (zero, records(&status, 0)),
        (
            200,
            json!({"coins": 0, "played": 0, "wins": 0, "games": []})
        )
    );
    assert_eq!(status["xp"], 0);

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
    let alex_shards = challenge_shards(&credited["credited"][0]);
    let (coins, _) = round_coins(&credited);
    assert_eq!(
        coins,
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
        records(&body(profile).await, alex_shards),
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
    let (status, credited) =
        realm_call(&hub, "POST", "/v1/network/results", course, Some(round)).await;
    assert_eq!(status, 200);
    let alex_shards = alex_shards + challenge_shards(&credited["credited"][0]);
    // the floor's barème: participation 2, win 10
    let (floor, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    let round = json!({"results": [{"account": alex_id, "placement": 1, "won": true}]});
    let (_, credited) = realm_call(&hub, "POST", "/v1/network/results", floor, Some(round)).await;
    let alex_shards = alex_shards + challenge_shards(&credited["credited"][0]);
    assert_eq!(round_coins(&credited).0["credited"][0]["coins"], 12);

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
        records(&alex_profile, alex_shards),
        json!({"coins": 17 + 7 + 12, "played": 3, "wins": 2, "games": [
            {"game": "course", "played": 2, "wins": 1, "best_score": 3, "best_time_ms": 7000},
            {"game": "floor", "played": 1, "wins": 1, "best_score": 0},
        ]})
    );
    // the catalogue counts the rounds of the week of each game, for the forge of the lobby
    let (_, games) = realm_call(&hub, "GET", "/v1/network/games", lobby, None).await;
    let week = |id: &str| {
        let game = games.as_array().unwrap().iter().find(|g| g["id"] == id);
        game.unwrap()["rounds_week"].clone()
    };
    assert_eq!(
        (week("course"), week("floor"), week("arena")),
        (json!(2), json!(1), json!(0))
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
    let (status, credited) = call("/v1/network/results", "POST", first).await;
    assert_eq!(status, 200);
    let mut alex_shards = challenge_shards(&credited["credited"][0]);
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
    alex_shards += challenge_shards(&credited["credited"][1]);
    assert_eq!(
        round_coins(&credited).0,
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
        records(&body(profile).await, alex_shards),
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
    assert_eq!(token.protocol_id, rustcraft_protocol::PROTOCOL_HASH);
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

/// A server of the network tells the hub who is connected to it: what each must learn, by
/// account.
async fn presence(hub: &TestHub, realm: Uuid, accounts: &[Uuid]) -> Value {
    let (status, answer) = realm_call(
        hub,
        "PUT",
        "/v1/network/parties",
        realm,
        Some(json!({ "accounts": accounts })),
    )
    .await;
    assert_eq!(status, 200, "{answer}");
    answer
}

/// What the hub answered of `account` in `answer`, a presence.
fn player_in(answer: &Value, account: Uuid) -> Value {
    answer["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|player| player["account"] == json!(account))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The keys of the notices of `player`, as a presence gives them.
fn notice_keys(player: &Value) -> Vec<String> {
    player["notices"]
        .as_array()
        .map(|notices| {
            notices
                .iter()
                .map(|notice| notice["chat"]["key"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Runs a `/party` of `account` from the server of `realm`: the keys of the lines answered, and
/// their parameters.
async fn party(hub: &TestHub, realm: Uuid, account: Uuid, command: Value) -> Vec<(String, Value)> {
    let (status, answer) = realm_call(
        hub,
        "POST",
        "/v1/network/parties/command",
        realm,
        Some(json!({ "account": account, "command": command })),
    )
    .await;
    assert_eq!(status, 200, "{answer}");
    answer["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            let args = line.get("args").cloned().unwrap_or(json!([]));
            (line["key"].as_str().unwrap().to_string(), args)
        })
        .collect()
}

fn line(key: &str, args: Value) -> (String, Value) {
    (key.to_string(), args)
}

/// The names of the members of the group of `player`, the leader first, with where each is.
fn members(player: &Value) -> Vec<(String, bool, String)> {
    player["party"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| {
            (
                member["name"].as_str().unwrap().to_string(),
                member["leader"].as_bool().unwrap(),
                member["place"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_group_forms_and_its_leader_takes_it_whole_into_one_instance() {
    let hub = TestHub::start_with(|hosting| hosting.network_max_running = 3).await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Blair").await;
    new_account(&hub, "Casey").await;
    let (alex_id, blair_id, casey_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Blair").await,
        account_id(&hub, "Casey").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 3).await;
    let everyone = [alex_id, blair_id, casey_id];
    // no one is in a group yet: nothing to tell
    assert_eq!(
        presence(&hub, lobby, &everyone).await,
        json!({"players": []})
    );

    // Alex invites Blair, who is told in the chat and over the hotbar
    assert_eq!(
        party(
            &hub,
            lobby,
            alex_id,
            json!({"action": "invite", "name": "blair"})
        )
        .await,
        [line("party.invite.sent", json!(["Blair"]))]
    );
    let told = presence(&hub, lobby, &everyone).await;
    let blair = player_in(&told, blair_id);
    assert_eq!(blair["invited_by"], json!(["Alex"]));
    assert_eq!(
        blair["notices"],
        json!([{"chat": {"key": "party.invite.received", "args": ["Alex"]},
                "action_bar": {"key": "party.invite.prompt", "args": ["Alex"]}}])
    );
    // told once
    assert_eq!(
        notice_keys(&player_in(
            &presence(&hub, lobby, &everyone).await,
            blair_id
        )),
        [] as [&str; 0]
    );

    // Blair accepts: Alex leads the group, Alex is told
    assert_eq!(
        party(&hub, lobby, blair_id, json!({"action": "accept"})).await,
        [line("party.accept", json!(["Alex"]))]
    );
    let told = presence(&hub, lobby, &everyone).await;
    let alex_now = player_in(&told, alex_id);
    assert_eq!(
        members(&alex_now),
        [
            ("Alex".to_string(), true, "lobby".to_string()),
            ("Blair".to_string(), false, "lobby".to_string())
        ]
    );
    assert_eq!(notice_keys(&alex_now), ["party.joined"]);
    assert_eq!(player_in(&told, blair_id)["invited_by"], Value::Null);
    assert_eq!(player_in(&told, casey_id), Value::Null);
    assert_eq!(
        party(&hub, lobby, alex_id, json!({"action": "list"})).await,
        [
            line("party.list", json!(["2"])),
            line("party.list.leader", json!(["Alex", "party.place.lobby"])),
            line("party.list.member", json!(["Blair", "party.place.lobby"])),
        ]
    );

    // Blair cannot take the group into a game: only the leader does
    let queue = |account: Uuid, game: &str| json!({"account": account, "game": game});
    let (status, refusal) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue(blair_id, "replica")),
    )
    .await;
    assert_eq!(
        (status, refusal["error"].as_str()),
        (409, Some("not_leader"))
    );
    assert!(refusal["message"].as_str().unwrap().contains("Alex"));

    // Alex queues: an instance starts, then takes Alex, and keeps a place for Blair
    let (status, _) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue(alex_id, "replica")),
    )
    .await;
    assert_eq!(status, 202);
    let replica = game_starts(&hub, "replica")[0];
    answer(&hub, replica, 0).await;
    let port = BASE_PORT + 2 * slot_of(&hub, replica).await as u16;
    let (status, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue(alex_id, "replica")),
    )
    .await;
    assert_eq!(
        (status, place),
        (200, json!({"host": REALM_HOST, "port": port}))
    );

    // Blair's server sends Blair to the same instance, once
    let told = presence(&hub, lobby, &[blair_id, casey_id]).await;
    let blair = player_in(&told, blair_id);
    assert_eq!(blair["transfer"], json!({"host": REALM_HOST, "port": port}));
    assert_eq!(
        blair["notices"][0]["chat"],
        json!({"key": "party.follow", "args": ["Alex", "replica.name"]})
    );
    let told = presence(&hub, lobby, &[blair_id, casey_id]).await;
    assert_eq!(player_in(&told, blair_id)["transfer"], Value::Null);
    // Alex is counted at once, and Blair's place is kept until Blair arrives
    let moving: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_party_moves WHERE realm_id = $1")
            .bind(replica)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(moving, 1);
    let told = presence(&hub, replica, &[alex_id, blair_id]).await;
    assert_eq!(
        members(&player_in(&told, alex_id)),
        [
            ("Alex".to_string(), true, "game".to_string()),
            ("Blair".to_string(), false, "game".to_string())
        ]
    );
    let moving: i64 = sqlx::query_scalar("SELECT count(*) FROM network_party_moves")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(moving, 0, "arrived");
}

#[tokio::test]
async fn a_group_is_never_split_and_members_in_a_round_stay() {
    let hub = TestHub::start_with(|hosting| hosting.network_max_running = 4).await;
    let alex = new_account(&hub, "Alex").await;
    for name in ["Blair", "Casey", "Dana"] {
        new_account(&hub, name).await;
    }
    let mut ids = Vec::new();
    for name in ["Alex", "Blair", "Casey", "Dana"] {
        ids.push(account_id(&hub, name).await);
    }
    let [alex_id, blair_id, casey_id, dana_id] = ids[..] else {
        unreachable!()
    };
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 4).await;
    presence(&hub, lobby, &ids).await;
    for (name, id) in [("Blair", blair_id), ("Casey", casey_id), ("Dana", dana_id)] {
        party(
            &hub,
            lobby,
            alex_id,
            json!({"action": "invite", "name": name}),
        )
        .await;
        party(&hub, lobby, id, json!({"action": "accept", "name": "Alex"})).await;
    }

    // An instance of the Wall waits with 6 of its 8 players: no room for the group of 3 that
    // follows (Dana plays a round elsewhere), so another starts
    let (wall, _) = network::start_instance(&hub.state, Some("wall"))
        .await
        .unwrap();
    answer(&hub, wall, 6).await;
    let waiting = json!({"phase": "waiting", "players": 6});
    realm_call(&hub, "PUT", "/v1/network/phase", wall, Some(waiting)).await;
    let (other, _) = network::start_instance(&hub.state, Some("wall"))
        .await
        .unwrap();
    answer(&hub, other, 1).await;
    let playing = json!({"phase": "playing", "players": 1});
    realm_call(&hub, "PUT", "/v1/network/phase", other, Some(playing)).await;
    presence(&hub, lobby, &[alex_id, blair_id, casey_id]).await;
    presence(&hub, other, &[dana_id]).await;
    let queue = json!({"account": alex_id, "game": "wall"});
    let (status, _) = realm_call(
        &hub,
        "POST",
        "/v1/network/queue",
        lobby,
        Some(queue.clone()),
    )
    .await;
    assert_eq!(status, 202, "a new instance starts");
    let third = *game_starts(&hub, "wall").last().unwrap();
    assert!(third != wall && third != other);
    assert_eq!(
        sqlx::query_scalar::<_, i32>("SELECT players FROM realms WHERE id = $1")
            .bind(wall)
            .fetch_one(&hub.state.db)
            .await
            .unwrap(),
        6,
        "no one went to the instance too small"
    );
    answer(&hub, third, 0).await;
    let (status, place) = realm_call(&hub, "POST", "/v1/network/queue", lobby, Some(queue)).await;
    let port = BASE_PORT + 2 * slot_of(&hub, third).await as u16;
    assert_eq!((status, place["port"].clone()), (200, json!(port)));

    // Blair and Casey follow; Dana, in a round, stays and is told; Alex is told
    let told = presence(&hub, lobby, &[blair_id, casey_id]).await;
    for id in [blair_id, casey_id] {
        assert_eq!(player_in(&told, id)["transfer"]["port"], json!(port));
    }
    let told = presence(&hub, other, &[dana_id]).await;
    let dana = player_in(&told, dana_id);
    assert_eq!(dana["transfer"], Value::Null);
    assert_eq!(notice_keys(&dana), ["party.follow.busy"]);
    let told = presence(&hub, third, &[alex_id]).await;
    let alex_now = player_in(&told, alex_id);
    assert_eq!(notice_keys(&alex_now), ["party.follow.left_busy"]);
    assert_eq!(alex_now["notices"][0]["chat"]["args"], json!(["Dana"]));
}

#[tokio::test]
async fn the_oldest_member_leads_when_the_leader_leaves_and_a_group_of_one_ends() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    for name in ["Blair", "Casey"] {
        new_account(&hub, name).await;
    }
    let (alex_id, blair_id, casey_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Blair").await,
        account_id(&hub, "Casey").await,
    );
    let everyone = [alex_id, blair_id, casey_id];
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 3).await;
    presence(&hub, lobby, &everyone).await;

    // What a player cannot do
    assert_eq!(
        party(
            &hub,
            lobby,
            alex_id,
            json!({"action": "invite", "name": "Alex"})
        )
        .await,
        [line("party.invite.self", json!([]))]
    );
    assert_eq!(
        party(
            &hub,
            lobby,
            alex_id,
            json!({"action": "invite", "name": "Nobody"})
        )
        .await,
        [line("party.no_player", json!(["Nobody"]))]
    );
    assert_eq!(
        party(&hub, lobby, alex_id, json!({"action": "leave"})).await,
        [line("party.none", json!([]))]
    );
    assert_eq!(
        party(&hub, lobby, blair_id, json!({"action": "accept"})).await,
        [line("party.accept.none", json!([]))]
    );

    for (name, id) in [("Blair", blair_id), ("Casey", casey_id)] {
        party(
            &hub,
            lobby,
            alex_id,
            json!({"action": "invite", "name": name}),
        )
        .await;
        party(&hub, lobby, id, json!({"action": "accept"})).await;
    }
    assert_eq!(
        party(
            &hub,
            lobby,
            blair_id,
            json!({"action": "invite", "name": "Alex"})
        )
        .await,
        [line("party.invite.not_leader", json!([]))]
    );
    assert_eq!(
        party(
            &hub,
            lobby,
            blair_id,
            json!({"action": "kick", "name": "Casey"})
        )
        .await,
        [line("party.kick.not_leader", json!([]))]
    );
    presence(&hub, lobby, &everyone).await;

    // The leader leaves: Blair, the oldest member, leads, and the others are told
    assert_eq!(
        party(&hub, lobby, alex_id, json!({"action": "leave"})).await,
        [line("party.leave", json!([]))]
    );
    let told = presence(&hub, lobby, &everyone).await;
    assert_eq!(player_in(&told, alex_id)["party"], Value::Null);
    let casey = player_in(&told, casey_id);
    assert_eq!(notice_keys(&casey), ["party.left", "party.leader"]);
    assert_eq!(casey["notices"][1]["chat"]["args"], json!(["Blair"]));
    assert_eq!(
        members(&casey),
        [
            ("Blair".to_string(), true, "lobby".to_string()),
            ("Casey".to_string(), false, "lobby".to_string())
        ]
    );

    // Blair sends Casey out: a group of one is no group
    assert_eq!(
        party(
            &hub,
            lobby,
            blair_id,
            json!({"action": "kick", "name": "casey"})
        )
        .await,
        [line("party.kick", json!(["Casey"]))]
    );
    let told = presence(&hub, lobby, &everyone).await;
    assert_eq!(notice_keys(&player_in(&told, casey_id)), ["party.kick.you"]);
    let blair = player_in(&told, blair_id);
    assert_eq!(blair["party"], Value::Null);
    assert_eq!(notice_keys(&blair), ["party.kick.other", "party.disbanded"]);
    let parties: i64 = sqlx::query_scalar("SELECT count(*) FROM network_parties")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(parties, 0);
}

#[tokio::test]
async fn invites_expire_and_members_away_for_minutes_leave() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    for name in ["Blair", "Casey"] {
        new_account(&hub, name).await;
    }
    let (alex_id, blair_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Blair").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 3).await;
    // Casey is not on the network: no invite
    presence(&hub, lobby, &[alex_id, blair_id]).await;
    assert_eq!(
        party(
            &hub,
            lobby,
            alex_id,
            json!({"action": "invite", "name": "Casey"})
        )
        .await,
        [line("party.invite.offline", json!(["Casey"]))]
    );

    // An invite not answered in time expires, and its inviter is told
    party(
        &hub,
        lobby,
        alex_id,
        json!({"action": "invite", "name": "Blair"}),
    )
    .await;
    sqlx::query("UPDATE network_party_invites SET expires_at = now() - interval '1 second'")
        .execute(&hub.state.db)
        .await
        .unwrap();
    let told = presence(&hub, lobby, &[alex_id, blair_id]).await;
    assert_eq!(
        notice_keys(&player_in(&told, alex_id)),
        ["party.invite.expired"]
    );
    assert_eq!(
        party(&hub, lobby, blair_id, json!({"action": "accept"})).await,
        [line("party.accept.none", json!([]))]
    );

    // A group whose member left the network: offline for a while, then out of the group
    party(
        &hub,
        lobby,
        alex_id,
        json!({"action": "invite", "name": "Blair"}),
    )
    .await;
    party(&hub, lobby, blair_id, json!({"action": "accept"})).await;
    let told = presence(&hub, lobby, &[alex_id]).await;
    assert_eq!(
        members(&player_in(&told, alex_id))[1],
        ("Blair".to_string(), false, "offline".to_string())
    );
    sqlx::query(
        "UPDATE network_presence SET seen_at = now() - interval '6 minutes' WHERE account_id = $1",
    )
    .bind(blair_id)
    .execute(&hub.state.db)
    .await
    .unwrap();
    sqlx::query("UPDATE network_party_members SET joined_at = now() - interval '6 minutes'")
        .execute(&hub.state.db)
        .await
        .unwrap();
    let told = presence(&hub, lobby, &[alex_id]).await;
    let alex_now = player_in(&told, alex_id);
    assert_eq!(alex_now["party"], Value::Null);
    assert_eq!(notice_keys(&alex_now), ["party.gone", "party.disbanded"]);
}

#[tokio::test]
async fn a_member_back_from_a_game_joins_the_lobby_of_its_group() {
    let hub = TestHub::start_with(|hosting| hosting.network_max_running = 3).await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Blair").await;
    let (alex_id, blair_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Blair").await,
    );
    network_status(&hub, &alex).await;
    let first = starts(&hub)[0].0;
    let (second, _) = network::start_instance(&hub.state, None).await.unwrap();
    // the first lobby has fewer players, but Blair is in the second
    answer(&hub, first, 1).await;
    answer(&hub, second, 5).await;
    presence(&hub, second, &[alex_id, blair_id]).await;
    party(
        &hub,
        second,
        alex_id,
        json!({"action": "invite", "name": "Blair"}),
    )
    .await;
    party(&hub, second, blair_id, json!({"action": "accept"})).await;
    let second_port = BASE_PORT + 2 * slot_of(&hub, second).await as u16;
    let (_, place) = realm_call(
        &hub,
        "POST",
        "/v1/network/lobby",
        second,
        Some(json!({"account": alex_id})),
    )
    .await;
    assert_eq!(place["port"], json!(second_port));
}

/// Moves the clock of every Game Night `secs` seconds on: its stage began that much earlier.
async fn age_nights(hub: &TestHub, secs: f64) {
    sqlx::query("UPDATE network_nights SET stage_at = stage_at - $1 * interval '1 second'")
        .bind(secs)
        .execute(&hub.state.db)
        .await
        .unwrap();
}

/// The instance the Game Night of the tests plays in now.
async fn night_realm(hub: &TestHub) -> Option<Uuid> {
    sqlx::query_scalar("SELECT realm_id FROM network_nights")
        .fetch_one(&hub.state.db)
        .await
        .unwrap()
}

/// Tells the hub that `accounts` are in `lobby` until it sends them both to the instance of
/// the night's game, starting it as the agent would: the instance.
async fn reach_the_game(hub: &TestHub, lobby: Uuid, accounts: &[Uuid]) -> Uuid {
    for _ in 0..4 {
        let told = presence(hub, lobby, accounts).await;
        let transfers: Vec<Value> = accounts
            .iter()
            .map(|account| player_in(&told, *account)["transfer"].clone())
            .collect();
        if transfers.iter().all(|transfer| !transfer.is_null()) {
            let realm = night_realm(hub).await.expect("the night plays somewhere");
            let port = BASE_PORT + 2 * slot_of(hub, realm).await as u16;
            assert!(transfers
                .iter()
                .all(|transfer| transfer["port"] == json!(port)));
            return realm;
        }
        assert!(
            transfers.iter().all(Value::is_null),
            "the group goes together"
        );
        let starting: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM realms WHERE kind = 'game' AND state = 'starting'")
                .fetch_all(&hub.state.db)
                .await
                .unwrap();
        for realm in starting {
            answer(hub, realm, 0).await;
        }
    }
    panic!("the group never reached its game");
}

#[tokio::test]
async fn a_game_night_of_two_plays_five_games_and_a_finale_and_crowns_its_winner() {
    // the instances of the night are never stopped here: room for the lobby, each of the five
    // games of the night in an instance of its own (five games for two in the catalogue), and
    // the finale's
    let hub = TestHub::start_with(|hosting| {
        hosting.slots = 8;
        hosting.network_max_running = 8;
    })
    .await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Blair").await;
    let (alex_id, blair_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Blair").await,
    );
    let both = [alex_id, blair_id];
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 2).await;
    presence(&hub, lobby, &both).await;

    // without a group there is no night; Blair, a member, cannot start one
    let night = json!({"action": "night"});
    assert_eq!(
        party(&hub, lobby, alex_id, night.clone()).await,
        [line("game_night.no_group", json!([]))]
    );
    party(
        &hub,
        lobby,
        alex_id,
        json!({"action": "invite", "name": "Blair"}),
    )
    .await;
    party(&hub, lobby, blair_id, json!({"action": "accept"})).await;
    presence(&hub, lobby, &both).await;
    assert_eq!(
        party(&hub, lobby, blair_id, night.clone()).await,
        [line("game_night.not_leader", json!(["Alex"]))]
    );

    // Alex starts it: both are told, and its first game is one for two
    assert_eq!(party(&hub, lobby, alex_id, night.clone()).await, []);
    assert_eq!(
        party(&hub, lobby, alex_id, night).await,
        [line("game_night.already", json!([]))]
    );
    let told = presence(&hub, lobby, &both).await;
    let blair = player_in(&told, blair_id);
    assert_eq!(
        notice_keys(&blair),
        ["game_night.started", "game_night.game"]
    );
    assert_eq!(blair["night"]["stage"], json!("moving"));
    assert_eq!(blair["night"]["game"], json!(1));
    assert_eq!(blair["night"]["multiplier"], json!(100));
    let first = blair["night"]["current"].as_str().unwrap().to_string();
    assert!(
        [
            "floor",
            "course",
            "replica",
            "wall",
            "pass",
            "descent",
            "bedwars",
            "skyway",
            "skyblock",
            "orb",
            "weightless",
        ]
        .contains(&first.as_str()),
        "{first}"
    );
    assert_eq!(
        blair["night"]["standings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|score| (score["name"].clone(), score["color"].clone()))
            .collect::<Vec<_>>(),
        [
            (json!("Alex"), json!(0xFF6A1A)),
            (json!("Blair"), json!(0x5FE1FF))
        ],
        "Braise and Givre"
    );

    let mut rounds: std::collections::HashMap<Uuid, u32> = std::collections::HashMap::new();
    let mut points = (0, 0);
    for number in 1..=5u32 {
        // the group goes whole to the game, with no one asking
        let realm = reach_the_game(&hub, lobby, &both).await;
        let told = presence(&hub, realm, &both).await;
        let night = &player_in(&told, alex_id)["night"];
        assert_eq!(night["stage"], json!("playing"));
        assert_eq!(night["game"], json!(number));
        // Blair wins every game but the first, among a stranger's result
        let (winner, loser) = if number == 1 {
            (alex_id, blair_id)
        } else {
            (blair_id, alex_id)
        };
        let round = rounds.entry(realm).or_default();
        let results = json!({"round": *round, "results": [
            {"account": winner, "placement": 1, "won": true},
            {"account": loser, "placement": 3, "won": false},
        ]});
        *round += 1;
        let (status, _) =
            realm_call(&hub, "POST", "/v1/network/results", realm, Some(results)).await;
        assert_eq!(status, 200);
        let multiplier = [100, 100, 150, 150, 200][number as usize - 1];
        if number == 1 {
            points = (points.0 + 100, points.1 + 50);
        } else {
            points = (points.0 + 50 * multiplier / 100, points.1 + multiplier);
        }

        // the game's results show, then the standings
        let told = presence(&hub, realm, &both).await;
        let night = player_in(&told, alex_id)["night"].clone();
        assert_eq!(night["stage"], json!("results"));
        assert_eq!(
            night["standings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|score| (
                    score["name"].as_str().unwrap().to_string(),
                    score["points"].as_u64().unwrap()
                ))
                .collect::<std::collections::HashMap<_, _>>(),
            std::collections::HashMap::from([
                ("Alex".to_string(), points.0),
                ("Blair".to_string(), points.1)
            ])
        );
        age_nights(&hub, 8.0).await;
        let told = presence(&hub, lobby, &both).await;
        let night = player_in(&told, blair_id)["night"].clone();
        if number == 5 {
            // the finale, between the first two, in The Cage
            assert_eq!(night["stage"], json!("finale"));
            assert_eq!(night["finale"], json!("arena"));
            assert_eq!(night["finalists"], json!(["Blair", "Alex"]));
            age_nights(&hub, 15.0).await;
            let told = presence(&hub, lobby, &both).await;
            assert!(
                notice_keys(&player_in(&told, alex_id)).contains(&"game_night.finale".to_string())
            );
            break;
        }
        assert_eq!(night["stage"], json!("vote"));
        assert_eq!(
            night["multiplier"],
            json!([100, 150, 150, 200][number as usize - 1])
        );
        let options = night["options"].as_array().unwrap();
        assert_eq!(options.len(), 3);
        // a vote out of the options is refused; both vote for the third
        assert_eq!(
            party(
                &hub,
                lobby,
                alex_id,
                json!({"action": "night_vote", "choice": 4})
            )
            .await,
            [line("game_night.vote.bad", json!(["3"]))]
        );
        let third = options[2]["game"].as_str().unwrap().to_string();
        for account in both {
            assert_eq!(
                party(
                    &hub,
                    lobby,
                    account,
                    json!({"action": "night_vote", "choice": 3})
                )
                .await,
                [line("game_night.voted", json!([format!("{third}.name")]))]
            );
        }
        let told = presence(&hub, lobby, &both).await;
        let night = &player_in(&told, alex_id)["night"];
        assert_eq!(night["vote"], json!(3));
        assert_eq!(night["options"][2]["votes"], json!(2));
        // everyone voted: a few seconds more, or /start from everyone ends it at once
        assert!(night["seconds"].as_u64().unwrap() <= 5, "{night}");
        for account in both {
            assert_eq!(
                party(&hub, lobby, account, json!({"action": "night_ready"})).await,
                []
            );
        }
        let told = presence(&hub, lobby, &both).await;
        let night = &player_in(&told, alex_id)["night"];
        assert_eq!(night["stage"], json!("moving"));
        assert_eq!(night["current"], json!(third));
    }

    // the finale: Alex, behind, wins it, and the night
    let realm = reach_the_game(&hub, lobby, &both).await;
    let round = rounds.entry(realm).or_default();
    let results = json!({"round": *round, "results": [
        {"account": alex_id, "placement": 1, "won": true},
        {"account": blair_id, "placement": 2, "won": false},
    ]});
    let (status, _) = realm_call(&hub, "POST", "/v1/network/results", realm, Some(results)).await;
    assert_eq!(status, 200);
    let told = presence(&hub, realm, &both).await;
    let blair = player_in(&told, blair_id);
    assert_eq!(blair["night"]["stage"], json!("podium"));
    assert_eq!(blair["night"]["winner"], json!("Alex"));
    assert!(notice_keys(&blair).contains(&"game_night.winner".to_string()));
    // Alex wears the crown, in the group and for its server
    assert_eq!(player_in(&told, alex_id)["crown"], json!(true));
    assert_eq!(blair["crown"], Value::Null);
    let crowned: Vec<bool> = blair["party"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["crown"] == json!(true))
        .collect();
    assert_eq!(crowned, [true, false]);
    let expires: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM expires_at - now())::float8 FROM network_crowns WHERE account_id = $1",
    )
    .bind(alex_id)
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert!((6.9 * 86400.0..=7.0 * 86400.0).contains(&expires));
    // the shards of each game were credited as usual
    let profile = hub
        .send("GET", "/v1/network/profile", PEER, Some(&alex), None)
        .await;
    assert_eq!(body(profile).await["played"], json!(6));

    // the podium shows, then the night is over: the crown stays
    age_nights(&hub, 30.0).await;
    let told = presence(&hub, lobby, &both).await;
    assert_eq!(player_in(&told, alex_id)["night"], Value::Null);
    assert_eq!(player_in(&told, alex_id)["crown"], json!(true));
    let nights: i64 = sqlx::query_scalar("SELECT count(*) FROM network_nights")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(nights, 0);
}

#[tokio::test]
async fn the_leader_stops_a_game_night_which_starts_only_from_a_lobby() {
    let hub = TestHub::start_with(|hosting| hosting.network_max_running = 3).await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Blair").await;
    let (alex_id, blair_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Blair").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 2).await;
    let (floor, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    answer(&hub, floor, 0).await;
    presence(&hub, lobby, &[alex_id, blair_id]).await;
    party(
        &hub,
        lobby,
        alex_id,
        json!({"action": "invite", "name": "Blair"}),
    )
    .await;
    party(&hub, lobby, blair_id, json!({"action": "accept"})).await;
    // Blair is not on the network: one is no night
    presence(&hub, lobby, &[alex_id]).await;
    sqlx::query("DELETE FROM network_presence WHERE account_id = $1")
        .bind(blair_id)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let night = json!({"action": "night"});
    assert_eq!(
        party(&hub, lobby, alex_id, night.clone()).await,
        [line("game_night.alone", json!([]))]
    );
    presence(&hub, lobby, &[alex_id, blair_id]).await;
    assert_eq!(
        party(&hub, floor, alex_id, night.clone()).await,
        [line("game_night.not_lobby", json!([]))]
    );
    assert_eq!(party(&hub, lobby, alex_id, night).await, []);
    // a vote out of the vote, /start out of the standings
    assert_eq!(
        party(
            &hub,
            lobby,
            blair_id,
            json!({"action": "night_vote", "choice": 1})
        )
        .await,
        [line("game_night.no_vote", json!([]))]
    );
    assert_eq!(
        party(&hub, lobby, blair_id, json!({"action": "night_ready"})).await,
        [line("game_night.not_now", json!([]))]
    );
    assert_eq!(
        party(&hub, lobby, blair_id, json!({"action": "night_stop"})).await,
        [line("game_night.not_leader", json!(["Alex"]))]
    );
    assert_eq!(
        party(&hub, lobby, alex_id, json!({"action": "night_stop"})).await,
        []
    );
    let told = presence(&hub, lobby, &[alex_id, blair_id]).await;
    let blair = player_in(&told, blair_id);
    assert_eq!(blair["night"], Value::Null);
    assert!(notice_keys(&blair).contains(&"game_night.stopped".to_string()));
    assert_eq!(
        party(&hub, lobby, alex_id, json!({"action": "night_stop"})).await,
        [line("game_night.none", json!([]))]
    );
}

#[tokio::test]
async fn a_game_instance_keeps_the_best_ghost_of_each_player_and_the_record() {
    let hub = TestHub::start().await;
    new_account(&hub, "Alex").await;
    new_account(&hub, "Bea").await;
    let (alex, bea) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Bea").await,
    );
    let (course, _) = network::start_instance(&hub.state, Some("course"))
        .await
        .unwrap();
    let ghost = |byte: u8, len: usize| rustcraft_protocol::api::ghost_data(&vec![byte; len]);
    let save = |account: Uuid, time_ms: u64, data: String| {
        let hub = &hub;
        async move {
            realm_call(
                hub,
                "PUT",
                &format!("/v1/network/ghosts/main/{account}"),
                course,
                Some(json!({"time_ms": time_ms, "data": data})),
            )
            .await
        }
    };
    let load = |whose: String| {
        let hub = &hub;
        async move {
            realm_call(
                hub,
                "GET",
                &format!("/v1/network/ghosts/main/{whose}"),
                course,
                None,
            )
            .await
        }
    };

    // None yet
    assert_eq!(load("record".into()).await.0, 404);
    assert_eq!(load(alex.to_string()).await.0, 404);

    // A first run is the best and the record; a slower one is kept out; a faster one replaces
    assert_eq!(
        save(alex, 9000, ghost(1, 10)).await,
        (200, json!({"best": true, "record": true}))
    );
    assert_eq!(
        save(alex, 9500, ghost(2, 10)).await,
        (200, json!({"best": false, "record": false}))
    );
    assert_eq!(
        save(bea, 9200, ghost(3, 10)).await,
        (200, json!({"best": true, "record": false}))
    );
    // a ghost as large as the hub keeps passes the body limit of the routes
    let largest = ghost(4, rustcraft_protocol::api::MAX_GHOST_BYTES);
    assert_eq!(
        save(bea, 8000, largest.clone()).await,
        (200, json!({"best": true, "record": true}))
    );
    assert_eq!(
        load(alex.to_string()).await,
        (
            200,
            json!({"account": alex, "name": "Alex", "time_ms": 9000, "data": ghost(1, 10)})
        )
    );
    let (status, record) = load("record".into()).await;
    assert_eq!(status, 200);
    assert_eq!(
        (&record["account"], &record["name"], &record["time_ms"]),
        (&json!(bea), &json!("Bea"), &json!(8000))
    );
    assert_eq!(record["data"], json!(largest));

    // Refused: too large a ghost, a bad course, an unknown account, a lobby
    let too_large = ghost(5, rustcraft_protocol::api::MAX_GHOST_BYTES + 1);
    assert_eq!(save(alex, 100, too_large).await.0, 400);
    let (status, _) = realm_call(
        &hub,
        "PUT",
        &format!("/v1/network/ghosts/Bad%20Course/{alex}"),
        course,
        Some(json!({"time_ms": 100, "data": ghost(1, 1)})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(save(Uuid::new_v4(), 100, ghost(1, 1)).await.0, 404);
    let (lobby, _) = network::start_instance(&hub.state, None).await.unwrap();
    let (status, _) = realm_call(&hub, "GET", "/v1/network/ghosts/main/record", lobby, None).await;
    assert_eq!(status, 403);

    // Another game's instance has courses of its own
    let (other, _) = network::start_instance(&hub.state, Some("floor"))
        .await
        .unwrap();
    let (status, _) = realm_call(&hub, "GET", "/v1/network/ghosts/main/record", other, None).await;
    assert_eq!(status, 404);
}

/// The challenges of `account` that a round of `game` moves on, as `progression` draws and counts
/// them: by id, its progress and whether it is done.
fn moved_on(
    account: Uuid,
    day: time::Date,
    round: &progression::Round,
    games: &[String],
) -> Vec<(String, u32, bool)> {
    progression::daily(account, day.to_julian_day(), games)
        .iter()
        .map(|drawn| {
            let progress = progression::daily_progress(drawn, std::slice::from_ref(round));
            (
                drawn.def.id.to_string(),
                progress,
                progress >= drawn.def.goal,
            )
        })
        .filter(|(_, progress, _)| *progress > 0)
        .collect()
}

fn challenges_of(progress: &Value) -> Vec<(String, u32, bool)> {
    progress["challenges"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|challenge| {
            (
                challenge["id"].as_str().unwrap().to_string(),
                challenge["progress"].as_u64().unwrap() as u32,
                challenge["done"].as_bool().unwrap(),
            )
        })
        .collect()
}

fn ids_of(list: &Value) -> Vec<String> {
    list.as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_round_reported_gives_xp_trophies_and_moves_the_challenges_on() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Bea").await;
    let (alex_id, bea_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Bea").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 2).await;
    // Alex and Bea play as a group, which gives them a challenge of the week
    presence(&hub, lobby, &[alex_id, bea_id]).await;
    party(
        &hub,
        lobby,
        alex_id,
        json!({"action": "invite", "name": "bea"}),
    )
    .await;
    let joined = party(&hub, lobby, bea_id, json!({"action": "accept"})).await;
    assert_eq!(joined[0].0, "party.accept", "{joined:?}");

    // Alex wins a Replica with a perfect copy
    let (replica, _) = network::start_instance(&hub.state, Some("replica"))
        .await
        .unwrap();
    let round = json!({"results": [
        {"account": alex_id, "placement": 1, "won": true, "score": 120, "stats": {"perfect": 1}},
        {"account": bea_id, "placement": 2, "won": false, "score": 80},
    ]});
    let (status, credited) =
        realm_call(&hub, "POST", "/v1/network/results", replica, Some(round)).await;
    assert_eq!(status, 200, "{credited}");

    // the challenges the hub drew for them today, and this week for the two
    let games = network::catalogue_ids(&hub.state);
    let mut conn = hub.state.db.acquire().await.unwrap();
    let (day, week) = progression::periods(&mut conn).await.unwrap();
    let played = |won: bool, perfect: i64| progression::Round {
        game: "replica".to_string(),
        won,
        stats: [("perfect".to_string(), perfect)].into(),
        ..Default::default()
    };
    let duo = progression::weekly(alex_id, bea_id, week.to_julian_day(), &games).unwrap();
    let together = progression::Shared {
        game: "replica".to_string(),
        won: [true, false],
        ..Default::default()
    };
    let duo_progress = progression::duo_progress(&duo, std::slice::from_ref(&together));
    let with_duo = |mut moved: Vec<(String, u32, bool)>| {
        if duo_progress > 0 {
            moved.push((duo.def.id.to_string(), duo_progress, false));
        }
        moved
    };
    let alex_moved = with_duo(moved_on(alex_id, day, &played(true, 1), &games));
    let bea_moved = with_duo(moved_on(bea_id, day, &played(false, 0), &games));
    let done = |moved: &[(String, u32, bool)]| moved.iter().filter(|m| m.2).count() as u32;

    let [alex_credit, bea_credit] = &credited["credited"].as_array().unwrap()[..] else {
        panic!("{credited}");
    };
    // Alex: taking part, first of two, a win, and the challenges it completed
    let progress = &alex_credit["progress"];
    let alex_xp = 20 + 20 + 30 + progression::DAILY_XP * done(&alex_moved);
    assert_eq!(progress["xp_before"], 0, "{progress}");
    assert_eq!(progress["xp_after"], alex_xp, "{progress}");
    assert_eq!(
        ids_of(&progress["trophies"]),
        ["replica_win", "replica_perfect", "first_round"]
    );
    assert_eq!(challenges_of(progress), alex_moved);
    // the shards of the challenges come with those of the round
    let round_coins: i32 =
        sqlx::query_scalar("SELECT coins FROM network_results WHERE account_id = $1")
            .bind(alex_id)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(
        alex_credit["coins"],
        round_coins as u32 + progression::DAILY_SHARDS * done(&alex_moved)
    );
    // Bea: taking part, and its first round
    let progress = &bea_credit["progress"];
    let bea_xp = 20 + progression::DAILY_XP * done(&bea_moved);
    assert_eq!(progress["xp_after"], bea_xp, "{progress}");
    assert_eq!(ids_of(&progress["trophies"]), ["first_round"]);
    assert_eq!(challenges_of(progress), bea_moved);

    // the profile tells it all: the experience, every trophy of the catalogue, the challenges,
    // the duo's partner
    let profile = body(
        hub.send("GET", "/v1/network/profile", PEER, Some(&alex), None)
            .await,
    )
    .await;
    assert_eq!(profile["xp"], alex_xp);
    let trophies = profile["trophies"].as_array().unwrap();
    assert_eq!(trophies.len(), progression::TROPHIES.len());
    let unlocked: Vec<&str> = trophies
        .iter()
        .filter(|trophy| trophy["unlocked"] == json!(true))
        .map(|trophy| trophy["id"].as_str().unwrap())
        .collect();
    assert_eq!(unlocked, ["replica_win", "replica_perfect", "first_round"]);
    let challenges = profile["challenges"].as_array().unwrap();
    assert_eq!(challenges.len(), progression::DAILY_CHALLENGES + 1);
    assert_eq!(challenges[3]["partner"], "Bea");
    assert_eq!(challenges[3]["id"], duo.def.id);
    assert_eq!(challenges[3]["progress"], duo_progress);

    // the servers learn the levels of their players, and the group shows them
    let told = presence(&hub, lobby, &[alex_id, bea_id]).await;
    let level = rustcraft_protocol::progression::level_of(u64::from(alex_xp));
    assert!(
        told["levels"]
            .as_array()
            .unwrap()
            .contains(&json!({"account": alex_id, "level": level})),
        "{told}"
    );
    let alex_seen = &player_in(&told, bea_id)["party"]["members"][0];
    assert_eq!(alex_seen["name"], "Alex");
    assert_eq!(alex_seen["level"], level);
}

/// What `account` does in the Workshop, from the server of `realm`: the Workshop it sees after.
async fn workshop(hub: &TestHub, realm: Uuid, account: Uuid, action: Value) -> (u16, Value) {
    let request = json!({"account": account, "action": action});
    realm_call(hub, "POST", "/v1/network/workshop", realm, Some(request)).await
}

#[tokio::test]
async fn the_workshop_sells_cosmetics_for_shards_and_players_wear_what_they_own() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    let alex_id = account_id(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 1).await;

    // a newcomer owns nothing and has no shards to buy with
    let (status, view) = workshop(&hub, lobby, alex_id, json!({"action": "view"})).await;
    assert_eq!(status, 200, "{view}");
    assert_eq!(view["coins"], 0);
    assert_eq!(view["owned"], json!([]));
    let buy = json!({"action": "buy", "cosmetic": "trail_frost"});
    let (_, view) = workshop(&hub, lobby, alex_id, buy.clone()).await;
    assert_eq!(view["refused"], "workshop.refused.shards");
    assert_eq!(view["owned"], json!([]));

    // with 200 shards, the trail of 150 is bought once, and worn
    sqlx::query("INSERT INTO network_profiles (account_id, coins) VALUES ($1, 200)")
        .bind(alex_id)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let (_, view) = workshop(&hub, lobby, alex_id, buy.clone()).await;
    assert_eq!(view["refused"], Value::Null, "{view}");
    assert_eq!(view["coins"], 50);
    assert_eq!(view["owned"], json!(["trail_frost"]));
    let (_, view) = workshop(&hub, lobby, alex_id, buy).await;
    assert_eq!(view["refused"], "workshop.refused.owned");
    assert_eq!(view["coins"], 50);
    // what is earned is not sold, what is not owned is not worn, and an unknown id is not found
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "buy", "cosmetic": "title_spark"}),
    )
    .await;
    assert_eq!(view["refused"], "workshop.refused.earned");
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "equip", "cosmetic": "aura_hearth"}),
    )
    .await;
    assert_eq!(view["refused"], "workshop.refused.locked");
    let (status, _) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "equip", "cosmetic": "trail_nothing"}),
    )
    .await;
    assert_eq!(status, 404);
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "equip", "cosmetic": "trail_frost"}),
    )
    .await;
    assert_eq!(view["looks"], json!({"trail": "trail_frost"}));

    // the level earns the first title, worn without buying it
    sqlx::query("UPDATE network_profiles SET xp = 150 WHERE account_id = $1")
        .bind(alex_id)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "equip", "cosmetic": "title_spark"}),
    )
    .await;
    assert_eq!(view["refused"], Value::Null, "{view}");
    assert_eq!(view["owned"], json!(["trail_frost", "title_spark"]));
    assert_eq!(
        view["looks"],
        json!({"trail": "trail_frost", "title": "title_spark"})
    );

    // the servers see what their players wear, and the profile what they own
    let told = presence(&hub, lobby, &[alex_id]).await;
    assert_eq!(
        told["looks"],
        json!([{"account": alex_id, "looks": {"trail": "trail_frost", "title": "title_spark"}}])
    );
    let profile = body(
        hub.send("GET", "/v1/network/profile", PEER, Some(&alex), None)
            .await,
    )
    .await;
    assert_eq!(profile["cosmetics"], json!(["trail_frost", "title_spark"]));
    assert_eq!(profile["looks"]["title"], "title_spark");

    // taken off, the trail is still owned
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "unequip", "kind": "trail"}),
    )
    .await;
    assert_eq!(view["looks"], json!({"title": "title_spark"}));
    assert_eq!(view["owned"], json!(["trail_frost", "title_spark"]));
}

#[tokio::test]
async fn the_hall_shows_the_record_holders_in_their_skins_and_the_profile_its_rivals() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Bea").await;
    new_account(&hub, "Cal").await;
    let (alex_id, bea_id, cal_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Bea").await,
        account_id(&hub, "Cal").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 3).await;

    // an empty Hall before any round
    let (status, hall) = realm_call(&hub, "GET", "/v1/network/hall", lobby, None).await;
    assert_eq!(status, 200, "{hall}");
    assert_eq!(hall, json!({"records": [], "crowns": []}));

    // Alex beats Bea on The Maze, then Bea beats Alex twice at Collapse; Cal plays Replica alone
    let call = |realm: Uuid, method: &'static str, path: &'static str, body: Value| {
        let hub = &hub;
        async move {
            let (status, answer) = realm_call(hub, method, path, realm, Some(body)).await;
            assert!(status == 200 || status == 204, "{status} {answer}");
        }
    };
    let instance = |game: &'static str| {
        let hub = &hub;
        async move {
            network::start_instance(&hub.state, Some(game))
                .await
                .unwrap()
                .0
        }
    };
    let course = instance("course").await;
    call(
        course,
        "POST",
        "/v1/network/results",
        json!({"results": [
            {"account": alex_id, "placement": 1, "won": true, "time_ms": 61000, "skin": "Miner"},
            {"account": bea_id, "placement": 2, "won": false, "time_ms": 65000, "skin": "Sailor"},
        ]}),
    )
    .await;
    let floor = instance("floor").await;
    for (round, score) in [(0, 40), (1, 50)] {
        if round > 0 {
            let waiting = json!({"phase": "waiting", "players": 2});
            call(floor, "PUT", "/v1/network/phase", waiting).await;
        }
        call(
            floor,
            "POST",
            "/v1/network/results",
            json!({"round": round, "results": [
                {"account": bea_id, "placement": 1, "won": true, "score": score},
                {"account": alex_id, "placement": 2, "won": false, "score": 20, "skin": "../x"},
            ]}),
        )
        .await;
    }
    let replica = instance("replica").await;
    call(
        replica,
        "POST",
        "/v1/network/results",
        json!({"results": [
            {"account": cal_id, "placement": 1, "won": true, "score": 90},
        ]}),
    )
    .await;
    sqlx::query(
        "INSERT INTO network_crowns (account_id, expires_at) VALUES ($1, now() + interval '1 day')",
    )
    .bind(bea_id)
    .execute(&hub.state.db)
    .await
    .unwrap();

    // the holder of each record, in the order of the catalogue, in the skin of its last round
    let (_, hall) = realm_call(&hub, "GET", "/v1/network/hall", lobby, None).await;
    let figure = |account: Uuid, name: &str, skin: Option<&str>| match skin {
        Some(skin) => json!({"account": account, "name": name, "skin": skin}),
        None => json!({"account": account, "name": name}),
    };
    assert_eq!(
        hall,
        json!({
            "records": [
                {"game": "floor", "holder": figure(bea_id, "Bea", Some("Sailor")),
                 "value": {"kind": "score", "value": 50}},
                {"game": "course", "holder": figure(alex_id, "Alex", Some("Miner")),
                 "value": {"kind": "time", "value": 61000}},
                {"game": "replica", "holder": figure(cal_id, "Cal", None),
                 "value": {"kind": "score", "value": 90}},
            ],
            "crowns": [figure(bea_id, "Bea", Some("Sailor"))],
        })
    );

    // Alex's Carnet: three rounds with Bea, one won, the last two lost, and their bests
    let (status, profile) = realm_call(
        &hub,
        "GET",
        &format!("/v1/network/profiles/{alex_id}"),
        lobby,
        None,
    )
    .await;
    assert_eq!(status, 200, "{profile}");
    assert_eq!(
        profile["rivals"],
        json!([{
            "account": bea_id, "name": "Bea", "rounds": 3, "wins": 1, "losses": 2, "streak": -2,
            "nemesis": true,
            "bests": [
                {"game": "course", "mine": {"kind": "time", "value": 61000},
                 "theirs": {"kind": "time", "value": 65000}},
                {"game": "floor", "mine": {"kind": "score", "value": 20},
                 "theirs": {"kind": "score", "value": 50}},
            ],
        }])
    );
    // Cal never played with anyone
    let (_, profile) = realm_call(
        &hub,
        "GET",
        &format!("/v1/network/profiles/{cal_id}"),
        lobby,
        None,
    )
    .await;
    assert_eq!(profile.get("rivals"), None, "{profile}");
}

/// The Monday of this week of UTC.
fn this_monday() -> time::Date {
    let today = OffsetDateTime::now_utc().date();
    today - time::Duration::days(i64::from(today.weekday().number_days_from_monday()))
}

/// Two players, Alex and Bea, on a hub whose catalogue has a Season 1 from `start`: the hub, the
/// session of Alex, their accounts and the lobby.
async fn season_hub(start: time::Date) -> (TestHub, String, Uuid, Uuid, Uuid) {
    let hub = TestHub::start_with(|hosting| {
        hosting.games.edit().seasons = vec![network::Season { number: 1, start }];
    })
    .await;
    let alex = new_account(&hub, "Alex").await;
    new_account(&hub, "Bea").await;
    let (alex_id, bea_id) = (
        account_id(&hub, "Alex").await,
        account_id(&hub, "Bea").await,
    );
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 2).await;
    (hub, alex, alex_id, bea_id, lobby)
}

/// A round of `game` that Alex wins against Bea, in a new instance: the credit of each.
async fn alex_wins(hub: &TestHub, game: &str, alex_id: Uuid, bea_id: Uuid) -> (Value, Value) {
    let (realm, _) = network::start_instance(&hub.state, Some(game))
        .await
        .unwrap();
    let round = json!({"results": [
        {"account": alex_id, "placement": 1, "won": true},
        {"account": bea_id, "placement": 2, "won": false},
    ]});
    let (status, credited) =
        realm_call(hub, "POST", "/v1/network/results", realm, Some(round)).await;
    assert_eq!(status, 200, "{credited}");
    let credits = credited["credited"].as_array().unwrap();
    (credits[0].clone(), credits[1].clone())
}

/// The experience of a line of a round's progress, by its reason.
fn xp_line(progress: &Value, reason: &str) -> Option<u64> {
    progress["xp_lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["reason"] == reason)
        .map(|line| line["xp"].as_u64().unwrap())
}

#[tokio::test]
async fn a_season_doubles_its_featured_mode_and_its_track_gives_shards_and_cosmetics() {
    use rustcraft_protocol::season::shards_between;
    let (hub, alex, alex_id, bea_id, lobby) = season_hub(this_monday()).await;

    // the servers of the network learn the week and its featured mode: the first game of the
    // catalogue in the first week of Season 1
    let token = token_of(&hub, lobby);
    let config = body(
        hub.get_with(
            &format!("/v1/realms/{lobby}/config"),
            &format!("Realm {token}"),
        )
        .await,
    )
    .await;
    assert_eq!(
        config["season"],
        json!({"number": 1, "week": 1, "featured": "floor"})
    );

    // Alex wins a round of Collapse, on the poster: the experience of the round twice, all of it
    // in the season too, whose tiers passed give their shards
    let (alex_credit, bea_credit) = alex_wins(&hub, "floor", alex_id, bea_id).await;
    let progress = &alex_credit["progress"];
    assert_eq!(
        xp_line(progress, "progress.xp.featured"),
        Some(20 + 20 + 30)
    );
    assert_eq!(
        xp_line(&bea_credit["progress"], "progress.xp.featured"),
        Some(20)
    );
    let xp = progress["xp_after"].as_u64().unwrap();
    assert!(xp >= 140, "{progress}");
    assert_eq!(
        progress["season"],
        json!({"number": 1, "xp_before": 0, "xp_after": xp})
    );
    assert_eq!(
        alex_credit["coins"].as_u64().unwrap(),
        12 + challenge_shards(&alex_credit) + u64::from(shards_between(0, xp))
    );

    // a round of a game off the poster gives its experience once, and climbs on
    let (alex_credit, _) = alex_wins(&hub, "arena", alex_id, bea_id).await;
    let progress = &alex_credit["progress"];
    assert_eq!(xp_line(progress, "progress.xp.featured"), None);
    let gained = progress["xp_after"].as_u64().unwrap() - progress["xp_before"].as_u64().unwrap();
    let season_xp = xp + gained;
    assert_eq!(
        progress["season"],
        json!({"number": 1, "xp_before": xp, "xp_after": season_xp})
    );

    // the profile shows the season running, its week, its featured mode and the experience
    let profile = body(
        hub.send("GET", "/v1/network/profile", PEER, Some(&alex), None)
            .await,
    )
    .await;
    let into_the_week = OffsetDateTime::now_utc()
        .date()
        .weekday()
        .number_days_from_monday();
    assert_eq!(
        profile["season"],
        json!({
            "number": 1,
            "phase": "running",
            "week": 1,
            "days": 42 - u32::from(into_the_week),
            "featured": "floor",
            "xp": season_xp,
        })
    );

    // the fifth tier gives the first cosmetic of the track, for good, worn as any other
    sqlx::query("UPDATE network_seasons SET xp = 1000 WHERE account_id = $1")
        .bind(alex_id)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let profile = body(
        hub.send("GET", "/v1/network/profile", PEER, Some(&alex), None)
            .await,
    )
    .await;
    assert_eq!(profile["season"]["xp"], 1000);
    let cosmetics = profile["cosmetics"].as_array().unwrap();
    assert!(cosmetics.contains(&json!("title_stoker")), "{cosmetics:?}");
    assert!(
        !cosmetics.contains(&json!("feather_cinder")),
        "{cosmetics:?}"
    );
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "equip", "cosmetic": "title_stoker"}),
    )
    .await;
    assert_eq!(view["refused"], Value::Null, "{view}");
    assert_eq!(view["looks"]["title"], "title_stoker");
    let (_, view) = workshop(
        &hub,
        lobby,
        alex_id,
        json!({"action": "buy", "cosmetic": "trail_sparks"}),
    )
    .await;
    assert_eq!(view["refused"], "workshop.refused.earned");
}

#[tokio::test]
async fn a_season_over_keeps_its_track_frozen_and_without_one_nothing_shows() {
    // Season 1 ended last Monday
    let start = this_monday() - time::Duration::weeks(7);
    let (hub, alex, alex_id, bea_id, lobby) = season_hub(start).await;
    sqlx::query("INSERT INTO network_seasons (account_id, season, xp) VALUES ($1, 1, 2050)")
        .bind(alex_id)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let token = token_of(&hub, lobby);
    let config = body(
        hub.get_with(
            &format!("/v1/realms/{lobby}/config"),
            &format!("Realm {token}"),
        )
        .await,
    )
    .await;
    assert_eq!(config.get("season"), None, "{config}");

    // a round gives its experience once, and none to the season
    let (alex_credit, _) = alex_wins(&hub, "floor", alex_id, bea_id).await;
    let progress = &alex_credit["progress"];
    assert_eq!(xp_line(progress, "progress.xp.featured"), None);
    assert_eq!(progress.get("season"), None, "{progress}");
    assert_eq!(
        alex_credit["coins"].as_u64().unwrap(),
        12 + challenge_shards(&alex_credit)
    );

    // the profile shows it over, its track where it stopped, and its cosmetics kept
    let profile = body(
        hub.send("GET", "/v1/network/profile", PEER, Some(&alex), None)
            .await,
    )
    .await;
    assert_eq!(
        profile["season"],
        json!({"number": 1, "phase": "over", "week": 0, "days": 0, "xp": 2050})
    );
    let cosmetics = profile["cosmetics"].as_array().unwrap();
    assert!(cosmetics.contains(&json!("title_stoker")));
    assert!(cosmetics.contains(&json!("feather_cinder")));

    // with no season at all, the profile has none, and Bea none either
    let hub = TestHub::start().await;
    let bea = new_account(&hub, "Bea").await;
    let profile = body(
        hub.send("GET", "/v1/network/profile", PEER, Some(&bea), None)
            .await,
    )
    .await;
    assert_eq!(profile.get("season"), None, "{profile}");
}

#[tokio::test]
async fn the_servers_report_their_habitants_and_learn_which_not_to_run() {
    let hub = TestHub::start().await;
    let alex = new_account(&hub, "Alex").await;
    let account = account_id(&hub, "Alex").await;
    network_status(&hub, &alex).await;
    let lobby = starts(&hub)[0].0;
    answer(&hub, lobby, 1).await;
    let queue = json!({"account": account, "game": "floor"});
    realm_call(&hub, "POST", "/v1/network/queue", lobby, Some(queue)).await;
    let game = game_starts(&hub, "floor")[0];
    answer(&hub, game, 1).await;
    let report = |ids: &[u32]| Some(json!({ "habitants": ids }));

    // the game runs two (an unknown id and a repeat left out): nothing excluded for it
    let (status, policy) = realm_call(
        &hub,
        "PUT",
        "/v1/network/habitants",
        game,
        report(&[3, 4, 4, 100_000]),
    )
    .await;
    assert_eq!(status, 200, "{policy}");
    assert_eq!(
        policy,
        json!({"enabled": true, "population_factor": 1.0, "excluded": []})
    );
    // the lobby must not run them; nor one whose name an account has
    let held = &rustcraft_habitants::population()[7];
    sqlx::query("INSERT INTO accounts (id, username, display_name) VALUES ($1, $2, $2)")
        .bind(Uuid::new_v4())
        .bind(held.name.to_uppercase())
        .execute(&hub.state.db)
        .await
        .unwrap();
    let (_, policy) = realm_call(&hub, "PUT", "/v1/network/habitants", lobby, report(&[5])).await;
    assert_eq!(policy["excluded"], json!([3, 4, held.id]));
    let (_, policy) = realm_call(&hub, "PUT", "/v1/network/habitants", game, report(&[3, 4])).await;
    assert_eq!(policy["excluded"], json!([5, held.id]));

    // the players see the habitants among the players of the games, the admin does not
    let (_, games) = realm_call(&hub, "GET", "/v1/network/games", lobby, None).await;
    assert_eq!(
        (games[0]["id"].as_str(), games[0]["players"].as_u64()),
        (Some("floor"), Some(3))
    );
    let (_, status) = network_status(&hub, &alex).await;
    let floor = status["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|game| game["id"] == "floor")
        .unwrap()
        .clone();
    assert_eq!(floor["players"], 3);
    let humans = network::games(&hub.state.db).await.unwrap();
    assert_eq!(humans.iter().find(|g| g.id == "floor").unwrap().players, 1);
    // the public status counts the humans only: one in the lobby, one in the game
    let public = rustcraft_hub::status::network_now(&hub.state)
        .await
        .unwrap();
    assert_eq!(public.players, 2);

    // the admins' settings
    let mut conn = hub.state.db.acquire().await.unwrap();
    network::settings::set_habitants(
        &mut conn,
        "admin:test",
        network::settings::HabitantsSettings {
            enabled: false,
            population_factor: 0.5,
        },
    )
    .await
    .unwrap();
    let (_, policy) = realm_call(&hub, "PUT", "/v1/network/habitants", game, report(&[])).await;
    assert_eq!(
        policy,
        json!({"enabled": false, "population_factor": 0.5, "excluded": [5, held.id]})
    );
    // none reported any more: the game's habitants are no longer counted
    let (_, games) = realm_call(&hub, "GET", "/v1/network/games", lobby, None).await;
    assert_eq!(games[0]["players"], 1);
    // a session is no realm
    let response = hub
        .send(
            "PUT",
            "/v1/network/habitants",
            PEER,
            Some(&alex),
            report(&[1]),
        )
        .await;
    assert_eq!(response.status(), 401);
}
