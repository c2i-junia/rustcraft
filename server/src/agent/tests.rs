use std::sync::mpsc;

use bevy::math::{IVec3, Vec3};
use serde_json::json;
use shared::world::{BlockId, ChunkMap};
use shared::CHUNK_SIZE;

use super::api::*;
use super::http::{answer, parse_head, Call, Head};

const TOKEN: &str = "0123456789abcdef";
const PING: &[u8] = br#"{"op":"ping"}"#;

/// A POST to `/` bearing `token`, if any.
fn post(token: Option<&str>) -> Head {
    Head {
        method: "POST".into(),
        path: "/".into(),
        authorization: token.map(|token| format!("Bearer {token}")),
        ..Default::default()
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

#[test]
fn a_request_head_is_read_whatever_the_case_of_its_headers() {
    let head = parse_head(
        "POST / HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-LENGTH: 12\r\n\
         AUTHORIZATION: Bearer abc\r\nConnection: Close\r\n",
    )
    .unwrap();
    assert_eq!(head.method, "POST");
    assert_eq!(head.path, "/");
    assert_eq!(head.content_length, Some(12));
    assert_eq!(head.authorization.as_deref(), Some("Bearer abc"));
    assert!(head.close);
    assert!(!head.chunked);
    // HTTP/1.0 closes unless it asks to keep the connection
    assert!(parse_head("POST / HTTP/1.0\r\n").unwrap().close);
    assert!(
        !parse_head("POST / HTTP/1.0\r\nConnection: keep-alive\r\n")
            .unwrap()
            .close
    );
}

#[test]
fn a_head_that_is_no_http_request_is_refused() {
    for wrong in [
        "",
        "hello",
        "GET / SPDY/3\r\n",
        "POST / HTTP/1.1 extra\r\n",
        "POST / HTTP/1.1\r\nno colon\r\n",
        "POST / HTTP/1.1\r\nContent-Length: many\r\n",
    ] {
        assert!(parse_head(wrong).is_err(), "{wrong:?}");
    }
}

#[test]
fn a_request_without_the_token_never_reaches_the_server() {
    let (calls, received) = mpsc::channel::<Call>();
    let lowercase = Head {
        authorization: Some(format!("bearer {TOKEN}")),
        ..post(None)
    };
    let bare = Head {
        authorization: Some(TOKEN.to_string()),
        ..post(None)
    };
    for head in [
        post(None),
        post(Some("wrong")),
        post(Some("")),
        lowercase,
        bare,
    ] {
        let (status, value) = answer(&head, PING, TOKEN, &calls);
        assert_eq!(status, 401, "{head:?}");
        assert_eq!(value["ok"], false);
    }
    let elsewhere = Head {
        path: "/other".into(),
        ..post(Some(TOKEN))
    };
    assert_eq!(answer(&elsewhere, PING, TOKEN, &calls).0, 404);
    let get = Head {
        method: "GET".into(),
        ..post(Some(TOKEN))
    };
    assert_eq!(answer(&get, PING, TOKEN, &calls).0, 405);
    assert!(received.try_recv().is_err());
}

#[test]
fn a_body_that_is_no_request_is_refused_before_the_server() {
    let (calls, received) = mpsc::channel::<Call>();
    for body in [
        &b"not json"[..],
        br#"{"op":"fly"}"#,
        br#"{"op":"blocks","min":[0,0,0]}"#,
        br#"{"op":"say","text":"hi","colour":"red"}"#,
        br#"{"op":"build","palette":["stone"],"cells":[0,0,0.5,0]}"#,
    ] {
        let (status, _) = answer(&post(Some(TOKEN)), body, TOKEN, &calls);
        assert_eq!(status, 400, "{}", String::from_utf8_lossy(body));
    }
    assert!(received.try_recv().is_err());
}

#[test]
fn a_request_bearing_the_token_gets_the_answer_of_the_server() {
    let (calls, received) = mpsc::channel::<Call>();
    let server = std::thread::spawn(move || {
        let call = received.recv().unwrap();
        let request = call.request.clone();
        call.reply.send(ok(json!({ "world": "test" })));
        request
    });
    let (status, value) = answer(&post(Some(TOKEN)), PING, TOKEN, &calls);
    assert_eq!(server.join().unwrap(), Request::Ping);
    assert_eq!(status, 200);
    assert_eq!(value["ok"], true);
    assert_eq!(value["world"], "test");
}

#[test]
fn a_closed_bridge_says_so() {
    let (calls, received) = mpsc::channel::<Call>();
    drop(received);
    assert_eq!(answer(&post(Some(TOKEN)), PING, TOKEN, &calls).0, 503);
    // a request taken, whose answer the bridge dropped as it closed
    let (calls, received) = mpsc::channel::<Call>();
    let server = std::thread::spawn(move || drop(received.recv().unwrap()));
    assert_eq!(answer(&post(Some(TOKEN)), PING, TOKEN, &calls).0, 503);
    server.join().unwrap();
}

#[test]
fn a_build_with_a_wrong_cell_or_block_is_refused() {
    let stone = names(&["stone"]);
    assert_eq!(cell_edit(&stone, &[]).map(|edit| edit.len()), Ok(0));
    assert!(
        cell_edit(&stone, &[0, 0, 0]).is_err(),
        "a cell without its block"
    );
    assert!(
        cell_edit(&stone, &[0, 0, 0, 1]).is_err(),
        "out of the palette"
    );
    assert!(cell_edit(&stone, &[0, 0, 0, -1]).is_err());
    assert!(cell_edit(&names(&["no_such_block"]), &[]).is_err());
    assert!(cell_edit(&names(&["stone@sideways"]), &[]).is_err());
    let tall = BlockId::all().find(|id| id.is_tall() && id.name().is_some());
    if let Some(name) = tall.and_then(|id| id.name()) {
        assert!(cell_edit(&names(&[name]), &[]).is_err(), "{name}");
    }
}

#[test]
fn a_cell_given_twice_is_one_cell_of_the_build() {
    let edit = cell_edit(
        &names(&["stone", "air"]),
        &[0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1],
    )
    .unwrap();
    assert_eq!(edit.len(), 2);
}

#[test]
fn what_blocks_reads_a_build_takes_back() {
    let mut chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(CHUNK_SIZE - 1));
    chunks.fill_box(IVec3::ZERO, IVec3::new(1, 0, 0), BlockId::Stone);
    // x from -1, in a chunk not loaded, to 1; y from 0 to 1; one z
    let read = read_blocks(&chunks, [1, 1, 0], [-1, 0, 0]);
    assert_eq!(read["ok"], true);
    assert_eq!(read["min"], json!([-1, 0, 0]));
    assert_eq!(read["size"], json!([3, 2, 1]));
    let palette: Vec<String> = serde_json::from_value(read["palette"].clone()).unwrap();
    let cells: Vec<i64> = serde_json::from_value(read["cells"].clone()).unwrap();
    assert_eq!(palette[0], "air");
    // in the order of x, then z, then y
    let cell = |x: i32, y: i32| cells[(y * 3 + x + 1) as usize];
    assert_eq!(cell(-1, 0), -1, "a cell of a chunk not loaded");
    assert_eq!(cell(0, 1), 0, "air");
    assert_eq!(cell(0, 0), cell(1, 0));
    assert!(cell(0, 0) > 0);
    // the palette read is one a build takes
    let back: Vec<i32> = [0, 0, 0, cell(0, 0) as i32].into();
    assert_eq!(cell_edit(&palette, &back).map(|edit| edit.len()), Ok(1));
}

#[test]
fn a_read_too_large_is_refused() {
    let chunks = ChunkMap::default();
    let side = (READ_CELLS as f64).cbrt() as i32 + 1;
    let read = read_blocks(&chunks, [0, 0, 0], [side, side, side]);
    assert_eq!(read["ok"], false);
}

#[test]
fn the_facing_follows_the_compass_north_toward_minus_z() {
    assert_eq!(cardinal(Vec3::NEG_Z), "north");
    assert_eq!(cardinal(Vec3::Z), "south");
    assert_eq!(cardinal(Vec3::X), "east");
    assert_eq!(cardinal(Vec3::NEG_X), "west");
    // looking down, a little ahead
    assert_eq!(cardinal(Vec3::new(0.1, -1.0, 0.0)), "east");
}

#[test]
fn the_agent_never_speaks_under_a_players_or_the_servers_name() {
    let taken = ["Ada", crate::network::commands::SERVER_AUTHOR];
    let allowed = |name: &str| say_name_allowed(name, taken.iter().copied());
    assert!(allowed(DEFAULT_SAY_NAME));
    assert!(allowed("Claude 2"));
    assert!(!allowed("ada"));
    assert!(!allowed(
        &crate::network::commands::SERVER_AUTHOR.to_uppercase()
    ));
    assert!(!allowed(""));
    assert!(!allowed(" Claude"));
    assert!(!allowed(&"x".repeat(SAY_NAME_CHARS + 1)));
    assert!(!allowed("<b>Claude</b>"));
}

/// A POST to `/mcp` bearing the token.
fn post_mcp() -> Head {
    Head {
        path: "/mcp".into(),
        ..post(Some(TOKEN))
    }
}

#[test]
fn an_mcp_client_is_answered_its_version_and_the_tools_of_the_bridge() {
    let (calls, received) = mpsc::channel::<Call>();
    let initialize = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2099-01-01","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;
    let (status, value) = answer(&post_mcp(), initialize, TOKEN, &calls);
    assert_eq!(status, 200);
    assert_eq!(value["id"], 1);
    assert_eq!(value["result"]["protocolVersion"], "2099-01-01");
    assert_eq!(
        value["result"]["serverInfo"]["name"],
        super::mcp::SERVER_NAME
    );
    // a notification is taken, with nothing to answer
    let initialized = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(
        answer(&post_mcp(), initialized, TOKEN, &calls),
        (202, serde_json::Value::Null)
    );
    let list = br#"{"jsonrpc":"2.0","id":"two","method":"tools/list"}"#;
    let (_, value) = answer(&post_mcp(), list, TOKEN, &calls);
    assert_eq!(value["id"], "two");
    let tools = value["result"]["tools"].as_array().expect("tools");
    assert!(!tools.is_empty());
    for tool in tools {
        assert!(tool["description"]
            .as_str()
            .is_some_and(|text| !text.is_empty()));
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
    }
    // without the token, nothing
    let bare = Head {
        authorization: None,
        ..post_mcp()
    };
    assert_eq!(answer(&bare, list, TOKEN, &calls).0, 401);
    assert!(received.try_recv().is_err());
}

#[test]
fn the_call_of_a_tool_is_the_request_of_the_same_name() {
    use super::mcp::{read, Rpc};
    let call = |name: &str, arguments: serde_json::Value| {
        let message = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": name, "arguments": arguments } });
        read(message.to_string().as_bytes())
    };
    assert_eq!(
        call("here", json!({})),
        Rpc::Call {
            id: json!(7),
            request: Request::Here
        }
    );
    assert_eq!(
        call("blocks", json!({ "min": [0, 1, 2], "max": [3, 4, 5] })),
        Rpc::Call {
            id: json!(7),
            request: Request::Blocks {
                min: [0, 1, 2],
                max: [3, 4, 5]
            }
        }
    );
    // wrong arguments are the tool's error, for the model to read and fix
    let Rpc::Answer(wrong) = call("blocks", json!({ "min": [0, 1] })) else {
        panic!("answered at once");
    };
    assert_eq!(wrong["result"]["isError"], true);
    // no tool of that name: neither an unknown request nor one the tools leave out
    for name in ["fly", "say", "ping"] {
        let Rpc::Answer(unknown) = call(name, json!({})) else {
            panic!("answered at once");
        };
        assert!(unknown["error"]["code"].is_i64(), "{name}: {unknown}");
    }
    // what the server answered goes back as the text of the result
    let refused = super::mcp::tool_result(json!(7), &error("no"));
    assert_eq!(refused["result"]["isError"], true);
    let done = super::mcp::tool_result(json!(7), &ok(json!({ "changed": 3 })));
    assert_eq!(done["result"]["isError"], false);
    let text = done["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(text).unwrap()["changed"],
        3
    );
}

#[test]
fn the_call_of_a_tool_waits_for_the_answer_of_the_server() {
    let (calls, received) = mpsc::channel::<Call>();
    let server = std::thread::spawn(move || {
        let call = received.recv().unwrap();
        let request = call.request.clone();
        call.reply.send(ok(json!({ "undo": 1 })));
        request
    });
    let undo = br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"undo"}}"#;
    let (status, value) = answer(&post_mcp(), undo, TOKEN, &calls);
    assert_eq!(server.join().unwrap(), Request::Undo);
    assert_eq!(status, 200);
    assert_eq!(value["result"]["isError"], false);
}

