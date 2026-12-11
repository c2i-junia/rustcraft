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
//! bridge writes beside the session file. `/claude <message>` (`claude`) opens the bridge and
//! runs Claude Code, the CLI of the player's computer, with them; the player follows what it does
//! in the thread of the game (`shared::claude`), which `/claude` alone opens.

pub mod api;
pub mod claude;
pub mod hands;
mod http;
pub mod mcp;
#[cfg(test)]
mod tests;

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
use shared::claude::{ClaudeNews, ClaudeOrder, ThreadLine};
use shared::features::FeatureCodec;
use shared::messages::{
    ChatConversation, FeatureMessage, FullChatMessage, LangText, PlayerId, ServerToClientMessage,
};
use shared::world::world_edit::EditOrder;
use shared::{GameFolderPaths, GameServerConfig};

use self::api::{error, ok, Request};
use self::http::{Call, Listener, Reply};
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
    /// The requests waiting for their `act`s to end, by ticket, with what the inventory held
    /// before.
    acts: HashMap<u32, (Reply, BTreeMap<u32, String>)>,
    next_ticket: u32,
    /// The conversation of `/claude`, whose runs act through the bridge.
    pub claude: claude::ClaudeChat,
    /// Whether its player was told Claude is at work, and not yet that it ended.
    working_told: bool,
    /// The player who asked Claude last, told when it ends.
    claude_host: Option<PlayerId>,
    /// Whether Claude was stopped, its run cut short, since its player was last told.
    stopped: bool,
    /// The players who asked from the thread to stop Claude in the tick (`ClaudeOrder::Stop`).
    stops: Vec<PlayerId>,
}

