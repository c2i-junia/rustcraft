//! The bridge as an MCP server (the Model Context Protocol, over its Streamable HTTP transport):
//! the JSON-RPC messages POSTed to `/mcp` with the token give an MCP client, such as the Claude
//! Code that `/claude` runs (`super::claude`), the requests of the bridge as tools. A thread of
//! `/claude` POSTs to a path of its own, `/mcp/<id>`: Claude has the tools that direct its agents
//! there, and not those that do their work. Each request is answered in the body of its POST; the
//! bridge sends nothing of its own (no `GET` stream, no session id), which the transport allows.

use serde_json::{json, Map, Value};
use shared::claude::{ThreadId, MAIN_THREAD};

use super::api::{error, Request};
use super::threads::MAX_AGENTS;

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

/// Reads the JSON-RPC message of `body`, from the thread `thread` of `/claude`, if any.
pub fn read(body: &[u8], thread: Option<ThreadId>) -> Rpc {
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
        "tools/list" => Rpc::Answer(result(id, json!({ "tools": tools(thread) }))),
        "tools/call" => call(id, params, thread),
        method => Rpc::Answer(rpc_error(id, -32601, format!("no method {method}"))),
    }
}

/// The request of the call of a tool, named as the bridge's requests.
fn call(id: Value, params: &Value, thread: Option<ThreadId>) -> Rpc {
    let name = params["name"].as_str().unwrap_or_default();
    if !tools(thread).iter().any(|tool| tool["name"] == name) {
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

/// The tools that change the world or the player piece by piece: the work of the agents, which
/// Claude hands them.
const WORK: [&str; 2] = ["build", "act"];

/// The tools of the thread `thread` of `/claude`: those that act in the world, but for Claude,
/// who directs, the tools of the agents instead of their work. Without a thread, for an agent
/// the player runs, those that act in the world.
pub fn tools(thread: Option<ThreadId>) -> Vec<Value> {
    let mut tools = world_tools();
    if thread == Some(MAIN_THREAD) {
        tools.retain(|tool| !WORK.iter().any(|work| tool["name"] == *work));
        tools.extend(agent_tools());
    }
    tools
}

/// The tools that direct the agents.
fn agent_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "start_agent",
            "description": format!(
                "Starts an agent on a task in the world, and returns its number at once: it \
                 works on its own, {MAX_AGENTS} at most at a time, and the game tells you its \
                 report when it ends. `title`: the task in 2 to 4 words, in the player's \
                 language, which the player sees. `task`: all the agent needs to know, as it \
                 sees nothing of this conversation."
            ),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "task": { "type": "string" },
                },
                "required": ["title", "task"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "tell_agent",
            "description": "Writes to an agent: at work, it reads the message on its way; done \
                or stopped, it goes back to work with it, remembering what it did.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent": { "type": "integer" },
                    "message": { "type": "string" },
                },
                "required": ["agent", "message"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "stop_agent",
            "description": "Stops an agent where it is. What it built stays.",
            "inputSchema": {
                "type": "object",
                "properties": { "agent": { "type": "integer" } },
                "required": ["agent"],
                "additionalProperties": false,
            },
        }),
    ]
}

/// The tools that act in the world: the requests of the bridge but `ping` and `say` (Claude's
/// replies already go to the chat).
fn world_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "here",
            "description": "Where the player stands and looks: `feet` (x, y, z) and `block`, \
                the cell of the feet; `eyes`, `look` and `facing` (north, south, east or west); \
                `target`, the block aimed at within 96 blocks (`at`, the `face` hit and `place`, \
                the empty cell before that face); the game mode, whether the player flies, the \
                time, the other players and the nearest mobs (`id`, `kind`, `at`, `distance`).",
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
                the player's own. Refused while another agent works: it would take back its \
                work.",
            "inputSchema": no_arguments(),
        }),
        json!({
            "name": "redo",
            "description": "Does again the last edit `undo` took back.",
            "inputSchema": no_arguments(),
        }),
        json!({
            "name": "inventory",
            "description": format!(
                "The inventory of the player: `selected`, the hotbar slot in hand, and \
                 `in_hand`, what it holds; `cursor`, the stack the cursor holds; `open`, the \
                 table, chest or furnace open; `slots`, the slots that hold something, as \
                 [slot, \"item xcount\"]. Slots: {}.",
                super::api::slot_layout()
            ),
            "inputSchema": no_arguments(),
        }),
        json!({
            "name": "act",
            "description": "Does with the hands of the player what a player does, under the \
                rules of the game, step after step. A step gives `inventory`, actions of the \
                open inventory as the game sends them (\"Close\", {\"LeftClickSlot\": 9}, \
                {\"RightClickSlot\": 9}, {\"QuickMoveSlot\": 9} to shift-click (it puts armour \
                on and takes it off), {\"SwapWithHotbar\": {\"slot\": 12, \"hotbar\": 0}}, \
                {\"DropSlot\": {\"slot\": 3, \"all\": true}}, {\"OpenChest\": [x, y, z]}, \
                {\"OpenCraftingTable\": [x, y, z]}, {\"OpenFurnace\": [x, y, z]}, \
                \"TakeCraftResult\", \"CraftAll\", {\"SwapHands\": 0}...), done first; then \
                `click` (\"use\", the right button: place, use, eat, open, ride; \"hit\", the \
                left: break, strike) aimed at a `block` (with its `face`: up, down, north, \
                south, east, west), a `mob` (its id in `here`) or along a `look` [x, y, z], \
                with the item of the `hotbar` slot in hand, and `keys` (forward, back, left, \
                right, jump, sneak, sprint, toggle_fly, glide, use_accessory, slide), held \
                `hold` seconds (0: one tick; eating holds 2). The player reaches 5 blocks. \
                The answer gives the slots changed, [slot, before, after], what is in hand \
                and on the cursor, and what the aim met instead of its block.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "inventory": { "type": "array" },
                                "hotbar": { "type": "integer" },
                                "click": { "enum": ["use", "hit"] },
                                "block": corner(),
                                "face": {
                                    "enum": ["up", "down", "north", "south", "east", "west"],
                                },
                                "mob": { "type": "string" },
                                "look": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                },
                                "keys": { "type": "array", "items": { "type": "string" } },
                                "hold": { "type": "number" },
                            },
                            "additionalProperties": false,
                        },
                    },
                },
                "required": ["steps"],
                "additionalProperties": false,
            },
        }),
    ]
}
