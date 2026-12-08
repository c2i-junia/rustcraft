//! The friends (`/v1/friends`): requests, blocks, settings, where each friend is, invites to
//! play, and joining a friend on the official network, in a hosted world and through the relay.

mod common;

use std::time::Instant;

use axum::{body::Body, http::Response};
use common::{TestHub, RELAY_PUBLIC};
use http_body_util::BodyExt;
use rustcraft_hub::{
    network,
    realms::monitor::{self, Timings},
};
use serde_json::{json, Value};
use time::OffsetDateTime;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// A player: its account and the token of its game session.
#[derive(Clone)]
struct Player {
    id: Uuid,
    token: String,
}

async fn new_player(hub: &TestHub, username: &str) -> Player {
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
    Player {
        id: body["account"]["id"].as_str().unwrap().parse().unwrap(),
        token: body["session"].as_str().unwrap().to_owned(),
    }
}

/// A call of `player`: its status and its body.
async fn call(
    hub: &TestHub,
    player: &Player,
    method: &str,
    path: &str,
    body_json: Option<Value>,
) -> (u16, Value) {
    let response = hub
        .send(method, path, PEER, Some(&player.token), body_json)
        .await;
    let status = response.status().as_u16();
    (status, body(response).await)
}

async fn ask(hub: &TestHub, from: &Player, name: &str) -> (u16, Value) {
    call(
        hub,
        from,
        "POST",
        "/v1/friends/requests",
        Some(json!({"name": name})),
    )
    .await
}

async fn view(hub: &TestHub, player: &Player) -> Value {
    let (status, view) = call(hub, player, "GET", "/v1/friends", None).await;
    assert_eq!(status, 200, "{view}");
    view
}

async fn sync(hub: &TestHub, player: &Player, activity: &str) -> Value {
    let (status, view) = call(
        hub,
        player,
        "POST",
        "/v1/friends/sync",
        Some(json!({"activity": activity})),
    )
    .await;
    assert_eq!(status, 200, "{view}");
    view
}

