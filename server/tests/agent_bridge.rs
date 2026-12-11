//! The agent bridge (`server::agent`) of a solo world on a server without a network
//! (`server::testing`), its requests sent over 127.0.0.1 as an agent sends them: `/agent on` from
//! the player of the world writes the session file; a build is one edit of the player, which its
//! undo takes back; a command runs as the player typed it, `/agent off` included; a wrong token
//! changes nothing; a friend opens nothing.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use bevy_renet::renet::{DisconnectReason, ServerEvent};
use bevy_renet::RenetServerEvent;
use serde_json::{json, Value};
use server::agent::{api, session_file, AgentBridge};
use server::testing::{connect_local, tick_app};
use server::ServerWorldMap;
use shared::messages::ChatConversation;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{BlockId, ChunkMap};
use shared::{GameFolderPaths, GameServerConfig, SoloHost};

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
    let mut app = tick_app(world(), 1);
    {
        let mut config = app.world_mut().resource_mut::<GameServerConfig>();
        config.is_solo = true;
        config.solo_host = Some(SoloHost::new(HOST));
    }
    app.world_mut()
        .resource_mut::<GameFolderPaths>()
        .game_folder_path = folder.to_path_buf();
    connect_local(&mut app, HOST);
    connect_local(&mut app, FRIEND);
    app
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
    let mut stream = TcpStream::connect(&session.address).expect("the bridge listens");
    let body = request.to_string();
    write!(
        stream,
        "POST / HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\n\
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
            Err(err) if err.kind() == ErrorKind::WouldBlock => app.update(),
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
    let mut app = solo_server(&folder);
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
    ask(&mut app, &session, json!({ "op": "command", "line": line }));
    // the fill runs on the world tick after the command
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(block_at(&mut app, &session, at + IVec3::Y), "glass");
    let answer = ask(
        &mut app,
        &session,
        json!({ "op": "command", "line": "/no_such_command" }),
    );
    assert!(
        !answer["answer"].as_str().unwrap().is_empty(),
        "the server's answer"
    );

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
