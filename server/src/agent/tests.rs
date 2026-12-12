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

/// The cells of a build without shapes, on a world where nothing is loaded.
fn build(palette: &[String], cells: &[i32]) -> Result<crate::world_edit::CellEdit, String> {
    cell_edit(&ChunkMap::default(), palette, cells, &[])
}

#[test]
fn a_build_with_a_wrong_cell_or_block_is_refused() {
    let stone = names(&["stone"]);
    assert_eq!(build(&stone, &[]).map(|edit| edit.len()), Ok(0));
    assert!(
        build(&stone, &[0, 0, 0]).is_err(),
        "a cell without its block"
    );
    assert!(build(&stone, &[0, 0, 0, 1]).is_err(), "out of the palette");
    assert!(build(&stone, &[0, 0, 0, -1]).is_err());
    assert!(build(&names(&["no_such_block"]), &[]).is_err());
    assert!(build(&names(&["stone@sideways"]), &[]).is_err());
}

#[test]
fn a_door_is_built_whole_and_a_fence_may_be() {
    let door = BlockId::all()
        .find(|id| id.door_top().is_some())
        .expect("a door");
    let built = build(&names(&[door.name().unwrap()]), &[0, 0, 0, 0]).unwrap();
    let top = built.at(IVec3::Y).flatten().map(|block| block.id);
    assert_eq!(top, door.door_top());
    let fence = BlockId::all().find(|id| id.is_tall() && id.name().is_some());
    let fence = fence.and_then(|id| id.name()).expect("a fence");
    assert!(build(&names(&[fence]), &[0, 0, 0, 0]).is_ok());
}

/// The bug caught: the agents' blocks came out turned otherwise than they named them, or named
/// otherwise than they read them back.
#[test]
fn every_block_that_turns_is_built_from_the_side_named_and_read_back_so() {
    use crate::network::names::{agent_block, agent_name};
    use shared::players::blocks::{placed_from, side_placed_from};
    use shared::world::world_edit::may_put;
    let mut turning = 0;
    for id in BlockId::all() {
        let Some(name) = id.name() else { continue };
        for (word, side) in [
            ("north", IVec3::NEG_Z),
            ("south", IVec3::Z),
            ("east", IVec3::X),
            ("west", IVec3::NEG_X),
        ] {
            let Some(placed) = placed_from(id, side) else {
                continue;
            };
            if side_placed_from(&placed).is_none() || !may_put(&placed) {
                continue;
            }
            turning += 1;
            let cell = format!("{name}@{word}");
            let built = build(&names(&[cell.as_str()]), &[0, 0, 0, 0]).unwrap();
            let block = built.at(IVec3::ZERO).flatten();
            assert_eq!(
                block.map(|b| (b.id, b.direction, b.level)),
                Some((placed.id, placed.direction, placed.level)),
                "{cell}"
            );
            assert_eq!(agent_name(&placed), cell);
            assert_eq!(agent_block(&agent_name(&placed)), Ok(placed), "{cell}");
        }
        // named without a side, it is placed from the north
        if let Some(north) = placed_from(id, IVec3::NEG_Z).filter(may_put) {
            if side_placed_from(&north).is_some() {
                assert_eq!(agent_block(name), Ok(north), "{name}");
            }
        }
    }
    assert!(turning > 0, "some block turns");
}

#[test]
fn a_cell_given_twice_is_one_cell_of_the_build() {
    let edit = build(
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
    assert_eq!(build(&palette, &back).map(|edit| edit.len()), Ok(1));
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
        read(message.to_string().as_bytes(), None)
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
fn claude_directs_its_agents_and_leaves_them_the_work() {
    use super::mcp::{read, tools, Rpc};
    use shared::claude::MAIN_THREAD;
    let names = |thread| -> Vec<String> {
        let tools = tools(thread);
        let names = tools.iter().filter_map(|tool| tool["name"].as_str());
        names.map(str::to_string).collect()
    };
    let (claude, agent) = (names(Some(MAIN_THREAD)), names(Some(1)));
    for tool in names(None) {
        assert!(agent.contains(&tool), "an agent has the tools of the world");
    }
    // only a thread is told where its player asked to go; an outside agent has `/tp`
    assert!(!names(None).iter().any(|name| name == "teleport"));
    assert!([&claude, &agent]
        .iter()
        .all(|all| all.iter().any(|name| name == "teleport")));
    for directing in ["start_agent", "tell_agent", "stop_agent"] {
        assert!(claude.iter().any(|name| name == directing));
        assert!(!agent.iter().any(|name| name == directing));
    }
    // the bodies are Claude's to play
    for playing in ["body_control", "body_state"] {
        assert!(claude.iter().any(|name| name == playing));
        assert!(!agent.iter().any(|name| name == playing));
    }
    assert!(agent.iter().any(|name| name == "build"));
    let build = br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"build","arguments":{"palette":["stone"],"cells":[0,0,0,0]}}}"#;
    assert!(matches!(read(build, Some(1)), Rpc::Call { .. }));
    assert!(matches!(read(build, Some(MAIN_THREAD)), Rpc::Answer(_)));
}

