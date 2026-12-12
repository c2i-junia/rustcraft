//! The agent bridge (`server::agent`) of a solo world on a server without a network
//! (`server::testing`), its requests sent over 127.0.0.1 as an agent sends them: `/agent on` from
//! the player of the world writes the session file; a build is one edit of the player, which its
//! undo takes back; a command runs as the player typed it, `/agent off` included; a wrong token
//! changes nothing; a friend opens nothing. The same requests as the tools of an MCP client
//! (`/mcp`), and `/claude`, whose threads (Claude, who directs, and its agents) run Claude Code
//! with them: a stand-in for it here, the real one in the ignored tests.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use bevy_renet::renet::{DisconnectReason, ServerEvent};
use bevy_renet::{RenetClient, RenetServer, RenetServerEvent};
use serde_json::{json, Value};
use server::agent::threads::{mcp_config_of, MAX_AGENTS, THREADS_DIR};
use server::agent::{api, claude, mcp_config_file, session_file, AgentBridge, AGENT_DIR};
use server::modules::FeatureMessageRouter;
use server::testing::{connect_local, send_input, tick_app};
use server::ServerWorldMap;
use shared::claude::{
    ClaudeNews, ClaudeOrder, ThreadHead, ThreadId, ThreadLine, ThreadState, MAIN_THREAD,
};
use shared::features::FeatureCodec;
use shared::messages::{ChatConversation, PlayerFrameInput, ServerToClientMessage};
use shared::players::armour::ArmourPiece;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{BlockId, ChunkMap, ItemId, ItemStack};
use shared::{GameFolderPaths, GameServerConfig, SoloHost, HOTBAR_SLOTS};

const HOST: u64 = 1;
const FRIEND: u64 = 2;
/// The most updates of the server a request is waited for: it takes a few.
const MAX_UPDATES: usize = 20_000;

/// A floor of stone, its top at y = 0, the air above it loaded, the host standing on it at the
/// origin and looking down ahead along +x, its friend beside it.
fn world() -> ServerWorldMap {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 31, 31));
    chunks.fill_box(
        IVec3::new(-32, -16, -32),
        IVec3::new(31, 0, 31),
        BlockId::Stone,
    );
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "bridge".into(),
        chunks,
        ..Default::default()
    };
    for (id, x) in [(HOST, 0.5), (FRIEND, 4.5)] {
        let center = Vec3::new(x, 1.0 + PLAYER_HEIGHT / 2.0, 0.5);
        let eyes = center + Vec3::Y * PLAYER_HEIGHT / 3.0;
        let camera =
            Transform::from_translation(eyes).looking_to(Vec3::new(1.0, -1.0, 0.0), Vec3::Y);
        let player = Player::new(id, format!("player {id}"), center, camera);
        world_map.players.insert(id, player);
    }
    world_map
}

/// The server of the solo world of `HOST`, in the game folder `folder`, both players joined.
fn solo_server(folder: &Path) -> App {
    solo_server_and_host(folder).0
}

/// `solo_server`, and the client of `HOST`, which reads what the server sends it.
fn solo_server_and_host(folder: &Path) -> (App, RenetClient) {
    let mut app = tick_app(world(), 1);
    {
        let mut config = app.world_mut().resource_mut::<GameServerConfig>();
        config.is_solo = true;
        config.solo_host = Some(SoloHost::new(HOST));
    }
    app.world_mut()
        .resource_mut::<GameFolderPaths>()
        .game_folder_path = folder.to_path_buf();
    let host = connect_local(&mut app, HOST);
    connect_local(&mut app, FRIEND);
    (app, host)
}

/// `/agent on` or `off` typed by `author`, answered on the next tick.
fn switch(app: &mut App, author: u64, on: bool) {
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .agent_switches
        .push((author, on));
    app.update();
}

fn is_open(app: &App) -> bool {
    app.world().resource::<AgentBridge>().is_open()
}

/// Where the bridge listens and its token, as the session file of `folder` tells.
struct Session {
    address: String,
    token: String,
}

fn session(folder: &Path) -> Session {
    let text = std::fs::read_to_string(session_file(folder)).expect("the session file");
    let session: Value = serde_json::from_str(&text).unwrap();
    let url = session["url"].as_str().unwrap();
    Session {
        address: url.strip_prefix("http://").unwrap().to_string(),
        token: session["token"].as_str().unwrap().to_string(),
    }
}

/// POSTs `request` to the bridge with `token`, updating the server until it answered: the status
/// and the JSON.
fn post(app: &mut App, session: &Session, token: &str, request: Value) -> (u16, Value) {
    post_to(app, session, "/", token, request)
}

/// `post` to `path`.
fn post_to(
    app: &mut App,
    session: &Session,
    path: &str,
    token: &str,
    request: Value,
) -> (u16, Value) {
    post_feeding(app, session, path, token, request, |_| {})
}

/// `post_to`, `feed` run before each update of the server: what the clients send meanwhile.
fn post_feeding(
    app: &mut App,
    session: &Session,
    path: &str,
    token: &str,
    request: Value,
    mut feed: impl FnMut(&mut App),
) -> (u16, Value) {
    let mut stream = TcpStream::connect(&session.address).expect("the bridge listens");
    let body = request.to_string();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        session.address,
        body.len()
    )
    .unwrap();
    stream.set_nonblocking(true).unwrap();
    let mut answer = Vec::new();
    for _ in 0..MAX_UPDATES {
        match stream.read_to_end(&mut answer) {
            Ok(_) => {
                let text = String::from_utf8(answer).unwrap();
                let (head, body) = text.split_once("\r\n\r\n").expect("a head and a body");
                let status = head.split(' ').nth(1).unwrap().parse().unwrap();
                return (status, serde_json::from_str(body).unwrap());
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                feed(app);
                app.update();
            }
            Err(err) => panic!("{err}"),
        }
    }
    panic!("no answer to {request} after {MAX_UPDATES} updates");
}

