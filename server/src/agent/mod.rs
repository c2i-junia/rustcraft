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
//!
//! The agent acts with the hands of the player too (`hands`): its inventory, its buttons aimed at
//! a block or a mob, its keys, merged into its inputs before the server simulates them.
//!
//! The same requests are the tools of an MCP client on `/mcp` (`mcp`), whose configuration the
//! bridge writes beside the session file. `/claude <message>` opens the bridge and hands the
//! message to Claude, a conversation with Claude Code, the CLI of the player's computer
//! (`claude`); Claude directs agents, conversations too, that do the work in the world with the
//! tools of the bridge (`threads`). The player follows them all in the threads of the game
//! (`shared::claude`), which `/claude` alone opens, and writes to them or stops them there.

pub mod api;
pub mod claude;
pub mod guide;
pub mod hands;
mod http;
pub mod mcp;
#[cfg(test)]
mod tests;
pub mod threads;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use std::time::Instant;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use serde_json::{json, Value};
use shared::claude::{ClaudeNews, ClaudeOrder, ThreadId, MAIN_THREAD, MESSAGE_CHARS};
use shared::features::FeatureCodec;
use shared::messages::{
    ChatConversation, FeatureMessage, FullChatMessage, LangText, PlayerId, ServerToClientMessage,
};
use shared::world::world_edit::EditOrder;
use shared::{GameFolderPaths, GameServerConfig};

use self::api::{error, ok, Request};
use self::http::{Call, Listener, Reply};
use self::threads::{Desk, Threads};
use crate::init::{ServerLobby, ServerTime};
use crate::modules::ServerModule;
use crate::network::broadcast_chat::record_chat_message;
use crate::network::commands::SERVER_AUTHOR;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world_edit::Origin;

/// The folder of the game folder the session file is written in.
pub const AGENT_DIR: &str = "agent";
/// The file that tells the agent where the bridge listens, and its token.
pub const SESSION_FILE: &str = "session.json";
/// The configuration of an MCP client for the bridge (`claude --mcp-config <file>`).
pub const MCP_CONFIG_FILE: &str = "mcp.json";

/// The session file of the game folder `game_folder`.
pub fn session_file(game_folder: &Path) -> PathBuf {
    game_folder.join(AGENT_DIR).join(SESSION_FILE)
}

/// The MCP configuration file of the game folder `game_folder`.
pub fn mcp_config_file(game_folder: &Path) -> PathBuf {
    game_folder.join(AGENT_DIR).join(MCP_CONFIG_FILE)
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
    /// The `act`s under way, done by the hands of the player.
    pub(crate) hands: hands::Hands,
    /// The requests waiting for their `act`s to end, by ticket.
    acts: HashMap<u32, Act>,
    next_ticket: u32,
    /// The threads of `/claude`, which act through the bridge.
    pub threads: Threads,
    /// The player who talks with Claude, told of its threads.
    claude_host: Option<PlayerId>,
    /// What the players ordered from the threads in the tick, with their authors.
    orders: Vec<(PlayerId, ClaudeOrder)>,
}

/// An `act` under way: what it takes to answer it.
struct Act {
    reply: Reply,
    /// What the inventory held before.
    before: BTreeMap<u32, String>,
    /// The thread that asked for it.
    thread: Option<ThreadId>,
}

/// An open bridge: the listener, the calls it hands over and the files it wrote.
struct Link {
    /// The player the agent acts as: the one who opened the bridge.
    host: PlayerId,
    /// Behind a lock for the resource to be `Sync`: only the requests system takes them.
    calls: Mutex<Receiver<Call>>,
    listener: Listener,
    /// Where it listens, and its token.
    url: String,
    token: String,
    /// The folder of the files it wrote.
    dir: PathBuf,
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.dir.join(SESSION_FILE));
        let _ = std::fs::remove_file(self.dir.join(MCP_CONFIG_FILE));
        let _ = std::fs::remove_dir_all(self.dir.join(threads::THREADS_DIR));
    }
}

