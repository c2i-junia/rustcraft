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
    server, as that player: start with `here` to know where they stand and look. All but `act` \
    work at a distance: never move the player unless they ask for it. Coordinates are whole \
    blocks: x east, y up, z south (north is -z).";

/// The field of an answer that holds a picture, a JPEG in base 64.
pub const JPEG: &str = "jpeg";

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
    read_as(body, thread, false)
}

/// `read`, from an inspector when `inspector`: it has `inspector_tools` only.
pub fn read_as(body: &[u8], thread: Option<ThreadId>, inspector: bool) -> Rpc {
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
        "tools/list" => {
            let tools = tools_of(thread, inspector);
            Rpc::Answer(result(id, json!({ "tools": tools })))
        }
        "tools/call" => call(id, params, tools_of(thread, inspector)),
        method => Rpc::Answer(rpc_error(id, -32601, format!("no method {method}"))),
    }
}

/// The request of the call of a tool, named as the bridge's requests.
fn call(id: Value, params: &Value, tools: Vec<Value>) -> Rpc {
    let name = params["name"].as_str().unwrap_or_default();
    if !tools.iter().any(|tool| tool["name"] == name) {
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
/// when the bridge refused, or a picture (`JPEG`) as an image.
pub fn tool_result(id: Value, answer: &Value) -> Value {
    let content = match answer[JPEG].as_str() {
        Some(jpeg) => json!({ "type": "image", "data": jpeg, "mimeType": "image/jpeg" }),
        None => json!({ "type": "text", "text": answer.to_string() }),
    };
    result(
        id,
        json!({ "content": [content], "isError": answer["ok"] == false }),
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
pub const WORK: [&str; 6] = ["build", "terraform", "path", "scatter", "furnish", "act"];

/// The tools of the thread `thread` of `/claude`: those that act in the world, but for Claude,
/// who directs, the tools of the agents instead of their work. Without a thread, for an agent
/// the player runs, those that act in the world.
pub fn tools(thread: Option<ThreadId>) -> Vec<Value> {
    let mut tools = world_tools();
    if thread.is_some() {
        tools.push(teleport_tool());
    }
    // the bodies are played by Claude, who talks with the player
    if thread == Some(MAIN_THREAD) {
        tools.extend(super::body::tools());
    }
    if thread == Some(MAIN_THREAD) {
        tools.retain(|tool| !WORK.iter().any(|work| tool["name"] == *work));
        tools.extend(agent_tools());
        tools.push(remember_tool());
        tools.push(super::plan::tool());
    }
    tools
}

/// The tools of the thread `thread`, an inspector when `inspector`.
pub fn tools_of(thread: Option<ThreadId>, inspector: bool) -> Vec<Value> {
    match (thread, inspector) {
        (Some(_), true) => inspector_tools(),
        _ => tools(thread),
    }
}

/// The tools of an inspector: those that read, and `tell_agent` to the agent it inspects. None
/// changes the world.
pub fn inspector_tools() -> Vec<Value> {
    let mut tools = reading_tools();
    tools.extend(
        agent_tools()
            .into_iter()
            .filter(|tool| tool["name"] == "tell_agent"),
    );
    tools
}

/// The only way a thread of `/claude` moves its player: an agent the player runs itself
/// (`/agent on`) has `/tp`.
fn teleport_tool() -> Value {
    json!({
        "name": "teleport",
        "description": "Teleports the player, only when they asked to be moved. `to` is what \
            /tp takes: \"x y z\" or the name of a player. `asked` quotes the words of the \
            player's message that ask for it: refused when the player did not write them to you.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "to": { "type": "string" },
                "asked": { "type": "string" },
            },
            "required": ["to", "asked"],
            "additionalProperties": false,
        },
    })
}

/// The memory of the world, which Claude keeps from a session to the next (`super::memory`).
fn remember_tool() -> Value {
    json!({
        "name": "remember",
        "description": "Keeps something in your memory of this world, which you find again the \
            next time it opens (the player reads and edits it too), or forgets it with \
            `forget`. `section`: `places` (a place the player names, \"my base\": `at` its \
            coordinates, where the player stood as they wrote by default, `text` a short note), \
            `tastes` (what they like: a style, a material) or `ongoing` (the work under way or \
            planned). `key`: the name of the entry, which a new `text` replaces. The places \
            come back in `here` and go to the agents with their tasks.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "section": { "enum": ["places", "tastes", "ongoing"] },
                "key": { "type": "string" },
                "text": { "type": "string" },
                "at": corner(),
                "forget": { "type": "boolean" },
            },
            "required": ["section", "key"],
            "additionalProperties": false,
        },
    })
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

fn flat_corner() -> Value {
    json!({ "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2 })
}

fn point() -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 })
}