/// An open bridge: the listener, the calls it hands over and the files it wrote.
struct Link {
    /// The player the agent acts as: the one who opened the bridge.
    host: PlayerId,
    /// Behind a lock for the resource to be `Sync`: only the requests system takes them.
    calls: Mutex<Receiver<Call>>,
    listener: Listener,
    session: PathBuf,
    mcp_config: PathBuf,
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.session);
        let _ = std::fs::remove_file(&self.mcp_config);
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
        let mcp_config = mcp_config_file(game_folder);
        let mcp = json!({
            "mcpServers": {
                mcp::SERVER_NAME: {
                    "type": "http",
                    "url": format!("{url}/mcp"),
                    "headers": { "Authorization": format!("Bearer {token}") },
                },
            },
        });
        let link = Self {
            host,
            calls: Mutex::new(calls),
            listener,
            session,
            mcp_config,
        };
        write_private(&link.mcp_config, &mcp.to_string())
            .map_err(|err| format!("{}: {err}", link.mcp_config.display()))?;
        Ok(link)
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

    /// Closes the bridge: the requests still waiting are told it closed, and Claude stops.
    fn close(&mut self) {
        self.stop_claude();
        self.link = None;
        self.edits.clear();
        self.ran.clear();
        self.commands.clear();
    }

    /// Stops Claude where it is, and what it does with the hands of its player.
    fn stop_claude(&mut self) {
        if self.claude.is_running() {
            self.stopped = true;
        }
        self.claude.stop();
        self.hands.clear();
        self.acts.clear();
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
fn tell_lang(server: &mut RenetServer, id: PlayerId, key: &str, args: Vec<String>) {
    let text = LangText {
        key: key.to_string(),
        args,
    };
    server.send_game_message(id, ServerToClientMessage::ModLangChat(text));
}

/// Tells the player `id` of the work of Claude, in its thread.
fn tell_news(server: &mut RenetServer, id: PlayerId, news: ClaudeNews) {
    match news.encode() {
        Ok(msg) => server.send_game_message(id, ServerToClientMessage::Feature(msg)),
        Err(err) => warn!("{err}"),
    }
}

/// The line of the thread of an event of Claude's run, if it has one.
fn thread_line(event: &claude::Event) -> Option<ThreadLine> {
    match event {
        claude::Event::Session(_) => None,
        claude::Event::Text(text) => Some(ThreadLine::Said(text.clone())),
        claude::Event::Called { tool, input } => Some(ThreadLine::Called {
            tool: tool.clone(),
            detail: claude::call_detail(tool, input),
        }),
        claude::Event::Answered { ok, text } => Some(ThreadLine::Answered {
            ok: *ok,
            detail: claude::answer_detail(text),
        }),
        claude::Event::Ended { ms, turns } => Some(ThreadLine::Ended {
            ms: *ms,
            turns: *turns,
        }),
        claude::Event::Failed(failure) => {
            let (key, args) = failure.lang();
            Some(ThreadLine::Failed(LangText {
                key: key.to_string(),
                args,
            }))
        }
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

/// Hands the messages of `/claude` of the tick to Claude, opening the bridge for it, and writes
/// in the chat what Claude answered: its text to every player, its failures to its player.
pub fn claude_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (config, paths, mut chat): (
        Res<GameServerConfig>,
        Res<GameFolderPaths>,
        ResMut<ChatConversation>,
    ),
) {
    let host = bridge.host();
    for author in std::mem::take(&mut bridge.stops) {
        if host == Some(author) {
            bridge.stop_claude();
        }
    }
    for event in bridge.claude.events() {
        if let (Some(host), Some(line)) = (host, thread_line(&event)) {
            tell_news(&mut server, host, ClaudeNews::Line(line));
        }
        match event {
            claude::Event::Text(text) => {
                for line in claude::chat_lines(&text) {
                    broadcast(&mut server, &lobby, &mut chat, claude::NAME, line);
                }
            }
            claude::Event::Failed(failure) => {
                let (key, args) = failure.lang();
                if let Some(host) = host {
                    tell_lang(&mut server, host, key, args);
                }
            }
            _ => {}
        }
    }
    // the end of a run, or its stop, which a closed bridge did too
    if bridge.working_told && !bridge.claude.is_running() {
        bridge.working_told = false;
        let stopped = std::mem::take(&mut bridge.stopped);
        if let Some(told) = host.or(bridge.claude_host) {
            if stopped {
                tell_news(&mut server, told, ClaudeNews::Line(ThreadLine::Stopped));
            }
            tell_news(&mut server, told, ClaudeNews::Working(false));
        }
    }
    bridge.stopped = false;
    for (author, message) in std::mem::take(&mut world_map.claude_messages) {
        if !config.is_solo || !config.is_owner(author) {
            tell_lang(&mut server, author, "claude.solo_only", vec![]);
            continue;
        }
        // alone, `/claude` opens the thread
        if message.is_empty() {
            tell_news(&mut server, author, ClaudeNews::Show);
            continue;
        }
        if bridge.claude.is_running() {
            tell_lang(&mut server, author, "claude.busy", vec![]);
            continue;
        }
        let name = lobby
            .players
            .get(&author)
            .map_or("?", |player| player.name.as_str());
        if !bridge.is_open() {
            match Link::open(author, name, &config.world_name, &paths.game_folder_path) {
                Ok(link) => {
                    info!(
                        "Agent bridge open for Claude on port {}",
                        link.listener.port()
                    );
                    bridge.link = Some(link);
                    tell_lang(&mut server, author, "claude.opened", vec![]);
                }
                Err(err) => {
                    tell_lang(&mut server, author, "claude.failed", vec![err]);
                    continue;
                }
            }
        }
        // the message, for every player to read what Claude answers to
        let asked = format!("@{} {message}", claude::NAME);
        broadcast(&mut server, &lobby, &mut chat, name, asked);
        let dir = paths.game_folder_path.join(AGENT_DIR);
        let mcp_config = mcp_config_file(&paths.game_folder_path);
        let system = claude::guide(name, &config.world_name);
        tell_news(
            &mut server,
            author,
            ClaudeNews::Line(ThreadLine::Asked(message.clone())),
        );
        let failure = match bridge.claude.ask(&message, &dir, &mcp_config, &system) {
            Ok(()) => {
                bridge.working_told = true;
                bridge.claude_host = Some(author);
                tell_news(&mut server, author, ClaudeNews::Working(true));
                None
            }
            Err(claude::StartError::NotInstalled) => Some(("claude.missing", vec![])),
            Err(claude::StartError::Failed(why)) => Some(("claude.failed", vec![why])),
        };
        if let Some((key, args)) = failure {
            tell_lang(&mut server, author, key, args.clone());
            let failed = LangText {
                key: key.to_string(),
                args,
            };
            tell_news(
                &mut server,
                author,
                ClaudeNews::Line(ThreadLine::Failed(failed)),
            );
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
                // the agent may be Claude itself, run by `/claude`
                if line.split_whitespace().next() == Some("/claude") {
                    reply.send(error("an agent does not run /claude"));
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
                bridge.acts.insert(ticket, (reply, before));
                bridge.hands.order(ticket, host, steps);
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
        let Some((reply, before)) = bridge.acts.remove(&done.ticket) else {
            continue;
        };
        match host.and_then(|host| world_map.players.get(&host)) {
            Some(player) => reply.send(api::act_answer(player, &before, done.notes)),
            None => reply.send(error("the player is not in the world")),
        }
    }
    for ticket in bridge.hands.take_stalled(Instant::now()) {
        if let Some((reply, _)) = bridge.acts.remove(&ticket) {
            reply.send(error(format!(
                "the game of the player sent no input for {} s: is it paused?",
                hands::STALL.as_secs()
            )));
        }
    }
}

/// The agent's module: it takes the orders of the thread of `/claude` (`ClaudeOrder`), always
/// on (only the player of a solo world has a thread).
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
            Ok(ClaudeOrder::Stop) => {
                if let Some(mut bridge) = world.get_resource_mut::<AgentBridge>() {
                    bridge.stops.push(client_id);
                }
            }
            Err(err) => debug!("{err}"),
        }
        true
    }
}