#[test]
fn the_call_of_a_tool_comes_with_the_thread_of_its_path() {
    let here = br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"here"}}"#;
    for (path, thread) in [("/mcp", None), ("/mcp/0", Some(0)), ("/mcp/12", Some(12))] {
        let (calls, received) = mpsc::channel::<Call>();
        let server = std::thread::spawn(move || {
            let call = received.recv().unwrap();
            call.reply.send(ok(json!({})));
            call.thread
        });
        let head = Head {
            path: path.into(),
            ..post_mcp()
        };
        assert_eq!(answer(&head, here, TOKEN, &calls).0, 200);
        assert_eq!(server.join().unwrap(), thread, "{path}");
    }
    let (calls, _received) = mpsc::channel::<Call>();
    for path in ["/mcp/", "/mcp/x", "/mcpx", "/mcp/-1"] {
        let head = Head {
            path: path.into(),
            ..post_mcp()
        };
        assert_eq!(answer(&head, here, TOKEN, &calls).0, 404, "{path}");
    }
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
    use super::super::claude::{chat_lines, Event, Failure, Reading};
    use super::super::guide;
    use shared::messages::CHAT_MAX_MESSAGE_LENGTH;
    use shared::world::ChunkMap;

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
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"text","text":"{\"ok\":true}"}]}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__rustcraft__command","input":{"line":"/time set day"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"no such time","is_error":true}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done: a house."}]}}"#,
            "not json",
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Done: a house.","duration_ms":4200,"num_turns":3}"#,
        ]);
        assert_eq!(
            events,
            [
                Event::Session("abc".into()),
                Event::Text("On it.".into()),
                Event::Called {
                    tool: "here".into(),
                    input: serde_json::json!({})
                },
                Event::Answered {
                    ok: true,
                    text: r#"{"ok":true}"#.into()
                },
                Event::Called {
                    tool: "command".into(),
                    input: serde_json::json!({ "line": "/time set day" })
                },
                Event::Answered {
                    ok: false,
                    text: "no such time".into()
                },
                Event::Text("Done: a house.".into()),
                Event::Ended {
                    ms: 4200,
                    turns: 3,
                    words: "Done: a house.".into()
                },
            ]
        );
        assert_eq!(reading.end(""), None);
    }

    #[test]
    fn a_message_told_back_is_read_and_not_an_answer_of_a_tool() {
        let (events, _) = read(&[
            r#"{"type":"user","isReplay":true,"message":{"role":"user","content":"one\ntwo"}}"#,
            r#"{"type":"user","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"three"}]}}"#,
        ]);
        assert_eq!(
            events,
            [Event::Read("one\ntwo".into()), Event::Read("three".into())]
        );
    }

    #[test]
    fn a_process_that_dies_in_its_second_answer_failed() {
        let init = r#"{"type":"system","subtype":"init","session_id":"abc"}"#;
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"done"}"#;
        let (_, reading) = read(&[init, result]);
        assert_eq!(reading.end(""), None);
        let (_, reading) = read(&[init, result, init]);
        assert!(matches!(reading.end(""), Some(Failure::Other(_))));
    }

    #[test]
    fn the_thread_shows_calls_and_answers_short() {
        use super::super::claude::{answer_detail, call_detail, DETAIL_CHARS};
        use serde_json::json;
        assert_eq!(
            call_detail("command", &json!({ "line": "/time set day" })),
            "/time set day"
        );
        assert_eq!(call_detail("here", &json!({})), "");
        let build = call_detail(
            "build",
            &json!({ "palette": ["stone", "glass"], "cells": [0, 0, 0, 0, 1, 0, 0, 1] }),
        );
        assert!(
            build.contains("stone") && build.contains("glass"),
            "{build}"
        );
        // a long argument or answer is cut
        let long = "x".repeat(DETAIL_CHARS * 3);
        assert!(
            call_detail("command", &json!({ "line": long }))
                .chars()
                .count()
                <= DETAIL_CHARS + 1
        );
        assert!(answer_detail(&long).chars().count() <= DETAIL_CHARS + 1);
        // an error is its text; the answer of a command, the server's text alone
        assert_eq!(
            answer_detail(r#"{"ok":false,"error":"too far"}"#),
            "too far"
        );
        assert_eq!(
            answer_detail(r#"{"ok":true,"answer":"Set the time"}"#),
            "Set the time"
        );
        assert_eq!(answer_detail(r#"{"ok":true}"#), "");
        // the cells of a read are counted, not shown
        let cells: Vec<u32> = (0..1000).collect();
        let read =
            answer_detail(&json!({ "ok": true, "size": [10, 10, 10], "cells": cells }).to_string());
        assert!(read.contains("size") && !read.contains("999"), "{read}");
    }

    #[test]
    fn the_guide_tells_the_slot_of_each_piece_of_armour() {
        let guide = guide::agent("player", "world");
        for piece in shared::players::armour::ArmourPiece::ALL {
            assert!(
                guide.contains(&piece.slot().to_string()),
                "{piece:?} in {guide}"
            );
        }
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
        assert_eq!(events, [Event::Failing]);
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

    /// The bug caught: a tool of the work the agents were never told of, so never used.
    #[test]
    fn the_guide_of_the_agents_names_every_tool_of_their_work() {
        let guide = guide::agent("player", "world");
        for tool in super::super::mcp::WORK {
            assert!(guide.contains(&format!("`{tool}`")), "{tool}");
        }
    }

    #[test]
    fn every_block_the_guide_names_can_be_built() {
        let guide = guide::agent("player", "world");
        let blocks = guide
            .lines()
            .find_map(|line| line.strip_prefix("Blocks: "))
            .expect("the blocks of the game");
        let names: Vec<String> = blocks.split(", ").map(str::to_string).collect();
        assert!(names.len() > 1);
        assert!(cell_edit(&ChunkMap::default(), &names, &[], &[]).is_ok());
        // the commands a thread may run, Claude itself left out
        for guide in [guide, guide::claude("player", "world")] {
            let commands: Vec<&str> = guide.lines().filter(|line| line.starts_with('/')).collect();
            assert!(commands.iter().any(|line| line.starts_with("/fill ")));
            assert!(!commands.iter().any(|line| line.starts_with("/claude")));
        }
    }
}

mod hands {
    use bevy::math::{IVec3, Vec3};
    use bevy::platform::collections::HashMap;
    use bevy::prelude::Transform;
    use serde_json::json;
    use shared::messages::{NetworkAction, PlayerFrameInput, PlayerId};
    use shared::players::armour::ArmourPiece;
    use shared::players::inventory::InventoryAction;
    use shared::players::Player;
    use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap, ItemId, ItemStack};
    use shared::{CHUNK_SIZE, MAX_INVENTORY_ACTIONS_PER_INPUT, REALTIME_TICKS_PER_SECOND};

    use super::super::api::{act_answer, slots_of};
    use super::super::hands::{Hands, Step, MAX_HOLD_SECS, STALL};

    const PLAYER: PlayerId = 1;
    const OTHER: PlayerId = 2;
    /// Where the eyes of the players are: above the floor of `chunks`.
    const EYES: Vec3 = Vec3::new(0.5, 3.6, 0.5);

    fn step(value: serde_json::Value) -> Step {
        serde_json::from_value(value).expect("a step")
    }

    fn players() -> HashMap<PlayerId, Player> {
        [PLAYER, OTHER]
            .into_iter()
            .map(|id| {
                let mut player =
                    Player::new(id, format!("p{id}"), Vec3::ZERO, Transform::default());
                player.position = EYES - Vec3::Y * (player.standing_eyes() - player.position).y;
                (id, player)
            })
            .collect()
    }

    /// A floor of stone at y = 1, under the players.
    fn chunks() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::splat(-1), IVec3::splat(CHUNK_SIZE - 1));
        chunks.fill_box(IVec3::new(-4, 1, -4), IVec3::new(4, 1, 4), BlockId::Stone);
        chunks
    }

    fn input(seq: u32) -> PlayerFrameInput {
        PlayerFrameInput {
            seq,
            camera: Transform::from_translation(EYES),
            ..Default::default()
        }
    }

    /// The inputs of one tick of the server, `PLAYER`'s and `OTHER`'s, after `hands` lent theirs.
    fn tick(
        hands: &mut Hands,
        players: &HashMap<PlayerId, Player>,
        chunks: &ChunkMap,
    ) -> [PlayerFrameInput; 2] {
        let mut inputs = [input(0), input(0)];
        let [mine, other] = &mut inputs;
        hands.lend(
            [(PLAYER, mine), (OTHER, other)].into_iter(),
            players,
            chunks,
            &HashMap::default(),
        );
        inputs
    }

    #[test]
    fn a_step_that_does_nothing_or_aims_out_of_reach_is_refused() {
        let players = players();
        let player = &players[&PLAYER];
        let mobs = HashMap::default();
        let check = |value| step(value).check(player, &mobs);
        assert!(check(json!({ "click": "use", "block": [1, 1, 0], "face": "up" })).is_ok());
        assert!(check(json!({ "inventory": [{ "QuickMoveSlot": 9 }] })).is_ok());
        assert!(check(json!({})).is_err(), "nothing to do");
        assert!(
            check(json!({ "click": "use", "block": [60, 1, 0] })).is_err(),
            "out of reach"
        );
        assert!(
            check(json!({ "block": [1, 1, 0], "look": [1, 0, 0] })).is_err(),
            "two aims"
        );
        assert!(
            check(json!({ "click": "hit", "face": "up" })).is_err(),
            "a face of no block"
        );
        assert!(check(json!({ "hotbar": shared::HOTBAR_SLOTS })).is_err());
        assert!(check(json!({ "keys": ["jump"], "hold": MAX_HOLD_SECS + 1.0 })).is_err());
        assert!(
            check(json!({ "click": "hit", "mob": "12345" })).is_err(),
            "no such mob"
        );
        // a field the game does not know is no step
        assert!(serde_json::from_value::<Step>(json!({ "jump": true })).is_err());
    }

    #[test]
    fn the_inventory_actions_of_a_step_come_before_its_click_aimed_at_the_block() {
        let players = players();
        let chunks = chunks();
        let mut hands = Hands::default();
        let block = IVec3::new(2, 1, 0);
        hands.order(
            7,
            PLAYER,
            vec![
                step(json!({ "inventory": [{ "QuickMoveSlot": 9 }] })),
                step(
                    json!({ "hotbar": 3, "click": "use", "block": block.to_array(), "face": "up" }),
                ),
            ],
        );
        let [mine, other] = tick(&mut hands, &players, &chunks);
        assert_eq!(mine.inventory_actions, [InventoryAction::QuickMoveSlot(9)]);
        assert!(mine.inputs.is_empty(), "the click waits for the actions");
        assert_eq!(other, input(0), "the hands are those of their player only");

        let [mine, _] = tick(&mut hands, &players, &chunks);
        assert!(mine.inventory_actions.is_empty());
        assert!(mine.inputs.contains(&NetworkAction::RightClick));
        assert_eq!(mine.hotbar_slot, 3);
        // aimed at the top face of the block: the ray of the player meets it there
        let top = block.as_vec3() + Vec3::new(0.5, 0.95, 0.5);
        let way = (top - mine.camera.translation).normalize();
        assert!(way.dot(mine.camera.forward().as_vec3()) > 0.999);
        let hit = shared::world::raycast::raycast(
            &chunks,
            &mine.camera,
            &players[&PLAYER].position,
            mine.view_mode,
        )
        .expect("the ray meets the floor");
        assert_eq!(hit.position, block);
        assert!(
            hands.take_finished().is_empty(),
            "done once the server simulated it"
        );

        let [mine, _] = tick(&mut hands, &players, &chunks);
        assert_eq!(mine, input(0), "nothing past the last step");
        let done = hands.take_finished();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].ticket, 7);
        assert!(done[0].notes.is_empty(), "the ray met the block aimed at");
    }

    #[test]
    fn a_block_in_the_way_of_the_aim_is_noted() {
        let players = players();
        let mut chunks = chunks();
        // a wall between the eyes and the cell aimed at
        let aimed = IVec3::new(3, 2, 0);
        chunks.set_block(
            IVec3::new(2, 3, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        chunks.set_block(
            IVec3::new(2, 2, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let mut hands = Hands::default();
        hands.order(
            1,
            PLAYER,
            vec![step(json!({ "click": "hit", "block": aimed.to_array() }))],
        );
        tick(&mut hands, &players, &chunks);
        tick(&mut hands, &players, &chunks);
        let done = hands.take_finished();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].notes.len(), 1, "{:?}", done[0].notes);
    }

    #[test]
    fn many_inventory_actions_and_a_long_hold_take_as_many_inputs_as_they_need() {
        let players = players();
        let chunks = chunks();
        let mut hands = Hands::default();
        let actions = MAX_INVENTORY_ACTIONS_PER_INPUT + 3;
        let hold = 0.25;
        hands.order(
            1,
            PLAYER,
            vec![
                step(json!({ "inventory": vec![json!({ "QuickMoveSlot": 9 }); actions] })),
                step(json!({ "keys": ["forward", "sprint"], "hold": hold })),
            ],
        );
        let mut given = Vec::new();
        let mut held = 0;
        // as many ticks as it may need, and some
        for _ in 0..(actions + REALTIME_TICKS_PER_SECOND as usize) {
            let [mine, _] = tick(&mut hands, &players, &chunks);
            assert!(mine.inventory_actions.len() <= MAX_INVENTORY_ACTIONS_PER_INPUT);
            assert!(mine.inventory_actions.is_empty() || mine.inputs.is_empty());
            given.extend(mine.inventory_actions);
            if mine.inputs.contains(&NetworkAction::MoveForward)
                && mine.inputs.contains(&NetworkAction::Sprint)
            {
                held += 1;
            }
        }
        assert_eq!(given.len(), actions);
        assert_eq!(
            held,
            (hold * REALTIME_TICKS_PER_SECOND as f32).round() as usize
        );
        assert_eq!(hands.take_finished().len(), 1);
    }

    #[test]
    fn an_input_the_server_already_simulated_takes_nothing() {
        let mut players = players();
        players.get_mut(&PLAYER).unwrap().last_input_seq = 10;
        let chunks = chunks();
        let mut hands = Hands::default();
        hands.order(
            1,
            PLAYER,
            vec![step(json!({ "click": "use", "look": [1, 0, 0] }))],
        );
        let mut old = input(10);
        hands.lend(
            [(PLAYER, &mut old)].into_iter(),
            &players,
            &chunks,
            &HashMap::default(),
        );
        assert_eq!(old, input(10));
        let mut new = input(11);
        hands.lend(
            [(PLAYER, &mut new)].into_iter(),
            &players,
            &chunks,
            &HashMap::default(),
        );
        assert!(new.inputs.contains(&NetworkAction::RightClick));
    }

    #[test]
    fn an_act_whose_player_sends_no_input_is_given_up() {
        let mut hands = Hands::default();
        hands.order(4, PLAYER, vec![step(json!({ "keys": ["jump"] }))]);
        let now = std::time::Instant::now();
        assert!(hands.take_stalled(now).is_empty());
        assert_eq!(hands.take_stalled(now + STALL), [4]);
        assert!(hands.clear().is_empty(), "given up once");
    }

    #[test]
    fn the_answer_of_an_act_tells_the_slots_it_changed() {
        let mut players = players();
        let player = players.get_mut(&PLAYER).unwrap();
        let helmet = ItemId::all()
            .find(|item| {
                item.armour()
                    .is_some_and(|armour| armour.piece == ArmourPiece::Helmet)
            })
            .expect("a helmet");
        player.inventory.inner.insert(
            9,
            ItemStack {
                item_id: helmet,
                item_type: helmet.get_default_type(),
                nb: 1,
            },
        );
        let before = slots_of(player);
        let stack = player.inventory.inner.remove(&9).unwrap();
        player
            .inventory
            .inner
            .insert(ArmourPiece::Helmet.slot(), stack);
        let answer = act_answer(player, &before, vec!["a note".into()]);
        assert_eq!(answer["ok"], true);
        let name = &before[&9];
        assert_eq!(
            answer["changed"],
            json!([[9, name, null], [ArmourPiece::Helmet.slot(), null, name]])
        );
        assert_eq!(answer["notes"], json!(["a note"]));
    }
}

/// The threads of `/claude` on a server without a network, their calls handed to the bridge as
/// its endpoint hands them, Claude Code a stand-in that reads its messages and never answers: the
/// threads stay at work.
#[cfg(unix)]
mod at_work {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, Sender};

    use bevy::math::{IVec3, Vec3};
    use bevy::prelude::{App, Transform};
    use bevy_renet::{RenetClient, RenetServer};
    use serde_json::{json, Value};
    use shared::claude::{Activity, ActivityKind, ClaudeNews, ClaudeOrder, ThreadId, MAIN_THREAD};
    use shared::features::FeatureCodec;
    use shared::messages::ServerToClientMessage;
    use shared::players::{Player, PLAYER_HEIGHT};
    use shared::world::{BlockId, ChunkMap};
    use shared::{GameFolderPaths, GameServerConfig, SoloHost};

    use super::super::api::Request;
    use super::super::http::{Call, Reply};
    use super::super::AgentBridge;
    use crate::testing::{connect_local, tick_app};
    use crate::ServerWorldMap;

    pub const HOST: u64 = 1;
    /// The most updates of the server a call is waited for.
    const MAX_UPDATES: usize = 2_000;

    /// A stand-in for `claude` in `dir` that reads its messages and says nothing.
    fn silent_claude(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("claude");
        std::fs::write(&script, "#!/bin/sh\nwhile IFS= read -r line; do :; done\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    /// A floor of stone, its top at y = 0, the air above it loaded, the host standing on it at
    /// the origin and looking along +x.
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
        let center = Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, 0.5);
        let eyes = center + Vec3::Y * PLAYER_HEIGHT / 3.0;
        let camera = Transform::from_translation(eyes).looking_to(Vec3::X, Vec3::Y);
        let player = Player::new(HOST, format!("player {HOST}"), center, camera);
        world_map.players.insert(HOST, player);
        world_map
    }

    /// A solo world whose player wrote `message` to Claude, which works on it; where the calls
    /// of its threads go.
    pub struct Desk {
        pub app: App,
        /// The game of the player, which the server tells of the threads.
        host: RenetClient,
        calls: Sender<Call>,
        _dir: tempfile::TempDir,
    }

    impl Desk {
        pub fn new(message: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let program = silent_claude(dir.path());
            Self::open(dir, program, message)
        }

        /// The solo world of the game folder in `dir`, opened again, whose player writes
        /// `message` to Claude, which `program` stands in for.
        pub fn open(dir: tempfile::TempDir, program: PathBuf, message: &str) -> Self {
            let mut app = tick_app(world(), 1);
            {
                let mut config = app.world_mut().resource_mut::<GameServerConfig>();
                config.is_solo = true;
                config.solo_host = Some(SoloHost::new(HOST));
            }
            app.world_mut()
                .resource_mut::<GameFolderPaths>()
                .game_folder_path = dir.path().join("game");
            let host = connect_local(&mut app, HOST);
            app.world_mut()
                .resource_mut::<AgentBridge>()
                .threads
                .program = Some(program);
            app.world_mut()
                .resource_mut::<ServerWorldMap>()
                .claude_messages
                .push((HOST, message.to_string()));
            app.update();
            let (calls, taken) = mpsc::channel();
            let bridge = app.world().resource::<AgentBridge>();
            let link = bridge.link.as_ref().expect("the bridge opened for Claude");
            *link.calls.lock().unwrap() = taken;
            assert!(bridge.threads.is_working(MAIN_THREAD));
            Self {
                app,
                host,
                calls,
                _dir: dir,
            }
        }

        /// Closes the world, its threads with it: the folder of the game, to open it again.
        pub fn close(self) -> tempfile::TempDir {
            drop(self.app);
            self._dir
        }

        /// The folder of the game.
        pub fn folder(&self) -> &Path {
            self._dir.path()
        }

        /// Updates the server until `done` holds, the news of the threads told meanwhile.
        /// Claude Code runs beside it: past `LONGEST` it has failed.
        pub fn until(&mut self, mut done: impl FnMut(&mut Self) -> bool) -> Vec<ClaudeNews> {
            const LONGEST: std::time::Duration = std::time::Duration::from_secs(60);
            let start = std::time::Instant::now();
            let mut news = Vec::new();
            while !done(self) {
                news.extend(self.news());
                assert!(start.elapsed() < LONGEST, "never came: {news:?}");
                std::thread::yield_now();
            }
            news.extend(self.news());
            news
        }

        /// What the server told the game of its player of the threads since the last call.
        pub fn news(&mut self) -> Vec<ClaudeNews> {
            // what the last tick told, sent at the next
            self.app.update();
            let mut server = self.app.world_mut().resource_mut::<RenetServer>();
            for packet in server.get_packets_to_send(HOST).unwrap() {
                self.host.process_packet(&packet);
            }
            let mut news = Vec::new();
            for channel in shared::STC_CHANNELS {
                while let Some(payload) = self.host.receive_message(channel) {
                    let message = shared::payload_to_game_message(&payload);
                    if let Ok(ServerToClientMessage::Feature(message)) = message {
                        news.extend(ClaudeNews::decode(&message).ok());
                    }
                }
            }
            news
        }

        /// The activities of the thread `thread` the server told, of the kind `kind`.
        pub fn activities(&mut self, thread: ThreadId, kind: ActivityKind) -> Vec<Activity> {
            let news = self.news().into_iter();
            news.filter_map(|news| match news {
                ClaudeNews::Activity(activity)
                    if (activity.thread, activity.kind) == (thread, kind) =>
                {
                    Some(activity)
                }
                _ => None,
            })
            .collect()
        }

        /// What the thread `thread` is answered to `request`, updating the server until it is.
        pub fn call(&mut self, thread: ThreadId, request: Value) -> Value {
            let answer = self.send(thread, request.clone());
            self.wait(answer, &request)
        }

        /// Hands the call of `request` by `thread` to the bridge, answered on the way.
        pub fn send(&mut self, thread: ThreadId, request: Value) -> Receiver<Value> {
            let request: Request = serde_json::from_value(request).expect("a request");
            let (reply, answer) = Reply::new();
            let call = Call {
                thread: Some(thread),
                request,
                reply,
            };
            self.calls.send(call).unwrap();
            answer
        }

        /// The answer of a call sent, updating the server until it came.
        pub fn wait(&mut self, answer: Receiver<Value>, request: &Value) -> Value {
            for _ in 0..MAX_UPDATES {
                self.app.update();
                if let Ok(answer) = answer.try_recv() {
                    return answer;
                }
            }
            panic!("no answer to {request} in {MAX_UPDATES} updates");
        }

        /// `call`, which succeeds.
        pub fn done(&mut self, thread: ThreadId, request: Value) -> Value {
            let answer = self.call(thread, request.clone());
            assert_eq!(answer["ok"], true, "{request}: {answer}");
            answer
        }

        /// Claude starts an agent: its id.
        pub fn start_agent(&mut self) -> ThreadId {
            let started = self.done(
                MAIN_THREAD,
                json!({ "op": "start_agent", "title": "Work", "task": "build it" }),
            );
            serde_json::from_value(started["agent"].clone()).unwrap()
        }

        /// The player writes `message` to the thread `thread`, from the threads of the game.
        pub fn tell(&mut self, thread: ThreadId, message: &str) {
            let order = ClaudeOrder::Tell {
                thread,
                message: message.to_string(),
            };
            let mut bridge = self.app.world_mut().resource_mut::<AgentBridge>();
            bridge.orders.push((HOST, order));
            self.app.update();
        }

        /// The player walks `by`, its eyes with it, and turns to look along `look`.
        pub fn walk(&mut self, by: Vec3, look: Vec3) {
            let mut world_map = self.app.world_mut().resource_mut::<ServerWorldMap>();
            let player = world_map.players.get_mut(&HOST).unwrap();
            player.position += by;
            let eyes = player.camera_transform.translation + by;
            player.camera_transform = Transform::from_translation(eyes).looking_to(look, Vec3::Y);
        }

        pub fn player(&self) -> &Player {
            &self.app.world().resource::<ServerWorldMap>().players[&HOST]
        }

        pub fn block(&self, at: IVec3) -> Option<BlockId> {
            let world_map = self.app.world().resource::<ServerWorldMap>();
            world_map.chunks.get_block(at).map(|block| block.id)
        }
    }

    /// The feet of a player, in whole blocks.
    pub fn feet_block(player: &Player) -> IVec3 {
        (player.position - Vec3::Y * PLAYER_HEIGHT / 2.0)
            .floor()
            .as_ivec3()
    }

    /// The bug caught: a `/fill ~...` of an agent fell where the player had walked to since they
    /// asked, not where they asked from.
    #[test]
    fn the_commands_of_a_thread_take_their_tildes_from_where_the_player_asked() {
        let mut desk = Desk::new("a glass block two steps ahead of me");
        let agent = desk.start_agent();
        let asked = feet_block(desk.player());
        desk.walk(Vec3::new(9.0, 0.0, 5.0), Vec3::NEG_Z);
        let walked = desk.player().position;
        let fill = json!({ "op": "command", "line": "/fill ~2 ~ ~ ~2 ~ ~ glass" });
        desk.done(agent, fill.clone());
        let glass = BlockId::from_name("glass");
        assert_eq!(desk.block(asked + IVec3::X * 2), glass, "at the anchor");
        let now = feet_block(desk.player()) + IVec3::X * 2;
        assert_ne!(desk.block(now), glass, "not where the player is now");
        // the player stays where it walked to
        assert_eq!(desk.player().position, walked);

        // `here` tells both
        let here = desk.done(agent, json!({ "op": "here" }));
        let feet = |value: &Value| -> Vec3 { serde_json::from_value(value.clone()).unwrap() };
        let asked_feet = feet(&here["asked"]["feet"]);
        assert_eq!(asked_feet.floor().as_ivec3(), asked);
        assert_ne!(feet(&here["feet"]).floor().as_ivec3(), asked);

        // written to directly, the agent works from where the player is then
        desk.tell(agent, "one more there");
        desk.done(agent, fill);
        assert_eq!(desk.block(now), glass, "from the new anchor");
    }

    /// The bug caught: Claude's own commands took `~` from where the player is now too.
    #[test]
    fn claude_s_commands_take_their_tildes_from_the_player_s_last_message() {
        let mut desk = Desk::new("a block of glass under my feet");
        let asked = feet_block(desk.player());
        desk.walk(Vec3::new(-7.0, 0.0, 3.0), Vec3::Z);
        let fill = json!({ "op": "command", "line": "fill ~ ~-1 ~ ~ ~-1 ~ glass" });
        desk.done(MAIN_THREAD, fill);
        assert_eq!(desk.block(asked - IVec3::Y), BlockId::from_name("glass"));
    }
}