/// `a` and `b` become friends.
async fn befriend(hub: &TestHub, a: &Player, a_name: &str, b: &Player, b_name: &str) {
    assert_eq!(ask(hub, a, b_name).await.0, 200);
    let (status, _) = call(
        hub,
        b,
        "POST",
        &format!("/v1/friends/requests/{}/accept", a.id),
        None,
    )
    .await;
    assert_eq!(status, 204);
    let of_a = names(&view(hub, a).await["friends"]);
    assert!(of_a.contains(&b_name.to_owned()), "{of_a:?}");
    let of_b = names(&view(hub, b).await["friends"]);
    assert!(of_b.contains(&a_name.to_owned()), "{of_b:?}");
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            entry
                .get("name")
                .or_else(|| entry["player"].get("name"))
                .or_else(|| entry["from"].get("name"))
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// The friend `name` in `view`.
fn friend<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["friends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|friend| friend["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not in {view}"))
}

/// Starts an instance of `game` (a lobby when `None`) and makes it run.
async fn running_instance(hub: &TestHub, game: Option<&str>) -> Uuid {
    let (id, _) = network::start_instance(&hub.state, game).await.unwrap();
    let slot: i16 = sqlx::query_scalar("SELECT slot FROM realms WHERE id = $1")
        .bind(id)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    hub.probe.answer(slot as u16, Some(1));
    let now = OffsetDateTime::now_utc();
    monitor::check_starting(&hub.state, &Timings::default(), now)
        .await
        .unwrap();
    id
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

/// A hosted world of `owner`, running on slot 3, whose server tells `connected` are on it.
async fn running_realm(hub: &TestHub, owner: Uuid, name: &str, connected: &[Uuid]) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO realms (id, owner_id, name, state, slot, players, connected, connected_at) \
         VALUES ($1, $2, $3, 'running', 3, $5, $4, now())",
    )
    .bind(id)
    .bind(owner)
    .bind(name)
    .bind(connected)
    .bind(connected.len() as i32)
    .execute(&hub.state.db)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn requests_go_both_ways_and_are_accepted_declined_or_cancelled() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;

    // unknown and self
    let (status, error) = ask(&hub, &alex, "nobody").await;
    assert_eq!((status, error["error"].as_str()), (404, Some("not_found")));
    let (status, error) = ask(&hub, &alex, "ALEX").await;
    assert_eq!(
        (status, error["error"].as_str()),
        (400, Some("invalid_request"))
    );

    // sent, in any case of the name: each sees it its side
    let (status, outcome) = ask(&hub, &alex, "BEA").await;
    assert_eq!(status, 200);
    assert_eq!(
        outcome,
        json!({"outcome": "sent", "player": {"account": bea.id.to_string(), "name": "bea"}})
    );
    assert_eq!(names(&view(&hub, &alex).await["outgoing"]), ["bea"]);
    let bea_view = view(&hub, &bea).await;
    assert_eq!(names(&bea_view["incoming"]), ["alex"]);
    assert!(bea_view["incoming"][0]["sent_secs"].as_u64().unwrap() < 5);
    // sent again: still one
    assert_eq!(ask(&hub, &alex, "bea").await.0, 200);
    assert_eq!(names(&view(&hub, &bea).await["incoming"]), ["alex"]);

    // declined
    let path = format!("/v1/friends/requests/{}", alex.id);
    assert_eq!(call(&hub, &bea, "DELETE", &path, None).await.0, 204);
    assert!(names(&view(&hub, &alex).await["outgoing"]).is_empty());
    // accepting what is gone is 404
    let accept = format!("/v1/friends/requests/{}/accept", alex.id);
    assert_eq!(call(&hub, &bea, "POST", &accept, None).await.0, 404);

    // cancelled by its sender
    ask(&hub, &alex, "bea").await;
    let path = format!("/v1/friends/requests/{}", bea.id);
    assert_eq!(call(&hub, &alex, "DELETE", &path, None).await.0, 204);
    assert!(names(&view(&hub, &bea).await["incoming"]).is_empty());

    // accepted: friends both ways, the requests gone
    ask(&hub, &alex, "bea").await;
    assert_eq!(call(&hub, &bea, "POST", &accept, None).await.0, 204);
    for (player, other) in [(&alex, "bea"), (&bea, "alex")] {
        let view = view(&hub, player).await;
        assert_eq!(names(&view["friends"]), [other]);
        assert!(names(&view["incoming"]).is_empty() && names(&view["outgoing"]).is_empty());
        let friend = friend(&view, other);
        assert_eq!(friend["presence"], json!({"state": "offline"}));
        assert_eq!(friend["joinable"], false);
    }
    // asking a friend tells it
    let (_, outcome) = ask(&hub, &alex, "bea").await;
    assert_eq!(outcome["outcome"], "friends");

    // removed: gone both ways
    let path = format!("/v1/friends/{}", alex.id);
    assert_eq!(call(&hub, &bea, "DELETE", &path, None).await.0, 204);
    assert!(names(&view(&hub, &alex).await["friends"]).is_empty());

    // a request crossing one sent the other way makes friends
    ask(&hub, &alex, "bea").await;
    let (status, outcome) = ask(&hub, &bea, "alex").await;
    assert_eq!(
        (status, outcome["outcome"].as_str()),
        (200, Some("friends"))
    );
    assert_eq!(names(&view(&hub, &alex).await["friends"]), ["bea"]);

    // a path that is no id
    let (status, _) = call(&hub, &alex, "DELETE", "/v1/friends/not-an-id", None).await;
    assert_eq!(status, 404);
    // logged out
    let response = hub
        .send("GET", "/v1/friends", PEER, Some("bogus"), None)
        .await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn a_block_ends_everything_and_is_never_told() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    befriend(&hub, &alex, "alex", &bea, "bea").await;

    let path = format!("/v1/friends/blocks/{}", alex.id);
    assert_eq!(call(&hub, &bea, "PUT", &path, None).await.0, 204);
    let bea_view = view(&hub, &bea).await;
    assert!(names(&bea_view["friends"]).is_empty());
    assert_eq!(names(&bea_view["blocked"]), ["alex"]);
    assert!(names(&view(&hub, &alex).await["friends"]).is_empty());

    // alex's request is sent and waits as any other, and bea never sees it nor accepts it
    let (status, outcome) = ask(&hub, &alex, "bea").await;
    assert_eq!((status, outcome["outcome"].as_str()), (200, Some("sent")));
    assert_eq!(names(&view(&hub, &alex).await["outgoing"]), ["bea"]);
    assert!(names(&view(&hub, &bea).await["incoming"]).is_empty());
    let accept = format!("/v1/friends/requests/{}/accept", alex.id);
    assert_eq!(call(&hub, &bea, "POST", &accept, None).await.0, 404);
    assert!(names(&view(&hub, &bea).await["friends"]).is_empty());
    // bea must unblock first
    let (status, error) = ask(&hub, &bea, "alex").await;
    assert_eq!(status, 400);
    assert_eq!(error["message"], "You blocked alex: unblock them first.");
    // blocking oneself, or no one
    let own = format!("/v1/friends/blocks/{}", bea.id);
    assert_eq!(call(&hub, &bea, "PUT", &own, None).await.0, 400);
    let nobody = format!("/v1/friends/blocks/{}", Uuid::new_v4());
    assert_eq!(call(&hub, &bea, "PUT", &nobody, None).await.0, 404);

    // unblocked: the request held back is dropped as if declined, and requests go again
    assert_eq!(call(&hub, &bea, "DELETE", &path, None).await.0, 204);
    assert!(names(&view(&hub, &bea).await["blocked"]).is_empty());
    assert!(names(&view(&hub, &alex).await["outgoing"]).is_empty());
    assert!(names(&view(&hub, &bea).await["incoming"]).is_empty());
    let (_, outcome) = ask(&hub, &alex, "bea").await;
    assert_eq!(outcome["outcome"], "sent");
    assert_eq!(names(&view(&hub, &bea).await["incoming"]), ["alex"]);
}