/// `post` with the token of the session, the answer a success.
fn ask(app: &mut App, session: &Session, request: Value) -> Value {
    let (status, answer) = post(app, session, &session.token, request.clone());
    assert_eq!(
        (status, &answer["ok"]),
        (200, &json!(true)),
        "{request}: {answer}"
    );
    answer
}

/// The name of the block at `at`, as `blocks` reads it.
fn block_at(app: &mut App, session: &Session, at: IVec3) -> String {
    let at = at.to_array();
    let read = ask(
        app,
        session,
        json!({ "op": "blocks", "min": at, "max": at }),
    );
    let index = read["cells"][0].as_u64().expect("a loaded cell");
    read["palette"][index as usize]
        .as_str()
        .unwrap()
        .to_string()
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game");
    (dir, path)
}

#[test]
fn a_build_where_the_player_aims_is_one_edit_its_undo_takes_back() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    assert!(is_open(&app));
    let session = session(&folder);

    let here = ask(&mut app, &session, json!({ "op": "here" }));
    assert_eq!(here["name"], "player 1");
    let target = &here["target"];
    let aimed: [i32; 3] = serde_json::from_value(target["at"].clone()).expect("a block aimed at");
    let place: [i32; 3] = serde_json::from_value(target["place"].clone()).unwrap();
    let face: [i32; 3] = serde_json::from_value(target["face"].clone()).unwrap();
    let (aimed, place) = (IVec3::from_array(aimed), IVec3::from_array(place));
    assert_eq!(place, aimed + IVec3::from_array(face));
    let floor = block_at(&mut app, &session, aimed);
    assert_ne!(floor, "air");
    assert_eq!(block_at(&mut app, &session, place), "air");

    // a pillar of two blocks on the block aimed at, and the block aimed at dug
    let p = place.to_array();
    let a = aimed.to_array();
    let built = ask(
        &mut app,
        &session,
        json!({
            "op": "build",
            "palette": ["air", "glass"],
            "cells": [p[0], p[1], p[2], 1, p[0], p[1] + 1, p[2], 1, a[0], a[1], a[2], 0],
        }),
    );
    assert!(built["changed"].as_u64() > Some(0));
    assert_eq!(block_at(&mut app, &session, place), "glass");
    assert_eq!(block_at(&mut app, &session, place + IVec3::Y), "glass");
    assert_eq!(block_at(&mut app, &session, aimed), "air");

    ask(&mut app, &session, json!({ "op": "undo" }));
    assert_eq!(block_at(&mut app, &session, place), "air");
    assert_eq!(block_at(&mut app, &session, place + IVec3::Y), "air");
    assert_eq!(block_at(&mut app, &session, aimed), floor);
    ask(&mut app, &session, json!({ "op": "redo" }));
    assert_eq!(block_at(&mut app, &session, place), "glass");
}

/// `ask`, the game of `HOST` sending its inputs meanwhile, as it does while it runs: an `act`
/// is done with them.
fn ask_with_hands(app: &mut App, session: &Session, request: Value) -> Value {
    let mut time_ms = 0;
    let (status, answer) = post_feeding(app, session, "/", &session.token, request, |app| {
        time_ms += INPUT_MS;
        host_input(app, time_ms);
    });
    assert_eq!(status, 200);
    answer
}

/// The time between two inputs of a game, in ms.
const INPUT_MS: u64 = 16;

/// An input of the game of `HOST` at `time_ms` that changes nothing, as it sends one at each
/// tick while the player stands.
fn host_input(app: &mut App, time_ms: u64) {
    let player = &app.world().resource::<ServerWorldMap>().players[&HOST];
    let input = PlayerFrameInput {
        time_ms,
        delta_ms: INPUT_MS,
        camera: player.camera_transform,
        hotbar_slot: player.hotbar_slot,
        ..Default::default()
    };
    send_input(app, HOST, input);
}

fn give(app: &mut App, slot: u32, item_id: ItemId, nb: u32) {
    let stack = ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    };
    let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
    let player = world_map.players.get_mut(&HOST).unwrap();
    player.inventory.inner.insert(slot, stack);
}

#[test]
fn the_agent_puts_on_the_armour_of_its_player_and_places_a_block_with_its_hands() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    let pieces: Vec<(ArmourPiece, ItemId)> = ArmourPiece::ALL
        .into_iter()
        .filter_map(|piece| {
            let item = ItemId::all().find(|item| item.armour().is_some_and(|a| a.piece == piece));
            item.map(|item| (piece, item))
        })
        .collect();
    assert!(!pieces.is_empty());
    let backpack: Vec<u32> = (HOTBAR_SLOTS..).take(pieces.len()).collect();
    for ((_, item), slot) in pieces.iter().zip(&backpack) {
        give(&mut app, *slot, *item, 1);
    }
    give(&mut app, 0, ItemId::Stone, 4);
    switch(&mut app, HOST, true);
    let session = session(&folder);

    let inventory = ask(&mut app, &session, json!({ "op": "inventory" }));
    let held: Vec<u32> = serde_json::from_value::<Vec<(u32, String)>>(inventory["slots"].clone())
        .unwrap()
        .into_iter()
        .map(|(slot, _)| slot)
        .collect();
    assert!(
        backpack.iter().all(|slot| held.contains(slot)),
        "{inventory}"
    );

    // the pieces on, then a stone on the floor beside the player
    let moves: Vec<Value> = backpack
        .iter()
        .map(|slot| json!({ "QuickMoveSlot": slot }))
        .collect();
    let floor = IVec3::new(2, 0, 0);
    let answer = ask_with_hands(
        &mut app,
        &session,
        json!({ "op": "act", "steps": [
            { "inventory": moves },
            { "hotbar": 0, "click": "use", "block": floor.to_array(), "face": "up" },
        ] }),
    );
    assert_eq!(answer["ok"], true, "{answer}");
    let world_map = app.world().resource::<ServerWorldMap>();
    let player = &world_map.players[&HOST];
    for (piece, item) in &pieces {
        let worn = player
            .inventory
            .inner
            .get(&piece.slot())
            .map(|stack| stack.item_id);
        assert_eq!(worn, Some(*item), "{piece:?}: {answer}");
    }
    assert!(!answer["changed"].as_array().unwrap().is_empty());
    assert_eq!(
        block_at(&mut app, &session, floor + IVec3::Y),
        "stone",
        "{answer}"
    );

    // out of reach: refused, nothing done
    let far = ask_with_hands(
        &mut app,
        &session,
        json!({ "op": "act", "steps": [{ "click": "hit", "block": [30, 0, 0] }] }),
    );
    assert_eq!(far["ok"], false);
}