/// The places the threads work at, told to the game.
#[cfg(unix)]
mod activity {
    use bevy::math::IVec3;
    use serde_json::json;
    use shared::claude::{Activity, ActivityKind};

    use super::at_work::Desk;

    /// Whether `area` holds `at`.
    fn holds(activity: &Activity, at: IVec3) -> bool {
        activity.area.is_some_and(|(min, max)| {
            let (min, max) = (IVec3::from(min), IVec3::from(max));
            at.cmpge(min).all() && at.cmple(max).all()
        })
    }

    /// The bug caught: the game was not told where an agent builds, or told a box that misses
    /// the blocks it lays.
    #[test]
    fn a_build_of_an_agent_tells_the_box_it_lays_its_blocks_in() {
        let mut desk = Desk::new("a small wall");
        let agent = desk.start_agent();
        desk.news();
        let cells = [
            IVec3::new(3, 1, 3),
            IVec3::new(3, 3, 3),
            IVec3::new(6, 1, -2),
        ];
        let flat: Vec<i32> = cells.iter().flat_map(|at| [at.x, at.y, at.z, 0]).collect();
        desk.done(
            agent,
            json!({ "op": "build", "palette": ["glass"], "cells": flat }),
        );
        // answered once it stands whole
        let glass = shared::world::BlockId::from_name("glass");
        assert!(cells.iter().all(|at| desk.block(*at) == glass));
        let builds = desk.activities(agent, ActivityKind::Build);
        for at in cells {
            assert!(
                builds.iter().all(|build| holds(build, at)),
                "{at} in {builds:?}"
            );
        }
        // told at each layer it laid, from the bottom up
        let mut layers: Vec<i32> = cells.iter().map(|at| at.y).collect();
        layers.sort_unstable();
        layers.dedup();
        let told: Vec<i32> = builds
            .iter()
            .map(|build| build.at[1].floor() as i32)
            .collect();
        assert_eq!(told, layers, "{builds:?}");
    }