#[tokio::test]
async fn the_settings_close_requests_and_hide_a_player() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    let carl = new_player(&hub, "carl").await;
    befriend(&hub, &alex, "alex", &bea, "bea").await;

    assert_eq!(
        view(&hub, &bea).await["settings"],
        json!({"accept_requests": true, "appear_offline": false})
    );
    let closed = json!({"accept_requests": false, "appear_offline": true});
    let (status, answer) = call(
        &hub,
        &bea,
        "PUT",
        "/v1/friends/settings",
        Some(closed.clone()),
    )
    .await;
    assert_eq!((status, &answer), (200, &closed));
    assert_eq!(view(&hub, &bea).await["settings"], closed);

    let (status, error) = ask(&hub, &carl, "bea").await;
    assert_eq!(status, 403);
    assert_eq!(error["error"], "requests_closed");
    assert_eq!(error["message"], "bea does not take friend requests.");

    // bea plays, and appears offline, with no time seen
    sync(&hub, &bea, "menus").await;
    let alex_view = sync(&hub, &alex, "menus").await;
    assert_eq!(
        friend(&alex_view, "bea")["presence"],
        json!({"state": "offline"})
    );
    // and cannot be joined, nor invite
    let join = format!("/v1/friends/{}/join", bea.id);
    let (status, error) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!(
        (status, error["error"].as_str()),
        (409, Some("not_joinable"))
    );
    let invite = format!("/v1/friends/{}/invite", alex.id);
    let (status, error) = call(&hub, &bea, "POST", &invite, None).await;
    assert_eq!(
        (status, error["error"].as_str()),
        (409, Some("not_joinable"))
    );
    // while bea still sees alex
    assert_eq!(
        friend(&view(&hub, &bea).await, "alex")["presence"]["state"],
        "menus"
    );
}