mod claude {
    use super::super::api::cell_edit;
    use super::super::claude::{chat_lines, guide, Event, Failure, Reading};
    use shared::messages::CHAT_MAX_MESSAGE_LENGTH;

    fn read(lines: &[&str]) -> (Vec<Event>, Reading) {
        let mut reading = Reading::default();
        let events = lines
            .iter()
            .flat_map(|line| reading.events_of(line))
            .collect();
        (events, reading)
    }

    #[test]
    fn the_output_of_claude_code_tells_its_conversation_and_its_texts() {
        let (events, reading) = read(&[
            r#"{"type":"system","subtype":"init","session_id":"abc","tools":[]}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":""},{"type":"text","text":" On it. "},{"type":"tool_use","name":"mcp__rustcraft__here","input":{}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"{}"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done: a house."}]}}"#,
            "not json",
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Done: a house."}"#,
        ]);
        assert_eq!(
            events,
            [
                Event::Session("abc".into()),
                Event::Text("On it.".into()),
                Event::Text("Done: a house.".into()),
            ]
        );
        assert_eq!(reading.end(""), None);
    }

    #[test]
    fn a_failure_of_claude_code_is_told_once() {
        // signed out: the error in a message, then in the result
        let (events, _) = read(&[
            r#"{"type":"system","subtype":"init","session_id":"abc"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Not logged in"}]},"error":"authentication_failed"}"#,
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#,
        ]);
        assert_eq!(events[1..], [Event::Failed(Failure::NotSignedIn)]);
        // an error in the result with no text: its errors tell why, else its kind
        let (events, reading) =
            read(&[r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#]);
        assert!(events.is_empty());
        assert_eq!(
            reading.end("No conversation found with session ID: abc\n"),
            Some(Failure::Other(
                "No conversation found with session ID: abc".into()
            ))
        );
        assert_eq!(
            reading.end(""),
            Some(Failure::Other("error_during_execution".into()))
        );
        // a result with no error ends well, whatever the errors say
        let (_, reading) = read(&[r#"{"type":"result","subtype":"success","is_error":false}"#]);
        assert_eq!(reading.end("a warning\n"), None);
        // an output that ended with no result: the last line of the errors
        let (events, reading) = read(&[]);
        assert!(events.is_empty());
        let outdated = reading.end("Usage: claude\nerror: unknown option '--restricted'\n\n");
        assert!(matches!(outdated, Some(Failure::Outdated(why)) if why.contains("--restricted")));
        assert!(matches!(reading.end(""), Some(Failure::Other(_))));
    }

    #[test]
    fn a_long_answer_is_cut_in_lines_of_the_chat_between_words() {
        let long_word = "x".repeat(CHAT_MAX_MESSAGE_LENGTH * 2 + 5);
        let sentence = "a few words ".repeat(CHAT_MAX_MESSAGE_LENGTH / 4);
        let text = format!("First line.\n\n  {sentence}\n{long_word} end");
        let lines = chat_lines(&text);
        assert_eq!(lines[0], "First line.");
        for line in &lines {
            let count = line.chars().count();
            assert!((1..=CHAT_MAX_MESSAGE_LENGTH).contains(&count), "{count}");
        }
        // nothing lost, nothing added
        let words = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(words(&lines.join(" ")), words(&text));
        assert!(lines.len() > 3);
    }

    #[test]
    fn every_block_the_guide_names_can_be_built() {
        let guide = guide("player", "world");
        let blocks = guide
            .lines()
            .find_map(|line| line.strip_prefix("Blocks: "))
            .expect("the blocks of the game");
        let names: Vec<String> = blocks.split(", ").map(str::to_string).collect();
        assert!(names.len() > 1);
        assert!(cell_edit(&names, &[]).is_ok());
        // the commands it may run, Claude itself left out
        let commands: Vec<&str> = guide.lines().filter(|line| line.starts_with('/')).collect();
        assert!(commands.iter().any(|line| line.starts_with("/fill ")));
        assert!(!commands.iter().any(|line| line.starts_with("/claude")));
    }
}