    /// The bug caught: a read was told several times, or not at all, or without its box.
    #[test]
    fn a_read_of_a_box_is_told_once_with_its_box() {
        let mut desk = Desk::new("what is there?");
        let agent = desk.start_agent();
        desk.news();
        let (min, max) = (IVec3::new(-4, 0, 2), IVec3::new(2, 3, 5));
        let read = json!({ "op": "blocks", "min": max.to_array(), "max": min.to_array() });
        desk.done(agent, read);
        let reads = desk.activities(agent, ActivityKind::Read);
        assert_eq!(reads.len(), 1, "{reads:?}");
        assert!(holds(&reads[0], min) && holds(&reads[0], max), "{reads:?}");
    }
}

/// The tools that shape a landscape, used by an agent of `/claude`.
#[cfg(unix)]
mod landscape {
    use bevy::math::IVec3;
    use serde_json::json;
    use shared::claude::ActivityKind;
    use shared::world::BlockId;

    use super::at_work::Desk;

    /// The bug caught: a terraform took more than one undo to take back, or none.
    #[test]
    fn one_undo_takes_a_whole_terraform_back() {
        let mut desk = Desk::new("a pond and a hill");
        let agent = desk.start_agent();
        let hollow = json!({ "op": "terraform", "brush": "lower", "center": [6, 0],
            "radius": 4.0, "amount": 3 });
        let lowered = desk.done(agent, hollow);
        assert!(lowered["changed"].as_u64().unwrap() > 0, "{lowered}");
        assert_eq!(desk.block(IVec3::new(6, 0, 0)), None, "dug");
        desk.done(agent, json!({ "op": "undo" }));
        assert_eq!(desk.block(IVec3::new(6, 0, 0)), Some(BlockId::Stone));
        assert_eq!(desk.block(IVec3::new(6, -1, 0)), Some(BlockId::Stone));
    }