#[tokio::test]
async fn presence_comes_from_the_game_and_from_the_official_network() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    let carl = new_player(&hub, "carl").await;
    befriend(&hub, &alex, "alex", &bea, "bea").await;
    befriend(&hub, &alex, "alex", &carl, "carl").await;

    // what the game says, while it says it
    sync(&hub, &bea, "solo").await;
    sync(&hub, &carl, "menus").await;
    let alex_view = view(&hub, &alex).await;
    assert_eq!(
        friend(&alex_view, "bea")["presence"],
        json!({"state": "solo"})
    );
    assert_eq!(
        friend(&alex_view, "carl")["presence"],
        json!({"state": "menus"})
    );
    assert_eq!(friend(&alex_view, "bea")["joinable"], false);
    // online, then by name
    assert_eq!(names(&alex_view["friends"]), ["bea", "carl"]);
    let join = format!("/v1/friends/{}/join", bea.id);
    let (status, error) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!(status, 409);
    assert_eq!(
        error["message"],
        "bea plays in a world of their own that is not opened to friends."
    );
    // silent for a minute: offline, seen a minute ago
    sqlx::query(
        "UPDATE friend_activity SET seen_at = now() - interval '60 seconds' WHERE account_id = $1",
    )
    .bind(carl.id)
    .execute(&hub.state.db)
    .await
    .unwrap();
    let seen = friend(&view(&hub, &alex).await, "carl")["presence"].clone();
    assert_eq!(seen["state"], "offline");
    assert!(
        (60..65).contains(&seen["seen_secs"].as_u64().unwrap()),
        "{seen}"
    );

    // carl in a lobby of the network, which the hub sees over what the game says
    let lobby = running_instance(&hub, None).await;
    on_network(&hub, carl.id, lobby).await;
    let alex_view = view(&hub, &alex).await;
    let carl_seen = friend(&alex_view, "carl");
    assert_eq!(carl_seen["presence"], json!({"state": "lobby"}));
    assert_eq!(carl_seen["joinable"], true);
    // the joinable first
    assert_eq!(names(&alex_view["friends"]), ["carl", "bea"]);

    // alex, in the menus, gets the lobby's address
    let join_carl = format!("/v1/friends/{}/join", carl.id);
    let (status, ticket) = call(&hub, &alex, "POST", &join_carl, None).await;
    assert_eq!(status, 200, "{ticket}");
    assert_eq!(ticket["kind"], "network");
    assert_eq!(ticket["address"]["host"], common::REALM_HOST);

    // bea in a game whose round plays: seen, not joinable
    let game = running_instance(&hub, Some("floor")).await;
    sqlx::query("UPDATE realms SET phase = 'playing' WHERE id = $1")
        .bind(game)
        .execute(&hub.state.db)
        .await
        .unwrap();
    on_network(&hub, bea.id, game).await;
    let bea_seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(
        bea_seen["presence"],
        json!({"state": "game", "game": "floor", "phase": "playing"})
    );
    assert_eq!(bea_seen["joinable"], false);
    let (status, error) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!(status, 409);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .starts_with("bea is in the middle of a game of"),
        "{error}"
    );

    // the round over and waiting again: alex, on the network itself now, is moved there
    sqlx::query("UPDATE realms SET phase = 'waiting' WHERE id = $1")
        .bind(game)
        .execute(&hub.state.db)
        .await
        .unwrap();
    on_network(&hub, alex.id, lobby).await;
    assert_eq!(friend(&view(&hub, &alex).await, "bea")["joinable"], true);
    let (status, ticket) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!((status, &ticket), (200, &json!({"kind": "moving"})));
    let moved: Uuid =
        sqlx::query_scalar("SELECT realm_id FROM network_party_moves WHERE account_id = $1")
            .bind(alex.id)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(moved, game);
    // bea, waiting in her game, invites alex, in the lobby: an invite into her group too
    let invite = format!("/v1/friends/{}/invite", alex.id);
    assert_eq!(call(&hub, &bea, "POST", &invite, None).await.0, 204);
    let grouped: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_party_invites WHERE account_id = $1 AND inviter_id = $2",
    )
    .bind(alex.id)
    .bind(bea.id)
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert_eq!(grouped, 1);
    let alex_view = view(&hub, &alex).await;
    assert_eq!(names(&alex_view["invites"]), ["bea"]);
    assert_eq!(alex_view["invites"][0]["place"]["state"], "game");
    // with carl already: nothing to join
    let (status, error) = call(&hub, &alex, "POST", &join_carl, None).await;
    assert_eq!(status, 409);
    assert_eq!(error["message"], "You are already with carl.");
}

#[tokio::test]
async fn a_friend_hosting_through_the_relay_is_joined_without_a_code() {
    let hub = TestHub::start_with_relay().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    let carl = new_player(&hub, "carl").await;
    befriend(&hub, &alex, "alex", &bea, "bea").await;
    hub.state
        .relay
        .with_sessions(|s| {
            s.open(
                bea.id,
                &mut rand::rngs::OsRng,
                Instant::now(),
                &mut Vec::new(),
            )
        })
        .unwrap();

    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(
        seen["presence"],
        json!({"state": "hosting", "guests": 0, "max": 4})
    );
    assert_eq!(seen["joinable"], true);
    let (status, ticket) = call(
        &hub,
        &alex,
        "POST",
        &format!("/v1/friends/{}/join", bea.id),
        None,
    )
    .await;
    assert_eq!(status, 200, "{ticket}");
    assert_eq!(ticket["kind"], "hosting");
    assert_eq!(ticket["host"], "bea");
    assert_eq!(ticket["guest"]["relay"], RELAY_PUBLIC);
    let guests = hub.state.relay.snapshot().sessions[0].guests.clone();
    assert_eq!(guests.len(), 1);
    assert_eq!(guests[0].account, alex.id);

    // carl is no friend of bea's
    let (status, error) = call(
        &hub,
        &carl,
        "POST",
        &format!("/v1/friends/{}/join", bea.id),
        None,
    )
    .await;
    assert_eq!(
        (status, error["error"].as_str()),
        (403, Some("not_friends"))
    );
    let (status, error) = call(
        &hub,
        &carl,
        "POST",
        &format!("/v1/friends/{}/invite", bea.id),
        None,
    )
    .await;
    assert_eq!(
        (status, error["error"].as_str()),
        (403, Some("not_friends"))
    );
}