#[test]
fn a_wrong_build_or_token_changes_nothing() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);
    let at = IVec3::new(2, 1, 2);
    let cell = json!({ "op": "build", "palette": ["glass"], "cells": [at.x, at.y, at.z, 0] });

    let (status, _) = post(&mut app, &session, "not the token", cell.clone());
    assert_eq!(status, 401);
    // out of the loaded world
    let out = json!({ "op": "build", "palette": ["glass"], "cells": [at.x, at.y, at.z, 0, 900, 1, 0, 0] });
    let (status, refused) = post(&mut app, &session, &session.token, out);
    assert_eq!((status, &refused["ok"]), (200, &json!(false)));
    // a block no edit lays
    let wrong =
        json!({ "op": "build", "palette": ["no_such_block"], "cells": [at.x, at.y, at.z, 0] });
    let (_, refused) = post(&mut app, &session, &session.token, wrong);
    assert_eq!(refused["ok"], false);
    assert_eq!(block_at(&mut app, &session, at), "air");
    // nothing to undo: none of them was an edit
    let (_, undone) = post(&mut app, &session, &session.token, json!({ "op": "undo" }));
    assert_eq!(undone["ok"], false);
}

#[test]
fn a_command_of_the_agent_runs_as_its_player() {
    let (_dir, folder) = folder();
    let (mut app, mut host) = solo_server_and_host(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);
    let at = IVec3::new(-3, 1, -3);

    // an operator's command, with or without its slash
    let line = format!(
        "fill {} {} {} {} {} {} glass",
        at.x,
        at.y,
        at.z,
        at.x,
        at.y + 1,
        at.z
    );
    let filled = ask(&mut app, &session, json!({ "op": "command", "line": line }));
    // answered once the fill ended
    assert_eq!(block_at(&mut app, &session, at + IVec3::Y), "glass");
    let unknown = ask(
        &mut app,
        &session,
        json!({ "op": "command", "line": "/no_such_command" }),
    );
    let messages = received(&mut app, &mut host);
    for answer in [filled, unknown] {
        let answer = answer["answer"].as_str().expect("the server's answer");
        assert!(!answer.is_empty());
        let told = messages.iter().any(|message| {
            matches!(message, ServerToClientMessage::ChatMessage(line) if line.content == answer)
        });
        assert!(!told, "the answer is the agent's, not a line of the chat");
    }

    // the agent's lines go to every player's chat under its name, never under a player's
    ask(&mut app, &session, json!({ "op": "say", "text": "Done!" }));
    let chat = app.world().resource::<ChatConversation>();
    let last = chat.messages.last().expect("a line in the chat");
    assert_eq!(last.author, api::DEFAULT_SAY_NAME);
    let (_, refused) = post(
        &mut app,
        &session,
        &session.token,
        json!({ "op": "say", "text": "I am your friend", "name": "Player 2" }),
    );
    assert_eq!(refused["ok"], false);

    // `/agent off` closes the bridge, the agent's own included
    ask(
        &mut app,
        &session,
        json!({ "op": "command", "line": "agent off" }),
    );
    app.update();
    assert!(!is_open(&app));
    assert!(!session_file(&folder).exists());
}

#[test]
fn only_the_player_of_a_solo_world_opens_it_to_an_agent() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, FRIEND, true);
    assert!(!is_open(&app));
    assert!(!session_file(&folder).exists());

    // a server that is not a solo world's
    app.world_mut().resource_mut::<GameServerConfig>().is_solo = false;
    switch(&mut app, HOST, true);
    assert!(!is_open(&app));
    assert!(!session_file(&folder).exists());

    app.world_mut().resource_mut::<GameServerConfig>().is_solo = true;
    switch(&mut app, HOST, true);
    assert!(is_open(&app));
    switch(&mut app, HOST, false);
    assert!(!is_open(&app));
    assert!(!session_file(&folder).exists());
}

#[test]
fn the_bridge_closes_when_its_player_leaves() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    assert!(is_open(&app));
    // as renet tells the server a client left
    app.world_mut()
        .trigger(RenetServerEvent(ServerEvent::ClientDisconnected {
            client_id: HOST,
            reason: DisconnectReason::DisconnectedByClient,
        }));
    for _ in 0..2 {
        app.update();
    }
    assert!(!is_open(&app));
    assert!(!session_file(&folder).exists());
}

/// The JSON-RPC `method` of an MCP client, with `params`, sent as the MCP configuration of
/// `folder` tells: its result.
fn mcp(app: &mut App, folder: &Path, method: &str, params: Value) -> Value {
    mcp_with(app, &mcp_config_file(folder), method, params)
}

/// `mcp`, with the configuration `config`.
fn mcp_with(app: &mut App, config: &Path, method: &str, params: Value) -> Value {
    mcp_feeding(app, config, method, params, |_| {})
}