    /// The bug caught: a dig of an agent was laid from the bottom up, its top last, so that
    /// nothing showed until it ended; or it told no layer at all.
    #[test]
    fn a_dig_of_an_agent_goes_down_layer_by_layer_and_a_raise_goes_up() {
        let mut desk = Desk::new("dig here, then make a mound");
        let agent = desk.start_agent();
        desk.news();
        let dig = json!({ "op": "terraform", "brush": "lower", "center": [-8, 0],
            "radius": 3.0, "amount": 4, "soft": 0 });
        desk.done(agent, dig);
        let layers: Vec<i32> = desk
            .activities(agent, ActivityKind::Build)
            .iter()
            .map(|build| build.at[1].floor() as i32)
            .collect();
        assert!(layers.len() > 1, "{layers:?}");
        assert!(
            layers.windows(2).all(|pair| pair[0] > pair[1]),
            "down: {layers:?}"
        );

        let mound = json!({ "op": "terraform", "brush": "raise", "center": [8, 8],
            "radius": 3.0, "amount": 4, "soft": 0 });
        desk.done(agent, mound);
        let layers: Vec<i32> = desk
            .activities(agent, ActivityKind::Build)
            .iter()
            .map(|build| build.at[1].floor() as i32)
            .collect();
        assert!(layers.len() > 1, "{layers:?}");
        assert!(
            layers.windows(2).all(|pair| pair[0] < pair[1]),
            "up: {layers:?}"
        );
    }