#[tokio::test]
async fn an_invite_of_a_realm_s_owner_makes_its_friend_a_member() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    let carl = new_player(&hub, "carl").await;
    befriend(&hub, &alex, "alex", &bea, "bea").await;
    befriend(&hub, &alex, "alex", &carl, "carl").await;
    befriend(&hub, &bea, "bea", &carl, "carl").await;
    // bea's world, where carl is an operator, both in it
    let realm = running_realm(&hub, bea.id, "Castle", &[bea.id, carl.id]).await;
    sqlx::query(
        "INSERT INTO realm_members (realm_id, account_id, role) VALUES ($1, $2, 'operator')",
    )
    .bind(realm)
    .bind(carl.id)
    .execute(&hub.state.db)
    .await
    .unwrap();

    // alex sees bea in a world it may not enter, without its name
    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(seen["presence"], json!({"state": "realm"}));
    assert_eq!(seen["joinable"], false);
    // an operator cannot invite to it: only the owner adds members
    let (status, error) = call(
        &hub,
        &carl,
        "POST",
        &format!("/v1/friends/{}/invite", alex.id),
        None,
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(
        error["message"],
        "Only the owner of this world can invite players to it."
    );
    // its owner can; an invite from the menus cannot be
    sync(&hub, &alex, "menus").await;
    let (status, error) = call(
        &hub,
        &alex,
        "POST",
        &format!("/v1/friends/{}/invite", bea.id),
        None,
    )
    .await;
    assert_eq!(
        (status, error["error"].as_str()),
        (409, Some("not_joinable"))
    );
    let (status, _) = call(
        &hub,
        &bea,
        "POST",
        &format!("/v1/friends/{}/invite", alex.id),
        None,
    )
    .await;
    assert_eq!(status, 204);
    assert_eq!(
        view(&hub, &bea).await["invited"],
        json!([alex.id.to_string()])
    );
    let alex_view = view(&hub, &alex).await;
    let invite = &alex_view["invites"][0];
    assert_eq!(invite["from"]["name"], "bea");
    assert_eq!(invite["place"], json!({"state": "realm", "name": "Castle"}));
    assert!((295..=300).contains(&invite["expires_secs"].as_u64().unwrap()));
    assert_eq!(friend(&alex_view, "bea")["joinable"], true);

    // the invite is to Castle: with bea gone to another world of hers, it lets alex into neither
    let keep = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO realms (id, owner_id, name, state, slot, connected, connected_at) \
         VALUES ($1, $2, 'Keep', 'running', 2, $3, now())",
    )
    .bind(keep)
    .bind(bea.id)
    .bind(vec![bea.id])
    .execute(&hub.state.db)
    .await
    .unwrap();
    let set_connected = |id: Uuid, connected: Vec<Uuid>| {
        sqlx::query("UPDATE realms SET connected = $2, connected_at = now() WHERE id = $1")
            .bind(id)
            .bind(connected)
            .execute(&hub.state.db)
    };
    set_connected(realm, vec![carl.id]).await.unwrap();
    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(seen["presence"], json!({"state": "realm"}));
    assert_eq!(seen["joinable"], false);
    let join = format!("/v1/friends/{}/join", bea.id);
    let (status, error) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!(
        (status, error["error"].as_str()),
        (409, Some("not_joinable"))
    );
    let members: i64 =
        sqlx::query_scalar("SELECT count(*) FROM realm_members WHERE account_id = $1")
            .bind(alex.id)
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(members, 0);
    // back in Castle
    set_connected(keep, vec![]).await.unwrap();
    set_connected(realm, vec![bea.id, carl.id]).await.unwrap();

    // joining answers the invite and makes alex a member
    let (status, ticket) = call(
        &hub,
        &alex,
        "POST",
        &format!("/v1/friends/{}/join", bea.id),
        None,
    )
    .await;
    assert_eq!(status, 200, "{ticket}");
    assert_eq!(
        ticket,
        json!({"kind": "realm", "realm": realm.to_string(), "name": "Castle",
               "address": {"host": common::REALM_HOST, "port": common::BASE_PORT + 6}})
    );
    let role: String = sqlx::query_scalar(
        "SELECT role FROM realm_members WHERE realm_id = $1 AND account_id = $2",
    )
    .bind(realm)
    .bind(alex.id)
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert_eq!(role, "member");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'realm_member_invited' AND account_id = $1",
    )
    .bind(alex.id)
    .fetch_one(&hub.state.db)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    assert_eq!(view(&hub, &alex).await["invites"], json!([]));
    // a member now, alex sees carl's world by name too
    assert_eq!(
        friend(&view(&hub, &alex).await, "carl")["presence"],
        json!({"state": "realm", "name": "Castle"})
    );

    // an invite declined is gone
    let invite = format!("/v1/friends/{}/invite", alex.id);
    assert_eq!(call(&hub, &bea, "POST", &invite, None).await.0, 204);
    assert_eq!(names(&view(&hub, &alex).await["invites"]), ["bea"]);
    let path = format!("/v1/friends/invites/{}", bea.id);
    assert_eq!(call(&hub, &alex, "DELETE", &path, None).await.0, 204);
    assert_eq!(view(&hub, &alex).await["invites"], json!([]));

    // an invite of a friend who then appears offline ends: it would tell bea was just online
    assert_eq!(call(&hub, &bea, "POST", &invite, None).await.0, 204);
    let hidden = json!({"accept_requests": true, "appear_offline": true});
    call(&hub, &bea, "PUT", "/v1/friends/settings", Some(hidden)).await;
    assert_eq!(view(&hub, &alex).await["invites"], json!([]));
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM friend_invites WHERE from_id = $1")
        .bind(bea.id)
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// `host` opens its world to friends, and `guest` came in it (sent a packet).
fn hosts_with_guest(hub: &TestHub, host: Uuid, guest: Uuid) {
    use rustcraft_protocol::relay::{Packet, PacketKind};
    let relay = &hub.state.relay;
    let now = Instant::now();
    let (code, host_token) = relay
        .with_sessions(|s| s.open(host, &mut rand::rngs::OsRng, now, &mut Vec::new()))
        .unwrap();
    let from = |port| std::net::SocketAddr::from(([203, 0, 113, 9], port));
    let hello = Packet::control(host_token, PacketKind::Hello)
        .encode()
        .unwrap();
    relay.with_sessions(|s| s.route(from(1000), &hello, now));
    let token = relay
        .with_sessions(|s| s.join(&code, guest, &mut rand::rngs::OsRng, now))
        .unwrap();
    let data = Packet::data(token, &[1]).encode().unwrap();
    relay.with_sessions(|s| s.route(from(2000), &data, now));
}

