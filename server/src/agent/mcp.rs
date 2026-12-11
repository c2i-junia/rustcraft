//! The bridge as an MCP server (the Model Context Protocol, over its Streamable HTTP transport):
//! the JSON-RPC messages POSTed to `/mcp` with the token give an MCP client, such as the Claude
//! Code that `/claude` runs (`super::claude`), the requests of the bridge as tools. Each request
//! is answered in the body of its POST; the bridge sends nothing of its own (no `GET` stream, no
//! session id), which the transport allows.

use serde_json::{json, Map, Value};

use super::api::{error, Request};

/// The version of the protocol answered to a client that names none.
const PROTOCOL_VERSION: &str = "2025-06-18";
/// The name of the server, which the client puts before its tools: `mcp__rustcraft__here`.
pub const SERVER_NAME: &str = "rustcraft";
/// What the client is told of the tools as a whole.
const INSTRUCTIONS: &str = "The tools act in the Rustcraft world of the player who runs this \
    server, as that player: start with `here` to know where they stand and look. Coordinates are \
    whole blocks: x east, y up, z south (north is -z).";

/// What the bridge makes of a JSON-RPC message of the client.
#[derive(Debug, PartialEq)]
pub enum Rpc {
    /// A notification, or the answer of the client to a request: nothing to answer.
    Nothing,
    /// The answer, given at once.
    Answer(Value),
    /// A request of the bridge, for the call of a tool: its answer goes back with `tool_result`.
    Call { id: Value, request: Request },
}

/// Reads the JSON-RPC message of `body`.
pub fn read(body: &[u8]) -> Rpc {
    let message: Value = match serde_json::from_slice(body) {
        Ok(message) => message,
        Err(err) => return Rpc::Answer(rpc_error(Value::Null, -32700, format!("not JSON: {err}"))),
    };
    let (Some(id), Some(method)) = (message.get("id"), message["method"].as_str()) else {
        return Rpc::Nothing;
    };
    let id = id.clone();
    let params = &message["params"];
    match method {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .unwrap_or(PROTOCOL_VERSION);
            Rpc::Answer(result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            ))
        }
        "ping" => Rpc::Answer(result(id, json!({}))),
        "tools/list" => Rpc::Answer(result(id, json!({ "tools": tools() }))),
        "tools/call" => call(id, params),
        method => Rpc::Answer(rpc_error(id, -32601, format!("no method {method}"))),
    }
}

/// The request of the call of a tool, named as the bridge's requests.
fn call(id: Value, params: &Value) -> Rpc {
    let name = params["name"].as_str().unwrap_or_default();
    if !tools().iter().any(|tool| tool["name"] == name) {
        return Rpc::Answer(rpc_error(id, -32602, format!("no tool {name}")));
    }
    let mut fields = match &params["arguments"] {
        Value::Object(arguments) => arguments.clone(),
        Value::Null => Map::new(),
        _ => return Rpc::Answer(rpc_error(id, -32602, "the arguments are not an object")),
    };
    fields.insert("op".into(), name.into());
    match serde_json::from_value::<Request>(Value::Object(fields)) {
        Ok(request) => Rpc::Call { id, request },
        Err(err) => Rpc::Answer(tool_result(id, &error(format!("wrong arguments: {err}")))),
    }
}

/// The answer to the call `id` of a tool: the bridge's answer as JSON text, an error of the tool
/// when the bridge refused.
pub fn tool_result(id: Value, answer: &Value) -> Value {
    result(
        id,
        json!({
            "content": [{ "type": "text", "text": answer.to_string() }],
            "isError": answer["ok"] == false,
        }),
    )
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

fn corner() -> Value {
    json!({ "type": "array", "items": { "type": "integer" }, "minItems": 3, "maxItems": 3 })
}

fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

/// The tools: the requests of the bridge but `ping` and `say` (Claude's replies already go to
/// the chat).
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "here",
            "description": "Where the player stands and looks: `feet` (x, y, z) and `block`, \
                the cell of the feet; `eyes`, `look` and `facing` (north, south, east or west); \
                `target`, the block aimed at within 96 blocks (`at`, the `face` hit and `place`, \
                the empty cell before that face); the game mode, whether the player flies, the \
                time and the other players.",
            "inputSchema": no_arguments(),
        }),
        json!({
            "name": "blocks",
            "description": "The blocks of the box between two corners, both included: \
                `palette`, the names of its blocks (air first), and `cells`, the index in \
                `palette` of each cell's block, -1 where the world is not loaded, x first, then \
                z, then y (layer by layer from the bottom). Keep boxes small: every cell is in \
                the answer.",
            "inputSchema": {
                "type": "object",
                "properties": { "min": corner(), "max": corner() },
                "required": ["min", "max"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "build",
            "description": "Puts blocks, as one edit of the player, which `undo` takes back. \
                `cells` holds x, y, z and p for each cell, one after the other, p the index of \
                its block in `palette`: \"air\", or the name of a block, with the way it faces \
                for blocks that turn (`oak_stairs@east`). A cell given twice takes its last \
                block; doors cannot be put. For boxes, a /fill command is shorter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "palette": { "type": "array", "items": { "type": "string" } },
                    "cells": { "type": "array", "items": { "type": "integer" } },
                },
                "required": ["palette", "cells"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "command",
            "description": "Runs a chat command as the player typed it (the player is an \
                operator) and gives the server's answer: /fill, /give, /tp, /time, /weather, \
                /vehicle... The edit of a /fill is done on the next tick.",
            "inputSchema": {
                "type": "object",
                "properties": { "line": { "type": "string" } },
                "required": ["line"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "undo",
            "description": "Takes back the player's last edit, a build or a /fill, yours or \
                the player's own.",
            "inputSchema": no_arguments(),
        }),
        json!({
            "name": "redo",
            "description": "Does again the last edit `undo` took back.",
            "inputSchema": no_arguments(),
        }),
    ]
}
