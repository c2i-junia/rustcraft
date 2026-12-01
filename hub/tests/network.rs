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