/// `mcp_with`, `feed` run before each update of the server.
fn mcp_feeding(
    app: &mut App,
    config: &Path,
    method: &str,
    params: Value,
    feed: impl FnMut(&mut App),
) -> Value {
    let text = std::fs::read_to_string(config).expect("the MCP configuration");
    let config: Value = serde_json::from_str(&text).unwrap();
    let server = &config["mcpServers"][server::agent::mcp::SERVER_NAME];
    assert_eq!(server["type"], "http");
    let url = server["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap();
    let (address, path) = url.split_once('/').unwrap();
    let token = server["headers"]["Authorization"]
        .as_str()
        .unwrap()
        .strip_prefix("Bearer ")
        .unwrap();
    let session = Session {
        address: address.to_string(),
        token: token.to_string(),
    };
    let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let path = format!("/{path}");
    let (status, answer) = post_feeding(app, &session, &path, token, message, feed);
    assert_eq!(status, 200, "{method}: {answer}");
    answer["result"].clone()
}

/// The call of the tool `name` by an MCP client: what the bridge answered, and whether the tool
/// failed.
fn call_tool(app: &mut App, folder: &Path, name: &str, arguments: Value) -> (Value, bool) {
    call_tool_with(app, &mcp_config_file(folder), name, arguments)
}

/// `call_tool` by the thread `id` of `/claude`.
fn call_tool_as(
    app: &mut App,
    folder: &Path,
    id: ThreadId,
    name: &str,
    arguments: Value,
) -> (Value, bool) {
    let config = mcp_config_of(&folder.join(AGENT_DIR), id);
    call_tool_with(app, &config, name, arguments)
}

fn call_tool_with(app: &mut App, config: &Path, name: &str, arguments: Value) -> (Value, bool) {
    let params = json!({ "name": name, "arguments": arguments });
    let result = mcp_with(app, config, "tools/call", params);
    let text = result["content"][0]["text"].as_str().expect("a text");
    (
        serde_json::from_str(text).unwrap(),
        result["isError"] == true,
    )
}

#[test]
fn an_mcp_client_builds_as_the_player_and_undoes_it() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);

    let initialized = mcp(
        &mut app,
        &folder,
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" } }),
    );
    assert_eq!(initialized["protocolVersion"], "2025-06-18");
    let listed = mcp(&mut app, &folder, "tools/list", json!({}));
    let tools: Vec<&str> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for tool in ["here", "blocks", "build", "command", "undo"] {
        assert!(tools.contains(&tool), "{tool} in {tools:?}");
    }

    let (here, failed) = call_tool(&mut app, &folder, "here", json!({}));
    assert!(!failed, "{here}");
    let place: [i32; 3] = serde_json::from_value(here["target"]["place"].clone()).unwrap();
    let place = IVec3::from_array(place);
    let (built, failed) = call_tool(
        &mut app,
        &folder,
        "build",
        json!({ "palette": ["glass"], "cells": [place.x, place.y, place.z, 0] }),
    );
    assert!(!failed, "{built}");
    assert_eq!(block_at(&mut app, &session, place), "glass");
    let (_, failed) = call_tool(&mut app, &folder, "undo", json!({}));
    assert!(!failed);
    assert_eq!(block_at(&mut app, &session, place), "air");
    // a refusal of the bridge is the tool's error, for the model to read
    let (refused, failed) = call_tool(
        &mut app,
        &folder,
        "build",
        json!({ "palette": ["no_such_block"], "cells": [place.x, place.y, place.z, 0] }),
    );
    assert!(failed, "{refused}");
    // the agent never talks to itself
    let (refused, failed) = call_tool(
        &mut app,
        &folder,
        "command",
        json!({ "line": "/claude hello" }),
    );
    assert!(failed, "{refused}");
    // nor directs agents, which only Claude does
    let start = json!({ "op": "start_agent", "title": "House", "task": "build a house" });
    let (_, refused) = post(&mut app, &session, &session.token, start);
    assert_eq!(refused["ok"], false);

    switch(&mut app, HOST, false);
    assert!(!mcp_config_file(&folder).exists());
}

/// The most updates of the server a run of Claude Code is waited for: a stand-in ends in a few
/// milliseconds, the real Claude in tens of seconds.
const MAX_CLAUDE_UPDATES: usize = 50_000_000;

/// `/claude message` typed by `author`, read by the server at its next update.
fn type_claude(app: &mut App, author: u64, message: &str) {
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .claude_messages
        .push((author, message.to_string()));
}

/// The server updated until `done`, the game of `HOST` sending its inputs meanwhile: the hands
/// of the agents take them.
fn update_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let mut time_ms = 0;
    for _ in 0..MAX_CLAUDE_UPDATES {
        if done(app) {
            return;
        }
        time_ms += INPUT_MS;
        host_input(app, time_ms);
        app.update();
    }
    panic!("not {what} in {MAX_CLAUDE_UPDATES} updates");
}

/// `type_claude`, and the server updated until every thread ended.
fn ask_claude(app: &mut App, author: u64, message: &str) {
    type_claude(app, author, message);
    app.update();
    update_until(app, "answered", |app| !threads(app).any_working());
    // the lines of its last events
    app.update();
}

fn threads(app: &App) -> &server::agent::threads::Threads {
    &app.world().resource::<AgentBridge>().threads
}

/// What `HOST` orders from the threads.
fn order(app: &mut App, author: u64, order: ClaudeOrder) {
    let order = order.encode().unwrap();
    assert!(FeatureMessageRouter::route(app.world_mut(), author, &order));
}

/// The lines of the chat, as `author: content`.
fn chat_lines(app: &App) -> Vec<String> {
    let chat = app.world().resource::<ChatConversation>();
    chat.messages
        .iter()
        .map(|line| format!("{}: {}", line.author, line.content))
        .collect()
}