    /// The bug caught: a road took several undos to take back, or left its lanterns.
    #[test]
    fn one_undo_takes_a_whole_road_back() {
        let mut desk = Desk::new("a road to the east");
        let agent = desk.start_agent();
        let road = json!({ "op": "path", "points": [[20, 0]], "width": 3, "lanterns": 4 });
        let told = desk.done(agent, road);
        let route = told["route"].as_array().unwrap();
        assert!(route.len() > 1, "{told}");
        assert!(told["lanterns"].as_u64().unwrap() > 0, "{told}");
        let gravel = BlockId::from_name("gravel");
        assert_eq!(desk.block(IVec3::new(10, 0, 0)), gravel);
        desk.done(agent, json!({ "op": "undo" }));
        for x in -1..=21 {
            for z in -3..=3 {
                assert_eq!(desk.block(IVec3::new(x, 0, z)), Some(BlockId::Stone));
                for y in 1..=3 {
                    assert_eq!(desk.block(IVec3::new(x, y, z)), None, "{x} {y} {z}");
                }
            }
        }
    }

    /// The bug caught: the tools of the landscape did not chain: a road over a flattened
    /// ground, trees beside it, each its own step of the undo, every one taken back in turn.
    #[test]
    fn a_flattened_place_its_road_and_its_trees_are_three_steps_of_the_undo() {
        let mut desk = Desk::new("a little park");
        let agent = desk.start_agent();
        let flatten = json!({ "op": "terraform", "brush": "raise", "min": [-20, -12],
            "max": [20, 12], "amount": 2, "soft": 0 });
        desk.done(agent, flatten);
        assert_eq!(
            desk.block(IVec3::new(0, 2, 6)),
            Some(BlockId::Stone),
            "raised"
        );
        let road = json!({ "op": "path", "points": [[-18, 0], [18, 0]], "width": 3 });
        let route = desk.done(agent, road);
        let on_top = route["route"]
            .as_array()
            .unwrap()
            .iter()
            .all(|at| at[1] == 2);
        assert!(on_top, "the road runs on the raised ground: {route}");
        let trees = json!({ "op": "scatter", "min": [-18, 4], "max": [18, 10],
            "kinds": ["oak"], "density": 0.2 });
        let grown = desk.done(agent, trees);
        let placed = grown["placed"].as_array().unwrap();
        assert!(!placed.is_empty(), "{grown}");
        assert!(
            placed.iter().all(|one| one["at"][1] == 3),
            "on the raised ground: {grown}"
        );
        let gravel = BlockId::from_name("gravel");
        assert_eq!(desk.block(IVec3::new(0, 2, 0)), gravel);
        // the trees go first, then the road, then the ground
        desk.done(agent, json!({ "op": "undo" }));
        let first: [i32; 3] = serde_json::from_value(placed[0]["at"].clone()).unwrap();
        assert_eq!(desk.block(IVec3::from(first)), None, "the trees are gone");
        assert_eq!(desk.block(IVec3::new(0, 2, 0)), gravel, "the road stays");
        desk.done(agent, json!({ "op": "undo" }));
        assert_eq!(desk.block(IVec3::new(0, 2, 0)), Some(BlockId::Stone));
        desk.done(agent, json!({ "op": "undo" }));
        assert_eq!(
            desk.block(IVec3::new(0, 2, 6)),
            None,
            "the ground back down"
        );
    }
}

/// What Claude remembers of a world, and its conversation, from a session to the next.
#[cfg(unix)]
mod memory {
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};
    use shared::claude::{ClaudeNews, ThreadLine, MAIN_THREAD};

    use super::super::memory::{Store, MEMORY_DIR};
    use super::at_work::{feet_block, Desk};
    use bevy::math::Vec3;

    /// A stand-in for `claude` in `dir` that writes its arguments in `args.log` and its input in
    /// `input.log`, tells its conversation (`s-1`) and each message it read, and ends its answer to a message that says
    /// "finish". It cannot resume the conversation `gone`.
    pub fn recording_claude(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("claude");
        let text = r#"#!/bin/sh
dir=$(dirname "$0")
printf '%s' "$*" | tr '\n' ' ' >> "$dir/args.log"; echo >> "$dir/args.log"
case " $* " in *" --resume gone "*) echo "No conversation found with session ID: gone" >&2; exit 1;; esac
echo '{"type":"system","subtype":"init","session_id":"s-1"}'
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/input.log"
  printf '%s\n' "$line" | sed 's/^{/{"isReplay":true,/'
  case "$line" in *finish*) echo '{"type":"result","is_error":false,"duration_ms":1,"num_turns":1,"result":"done"}';; esac
done
"#;
        std::fs::write(&script, text).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    pub fn open(dir: tempfile::TempDir, message: &str) -> Desk {
        let program = recording_claude(dir.path());
        Desk::open(dir, program, message)
    }

    pub fn read(dir: &Path, file: &str) -> String {
        std::fs::read_to_string(dir.join(file)).unwrap_or_default()
    }

    /// The memory of the world of the desk.
    fn store(desk: &Desk) -> Store {
        let world = desk.folder().join("game").join("saves").join("bridge");
        Store::new(world.join(MEMORY_DIR), "bridge")
    }

    fn places(answer: &Value) -> Vec<(String, [i32; 3])> {
        let places = answer["places"].as_array().cloned().unwrap_or_default();
        places
            .iter()
            .map(|place| {
                let name = place["name"].as_str().unwrap_or_default().to_string();
                (name, serde_json::from_value(place["at"].clone()).unwrap())
            })
            .collect()
    }

    /// The bugs caught: closing the world forgot the places the player named; a place named
    /// "here" was not where the player stood as they said it; an agent was not told the places.
    #[test]
    fn a_place_named_here_is_found_again_after_the_world_opened_again() {
        let mut desk = open(tempfile::tempdir().unwrap(), "here is my base");
        let base = feet_block(desk.player());
        desk.walk(Vec3::new(8.0, 0.0, -6.0), Vec3::Z);
        desk.done(
            MAIN_THREAD,
            json!({ "op": "remember", "section": "places", "key": "my base" }),
        );
        let here = desk.done(MAIN_THREAD, json!({ "op": "here" }));
        let base = [base.x, base.y, base.z];
        assert_eq!(places(&here), vec![("my base".to_string(), base)]);

        let agent = desk.start_agent();
        // its task tells it the places
        desk.until(|desk| read(desk.folder(), "input.log").contains("memory"));
        let here = desk.done(agent, json!({ "op": "here" }));
        assert_eq!(places(&here), vec![("my base".to_string(), base)]);

        let dir = desk.close();
        let mut desk = open(dir, "build next to my base");
        let here = desk.done(MAIN_THREAD, json!({ "op": "here" }));
        assert_eq!(places(&here), vec![("my base".to_string(), base)]);
        // and Claude has it from the start, with a word that the world opened again
        let args = read(desk.folder(), "args.log");
        let last = args.lines().last().unwrap_or_default();
        assert!(last.contains("my base"), "{last}");
    }

    /// The bug caught: the conversation of Claude started anew each time the world opened.
    #[test]
    fn claude_resumes_its_conversation_when_the_world_opens_again() {
        let mut desk = open(tempfile::tempdir().unwrap(), "hello");
        let store = store(&desk);
        desk.until(|_| store.session().is_some());
        let dir = desk.close();

        let mut desk = open(dir, "hello again");
        desk.until(|desk| read(desk.folder(), "input.log").contains("hello again"));
        let args = read(desk.folder(), "args.log");
        let runs: Vec<&str> = args.lines().collect();
        assert!(!runs[0].contains("--resume"), "{args}");
        let session = store.session().unwrap();
        assert!(
            runs.last()
                .unwrap()
                .contains(&format!("--resume {session}")),
            "{args}"
        );
    }

    /// The bug caught: a conversation the CLI no longer has made the first `/claude` after the
    /// world opened fail, its message lost.
    #[test]
    fn a_conversation_that_cannot_be_resumed_starts_anew_without_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("game").join("saves").join("bridge");
        Store::new(world.join(MEMORY_DIR), "bridge")
            .keep_session("gone")
            .unwrap();
        let mut desk = open(dir, "are you there");
        let news = desk.until(|desk| read(desk.folder(), "input.log").contains("are you there"));
        let args = read(desk.folder(), "args.log");
        let runs: Vec<&str> = args.lines().collect();
        assert!(runs[0].contains("--resume gone"), "{args}");
        assert!(!runs.last().unwrap().contains("--resume"), "{args}");
        let failed = news.iter().any(|news| {
            matches!(
                news,
                ClaudeNews::Line {
                    thread: MAIN_THREAD,
                    line: ThreadLine::Failed(_)
                }
            )
        });
        assert!(!failed, "{news:?}");
        assert!(desk
            .app
            .world()
            .resource::<super::super::AgentBridge>()
            .threads
            .is_working(MAIN_THREAD));
    }

    /// The bug caught: the work of the agents was not written in the journal of the world.
    #[test]
    fn an_agent_that_ends_writes_its_work_in_the_journal() {
        let mut desk = open(tempfile::tempdir().unwrap(), "a glass block");
        let agent = desk.start_agent();
        let at = feet_block(desk.player()) + bevy::math::IVec3::new(3, 0, 0);
        desk.done(
            agent,
            json!({ "op": "build", "palette": ["glass"], "cells": [at.x, at.y, at.z, 0] }),
        );
        desk.tell(agent, "finish");
        let store = store(&desk);
        desk.until(|_| !store.load().journal.is_empty());
        let journal = store.load().journal;
        let line = journal.back().unwrap();
        // its title, where it built, and what
        assert!(line.contains("Work"), "{line}");
        assert!(
            line.contains(&format!("{} {} {}", at.x, at.y, at.z)),
            "{line}"
        );
    }
}