/// A token no one guesses: 32 hexadecimal digits.
fn new_token() -> String {
    let bytes: [u8; 16] = rand::thread_rng().gen();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The configuration of an MCP client for the bridge at `url`, bearing `token`.
fn mcp_config(url: &str, token: &str) -> Value {
    json!({
        "mcpServers": {
            mcp::SERVER_NAME: {
                "type": "http",
                "url": url,
                "headers": { "Authorization": format!("Bearer {token}") },
            },
        },
    })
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
        let mcp_file = mcp_config_file(game_folder);
        let mcp = mcp_config(&format!("{url}{}", http::MCP_PATH), &token).to_string();
        let link = Self {
            host,
            calls: Mutex::new(calls),
            listener,
            url,
            token,
            dir: game_folder.join(AGENT_DIR),
        };
        write_private(&mcp_file, &mcp).map_err(|err| format!("{}: {err}", mcp_file.display()))?;
        Ok(link)
    }

    /// What starting a thread of `/claude` takes, for the player `player` of the world `world`.
    fn desk<'a>(&'a self, player: &'a str, world: &'a str) -> Desk<'a> {
        Desk {
            player,
            world,
            dir: &self.dir,
            url: &self.url,
            token: &self.token,
        }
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

    /// Closes the bridge: the requests still waiting are told it closed, and Claude and its
    /// agents stop.
    fn close(&mut self) {
        self.threads.stop_all();
        self.link = None;
        self.edits.clear();
        self.ran.clear();
        self.commands.clear();
        self.hands.clear();
        self.acts.clear();
    }

    /// Stops the thread `id` where it is, and what it does with the hands of its player;
    /// `by_player` as for `Threads::stop`. Whether it was at work.
    fn stop_thread(&mut self, id: ThreadId, by_player: bool) -> bool {
        let of_thread = |act: &Act| act.thread == Some(id);
        let acts = self.acts.iter().filter(|(_, act)| of_thread(act));
        let tickets: Vec<u32> = acts.map(|(ticket, _)| *ticket).collect();
        self.hands.forget(&tickets);
        self.acts.retain(|_, act| !of_thread(act));
        self.threads.stop(id, by_player)
    }

    /// Why the last edit of the player is not to be undone for `thread`, if it is not: it may be
    /// another agent's.
    fn undo_refusal(&self, thread: Option<ThreadId>) -> Option<&'static str> {
        self.threads.another_agent_works(thread).then_some(
            "another agent works in the world, and the last edit may be its own: put the blocks \
             back with `build` or /fill, or wait for it to end",
        )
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

/// A line of the language files to the player `id`, in its language.
fn tell_lang(server: &mut RenetServer, id: PlayerId, text: LangText) {
    server.send_game_message(id, ServerToClientMessage::ModLangChat(text));
}

/// The line `key` of the language files, which takes no argument.
fn lang(key: &str) -> LangText {
    LangText {
        key: key.to_string(),
        args: Vec::new(),
    }
}

/// Tells the player `id` of the work of Claude, in its threads.
fn tell_news(server: &mut RenetServer, id: PlayerId, news: ClaudeNews) {
    match news.encode() {
        Ok(msg) => server.send_game_message(id, ServerToClientMessage::Feature(msg)),
        Err(err) => warn!("{err}"),
    }
}

/// Writes `line` in the chat of every player, kept in the history.
fn broadcast(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    chat: &mut ChatConversation,
    author: &str,
    line: String,
) {
    if let Some(line) = record_chat_message(chat, author, line, shared::utils::unix_time_ms()) {
        for &id in lobby.players.keys() {
            server.send_game_message(id, ServerToClientMessage::ChatMessage(line.clone()));
        }
    }
}

/// The name of the player `id`.
fn name_of(lobby: &ServerLobby, id: PlayerId) -> &str {
    lobby
        .players
        .get(&id)
        .map_or("?", |player| player.name.as_str())
}