/// A shape of `build` (`super::shapes`).
fn shape() -> Value {
    json!({
        "type": "object",
        "properties": {
            "shape": {
                "enum": [
                    "box", "cylinder", "sphere", "dome", "cone", "pyramid", "line", "roof",
                ],
            },
            "from": corner(),
            "to": corner(),
            "block": { "type": "string" },
            "fill": { "enum": ["solid", "hollow", "walls", "outline"] },
            "axis": { "enum": ["x", "y", "z"] },
            "gable": { "type": "string" },
            "ridge": { "type": "string" },
            "only": { "type": "string" },
            "repeat": {
                "type": "array",
                "items": { "type": "integer" },
                "minItems": 4,
                "maxItems": 4,
            },
        },
        "required": ["shape", "from", "to", "block"],
        "additionalProperties": false,
    })
}

/// The tools that act in the world: the requests of the bridge but `ping` and `say` (Claude's
/// replies already go to the chat).
fn world_tools() -> Vec<Value> {
    let mut tools = reading_tools();
    tools.extend(acting_tools());
    tools
}

/// The tools that read the world, at any distance the world is loaded at.
fn reading_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "copy_style",
            "description": "The palette of the building in the box `min`..`max` (corners, \
                both included; 262 144 cells at most), sorted by use, to build in its style: \
                `walls`, `floor`, `roof` (its stairs and slabs, and the top of its walls), \
                `frames` (around the doors and windows, and the corners), `openings` (doors, \
                glass, panes), `details` (fences, lanterns, trapdoors, signs...) and `fill` \
                (inside the walls); for each, [block, share] the most used first. The land \
                under it and what grows there are left out.",
            "inputSchema": {
                "type": "object",
                "properties": { "min": corner(), "max": corner() },
                "required": ["min", "max"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "here",
            "description": "Where the player stands and looks: `feet` (x, y, z) and `block`, \
                the cell of the feet; `eyes`, `look` and `facing` (north, south, east or west); \
                `target`, the block aimed at within 96 blocks (`at`, the `face` hit and `place`, \
                the empty cell before that face); the game mode, whether the player flies, its \
                health and food (of 20), its effects; the hour (0 to 24), the weather, the \
                biome, the difficulty; the other players and the nearest mobs (`id`, `kind`, \
                `at`, `distance`). For a thread of /claude, `asked` holds `feet`, `block`, `eyes`, \
                `look`, `facing` and `target` as they were when the player asked for its work: \
                place the work from them, not from where the player is now.",
            "inputSchema": no_arguments(),
        }),
        json!({
            "name": "look",
            "description": "A picture of the world, drawn by the game. Without arguments, what \
                the player saw as they asked for the work (what they see now, outside /claude); \
                else the view from the point `from` toward the point `at` \
                (without `from`, from the player's eyes), wherever the world is loaded and \
                without moving the player. Check what you built with it, from outside, a little \
                above, 15 to 40 blocks away.",
            "inputSchema": {
                "type": "object",
                "properties": { "from": point(), "at": point() },
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "terrain",
            "description": "The lie of the land between two corners [x, z], both included, at \
                most 4096 columns: `ground`, the height of the ground (or of the water) of each \
                column, a row for each z from the north, each from the west; `surface`, a letter \
                for the block there, told by `legend`, `?` where the world is not loaded; `over`, \
                how high the trees and plants on it reach, when there are some. `step` reads one \
                column every few blocks, for a wide area; `top` reads from that y down, for the \
                floor of a cave or under a roof. Read it before you place a building.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "min": flat_corner(),
                    "max": flat_corner(),
                    "step": { "type": "integer" },
                    "top": { "type": "integer" },
                },
                "required": ["min", "max"],
                "additionalProperties": false,
            },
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
            "name": "find",
            "description": "The nearest blocks of a kind: `block` is its name, or words its name \
                holds (\"diamond\", \"oak log\"). Around the player or `near`, within `radius` \
                (128 at most), `count` of them (8 by default).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "block": { "type": "string" },
                    "near": corner(),
                    "radius": { "type": "integer" },
                    "count": { "type": "integer" },
                },
                "required": ["block"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "mobs",
            "description": "The mobs around the player or `near`, within `radius` (64 by \
                default), of `kind` if given: their id, kind, place, distance and health, whether \
                they are young or still, and their owner.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string" },
                    "near": corner(),
                    "radius": { "type": "number" },
                },
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "inspect",
            "description": "A block, with what it holds (the slots of a chest, a furnace), says \
                (a sign) or shows (an item frame, a flower pot).",
            "inputSchema": {
                "type": "object",
                "properties": { "at": corner() },
                "required": ["at"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "search",
            "description": "The names of the game that hold every word of `text`, as the \
                commands and the tools take them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "what": {
                        "enum": [
                            "blocks", "items", "mobs", "sounds", "effects", "enchantments",
                            "biomes", "blueprints",
                        ],
                    },
                    "text": { "type": "string" },
                },
                "required": ["what"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "recipe",
            "description": "How an item is crafted (the grid, row by row, `#family` for any item \
                of a family) and smelted, what it smelts into, how long it burns, what it goes \
                into, and the enchantments it takes.",
            "inputSchema": {
                "type": "object",
                "properties": { "item": { "type": "string" } },
                "required": ["item"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "wait",
            "description": "Waits `seconds` in the world (120 at most): for a crop, a furnace, a \
                mob, an effect, or between the moments of a show.",
            "inputSchema": {
                "type": "object",
                "properties": { "seconds": { "type": "number" } },
                "required": ["seconds"],
                "additionalProperties": false,
            },
        }),
    ]
}

