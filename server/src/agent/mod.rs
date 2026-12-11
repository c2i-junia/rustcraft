//! The agent bridge (`docs/rfcs/agent-bridge.md`): `/agent on` opens a solo world to a program on
//! the computer of its player, an agent such as Claude Code, which acts in it as that player
//! while it plays. The bridge listens on 127.0.0.1 (`http`) and writes where and with which
//! token in `<game folder>/agent/session.json`; the agent POSTs JSON requests (`api::Request`):
//! where the player is and looks, the blocks of a box, builds that are edits of the player
//! (one step of its undo each, `crate::world_edit`), commands run as the player typed them,
//! and lines of the chat. `/agent off`, or the end of the world's server, closes it.
//!
//! The requests are taken at each world tick (`agent_requests_system`), before the edits run;
//! a build or an undo is answered once its edit ended (`agent_replies_system`), a command once
//! the dispatcher ran it, at the start of the next tick (`take_commands`).

pub mod api;
mod http;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use serde_json::{json, Value};
use shared::messages::{ChatConversation, FullChatMessage, PlayerId, ServerToClientMessage};
use shared::world::world_edit::EditOrder;
use shared::{GameFolderPaths, GameServerConfig};

use self::api::{error, ok, Request};
use self::http::{Call, Listener, Reply};
use crate::init::{ServerLobby, ServerTime};
use crate::network::broadcast_chat::record_chat_message;
use crate::network::commands::SERVER_AUTHOR;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world_edit::Origin;

/// The folder of the game folder the session file is written in.
pub const AGENT_DIR: &str = "agent";
/// The file that tells the agent where the bridge listens, and its token.
pub const SESSION_FILE: &str = "session.json";

/// The session file of the game folder `game_folder`.
pub fn session_file(game_folder: &Path) -> PathBuf {
    game_folder.join(AGENT_DIR).join(SESSION_FILE)
}

/// The agent bridge of the server: closed until its player types `/agent on`.
#[derive(Resource, Default)]
pub struct AgentBridge {
    link: Option<Link>,
    /// The requests waiting for their edits to end, by the tickets of their orders.
    edits: HashMap<u32, Reply>,
    /// The commands the dispatcher runs next, with their tickets and the player they run as.
    commands: Vec<(u32, PlayerId, String)>,
    /// The requests waiting for their commands to run, by ticket.
    ran: HashMap<u32, Reply>,
    next_ticket: u32,
}

/// An open bridge: the listener, the calls it hands over and the session file it wrote.
struct Link {
    /// The player the agent acts as: the one who opened the bridge.
    host: PlayerId,
    /// Behind a lock for the resource to be `Sync`: only the requests system takes them.
    calls: Mutex<Receiver<Call>>,
    listener: Listener,
    session: PathBuf,
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.session);
    }
}

/// A token no one guesses: 32 hexadecimal digits.
fn new_token() -> String {
    let bytes: [u8; 16] = rand::thread_rng().gen();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes `text` to `file`, readable by its owner only, through a file beside it renamed over
/// it: an agent never reads half a session.
fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = file.with_extension("partial");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&partial)?.write_all(text.as_bytes())?;
    std::fs::rename(&partial, file)
}

impl Link {
    /// Listens and writes the session file of `game_folder` for the agent of `host`.
    fn open(
        host: PlayerId,
        host_name: &str,
        world: &str,
        game_folder: &Path,
    ) -> Result<Self, String> {
        let token = new_token();
        let (calls_tx, calls) = mpsc::channel();
        let listener = Listener::start(token.clone(), calls_tx).map_err(|err| err.to_string())?;
        let url = format!("http://127.0.0.1:{}", listener.port());
        let session = session_file(game_folder);
        let text = json!({
            "url": url,
            "token": token,
            "world": world,
            "player": host_name,
            "pid": std::process::id(),
        })
        .to_string();
        write_private(&session, &text).map_err(|err| format!("{}: {err}", session.display()))?;
        Ok(Self {
            host,
            calls: Mutex::new(calls),
            listener,
            session,
        })
    }
}