/// Carries out what the player ordered from the threads of `/claude` in the tick, hands Claude
/// its messages, opening the bridge for them, and tells what the threads did: to the player's
/// threads, and what Claude wrote in the chat of every player.
pub fn claude_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (time, config, paths, mut chat): (
        Res<ServerTime>,
        Res<GameServerConfig>,
        Res<GameFolderPaths>,
        ResMut<ChatConversation>,
    ),
) {
    let bridge = &mut *bridge;
    let mut messages: Vec<(PlayerId, ThreadId, String)> =
        std::mem::take(&mut world_map.claude_messages)
            .into_iter()
            .map(|(author, message)| (author, MAIN_THREAD, message))
            .collect();
    for (author, order) in std::mem::take(&mut bridge.orders) {
        match order {
            ClaudeOrder::Stop(id) if bridge.claude_host == Some(author) => {
                bridge.stop_thread(id, true);
            }
            ClaudeOrder::Stop(_) => {}
            ClaudeOrder::Tell { thread, message } if !message.trim().is_empty() => {
                messages.push((author, thread, message));
            }
            ClaudeOrder::Tell { .. } => {}
        }
    }
    if let Some(link) = bridge.link.as_ref() {
        let host = link.host;
        let desk = link.desk(name_of(&lobby, host), &config.world_name);
        for event in bridge.threads.poll(&desk) {
            match event {
                claude::Event::Text(text) => {
                    for line in claude::chat_lines(&text) {
                        broadcast(&mut server, &lobby, &mut chat, claude::NAME, line);
                    }
                }
                claude::Event::Failed(failure) => tell_lang(&mut server, host, failure.lang()),
                _ => {}
            }
        }
    }
    for (author, thread, message) in messages {
        if !config.is_solo || !config.is_owner(author) {
            tell_lang(&mut server, author, lang("claude.solo_only"));
            continue;
        }
        // alone, `/claude` opens the threads
        if message.is_empty() {
            tell_news(&mut server, author, ClaudeNews::Show);
            continue;
        }
        let name = name_of(&lobby, author);
        if !bridge.is_open() {
            match Link::open(author, name, &config.world_name, &paths.game_folder_path) {
                Ok(link) => {
                    info!(
                        "Agent bridge open for Claude on port {}",
                        link.listener.port()
                    );
                    bridge.link = Some(link);
                    tell_lang(&mut server, author, lang("claude.opened"));
                }
                Err(err) => {
                    let failure = claude::Failure::Other(err);
                    tell_lang(&mut server, author, failure.lang());
                    continue;
                }
            }
        }
        let Some(link) = bridge.link.as_ref() else {
            continue;
        };
        bridge.claude_host = Some(author);
        let desk = link.desk(name, &config.world_name);
        let message: String = message.trim().chars().take(MESSAGE_CHARS).collect();
        if thread != MAIN_THREAD {
            // one that could not go on says so in its thread
            if let Err(why) = bridge.threads.tell_agent(thread, &message, true, &desk) {
                tell_lang(&mut server, author, claude::Failure::Other(why).lang());
            }
            continue;
        }
        // the message, for every player to read what Claude answers to
        for line in claude::chat_lines(&format!("@{} {message}", claude::NAME)) {
            broadcast(&mut server, &lobby, &mut chat, name, line);
        }
        let here = here_fields(&world_map, author, &lobby, time.0).unwrap_or_default();
        if let Err(failure) = bridge.threads.ask(&message, here, &desk) {
            tell_lang(&mut server, author, failure.lang());
        }
    }
    let news = bridge.threads.take_news();
    if let Some(host) = bridge.claude_host {
        for news in news {
            tell_news(&mut server, host, news);
        }
    }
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
        let name = name_of(&lobby, author);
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
                        let session = session_file(&paths.game_folder_path);
                        let session = session.display().to_string();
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
    let bridge = &mut *bridge;
    let Some(link) = bridge.link.as_ref() else {
        return;
    };
    let host = link.host;
    let calls: Vec<Call> = match link.calls.lock() {
        Ok(calls) => calls.try_iter().collect(),
        Err(_) => Vec::new(),
    };
    for Call {
        thread,
        request,
        reply,
    } in calls
    {
        // the last call of a thread stopped meanwhile
        if thread.is_some_and(|id| !bridge.threads.is_working(id)) {
            reply.send(error("this thread was stopped"));
            continue;
        }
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
            Request::StartAgent { .. } | Request::TellAgent { .. } | Request::StopAgent { .. } => {
                reply.send(if thread == Some(MAIN_THREAD) {
                    direct(bridge, request, name_of(&lobby, host), &config.world_name)
                } else {
                    error("only Claude, in the conversation of /claude, directs agents")
                });
            }
            Request::Undo | Request::Redo => {
                if let Some(why) = bridge.undo_refusal(thread) {
                    reply.send(error(why));
                    continue;
                }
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
                let refused = match line.split_whitespace().next() {
                    // the agent may be Claude itself, run by `/claude`
                    Some("/claude") => Some("an agent does not run /claude"),
                    Some("/undo" | "/redo") => bridge.undo_refusal(thread),
                    _ => None,
                };
                if let Some(why) = refused {
                    reply.send(error(why));
                    continue;
                }
                let ticket = bridge.ticket();
                bridge.ran.insert(ticket, reply);
                bridge.commands.push((ticket, host, line));
            }
            Request::Say { text, name } => {
                let name = name.unwrap_or_else(|| api::DEFAULT_SAY_NAME.to_string());
                reply.send(say(&mut server, &lobby, &mut chat, &name, text));
            }
            Request::Inventory => reply.send(match world_map.players.get(&host) {
                Some(player) => api::inventory_view(player),
                None => error("the player is not in the world"),
            }),
            Request::Act { steps } => {
                let Some(player) = world_map.players.get(&host) else {
                    reply.send(error("the player is not in the world"));
                    continue;
                };
                if steps.is_empty() || steps.len() > hands::MAX_STEPS {
                    reply.send(error(format!("an act has 1 to {} steps", hands::MAX_STEPS)));
                    continue;
                }
                let checked = steps.iter().enumerate().try_for_each(|(index, step)| {
                    step.check(player, &world_map.mobs)
                        .map_err(|why| format!("step {}: {why}", index + 1))
                });
                if let Err(why) = checked {
                    reply.send(error(why));
                    continue;
                }
                let before = api::slots_of(player);
                let ticket = bridge.ticket();
                let act = Act {
                    reply,
                    before,
                    thread,
                };
                bridge.acts.insert(ticket, act);
                bridge.hands.order(ticket, host, steps);
            }
        }
    }
}