/// How the agents name the way a block turns (`names::agent_block`), in the tools that put and
/// read blocks.
pub const TURNS: &str = "A block that turns is named with the side it is placed from, \
`name@north`, `@south`, `@east` or `@west` (none: from the north): turned as a player standing on \
that side of its cell, looking at it, places it. Its front faces that side: the lock of a chest, \
the mouth of a furnace, the seat of a chair (who sits there looks that way), the low step of a \
stair (it climbs away from that side: `oak_stairs@south` climbs toward the north), the foot of a \
bed (its head on the other side), the front of a door. A ladder, a wall torch, a painting, an item \
frame, a wall banner or a lever hangs on the wall across (`ladder@south` hangs on the wall north \
of its cell). A conveyor carries away from that side. `look`, `blocks` and `inspect` name the \
blocks the same way.";

/// The zone of a tool that works on the land: a box of columns, or a disc.
fn zone_properties() -> Map<String, Value> {
    let properties = json!({
        "min": flat_corner(),
        "max": flat_corner(),
        "center": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 3 },
        "radius": { "type": "number" },
    });
    match properties {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The points of a line of the land, `[x, z]` or `[x, y, z]` each.
fn line_points() -> Value {
    json!({
        "type": "array",
        "items": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 3 },
    })
}

fn terraform_tool() -> Value {
    let mut properties = zone_properties();
    properties.extend(
        json!({
            "brush": { "enum": ["raise", "lower", "flatten", "smooth", "carve", "paint"] },
            "amount": { "type": "integer" },
            "height": { "type": "integer" },
            "soft": { "type": "number" },
            "block": { "type": "string" },
            "points": line_points(),
            "width": { "type": "number" },
            "depth": { "type": "integer" },
            "water": { "type": "boolean" },
            "level": { "type": "integer" },
        })
        .as_object()
        .cloned()
        .unwrap_or_default(),
    );
    json!({
        "name": "terraform",
        "description": format!("Reshapes the ground of a zone, at any distance, as one edit of \
            the player, which `undo` takes back. The zone: `min` and `max` [x, z], or a `radius` \
            around `center` (where the player stood as they asked by default); {} columns at \
            most. `brush`:\n\
            - raise / lower: by `amount` blocks (4 by default), easing over the `soft` columns of \
            its edge (a third of its half-width by default), a hill or a hollow;\n\
            - flatten: to `height`, the y of the top of the ground (that of the middle by \
            default), filling and cutting, `soft` columns of its edge eased (none by default);\n\
            - smooth: evens out bumps and pits, each column toward the mean of those within \
            `amount` (2 by default);\n\
            - carve: a riverbed or a ditch along `points` (one point: from where the player \
            asked), `width` wide (5) and `depth` deep (3) in its middle, rounded; `water` fills \
            it up to `level` (a block under the lowest ground of the line by default): a river, \
            a moat, a pond (a short line);\n\
            - paint: lays `block` (or a mix: `grass,coarse_dirt`) as the surface: grass, sand, \
            snow, gravel, a dirt path.\n\
            The ground moved keeps its own surface and what lay under it, unless `block` names \
            another surface. Only natural ground is touched: a column under a building, a \
            path or anything a player laid is `kept` as it is. Plants and trees follow their \
            ground; a riverbed takes the trees it runs through. The answer tells the columns \
            changed and kept, the trees moved and removed, and the lowest and highest ground \
            laid.", super::land::MAX_ZONE_COLUMNS),
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": ["brush"],
            "additionalProperties": false,
        },
    })
}