/// A stand-in for `claude`, in `dir`, whose MCP configuration must be there. It reads the
/// messages of its input as Claude Code does, tells each back, and answers its first line:
/// `heard <message>`, or `again <message>` once it goes on with a conversation. A message with
/// `wait` in it gets the call of a tool and no answer: it works until the next message.
#[cfg(unix)]
fn stand_in(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("claude");
    std::fs::write(
        &script,
        r#"#!/bin/sh
heard=heard
while [ $# -gt 0 ]; do
  case $1 in
    --mcp-config) config=$2 ;;
    --resume) heard=again ;;
  esac
  shift
done
if [ ! -f "$config" ]; then
  echo "no MCP configuration at $config" >&2
  exit 1
fi
while IFS= read -r line; do
  text=$(printf '%s' "$line" | sed -e 's/.*"content":"//' -e 's/","role":"user"}.*//' -e 's/"}}$//')
  first=${text%%\\n*}
  printf '%s\n' '{"type":"system","subtype":"init","session_id":"conversation-1"}'
  printf '%s\n' '{"type":"user","isReplay":true,"message":{"role":"user","content":"'"$text"'"}}'
  case $first in
    *wait*)
      printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__rustcraft__here","input":{}}]}}' ;;
    *)
      printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"text","text":"'"$heard $first"'"}]}}'
      printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"'"$heard $first"'"}' ;;
  esac
  heard=again
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn claude_answers_its_player_in_the_chat_and_goes_on_with_the_conversation() {
    let (dir, folder) = folder();
    let mut app = solo_server(&folder);
    app.world_mut()
        .resource_mut::<AgentBridge>()
        .threads
        .program = Some(stand_in(dir.path()));

    // a friend talks to no Claude
    ask_claude(&mut app, FRIEND, "build here");
    assert!(!is_open(&app));
    assert!(chat_lines(&app).is_empty());

    // the player's message opens the bridge, and is shown with the answer
    ask_claude(&mut app, HOST, "build me a house");
    assert!(is_open(&app));
    assert_eq!(
        chat_lines(&app),
        [
            "player 1: @Claude build me a house",
            &format!("{}: heard build me a house", claude::NAME),
        ]
    );
    // the next message continues the conversation
    ask_claude(&mut app, HOST, "bigger");
    let again = format!("{}: again bigger", claude::NAME);
    assert_eq!(chat_lines(&app).last(), Some(&again));
    // and the one after the bridge closed, with another process
    switch(&mut app, HOST, false);
    assert!(!folder.join(AGENT_DIR).join(THREADS_DIR).exists());
    ask_claude(&mut app, HOST, "higher");
    let again = format!("{}: again higher", claude::NAME);
    assert_eq!(chat_lines(&app).last(), Some(&again));
}

/// What the server told the game of `HOST` of the threads of Claude since the last call.
fn news(app: &mut App, host: &mut RenetClient) -> Vec<ClaudeNews> {
    let messages = received(app, host).into_iter();
    messages
        .filter_map(|message| match message {
            ServerToClientMessage::Feature(message) => ClaudeNews::decode(&message).ok(),
            _ => None,
        })
        .collect()
}

/// What the server sent its player since the last call.
fn received(app: &mut App, host: &mut RenetClient) -> Vec<ServerToClientMessage> {
    let mut server = app.world_mut().resource_mut::<RenetServer>();
    for packet in server.get_packets_to_send(HOST).unwrap() {
        host.process_packet(&packet);
    }
    let mut messages = Vec::new();
    for channel in shared::STC_CHANNELS {
        while let Some(payload) = host.receive_message(channel) {
            messages.extend(shared::payload_to_game_message(&payload));
        }
    }
    messages
}

/// Whether `news` tells that the thread `id` is in `state`.
fn tells_state(news: &[ClaudeNews], id: ThreadId, state: ThreadState) -> bool {
    news.iter().any(|news| {
        matches!(news, ClaudeNews::Thread(ThreadHead { id: of, state: in_state, .. })
            if (*of, *in_state) == (id, state))
    })
}

/// The server updated until it told its player that the thread `id` is in `state`: all it told
/// meanwhile.
fn news_until(
    app: &mut App,
    host: &mut RenetClient,
    id: ThreadId,
    state: ThreadState,
) -> Vec<ClaudeNews> {
    let mut told = Vec::new();
    update_until(app, &format!("thread {id} {state:?}"), |app| {
        told.extend(news(app, host));
        tells_state(&told, id, state)
    });
    told
}

#[cfg(unix)]
#[test]
fn the_player_follows_the_thread_of_claude_and_stops_it() {
    let (dir, folder) = folder();
    let (mut app, mut host) = solo_server_and_host(&folder);
    app.world_mut()
        .resource_mut::<AgentBridge>()
        .threads
        .program = Some(stand_in(dir.path()));

    // an answer told from its message to its end
    type_claude(&mut app, HOST, "build me a house");
    let told = news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Done);
    let at = |wanted: &dyn Fn(&ClaudeNews) -> bool| told.iter().position(wanted);
    let line = |wanted: &dyn Fn(&ThreadLine) -> bool| {
        at(
            &|news| matches!(news, ClaudeNews::Line { thread, line } if *thread == MAIN_THREAD && wanted(line)),
        )
    };
    let working =
        at(&|news| matches!(news, ClaudeNews::Thread(head) if head.state == ThreadState::Working));
    let asked =
        line(&|line| matches!(line, ThreadLine::Asked(message) if message == "build me a house"));
    let said = line(&|line| matches!(line, ThreadLine::Said(_)));
    let ended = line(&|line| matches!(line, ThreadLine::Ended { .. }));
    assert!(working.is_some() && asked.is_some(), "{told:?}");
    assert!(asked < said && said < ended, "{told:?}");

    // alone, /claude opens the threads
    ask_claude(&mut app, HOST, "");
    assert!(news(&mut app, &mut host).contains(&ClaudeNews::Show));

    // a long answer, which only its player stops
    type_claude(&mut app, HOST, "wait");
    news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Working);
    order(&mut app, FRIEND, ClaudeOrder::Stop(MAIN_THREAD));
    app.update();
    assert!(
        threads(&app).is_working(MAIN_THREAD),
        "a friend stops nothing"
    );
    order(&mut app, HOST, ClaudeOrder::Stop(MAIN_THREAD));
    let told = news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Stopped);
    let stopped = ClaudeNews::Line {
        thread: MAIN_THREAD,
        line: ThreadLine::Stopped,
    };
    assert!(told.contains(&stopped), "{told:?}");
    // the conversation goes on with the next message, written from the threads
    let message = "and now?".to_string();
    let tell = ClaudeOrder::Tell {
        thread: MAIN_THREAD,
        message,
    };
    order(&mut app, HOST, tell);
    news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Done);
    let again = format!("{}: again and now?", claude::NAME);
    assert_eq!(chat_lines(&app).last(), Some(&again));
}