/// Does what Claude asks of its agents (`Request::StartAgent` and the two others), in the world
/// `world` of the player `player`.
fn direct(bridge: &mut AgentBridge, request: Request, player: &str, world: &str) -> Value {
    let done = match request {
        Request::StopAgent { agent }
            if agent == MAIN_THREAD || !bridge.stop_thread(agent, false) =>
        {
            Err(format!("no agent {agent} at work"))
        }
        Request::StopAgent { .. } => Ok(json!({})),
        Request::StartAgent { title, task } => match bridge.link.as_ref() {
            Some(link) => bridge
                .threads
                .start_agent(&title, &task, &link.desk(player, world))
                .map(|agent| json!({ "agent": agent })),
            None => Err("the bridge is closed".to_string()),
        },
        Request::TellAgent { agent, message } => match bridge.link.as_ref() {
            Some(link) => bridge
                .threads
                .tell_agent(agent, &message, false, &link.desk(player, world))
                .map(|()| json!({})),
            None => Err("the bridge is closed".to_string()),
        },
        _ => Err("not about the agents".to_string()),
    };
    done.map_or_else(error, ok)
}

/// The answer to `here`.
fn here(world_map: &ServerWorldMap, host: PlayerId, lobby: &ServerLobby, time: u64) -> Value {
    match here_fields(world_map, host, lobby, time) {
        Some(fields) => ok(fields),
        None => error("the player is not in the world"),
    }
}

/// What `here` tells: the view of the player the agent acts as, the time, the other players, the
/// mobs near it. None when the player is not in the world.
fn here_fields(
    world_map: &ServerWorldMap,
    host: PlayerId,
    lobby: &ServerLobby,
    time: u64,
) -> Option<Value> {
    let player = world_map.players.get(&host)?;
    let mut view = api::player_view(&world_map.chunks, player);
    let mobs = api::mobs_near(player, &world_map.mobs);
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
        map.insert("mobs".into(), mobs);
    }
    Some(view)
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

/// Answers the agent's builds, undos and redos whose edits ended in the tick, and its `act`s
/// done or given up.
pub fn agent_replies_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    for (ticket, news) in std::mem::take(&mut world_map.world_edit.agent_news) {
        if let Some(reply) = bridge.edits.remove(&ticket) {
            reply.send(api::edit_answer(&news));
        }
    }
    let host = bridge.host();
    for done in bridge.hands.take_finished() {
        let Some(Act { reply, before, .. }) = bridge.acts.remove(&done.ticket) else {
            continue;
        };
        match host.and_then(|host| world_map.players.get(&host)) {
            Some(player) => reply.send(api::act_answer(player, &before, done.notes)),
            None => reply.send(error("the player is not in the world")),
        }
    }
    for ticket in bridge.hands.take_stalled(Instant::now()) {
        if let Some(act) = bridge.acts.remove(&ticket) {
            act.reply.send(error(format!(
                "the game of the player sent no input for {} s: is it paused?",
                hands::STALL.as_secs()
            )));
        }
    }
}

/// The agent's module: it takes the orders of the threads of `/claude` (`ClaudeOrder`), always
/// on (only the player of a solo world has threads).
pub struct AgentModule;

impl ServerModule for AgentModule {
    fn id(&self) -> &'static str {
        "agent"
    }

    fn build(&self, app: &mut App) {
        crate::modules::gate_sets(app, self.sets(), self.feature());
    }

    fn handle_feature_message(
        &self,
        client_id: u64,
        msg: &FeatureMessage,
        world: &mut World,
    ) -> bool {
        if msg.feature != ClaudeOrder::FEATURE {
            return false;
        }
        match ClaudeOrder::decode(msg) {
            Ok(order) => {
                if let Some(mut bridge) = world.get_resource_mut::<AgentBridge>() {
                    bridge.orders.push((client_id, order));
                }
            }
            Err(err) => debug!("{err}"),
        }
        true
    }
}