fn path_tool() -> Value {
    json!({
        "name": "path",
        "description": "Lays a road, a path, a bridge or a tunnel through `points` ([x, z] or \
            [x, y, z]; one point: from where the player asked), as one edit of the player, \
            which `undo` takes back. Along the land, its line is found from point to point: it \
            climbs or goes down a block at most from a cell to the next, with a stair there, \
            goes around buildings, and around water, or over it on a bridge with `water`: \
            `bridge` (a deck of `bridge`, oak planks by default, `rails` on its sides, pillars \
            under it). With `tunnel`, it goes straight from point to point at an even slope, \
            dug through the hills (3 blocks of room), and laid on the land where it comes out. \
            `width` (3 by default, 1 to 9), `block` the road (gravel by default; a mix: \
            `gravel,cobblestone`), `border` the cells along its sides, `stairs` (hewn stone by \
            default), `lanterns` every so many cells (on a post beside the road, hung from the \
            roof of a tunnel), `lantern`. Trees and plants on its way are taken away. Add \
            points between to lead it. The answer tells its `route`, [x, y, z] for each cell \
            of its middle (y: the top of the road), its `length`, the `stairs`, `bridge` cells \
            and `lanterns` laid, and the columns `kept` (built on, left alone).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "points": line_points(),
                "width": { "type": "integer" },
                "block": { "type": "string" },
                "border": { "type": "string" },
                "stairs": { "type": "string" },
                "water": { "enum": ["avoid", "bridge"] },
                "bridge": { "type": "string" },
                "rails": { "type": "string" },
                "tunnel": { "type": "boolean" },
                "lanterns": { "type": "integer" },
                "lantern": { "type": "string" },
            },
            "required": ["points"],
            "additionalProperties": false,
        },
    })
}