impl AgentBridge {
    /// Whether an agent may act in the world.
    pub fn is_open(&self) -> bool {
        self.link.is_some()
    }

    /// The player the agent acts as, while the bridge is open.
    pub fn host(&self) -> Option<PlayerId> {
        self.link.as_ref().map(|link| link.host)
    }

    fn ticket(&mut self) -> u32 {
        self.next_ticket = self.next_ticket.wrapping_add(1);
        self.next_ticket
    }

    /// Closes the bridge: the requests still waiting are told it closed.
    fn close(&mut self) {
        self.link = None;
        self.edits.clear();
        self.ran.clear();
        self.commands.clear();
    }

    /// The commands of the agent the dispatcher runs now, as their players typed them, each
    /// answered with `answer_command`.
    pub fn take_commands(&mut self) -> Vec<(u32, PlayerId, String)> {
        std::mem::take(&mut self.commands)
    }

    /// Answers the command of `ticket` with what the server answered its player, or tells it
    /// did not run.
    pub fn answer_command(&mut self, ticket: u32, answer: Option<String>) {
        if let Some(reply) = self.ran.remove(&ticket) {
            reply.send(match answer {
                Some(answer) => ok(json!({ "answer": answer })),
                None => error("the command did not run: the player is not in the world"),
            });
        }
    }
}

/// A line of the server to the player `id`.
fn tell(server: &mut RenetServer, id: PlayerId, content: String) {
    let line = FullChatMessage {
        author: SERVER_AUTHOR.to_string(),
        content,
        timestamp: shared::utils::unix_time_ms(),
    };
    server.send_game_message(id, ServerToClientMessage::ChatMessage(line));
}

/// Opens and closes the bridge as `/agent` asked in the tick, and answers its author; closes it
/// once its player left.
pub fn agent_switch_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (config, paths): (Res<GameServerConfig>, Res<GameFolderPaths>),
) {
    if bridge
        .host()
        .is_some_and(|host| !lobby.players.contains_key(&host))
    {
        bridge.close();
        info!("Agent bridge closed: its player left");
    }
    for (author, on) in std::mem::take(&mut world_map.agent_switches) {
        let name = lobby
            .players
            .get(&author)
            .map_or("?", |player| player.name.as_str());
        let others = |server: &mut RenetServer, content: &str| {
            for &id in lobby.players.keys().filter(|id| **id != author) {
                tell(server, id, content.to_string());
            }
        };
        if !config.is_solo || !config.is_owner(author) {
            let why = "Only the player of a solo world opens it to an agent".to_string();
            tell(&mut server, author, why);
            continue;
        }
        match (on, bridge.is_open()) {
            (true, true) => tell(
                &mut server,
                author,
                "An agent may already act in this world (/agent off closes it)".to_string(),
            ),
            (true, false) => {
                match Link::open(author, name, &config.world_name, &paths.game_folder_path) {
                    Ok(link) => {
                        let session = link.session.display().to_string();
                        info!("Agent bridge open on port {}", link.listener.port());
                        bridge.link = Some(link);
                        tell(
                            &mut server,
                            author,
                            format!(
                                "An agent on this computer may now act in this world as you, \
                                 with {session}. /agent off closes it"
                            ),
                        );
                        others(
                            &mut server,
                            &format!("{name} let an agent act in this world"),
                        );
                    }
                    Err(err) => tell(
                        &mut server,
                        author,
                        format!("The agent bridge could not open: {err}"),
                    ),
                }
            }
            (false, true) => {
                bridge.close();
                info!("Agent bridge closed");
                tell(
                    &mut server,
                    author,
                    "No agent may act in this world any more".to_string(),
                );
                others(&mut server, "The agent no longer acts in this world");
            }
            (false, false) => tell(
                &mut server,
                author,
                "No agent may act in this world".to_string(),
            ),
        }
    }
}