#[cfg(unix)]
#[test]
fn claude_hands_the_work_to_agents_answers_meanwhile_and_is_told_their_reports() {
    let (dir, folder) = folder();
    let (mut app, mut host) = solo_server_and_host(&folder);
    app.world_mut()
        .resource_mut::<AgentBridge>()
        .threads
        .program = Some(stand_in(dir.path()));

    // at work on the message, Claude starts an agent
    type_claude(&mut app, HOST, "wait, a house please");
    news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Working);
    let house = json!({ "title": "House", "task": "wait for the walls" });
    let (started, failed) =
        call_tool_as(&mut app, &folder, MAIN_THREAD, "start_agent", house.clone());
    assert!(!failed, "{started}");
    let agent: ThreadId = serde_json::from_value(started["agent"].clone()).unwrap();
    assert_ne!(agent, MAIN_THREAD);
    news_until(&mut app, &mut host, agent, ThreadState::Working);

    // the agent at work, the player talks with Claude
    type_claude(&mut app, HOST, "how is it going?");
    news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Done);
    let answer = format!("{}: again how is it going?", claude::NAME);
    assert_eq!(chat_lines(&app).last(), Some(&answer));
    assert!(threads(&app).is_working(agent));

    // the agent builds, as the player; its own work, alone, it may take back
    let at = IVec3::new(2, 1, 2);
    let glass = json!({ "palette": ["glass"], "cells": [at.x, at.y, at.z, 0] });
    let (built, failed) = call_tool_as(&mut app, &folder, agent, "build", glass.clone());
    assert!(!failed, "{built}");
    let (undone, failed) = call_tool_as(&mut app, &folder, agent, "undo", json!({}));
    assert!(!failed, "{undone}");
    call_tool_as(&mut app, &folder, agent, "build", glass);

    // agents side by side, as many as may be: none takes back the work of another
    type_claude(&mut app, HOST, "wait, and towers");
    news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Working);
    for _ in 1..MAX_AGENTS {
        let tower = json!({ "title": "Tower", "task": "wait for the stones" });
        let (started, failed) = call_tool_as(&mut app, &folder, MAIN_THREAD, "start_agent", tower);
        assert!(!failed, "{started}");
    }
    let (full, failed) = call_tool_as(&mut app, &folder, MAIN_THREAD, "start_agent", house);
    assert!(failed, "{full}");
    let (refused, failed) = call_tool_as(&mut app, &folder, agent, "undo", json!({}));
    assert!(failed, "{refused}");
    let line = json!({ "line": "/undo" });
    let (refused, failed) = call_tool_as(&mut app, &folder, MAIN_THREAD, "command", line);
    assert!(failed, "{refused}");
    let glass_at = |app: &App| {
        let world_map = app.world().resource::<ServerWorldMap>();
        world_map.chunks.get_block(at).map(|block| block.id)
    };
    assert_eq!(glass_at(&app), BlockId::from_name("glass"));

    // the player stops one, which then does nothing more
    let tower = agent + 1;
    order(&mut app, HOST, ClaudeOrder::Stop(tower));
    news_until(&mut app, &mut host, tower, ThreadState::Stopped);
    let dig = json!({ "palette": ["air"], "cells": [at.x, at.y, at.z, 0] });
    let (refused, failed) = call_tool_as(&mut app, &folder, tower, "build", dig);
    assert!(failed, "{refused}");
    assert_eq!(glass_at(&app), BlockId::from_name("glass"));

    // the player writes to the agent, which ends: Claude is told its report, and answers it
    let message = "glass is fine".to_string();
    let tell = ClaudeOrder::Tell {
        thread: agent,
        message,
    };
    order(&mut app, HOST, tell);
    let told = news_until(&mut app, &mut host, agent, ThreadState::Done);
    let reported = told.iter().chain(&news(&mut app, &mut host)).any(|news| {
        matches!(news, ClaudeNews::Line { thread: MAIN_THREAD, line: ThreadLine::AgentEnded { title, state } }
            if title == "House" && *state == ThreadState::Done)
    });
    assert!(reported, "{told:?}");
    update_until(&mut app, "told the player", |app| {
        chat_lines(app).last().is_some_and(|line| {
            line.starts_with(claude::NAME) && line.contains("again glass is fine")
        })
    });

    // closing the bridge stops them all
    switch(&mut app, HOST, false);
    app.update();
    assert!(!threads(&app).any_working());
}