fn scatter_tool() -> Value {
    let mut properties = zone_properties();
    properties.extend(
        json!({
            "kinds": { "type": "array", "items": { "type": "string" } },
            "weights": { "type": "array", "items": { "type": "number" } },
            "density": { "type": "number" },
            "spacing": { "type": "number" },
            "on": { "type": "array", "items": { "type": "string" } },
            "seed": { "type": "integer" },
        })
        .as_object()
        .cloned()
        .unwrap_or_default(),
    );
    let grown = crate::world::generation::GROWN.join(", ");
    json!({
        "name": "scatter",
        "description": format!("Peoples a zone with trees, bushes, rocks and plants, as one \
            edit of the player, which `undo` takes back. The zone: `min` and `max` [x, z], or a \
            `radius` around `center` (where the player stood as they asked by default). \
            `kinds`: what grows, each taken as often as its `weights` (alike by default): the \
            trees and the like the world grows ({grown}), `rock` and `boulder`, or a plant, by \
            the name of its block (poppy, dandelion, tall_grass, fern, mushroom...). \
            `density`: the share of the columns something is tried on (0.05 by default: a \
            wood; 0.01 a few trees in a meadow, 0.3 a field of flowers). `spacing`: the fewest \
            blocks between two things grown (by default 5 between trees, 1 between plants). \
            Everything grows on natural ground only (grass, dirt, sand, snow, stone...), or \
            only on the grounds named in `on`: never on a block a player laid, in water, nor \
            into anything standing there. `seed` gives another draw. The answer tells how many \
            of each kind `grown` and where each was `placed`."),
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": ["kinds"],
            "additionalProperties": false,
        },
    })
}

/// The tools that change the world or the player.
fn acting_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "build",
            "description": format!("Puts blocks, at any distance, as one edit of the player, which `undo` \
                takes back: `shapes`, drawn one over the other, then `cells`.\n\
                A shape fills the box `from`..`to` with `block`: a name (a block that turns with \
                its side, below), a mix (`stone,cobblestone`), or `air` to dig. `box`; `cylinder` (along `axis`, y by default); `sphere`; `dome`; `cone`; \
                `pyramid` (its stairs turned outward); `line` from one corner to the other; \
                `roof`, a gable roof whose two slopes climb, a block up for a block in, from the \
                lowest y of the box and its long sides to a ridge along `axis` (x or z, the long \
                side by default): give it stairs as `block`, which are turned, `gable`, the block \
                that closes its two ends, and `ridge`, that of the top row when its width is odd. \
                `fill`: solid (default), hollow (a closed skin; no floor under a dome, a cone or \
                a pyramid), walls (the sides only), outline (the edges). `only` lays over that \
                block alone: `air` keeps what stands there. `repeat` [dx, dy, dz, times] draws \
                the shape `times` times, each a step further: columns, windows, steps, fences.\n\
                `cells` holds x, y, z and p for each cell, one after the other, p the index of \
                its block in `palette`. A cell given twice takes its last block. Doors, beds and \
                wide paintings are put whole from their first half: the bottom of a door, the \
                foot of a bed.\n{TURNS}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "shapes": { "type": "array", "items": shape() },
                    "palette": { "type": "array", "items": { "type": "string" } },
                    "cells": { "type": "array", "items": { "type": "integer" } },
                },
                "additionalProperties": false,
            },
        }),
        terraform_tool(),
        path_tool(),
        scatter_tool(),
        json!({
            "name": "furnish",
            "description": "Does at a distance what hands do to the block `at`: puts `items` in a \
                chest, a barrel or a furnace (`empty` takes out first what a chest holds), writes \
                `sign` on a sign (4 lines of 30 characters, \\n between them), makes an item \
                frame or a flower pot `show` an item (`air` for nothing), and with `switch` opens \
                or shuts a door, a trapdoor or a gate, or switches a lever. The answer is the \
                block after, and in `left` what did not fit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "at": corner(),
                    "items": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "item": { "type": "string" },
                                "count": { "type": "integer" },
                            },
                            "required": ["item"],
                            "additionalProperties": false,
                        },
                    },
                    "empty": { "type": "boolean" },
                    "sign": { "type": "string" },
                    "show": { "type": "string" },
                    "switch": { "type": "boolean" },
                },
                "required": ["at"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "command",
            "description": "Runs a chat command as the player typed it (the player is an \
                operator), or the commands of `lines`, one after the other, each once the one \
                before ended, and gives what the server answered to each: /fill, /replace, \
                /copy, /paste, /give, /summon, /effect, /time, /weather, /locate... Give \
                several commands that go together in `lines`, 64 at most.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "line": { "type": "string" },
                    "lines": { "type": "array", "items": { "type": "string" } },
                },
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
                south, east, west), a `mob` (its id in `mobs`) or along a `look` [x, y, z], \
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