/// Takes the agent's requests of the tick: answers at once those that read the world or write
/// in the chat, orders its builds and undos as edits of its player, answered once they ended,
/// and hands its commands to the dispatcher.
pub fn agent_requests_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (time, config, mut chat): (
        Res<ServerTime>,
        Res<GameServerConfig>,
        ResMut<ChatConversation>,
    ),
) {
    let Some(link) = bridge.link.as_ref() else {
        return;
    };
    let host = link.host;
    let calls: Vec<Call> = match link.calls.lock() {
        Ok(calls) => calls.try_iter().collect(),
        Err(_) => Vec::new(),
    };
    for Call { request, reply } in calls {
        match request {
            Request::Ping => reply.send(ok(json!({
                "world": config.world_name,
                "player": lobby.players.get(&host).map(|player| player.name.as_str()),
            }))),
            Request::Here => reply.send(here(&world_map, host, &lobby, time.0)),
            Request::Blocks { min, max } => {
                reply.send(api::read_blocks(&world_map.chunks, min, max))
            }
            Request::Build { palette, cells } => match api::cell_edit(&palette, &cells) {
                Ok(edit) if edit.is_empty() => {
                    reply.send(ok(json!({ "changed": 0 })));
                }
                Ok(edit) => {
                    let ticket = bridge.ticket();
                    bridge.edits.insert(ticket, reply);
                    world_map
                        .world_edit
                        .order_cells(host, edit, Origin::Agent(ticket));
                }
                Err(why) => reply.send(error(why)),
            },
            Request::Undo | Request::Redo => {
                let order = match request {
                    Request::Undo => EditOrder::Undo,
                    _ => EditOrder::Redo,
                };
                let ticket = bridge.ticket();
                bridge.edits.insert(ticket, reply);
                world_map
                    .world_edit
                    .order(host, order, Origin::Agent(ticket));
            }
            Request::Command { line } => {
                let line = line.trim();
                let line = format!("/{}", line.strip_prefix('/').unwrap_or(line));
                let ticket = bridge.ticket();
                bridge.ran.insert(ticket, reply);
                bridge.commands.push((ticket, host, line));
            }
            Request::Say { text, name } => {
                let name = name.unwrap_or_else(|| api::DEFAULT_SAY_NAME.to_string());
                reply.send(say(&mut server, &lobby, &mut chat, &name, text));
            }
        }
    }
}

/// The answer to `here`: the view of the player the agent acts as, the time, the other players.
fn here(world_map: &ServerWorldMap, host: PlayerId, lobby: &ServerLobby, time: u64) -> Value {
    let Some(player) = world_map.players.get(&host) else {
        return error("the player is not in the world");
    };
    let mut view = api::player_view(&world_map.chunks, player);
    let others: Vec<Value> = lobby
        .players
        .keys()
        .filter(|id| **id != host)
        .filter_map(|id| world_map.players.get(id))
        .map(api::other_player)
        .collect();
    if let Some(map) = view.as_object_mut() {
        map.insert("time".into(), json!(time));
        map.insert("others".into(), Value::Array(others));
    }
    ok(view)
}

/// Writes `text` in the chat of every player under `name`, kept in its history as a player's
/// line; refused under a name a player or the server has.
fn say(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    chat: &mut ChatConversation,
    name: &str,
    text: String,
) -> Value {
    let taken = lobby
        .players
        .values()
        .map(|player| player.name.as_str())
        .chain([SERVER_AUTHOR]);
    if !api::say_name_allowed(name, taken) {
        return error(format!(
            "{name} is no name to speak under: 1 to {} letters, digits, spaces, _ or -, \
             and no player's",
            api::SAY_NAME_CHARS
        ));
    }
    let Some(line) = record_chat_message(chat, name, text, shared::utils::unix_time_ms()) else {
        return error("the text is empty or too long for the chat");
    };
    for &id in lobby.players.keys() {
        server.send_game_message(id, ServerToClientMessage::ChatMessage(line.clone()));
    }
    ok(json!({}))
}

/// Answers the agent's builds, undos and redos whose edits ended in the tick.
pub fn agent_replies_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    for (ticket, news) in std::mem::take(&mut world_map.world_edit.agent_news) {
        if let Some(reply) = bridge.edits.remove(&ticket) {
            reply.send(api::edit_answer(&news));
        }
    }
}