/// The inspector that looks at what an agent built, and has it corrected.
#[cfg(unix)]
mod inspection {
    use std::collections::BTreeSet;

    use bevy::math::IVec3;
    use serde_json::json;
    use shared::claude::{ClaudeNews, ThreadId, MAIN_THREAD};

    use super::super::mcp::{self, WORK};
    use super::super::threads::{Threads, MAX_CORRECTIONS};
    use super::super::AgentBridge;
    use super::at_work::{feet_block, Desk};
    use super::memory::{open, read};

    fn threads(desk: &Desk) -> &Threads {
        &desk.app.world().resource::<AgentBridge>().threads
    }

    /// The agent `agent` builds a block of glass `x` blocks ahead of where the player stands.
    fn build(desk: &mut Desk, agent: ThreadId, x: i32) -> IVec3 {
        let at = feet_block(desk.player()) + IVec3::new(x, 0, 0);
        desk.done(
            agent,
            json!({ "op": "build", "palette": ["glass"], "cells": [at.x, at.y, at.z, 0] }),
        );
        at
    }

    /// Starts an agent that builds, and lets it end: it and its inspector.
    fn built_and_inspected(desk: &mut Desk) -> (ThreadId, ThreadId) {
        let builder = desk.start_agent();
        build(desk, builder, 3);
        desk.tell(builder, "finish");
        desk.until(|desk| threads(desk).inspector_of(builder).is_some());
        (builder, threads(desk).inspector_of(builder).unwrap())
    }

    /// The bugs caught: an agent that built was not checked; one that built nothing was.
    #[test]
    fn an_agent_that_built_is_inspected_and_one_that_built_nothing_is_not() {
        let mut desk = open(tempfile::tempdir().unwrap(), "a tower");
        let idle = desk.start_agent();
        desk.tell(idle, "finish");
        desk.until(|desk| !threads(desk).is_working(idle));
        assert_eq!(threads(&desk).inspector_of(idle), None);

        let (_, inspector) = built_and_inspected(&mut desk);
        assert!(threads(&desk).is_inspector(inspector));
        assert!(threads(&desk).is_working(inspector));
        // it is given the task of the agent it inspects, which its process logs once it has
        // read it: wait for the log rather than read it at once
        let folder = desk.folder().to_path_buf();
        desk.until(|_| read(&folder, "input.log").contains("Its task: build it"));
    }

    /// The bugs caught: an inspector could build or run commands, write to another agent, or
    /// send corrections without end.
    #[test]
    fn the_inspector_only_reads_and_corrects_its_agent_at_most_twice() {
        let tools = mcp::tools_of(Some(2), true);
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        for acting in WORK
            .iter()
            .chain(&["command", "undo", "redo", "teleport", "start_agent"])
        {
            assert!(!names.contains(acting), "{acting} in {names:?}");
        }
        assert!(names.contains(&"look") && names.contains(&"tell_agent"));

        let mut desk = open(tempfile::tempdir().unwrap(), "a tower and a wall");
        let other = desk.start_agent();
        let (builder, inspector) = built_and_inspected(&mut desk);

        // the server refuses what it has no tool for
        let at = feet_block(desk.player()) + IVec3::new(-4, 0, 0);
        let refused = desk.call(
            inspector,
            json!({ "op": "build", "palette": ["glass"], "cells": [at.x, at.y, at.z, 0] }),
        );
        assert_eq!(refused["ok"], false);
        assert_ne!(desk.block(at), shared::world::BlockId::from_name("glass"));
        let command = json!({ "op": "command", "line": "/time set day" });
        assert_eq!(desk.call(inspector, command)["ok"], false);
        let to_other = json!({ "op": "tell_agent", "agent": other, "message": "fix it" });
        assert_eq!(desk.call(inspector, to_other)["ok"], false);

        let fix = json!({ "op": "tell_agent", "agent": builder, "message": "a hole at 1 2 3" });
        for _ in 0..MAX_CORRECTIONS {
            desk.done(inspector, fix.clone());
        }
        assert_eq!(
            desk.call(inspector, fix)["ok"],
            false,
            "past the rounds allowed"
        );

        // the agent makes them, ends, and the same inspector looks again
        desk.tell(builder, "finish");
        let news =
            desk.until(|desk| read(desk.folder(), "input.log").contains("made your corrections"));
        let inspectors: BTreeSet<ThreadId> = news
            .iter()
            .filter_map(|news| match news {
                ClaudeNews::Thread(head) => Some(head.id),
                _ => None,
            })
            .filter(|id| threads(&desk).is_inspector(*id))
            .chain([inspector])
            .collect();
        assert_eq!(inspectors.len(), 1, "one inspector for one work");
        assert_eq!(threads(&desk).inspector_of(builder), Some(inspector));
        assert_eq!(threads(&desk).inspector_of(other), None);
        assert!(!threads(&desk).is_inspector(MAIN_THREAD));
    }
}

/// The bodies Claude plays (`super::body`): the Claude player, a real player under the rules,
/// and the hand of the player.
#[cfg(unix)]
mod bodies {
    use bevy::math::{IVec3, Vec3};
    use serde_json::{json, Value};
    use shared::claude::{ClaudeNews, ClaudeOrder, MAIN_THREAD};
    use shared::messages::NetworkAction;
    use shared::players::game_mode::GameMode;
    use shared::world::BlockId;

    use super::super::AgentBridge;
    use super::at_work::{Desk, HOST};
    use crate::bots::BotStyle;
    use crate::ServerWorldMap;

    /// A solo world in survival whose player asked Claude to play, the bodies played exactly.
    fn desk() -> Desk {
        let mut desk = Desk::new("play with me");
        desk.app
            .world_mut()
            .resource_mut::<ServerWorldMap>()
            .game_mode = GameMode::Survival;
        desk.app
            .world_mut()
            .resource_mut::<AgentBridge>()
            .bodies
            .style = BotStyle::exact();
        desk
    }