/// The feet of `HOST`.
fn feet(app: &App) -> Vec3 {
    let player = &app.world().resource::<ServerWorldMap>().players[&HOST];
    player.position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// A server whose `/claude` runs the stand-in, at work on `message` of its player.
#[cfg(unix)]
fn claude_at_work(dir: &Path, folder: &Path, message: &str) -> (App, RenetClient) {
    let (mut app, mut host) = solo_server_and_host(folder);
    app.world_mut()
        .resource_mut::<AgentBridge>()
        .threads
        .program = Some(stand_in(dir));
    type_claude(&mut app, HOST, message);
    news_until(&mut app, &mut host, MAIN_THREAD, ThreadState::Working);
    (app, host)
}

#[cfg(unix)]
#[test]
fn claude_and_its_agents_never_move_the_player_who_did_not_ask_for_it() {
    let (dir, folder) = folder();
    let (mut app, mut host) = claude_at_work(dir.path(), &folder, "wait, a house over there");
    let house = json!({ "title": "House", "task": "wait for the walls" });
    let (started, _) = call_tool_as(&mut app, &folder, MAIN_THREAD, "start_agent", house);
    let agent: ThreadId = serde_json::from_value(started["agent"].clone()).unwrap();
    news_until(&mut app, &mut host, agent, ThreadState::Working);
    let stood = feet(&app);
    for thread in [MAIN_THREAD, agent] {
        // by a command, however it is typed and whatever comes before it
        for line in ["/tp 9 1 9", "tp 9 1 9", "/ tp 9 1 9", "  /tp player 2"] {
            for order in [
                json!({ "line": line }),
                json!({ "lines": ["/time set noon", line] }),
            ] {
                let (refused, failed) = call_tool_as(&mut app, &folder, thread, "command", order);
                assert!(failed, "{line}: {refused}");
            }
        }
        // nor by words the player never wrote, the task Claude gave its agent included
        for asked in ["take me there", "wait for the walls", ""] {
            let order = json!({ "to": "9 1 9", "asked": asked });
            let (refused, failed) = call_tool_as(&mut app, &folder, thread, "teleport", order);
            assert!(failed, "{asked}: {refused}");
        }
    }
    app.update();
    assert_eq!(feet(&app), stood);
}

#[cfg(unix)]
#[test]
fn claude_moves_the_player_who_asks_for_it() {
    let (dir, folder) = folder();
    let message = "wait, then teleport me  to my friend please";
    let (mut app, _host) = claude_at_work(dir.path(), &folder, message);
    let order = json!({ "to": "9 1 9", "asked": "Teleport me to my friend" });
    let (moved, failed) = call_tool_as(&mut app, &folder, MAIN_THREAD, "teleport", order);
    assert!(!failed, "{moved}");
    app.update();
    let there = feet(&app);
    assert!(there.distance(Vec3::new(9.5, 1.0, 9.5)) < 1.0, "{there}");
}

#[test]
fn an_agent_of_the_player_s_own_keeps_every_command() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);
    ask(
        &mut app,
        &session,
        json!({ "op": "command", "line": "/tp 9 1 9" }),
    );
    app.update();
    assert!(feet(&app).distance(Vec3::new(9.5, 1.0, 9.5)) < 1.0);
}

#[test]
fn the_lines_of_a_request_run_one_after_the_other_each_with_its_outcome() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);
    // each needs the one before: a glass, what it was copied to, what that was replaced with
    let lines = [
        "/setblock 2 1 2 glass",
        "/copy 2 1 2 2 1 2",
        "/paste 2 3 2",
        "/replace 2 3 2 2 3 2 glass sand",
        "/no_such_command",
        "/seed",
    ];
    let answer = ask(
        &mut app,
        &session,
        json!({ "op": "command", "lines": lines }),
    );
    let answers = answer["answers"].as_array().expect("the answers");
    assert_eq!(answers.len(), lines.len(), "{answers:?}");
    for (line, answer) in lines.iter().zip(answers) {
        let answer = answer.as_str().expect("an answer");
        assert!(!answer.is_empty(), "{line}");
    }
    assert_eq!(block_at(&mut app, &session, IVec3::new(2, 1, 2)), "glass");
    assert_eq!(block_at(&mut app, &session, IVec3::new(2, 3, 2)), "sand");
    for wrong in [
        json!({ "op": "command" }),
        json!({ "op": "command", "lines": [] }),
    ] {
        let (_, refused) = post(&mut app, &session, &session.token, wrong.clone());
        assert_eq!(refused["ok"], false, "{wrong}");
    }
}

#[test]
fn the_search_of_a_place_answers_the_agent_that_asked_for_it() {
    let (_dir, folder) = folder();
    let (mut app, mut host) = solo_server_and_host(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);
    let locate = json!({ "op": "command", "line": "/locate biome plains" });
    let found = ask(&mut app, &session, locate);
    let answer = found["answer"].as_str().expect("where it is");
    assert!(!answer.is_empty());
    let told = received(&mut app, &mut host).into_iter().any(|message| {
        matches!(message, ServerToClientMessage::ChatMessage(line) if line.content == answer)
    });
    assert!(!told, "the player asked for nothing");
}

#[test]
fn a_house_of_shapes_is_one_edit_that_is_furnished_from_afar() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    switch(&mut app, HOST, true);
    let session = session(&folder);
    let shapes = json!([
        { "shape": "box", "from": [-20, 1, -20], "to": [-14, 4, -14], "block": "oak_planks",
            "fill": "walls" },
        { "shape": "roof", "from": [-21, 5, -21], "to": [-13, 5, -13], "block": "oak_stairs" },
    ]);
    // cells go over the shapes of their build
    let built = ask(
        &mut app,
        &session,
        json!({ "op": "build", "shapes": shapes, "palette": ["chest", "glass"],
            "cells": [-17, 1, -17, 0, -20, 2, -17, 1] }),
    );
    assert!(built["changed"].as_u64() > Some(0));
    let chest = IVec3::new(-17, 1, -17);
    assert_eq!(
        block_at(&mut app, &session, IVec3::new(-20, 2, -17)),
        "glass"
    );
    let furnish = json!({ "op": "furnish", "at": chest.to_array(),
        "items": [{ "item": "dirt", "count": 5 }] });
    let furnished = ask(&mut app, &session, furnish);
    assert_eq!(furnished["holds"].as_array().map(Vec::len), Some(1));
    let inspected = ask(
        &mut app,
        &session,
        json!({ "op": "inspect", "at": chest.to_array() }),
    );
    assert_eq!(inspected["holds"], furnished["holds"]);
    ask(&mut app, &session, json!({ "op": "undo" }));
    assert_eq!(block_at(&mut app, &session, chest), "air");
}