#[tokio::test]
async fn a_guest_names_its_host_only_to_the_host_s_friends() {
    let hub = TestHub::start_with_relay().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    let carl = new_player(&hub, "carl").await;
    befriend(&hub, &alex, "alex", &bea, "bea").await;
    // bea is in carl's world; alex is no friend of carl's
    hosts_with_guest(&hub, carl.id, bea.id);
    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(seen["presence"], json!({"state": "guest", "host": ""}));
    assert_eq!(seen["joinable"], false);
    let join = format!("/v1/friends/{}/join", bea.id);
    let (status, error) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!(status, 409);
    assert_eq!(
        error["message"],
        "bea is in the world of a player you cannot join."
    );

    // friends with carl: named, and joined through bea
    befriend(&hub, &alex, "alex", &carl, "carl").await;
    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(seen["presence"], json!({"state": "guest", "host": "carl"}));
    assert_eq!(seen["joinable"], true);
    let (status, ticket) = call(&hub, &alex, "POST", &join, None).await;
    assert_eq!(status, 200, "{ticket}");
    assert_eq!(ticket["host"], "carl");

    // carl appearing offline is no longer named, nor joined
    let hidden = json!({"accept_requests": true, "appear_offline": true});
    call(&hub, &carl, "PUT", "/v1/friends/settings", Some(hidden)).await;
    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(seen["presence"], json!({"state": "guest", "host": ""}));
    assert_eq!(seen["joinable"], false);
    // nor is carl once he blocked alex
    let visible = json!({"accept_requests": true, "appear_offline": false});
    call(&hub, &carl, "PUT", "/v1/friends/settings", Some(visible)).await;
    let block = format!("/v1/friends/blocks/{}", alex.id);
    assert_eq!(call(&hub, &carl, "PUT", &block, None).await.0, 204);
    let seen = friend(&view(&hub, &alex).await, "bea").clone();
    assert_eq!(seen["presence"], json!({"state": "guest", "host": ""}));
}