    /// `body_state` of `body` once its order is no longer working.
    fn ended(desk: &mut Desk, body: &str) -> Value {
        desk.done(
            MAIN_THREAD,
            json!({ "op": "body_state", "body": body, "wait": 30.0 }),
        )
    }

    fn claude_player(desk: &Desk) -> shared::players::Player {
        let bridge = desk.app.world().resource::<AgentBridge>();
        let id = bridge.bodies.claude().expect("spawned");
        desk.app.world().resource::<ServerWorldMap>().players[&id].clone()
    }

    /// The bug caught: the Claude player did not walk under the rules of a player, or broke a
    /// block at once, or with nothing to pick up. Spawned by its tool, it walks to a goal, then
    /// breaks a block in the time a hand takes in survival, which drops its item.
    #[test]
    fn the_claude_player_walks_to_a_goal_and_breaks_a_block_under_survival_rules() {
        let mut desk = desk();
        let spawned = desk.done(
            MAIN_THREAD,
            json!({ "op": "body_control", "body": "claude", "action": "spawn" }),
        );
        assert_eq!(spawned["mode"], GameMode::Survival.name());
        let claude = claude_player(&desk);
        assert_eq!(claude.game_mode, GameMode::Survival);
        assert!(claude.inventory.inner.is_empty(), "its own inventory");

        let goal = Vec3::new(6.5, 1.0, 3.5);
        desk.done(
            MAIN_THREAD,
            json!({ "op": "body_go", "body": "claude", "to": goal.to_array() }),
        );
        let state = ended(&mut desk, "claude");
        assert_eq!(state["order"]["state"], "done", "{state}");
        let claude = claude_player(&desk);
        let feet = claude.position - Vec3::Y * claude.height / 2.0;
        assert!(feet.distance(goal) < 1.0, "walked to {feet}, not {goal}");

        // a block of dirt in the floor, beside it
        let cell = IVec3::new(7, 0, 4);
        {
            let mut world_map = desk.app.world_mut().resource_mut::<ServerWorldMap>();
            world_map.chunks.fill_box(cell, cell, BlockId::Dirt);
        }
        let ordered = desk.app.world().resource::<crate::init::ServerTime>().0;
        desk.done(
            MAIN_THREAD,
            json!({ "op": "body_break", "body": "claude", "at": cell.to_array() }),
        );
        let state = ended(&mut desk, "claude");
        assert_eq!(state["order"]["state"], "done", "{state}");
        assert_eq!(desk.block(cell), None, "broken");
        let broken = desk.app.world().resource::<crate::init::ServerTime>().0;
        assert!(
            broken > ordered + 1,
            "a hand takes several ticks to break dirt: {ordered} to {broken}"
        );
        let world_map = desk.app.world().resource::<ServerWorldMap>();
        let held = !claude_player(&desk).inventory.inner.is_empty();
        assert!(
            held || !world_map.dropped_items.ids().is_empty(),
            "the block dropped its item"
        );
    }

    /// The `Pilot` frames and `Piloting` news the game of the player was told.
    fn piloting(news: &[ClaudeNews]) -> (Vec<bool>, usize) {
        let switches = news
            .iter()
            .filter_map(|news| match news {
                ClaudeNews::Piloting(on) => Some(*on),
                _ => None,
            })
            .collect();
        let frames = news
            .iter()
            .filter(|news| matches!(news, ClaudeNews::Pilot(_)))
            .count();
        (switches, frames)
    }

    /// The `Pilot` frames told after the hand was let go (`Piloting(false)`): those of the tick
    /// it was let go in may come before.
    fn frames_after_let_go(news: &[ClaudeNews]) -> usize {
        let after = news
            .iter()
            .skip_while(|news| !matches!(news, ClaudeNews::Piloting(false)));
        after
            .filter(|news| matches!(news, ClaudeNews::Pilot(_)))
            .count()
    }

    /// Claude takes the hand of the player and walks it east: what its game is told.
    fn take_and_walk(desk: &mut Desk) -> Vec<ClaudeNews> {
        desk.done(
            MAIN_THREAD,
            json!({ "op": "body_control", "body": "player", "action": "take_hand" }),
        );
        desk.done(
            MAIN_THREAD,
            json!({ "op": "body_go", "body": "player", "to": [8.5, 1.0, 0.5] }),
        );
        let mut news = Vec::new();
        for _ in 0..10 {
            news.extend(desk.news());
        }
        news
    }

    /// The bug caught: the hand of the player was simulated on the server instead of played by
    /// its game, or kept after the player took it back. Its game is told it is played, gets the
    /// inputs of the pilot, walking, and none once the player took the hand back.
    #[test]
    fn the_hand_of_the_player_goes_to_its_game_until_it_takes_it_back() {
        let mut desk = desk();
        let news = take_and_walk(&mut desk);
        let (switches, frames) = piloting(&news);
        assert_eq!(switches, [true]);
        assert!(frames > 0, "the inputs of the pilot go to its game");
        let walks = news.iter().any(|news| match news {
            ClaudeNews::Pilot(input) => input.inputs.contains(&NetworkAction::MoveForward),
            _ => false,
        });
        assert!(walks, "the pilot walks the player");
        assert!(
            desk.player().position.x < 2.0,
            "the server did not move it itself"
        );

        let mut bridge = desk.app.world_mut().resource_mut::<AgentBridge>();
        bridge.orders.push((HOST, ClaudeOrder::TakeBack));
        let mut news = Vec::new();
        for _ in 0..10 {
            news.extend(desk.news());
        }
        let (switches, _) = piloting(&news);
        assert_eq!(switches, [false]);
        assert_eq!(
            frames_after_let_go(&news),
            0,
            "no input of Claude once taken back"
        );
        let refused = desk.call(
            MAIN_THREAD,
            json!({ "op": "body_go", "body": "player", "to": [0.5, 1.0, 0.5] }),
        );
        assert_eq!(refused["ok"], false, "{refused}");
    }

    /// The bug caught: a hand given back kept being played.
    #[test]
    fn the_hand_given_back_is_played_no_more() {
        let mut desk = desk();
        take_and_walk(&mut desk);
        desk.done(
            MAIN_THREAD,
            json!({ "op": "body_control", "body": "player", "action": "give_back" }),
        );
        let mut news = Vec::new();
        for _ in 0..10 {
            news.extend(desk.news());
        }
        let (switches, _) = piloting(&news);
        assert_eq!(switches, [false]);
        assert_eq!(frames_after_let_go(&news), 0);
    }

    /// The bug caught: an order for a body that is not there went nowhere, or to the player.
    /// It is refused, and the refusal names the tool that brings the body.
    #[test]
    fn an_order_for_a_body_not_there_is_refused() {
        let mut desk = desk();
        for body in ["claude", "player"] {
            let refused = desk.call(
                MAIN_THREAD,
                json!({ "op": "body_go", "body": body, "to": [3.5, 1.0, 0.5] }),
            );
            assert_eq!(refused["ok"], false, "{refused}");
            let why = refused["error"].as_str().unwrap_or_default();
            assert!(why.contains("body_control"), "{why}");
        }
        let said = desk.call(
            MAIN_THREAD,
            json!({ "op": "body_say", "body": "claude", "text": "hello" }),
        );
        assert_eq!(said["ok"], false);
        // an agent never plays
        let agent = desk.start_agent();
        let refused = desk.call(
            agent,
            json!({ "op": "body_control", "body": "claude", "action": "spawn" }),
        );
        assert_eq!(refused["ok"], false);
        assert!(desk
            .app
            .world()
            .resource::<AgentBridge>()
            .bodies
            .claude()
            .is_none());
    }
}