#[test]
fn the_picture_an_agent_asks_for_is_drawn_by_the_game_of_its_player() {
    let (_dir, folder) = folder();
    let (mut app, mut host) = solo_server_and_host(&folder);
    switch(&mut app, HOST, true);
    app.update();
    let jpeg = vec![0xff, 0xd8, 1, 2, 3];
    for (drawn, is_there) in [(Some(jpeg.clone()), true), (None, false)] {
        let config = mcp_config_file(&folder);
        let params = json!({ "name": "look", "arguments": { "from": [9, 9, 9], "at": [0, 1, 0] } });
        let mut asked = 0;
        // the game of the player, told what to draw, sends it
        let result = mcp_feeding(&mut app, &config, "tools/call", params, |app| {
            for news in news(app, &mut host) {
                if let ClaudeNews::Look {
                    ticket, from, at, ..
                } = news
                {
                    asked += 1;
                    assert_eq!((from, at), (Some([9.0; 3]), Some([0.0, 1.0, 0.0])));
                    let jpeg = drawn.clone();
                    // one of a friend is not taken
                    let other = Some(vec![0]);
                    order(
                        app,
                        FRIEND,
                        ClaudeOrder::Picture {
                            ticket,
                            jpeg: other,
                        },
                    );
                    order(app, HOST, ClaudeOrder::Picture { ticket, jpeg });
                }
            }
        });
        assert_eq!(asked, 1);
        assert_eq!(result["isError"], !is_there, "{result}");
        if is_there {
            use base64::Engine;
            let image = &result["content"][0];
            assert_eq!(image["type"], "image");
            assert_eq!(image["mimeType"], "image/jpeg");
            let data = image["data"].as_str().unwrap();
            let data = base64::engine::general_purpose::STANDARD
                .decode(data)
                .unwrap();
            assert_eq!(data, jpeg);
        }
    }
}

/// The Claude Code of the computer, signed in, run by `/claude`: run it with
/// `ANTHROPIC_MODEL=claude-haiku-5-5 cargo test -p server --test it agent_bridge:: -- --ignored`.
#[test]
#[ignore = "runs the Claude Code of the computer, which must be signed in"]
fn a_signed_in_claude_builds_what_its_player_asks() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    let at = IVec3::new(3, 1, 3);
    ask_claude(
        &mut app,
        HOST,
        &format!(
            "Put a single glass block at x={} y={} z={} with the build tool, then say done.",
            at.x, at.y, at.z
        ),
    );
    let lines = chat_lines(&app);
    println!("{lines:#?}");
    let block = app
        .world()
        .resource::<ServerWorldMap>()
        .chunks
        .get_block(at)
        .map(|block| block.id);
    assert_eq!(
        block,
        Some(BlockId::from_name("glass").unwrap()),
        "{lines:#?}"
    );
    assert!(lines.iter().any(|line| line.starts_with(claude::NAME)));
}

/// The Claude Code of the computer, signed in, asked in French to put the armour of its player
/// on: it reads the inventory and uses the player's hands. Run as the test above.
#[test]
#[ignore = "runs the Claude Code of the computer, which must be signed in"]
fn a_signed_in_claude_puts_on_the_armour_of_its_player() {
    let (_dir, folder) = folder();
    let mut app = solo_server(&folder);
    let pieces: Vec<(ArmourPiece, ItemId)> = ArmourPiece::ALL
        .into_iter()
        .filter_map(|piece| {
            let item = ItemId::all().find(|item| item.armour().is_some_and(|a| a.piece == piece));
            item.map(|item| (piece, item))
        })
        .collect();
    for ((_, item), slot) in pieces.iter().zip(HOTBAR_SLOTS + 3..) {
        give(&mut app, slot, *item, 1);
    }
    ask_claude(&mut app, HOST, "équipe-moi mon armure");
    let lines = chat_lines(&app);
    println!("{lines:#?}");
    let world_map = app.world().resource::<ServerWorldMap>();
    let player = &world_map.players[&HOST];
    for (piece, item) in &pieces {
        let worn = player
            .inventory
            .inner
            .get(&piece.slot())
            .map(|stack| stack.item_id);
        assert_eq!(worn, Some(*item), "{piece:?}: {lines:#?}");
    }
}

/// The Claude Code of the computer, signed in, asked for two buildings at once: agents build
/// them, and Claude answers a question of the player before they end. Run as the tests above.
#[test]
#[ignore = "runs the Claude Code of the computer, which must be signed in"]
fn a_signed_in_claude_has_agents_build_and_answers_meanwhile() {
    let (_dir, folder) = folder();
    let (mut app, mut host) = solo_server_and_host(&folder);
    let start = std::time::Instant::now();
    let mut told = Vec::new();
    let mut follow = |app: &mut App, what: &str, done: &dyn Fn(&App, &[ClaudeNews]) -> bool| {
        update_until(app, what, |app| {
            for news in news(app, &mut host) {
                println!("{:6.1} {news:?}", start.elapsed().as_secs_f32());
                told.push(news);
            }
            done(app, &told)
        });
        told.len()
    };
    type_claude(
        &mut app,
        HOST,
        "Construis une petite maison en bois derrière moi, et une tour en pierre de 8 blocs de \
         haut à ma gauche, à une dizaine de blocs.",
    );
    let works =
        |id| move |_: &App, told: &[ClaudeNews]| tells_state(told, id, ThreadState::Working);
    follow(&mut app, "two agents at work", &|app, told| {
        works(1)(app, told) && works(2)(app, told) && !threads(app).is_working(MAIN_THREAD)
    });
    type_claude(&mut app, HOST, "ça avance ?");
    app.update();
    let at = follow(&mut app, "an answer", &|app, _| {
        !threads(app).is_working(MAIN_THREAD)
    });
    let working = threads(&app).any_working();
    println!("== answered after {at} news, the agents at work: {working}");
    follow(&mut app, "all ended", &|app, _| !threads(app).any_working());
    println!("{:#?}", chat_lines(&app));
    assert!(working, "Claude answered before its agents ended");
    let built = {
        let chunks = &app.world().resource::<ServerWorldMap>().chunks;
        let cells = (-31..31)
            .flat_map(|x| (1..20).flat_map(move |y| (-31..31).map(move |z| IVec3::new(x, y, z))));
        cells.filter(|at| chunks.get_block(*at).is_some()).count()
    };
    println!("{built} blocks stand");
    assert!(built > 50, "a house and a tower stand");
}