#[tokio::test]
async fn requests_are_limited_per_account() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    for n in 0..20 {
        assert_eq!(ask(&hub, &alex, &format!("nobody{n}")).await.0, 404);
    }
    let response = hub
        .send(
            "POST",
            "/v1/friends/requests",
            PEER,
            Some(&alex.token),
            Some(json!({"name": "nobody"})),
        )
        .await;
    assert_eq!(response.status(), 429);
    assert!(response.headers().contains_key("retry-after"));
}

#[tokio::test]
async fn a_request_to_a_habitant_waits_as_one_to_a_player_that_never_answers() {
    let hub = TestHub::start().await;
    let alex = new_player(&hub, "alex").await;
    let bea = new_player(&hub, "bea").await;
    let habitant = rustcraft_habitants::population()[0].name.clone();

    // sent, in any case of its name, with an account id as any player's
    let (status, outcome) = ask(&hub, &alex, &habitant.to_uppercase()).await;
    assert_eq!(status, 200, "{outcome}");
    assert_eq!(outcome["outcome"], "sent");
    assert_eq!(outcome["player"]["name"], habitant.as_str());
    let account: Uuid = outcome["player"]["account"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(account.get_version_num(), 4);
    // sent again: still one, the same id; shown among those sent, the latest first
    let (_, again) = ask(&hub, &alex, &habitant).await;
    assert_eq!(again, outcome);
    ask(&hub, &alex, "bea").await;
    let view_alex = view(&hub, &alex).await;
    assert_eq!(names(&view_alex["outgoing"]), ["bea", habitant.as_str()]);
    assert_eq!(
        view_alex["outgoing"][1]["player"]["account"],
        account.to_string()
    );
    assert!(names(&view_alex["friends"]).is_empty());
    // another sees the same id for it
    let (_, from_bea) = ask(&hub, &bea, &habitant).await;
    assert_eq!(from_bea["player"]["account"], account.to_string());

    // never accepted: no relation, nothing to accept from it
    let accept = format!("/v1/friends/requests/{account}/accept");
    assert_eq!(call(&hub, &alex, "POST", &accept, None).await.0, 404);
    let friendships: i64 = sqlx::query_scalar("SELECT count(*) FROM friendships")
        .fetch_one(&hub.state.db)
        .await
        .unwrap();
    assert_eq!(friendships, 0);

    // cancelled by its sender, as any
    let path = format!("/v1/friends/requests/{account}");
    assert_eq!(call(&hub, &alex, "DELETE", &path, None).await.0, 204);
    assert_eq!(names(&view(&hub, &alex).await["outgoing"]), ["bea"]);
    assert_eq!(
        names(&view(&hub, &bea).await["outgoing"]),
        [habitant.as_str()]
    );

    // an account of a habitant's name, made before the names were kept, is the one asked
    let other = rustcraft_habitants::population()[1].name.clone();
    let held = Uuid::new_v4();
    sqlx::query("INSERT INTO accounts (id, username, display_name) VALUES ($1, $2, $2)")
        .bind(held)
        .bind(&other)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let (status, outcome) = ask(&hub, &alex, &other).await;
    assert_eq!(status, 200, "{outcome}");
    assert_eq!(outcome["player"]["account"], held.to_string());
    // and suspended, it hides the habitant
    sqlx::query("UPDATE accounts SET status = 'suspended' WHERE id = $1")
        .bind(held)
        .execute(&hub.state.db)
        .await
        .unwrap();
    let (status, _) = ask(&hub, &bea, &other).await;
    assert_eq!(status, 404);
}
