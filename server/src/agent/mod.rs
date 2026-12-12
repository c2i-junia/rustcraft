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
//! the dispatcher ran it, at the start of the next tick, and once the edit or the search it
//! ordered ended (`errands`).
//!
//! The agent acts with the hands of the player too (`hands`): its inventory, its buttons aimed at
//! a block or a mob, its keys, merged into its inputs before the server simulates them. What it
//! would walk the player to see or to fill is done at a distance: the land and what it holds
//! (`survey`), pictures drawn by the game of the player, chests and signs (`furnish`). The
//! threads of `/claude` never move the player, who asks for it or stays where it is
//! (`command_refusal`, `Request::Teleport`).
//!
//! The same requests are the tools of an MCP client on `/mcp` (`mcp`), whose configuration the
//! bridge writes beside the session file. `/claude <message>` opens the bridge and hands the
//! message to Claude, a conversation with Claude Code, the CLI of the player's computer
//! (`claude`); Claude directs agents, conversations too, that do the work in the world with the
//! tools of the bridge (`threads`). The player follows them all in the threads of the game
//! (`shared::claude`), which `/claude` alone opens, and writes to them or stops them there.

pub mod activity;
pub mod api;
pub mod body;
pub mod claude;
pub mod errands;
pub mod furnish;
pub mod guide;
pub mod hands;
mod http;
pub mod land;
#[cfg(test)]
mod land_tests;
pub mod mcp;
pub mod memory;
pub mod plan;
pub mod roads;
pub mod roles;
pub mod scatter;
pub mod shapes;
pub mod style;
pub mod survey;
pub mod terraform;
#[cfg(test)]
mod tests;
pub mod threads;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use serde_json::{json, Value};
use shared::claude::{
    ActivityKind, ClaudeNews, ClaudeOrder, ThreadId, MAIN_THREAD, MESSAGE_CHARS, PICTURE_BYTES,
};
use shared::features::FeatureCodec;
use shared::messages::{
    ChatConversation, FeatureMessage, FullChatMessage, LangText, PlayerId, ServerToClientMessage,
};
use shared::world::world_edit::{EditNews, EditOrder};
use shared::world::{TerrainNoises, WeatherKind, WorldSeed};
use shared::{GameFolderPaths, GameServerConfig, TICKS_PER_SECOND};

use self::api::{error, ok, Request};
use self::errands::Errands;
use self::http::{Call, Listener, Reply};
use self::threads::{Anchor, Desk, Pose, Threads};
use crate::init::{ServerLobby, ServerTime};
use crate::modules::ServerModule;
use crate::network::broadcast_chat::record_chat_message;
use crate::network::commands::{hour_at, SERVER_AUTHOR};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::generation::WorldGeneration;
use crate::world::weather::ServerWeather;
use crate::world_edit::{chat_answer, CellEdit, Origin};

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

/// The commands that move a player, or send it away: no thread of `/claude` runs them.
const MOVES_PLAYERS: [&str; 2] = ["tp", "transfer"];
/// How long the game of the player has to draw a picture.
const PICTURE_TIME: Duration = Duration::from_secs(20);
/// How far ahead of the eyes of the player a `look` of a thread aims by default, in blocks: only
/// its direction matters.
const LOOK_AHEAD: f32 = 16.0;
/// The longest a `wait` lasts, in seconds.
const LONGEST_WAIT: f32 = 120.0;
/// What Claude is told when the player takes their hand back.
const TAKEN_BACK: &str = "[Game: the player took their hand back (a key or a click of their own): \
    you no longer play them, and their order was stopped. Do not take it again unless they ask \
    you to]";

/// The agent bridge of the server: closed until its player types `/agent on`.
#[derive(Resource, Default)]
pub struct AgentBridge {
    link: Option<Link>,
    /// The requests waiting for their edits to end, by the tickets of their orders, with what
    /// their answers tell besides the edit.
    edits: HashMap<u32, (Reply, Value)>,
    /// The threads whose builds rise, by the tickets of their orders, with the box of each.
    building: HashMap<u32, (ThreadId, Option<(IVec3, IVec3)>)>,
    /// The requests of commands under way.
    errands: Errands,
    /// The `act`s under way, done by the hands of the player.
    pub(crate) hands: hands::Hands,
    /// The requests waiting for their `act`s to end, by ticket.
    acts: HashMap<u32, Act>,
    /// The pictures the game of the player draws, by ticket, and since when.
    looks: HashMap<u32, (Reply, Instant)>,
    /// The requests that wait, and the ticks they still wait for.
    waits: Vec<(Reply, u32)>,
    /// The terrain of the world, which tells the biomes: made once, the first time.
    terrain: Option<TerrainNoises>,
    next_ticket: u32,
    /// The threads of `/claude`, which act through the bridge.
    pub threads: Threads,
    /// The player who talks with Claude, told of its threads.
    claude_host: Option<PlayerId>,
    /// What the players ordered from the threads in the tick, with their authors.
    orders: Vec<(PlayerId, ClaudeOrder)>,
    /// The bodies Claude plays: the player, whose hand it takes, and the Claude player.
    pub(crate) bodies: body::Bodies,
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
    /// What Claude remembers of the world, in the folder of the world.
    memory: Option<memory::Store>,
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
        paths: &GameFolderPaths,
    ) -> Result<Self, String> {
        let game_folder = paths.game_folder_path.as_path();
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
            memory: crate::world::data::world_dir(paths, world)
                .ok()
                .map(|dir| memory::Store::new(memory::dir_of(&dir), world)),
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
            memory: self.memory.as_ref(),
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
        self.building.clear();
        self.errands = Errands::default();
        self.hands.clear();
        self.acts.clear();
        self.looks.clear();
        self.waits.clear();
    }

    /// Stops the thread `id` where it is, and what it does with the hands of its player;
    /// `by_player` as for `Threads::stop`. Whether it was at work.
    fn stop_thread(&mut self, id: ThreadId, by_player: bool) -> bool {
        let of_thread = |act: &Act| act.thread == Some(id);
        let acts = self.acts.iter().filter(|(_, act)| of_thread(act));
        let tickets: Vec<u32> = acts.map(|(ticket, _)| *ticket).collect();
        self.hands.forget(&tickets);
        self.acts.retain(|_, act| !of_thread(act));
        self.errands.forget(id);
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

    /// Why the thread `thread` may not run the command `line`, if it may not.
    fn command_refusal(&self, thread: Option<ThreadId>, line: &str) -> Option<&'static str> {
        match errands::command_of(line) {
            // the agent may be Claude itself, run by `/claude`
            "claude" => Some("an agent does not run /claude"),
            "undo" | "redo" => self.undo_refusal(thread),
            // the player stays where it is, whatever the model makes of its instructions
            name if thread.is_some() && MOVES_PLAYERS.contains(&name) => Some(
                "the player is never moved unless they asked for it: everything here works at a \
                 distance. When they did ask, the tool `teleport` does it, with their words",
            ),
            _ => None,
        }
    }

    /// The next command of the agent the dispatcher runs: its ticket, the player it runs as, its
    /// line as that player typed it, and where the player stands for it (`stand_at`), when its
    /// thread knows where they asked for its work. It is answered with `answer_command`.
    pub fn next_command(&mut self) -> Option<(u32, PlayerId, String, Option<Pose>)> {
        self.errands.next_line()
    }

    /// Takes what the server answered its player to the command of `ticket`, none when it did
    /// not run; `edits` when it ordered an edit, whose outcome answers it once it ended.
    pub fn answer_command(&mut self, ticket: u32, answer: Option<String>, edits: bool) {
        self.errands.ran(ticket, answer, edits);
    }

    /// Takes the answer of a `/locate` of `player`, if the agent asked for it: whether it did.
    pub fn take_located(&mut self, player: PlayerId, answer: &str) -> bool {
        self.errands.located(player, answer)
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
    sky: Sky,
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
            ClaudeOrder::Picture { ticket, jpeg } if bridge.host() == Some(author) => {
                if let Some((reply, _)) = bridge.looks.remove(&ticket) {
                    reply.send(picture(jpeg));
                }
            }
            ClaudeOrder::Picture { .. } => {}
            // the player plays again: Claude lets go at once, and is told
            ClaudeOrder::TakeBack if bridge.host() == Some(author) => {
                if bridge.bodies.take_back(&mut world_map, author) {
                    tell_news(&mut server, author, ClaudeNews::Piloting(false));
                }
            }
            ClaudeOrder::TakeBack => {}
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
        if bridge.bodies.take_taken_back() {
            let told = bridge.threads.tell_claude(TAKEN_BACK, &desk);
            if let Err(failure) = told {
                tell_lang(&mut server, host, failure.lang());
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
            match Link::open(author, name, &config.world_name, &paths) {
                Ok(link) => {
                    info!(
                        "Agent bridge open for Claude on port {}",
                        link.listener.port()
                    );
                    // the models of the parts and the inspection, for the player to change
                    if let Err(err) = roles::Settings::write_default(&link.dir) {
                        warn!("{}: {err}", roles::SETTINGS_FILE);
                    }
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
        // where the player is as they write: the work they ask for is placed from there
        let sky = sky.of(&mut bridge.terrain);
        let anchor = anchor_of(&world_map, author, &lobby, time.0, sky);
        if thread != MAIN_THREAD {
            // one that could not go on says so in its thread
            let told = bridge
                .threads
                .tell_agent(thread, &message, Some(anchor), &desk);
            if let Err(why) = told {
                tell_lang(&mut server, author, claude::Failure::Other(why).lang());
            }
            continue;
        }
        // the message, for every player to read what Claude answers to
        for line in claude::chat_lines(&format!("@{} {message}", claude::NAME)) {
            broadcast(&mut server, &lobby, &mut chat, name, line);
        }
        if let Err(failure) = bridge.threads.ask(&message, anchor, &desk) {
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
        let host = bridge.host();
        bridge.bodies.close(&mut world_map, host);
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
            (true, false) => match Link::open(author, name, &config.world_name, &paths) {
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
            },
            (false, true) => {
                let (host, piloting) = (bridge.host(), bridge.bodies.piloting());
                bridge.bodies.close(&mut world_map, host);
                if piloting {
                    tell_news(&mut server, author, ClaudeNews::Piloting(false));
                }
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

/// What the sky and the terrain of the world are, for `here` and `search`.
#[derive(SystemParam)]
pub struct Sky<'w> {
    weather: Option<Res<'w, ServerWeather>>,
    seed: Option<Res<'w, WorldSeed>>,
    generation: Option<Res<'w, WorldGeneration>>,
}

/// The sky of `Sky` over the terrain kept by the bridge.
#[derive(Clone, Copy)]
struct SkyOver<'a> {
    weather: Option<WeatherKind>,
    terrain: Option<&'a TerrainNoises>,
    generation: Option<&'a WorldGeneration>,
}

impl Sky<'_> {
    /// What is natural ground in this world (`land::Nature`).
    fn nature(&self) -> land::Nature {
        match self.generation.as_deref() {
            Some(generation) => land::Nature::new(&generation.biomes),
            None => land::Nature::new(&shared::world::biome::Biomes::classic()),
        }
    }

    /// The sky, with the terrain `kept` since the first time it was asked.
    fn of<'a>(&'a self, kept: &'a mut Option<TerrainNoises>) -> SkyOver<'a> {
        let generation = self.generation.as_deref();
        if let (None, Some(seed), Some(generation)) = (&*kept, self.seed.as_deref(), generation) {
            let biomes = generation.biomes.clone();
            *kept = Some(TerrainNoises::with(seed.0, &generation.settings, biomes));
        }
        SkyOver {
            weather: self.weather.as_ref().map(|weather| weather.kind),
            terrain: kept.as_ref(),
            generation,
        }
    }
}

/// Takes the agent's requests of the tick: answers at once those that read the world, write in
/// the chat or furnish a block, orders its builds and undos as edits of its player, answered
/// once they ended, and hands its commands to the dispatcher and its pictures to the game of
/// the player.
pub fn agent_requests_system(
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
    sky: Sky,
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
        // an inspector reads, and writes to its agent
        let inspector = thread.filter(|id| bridge.threads.is_inspector(*id));
        if inspector.is_some()
            && !request.only_reads()
            && !matches!(request, Request::TellAgent { .. })
        {
            reply.send(error(
                "an inspector only reads, and writes to the agent it inspects",
            ));
            continue;
        }
        // the bodies Claude plays, Claude's alone: the agents build, and the player's words go
        // to Claude
        if request.is_body() {
            if thread != Some(MAIN_THREAD) {
                reply.send(error(
                    "only Claude, in the conversation of /claude, plays the bodies",
                ));
                continue;
            }
            body_request(
                bridge,
                &mut world_map,
                (&mut server, &lobby, &mut chat),
                host,
                request,
                reply,
            );
            continue;
        }
        let Some(player) = world_map.players.get(&host) else {
            reply.send(error("the player is not in the world"));
            continue;
        };
        // where a search that names no place starts from
        let from = |near: Option<[i32; 3]>| match near {
            Some(near) => IVec3::from(near).as_vec3() + 0.5,
            None => player.position,
        };
        // where a thread of `/claude` works, for the game to show it
        if let Some(id) = thread {
            let anchor = bridge.threads.anchor(id).map(|anchor| anchor.pose);
            let body = anchor.map_or(player.position, |pose| pose.position);
            let around = activity::Around {
                chunks: &world_map.chunks,
                mobs: &world_map.mobs,
                searched_from: from(None),
                feet_y: body.y - player.height / 2.0,
            };
            if let Some(place) = activity::place_of(&request, &around) {
                bridge.threads.activity(id, place);
            }
        }
        // where the player stood as they asked for the work: what it is placed from
        let origin = {
            let anchor = thread.and_then(|id| bridge.threads.anchor(id));
            let body = anchor.map_or(player.position, |anchor| anchor.pose.position);
            (body - Vec3::Y * player.height / 2.0).floor().as_ivec3()
        };
        let chunks = &world_map.chunks;
        match request {
            Request::Ping => reply.send(ok(json!({
                "world": config.world_name,
                "player": lobby.players.get(&host).map(|player| player.name.as_str()),
            }))),
            Request::Here => {
                let sky = sky.of(&mut bridge.terrain);
                reply.send(match here_fields(&world_map, host, &lobby, time.0, sky) {
                    Some(mut fields) => {
                        // where the player was as they asked: what the work is placed from
                        let anchor = thread.and_then(|id| bridge.threads.anchor(id));
                        if let Some(anchor) = anchor {
                            fields["asked"] = anchor.asked();
                        }
                        // the places the player named
                        let memory = bridge.link.as_ref().and_then(|link| link.memory.as_ref());
                        if let Some(store) = memory.filter(|_| thread.is_some()) {
                            let places = store.load().places_view();
                            if places.as_array().is_some_and(|places| !places.is_empty()) {
                                fields["places"] = places;
                            }
                        }
                        ok(fields)
                    }
                    None => error("the player is not in the world"),
                });
            }
            Request::Blocks { min, max } => reply.send(api::read_blocks(chunks, min, max)),
            Request::CopyStyle { min, max } => {
                reply.send(style::copy_style(chunks, &sky.nature(), min, max));
            }
            Request::Terrain {
                min,
                max,
                step,
                top,
            } => reply.send(survey::terrain(chunks, min, max, step, top)),
            Request::Find {
                block,
                near,
                radius,
                count,
            } => reply.send(survey::find(chunks, from(near), &block, radius, count)),
            Request::Mobs { kind, near, radius } => reply.send(survey::mobs(
                &world_map.mobs,
                from(near),
                kind.as_deref(),
                radius,
            )),
            Request::Inspect { at } => reply.send(survey::inspect(&world_map, at)),
            Request::Search { what, text } => {
                let biomes: Vec<String> = sky
                    .generation
                    .as_ref()
                    .map(|generation| generation.biomes.defs().iter())
                    .into_iter()
                    .flatten()
                    .map(|biome| biome.key.clone())
                    .collect();
                let folders = (
                    paths.game_folder_path.as_path(),
                    paths.assets_folder_path.as_path(),
                );
                reply.send(survey::search(what, &text, &biomes, folders));
            }
            Request::Recipe { item } => reply.send(survey::recipe(&item)),
            Request::Inventory => reply.send(api::inventory_view(player)),
            Request::Furnish(order) => {
                reply.send(furnish::furnish(&mut world_map, &order));
            }
            Request::Wait { seconds } => match seconds {
                0.0..=LONGEST_WAIT => {
                    let ticks = (seconds * TICKS_PER_SECOND as f32).ceil() as u32;
                    bridge.waits.push((reply, ticks));
                }
                _ => reply.send(error(format!("a wait lasts 0 to {LONGEST_WAIT} seconds"))),
            },
            Request::Look { from, at } => {
                if from.is_some() && at.is_none() {
                    reply.send(error("say what to look `at` from there"));
                    continue;
                }
                // a thread sees by default what the player saw as they asked
                let anchor = thread.and_then(|id| bridge.threads.anchor(id));
                let (from, at) = match (from, at, anchor) {
                    (None, None, Some(anchor)) => {
                        let eyes = anchor.pose.camera.translation;
                        let ahead = eyes + anchor.pose.camera.forward() * LOOK_AHEAD;
                        (Some(eyes.to_array()), Some(ahead.to_array()))
                    }
                    (from, at, _) => (from, at),
                };
                if let Some(id) = thread {
                    let camera = player.camera_transform;
                    let ahead = camera.translation + camera.forward() * LOOK_AHEAD;
                    let place = activity::Place {
                        kind: ActivityKind::Look,
                        at: at.map_or(ahead, Vec3::from_array),
                        area: None,
                    };
                    bridge.threads.activity(id, place);
                }
                let ticket = bridge.ticket();
                bridge.looks.insert(ticket, (reply, Instant::now()));
                let look = ClaudeNews::Look {
                    ticket,
                    from,
                    at,
                    thread,
                };
                tell_news(&mut server, host, look);
            }
            Request::Build {
                palette,
                cells,
                shapes,
            } => match api::cell_edit(chunks, &palette, &cells, &shapes) {
                Ok(edit) => order_edit(
                    bridge,
                    &mut world_map,
                    (host, thread),
                    reply,
                    (edit, json!({})),
                ),
                Err(why) => reply.send(error(why)),
            },
            Request::Terraform(order) => {
                let nature = sky.nature();
                let mut land = land::Land::new(chunks);
                match terraform::terraform(&mut land, &nature, &order, origin) {
                    Ok(done) => order_edit(bridge, &mut world_map, (host, thread), reply, done),
                    Err(why) => reply.send(error(why)),
                }
            }
            Request::Path(order) => {
                let nature = sky.nature();
                let mut land = land::Land::new(chunks);
                match roads::path(&mut land, &nature, &order, origin) {
                    Ok(done) => order_edit(bridge, &mut world_map, (host, thread), reply, done),
                    Err(why) => reply.send(error(why)),
                }
            }
            Request::Scatter(order) => {
                let nature = sky.nature();
                let mut land = land::Land::new(chunks);
                match scatter::scatter(&mut land, &nature, &order, origin) {
                    Ok(done) => order_edit(bridge, &mut world_map, (host, thread), reply, done),
                    Err(why) => reply.send(error(why)),
                }
            }
            Request::StartAgent { .. }
            | Request::TellAgent { .. }
            | Request::StopAgent { .. }
            | Request::Remember { .. } => {
                reply.send(if thread == Some(MAIN_THREAD) {
                    direct(bridge, request, name_of(&lobby, host), &config.world_name)
                } else if let (Some(id), Request::TellAgent { agent, message }) =
                    (inspector, &request)
                {
                    let player = name_of(&lobby, host);
                    match bridge.link.as_ref() {
                        Some(link) => {
                            let desk = link.desk(player, &config.world_name);
                            let told = bridge.threads.inspector_tells(id, *agent, message, &desk);
                            told.map_or_else(error, ok)
                        }
                        None => error("the bridge is closed"),
                    }
                } else {
                    error("only Claude, in the conversation of /claude, directs agents")
                });
            }
            Request::Plan { steps } => {
                reply.send(match thread {
                    Some(MAIN_THREAD) => bridge.threads.plan(&steps).map_or_else(error, ok),
                    _ => error("only Claude, in the conversation of /claude, writes the plan"),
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
                bridge.edits.insert(ticket, (reply, json!({})));
                world_map
                    .world_edit
                    .order(host, order, Origin::Agent(ticket));
            }
            Request::Command { line, lines } => {
                let listed = line.is_none();
                let lines: Vec<String> = line.into_iter().chain(lines).collect();
                if lines.is_empty() || lines.len() > errands::MOST_LINES {
                    let most = errands::MOST_LINES;
                    reply.send(error(format!("give a `line`, or 1 to {most} `lines`")));
                    continue;
                }
                // none runs when one may not
                let refused = lines
                    .iter()
                    .find_map(|line| bridge.command_refusal(thread, line));
                if let Some(why) = refused {
                    reply.send(error(why));
                    continue;
                }
                let lines = lines.iter().map(|line| errands::typed(line)).collect();
                let ticket = bridge.ticket();
                let pose = thread
                    .and_then(|id| bridge.threads.anchor(id))
                    .map(|anchor| anchor.pose);
                bridge
                    .errands
                    .start(ticket, (host, pose), thread, (lines, listed), reply);
            }
            Request::Teleport { to, asked } => {
                if thread.is_some_and(|id| !bridge.threads.was_asked(id, &asked)) {
                    reply.send(error(
                        "the player did not write that to you: they are moved only when they \
                         ask for it, with their words quoted in `asked`",
                    ));
                    continue;
                }
                let ticket = bridge.ticket();
                // `~` from where the player is: they asked to be moved from there
                let lines = vec![format!("/tp {}", to.trim())];
                bridge
                    .errands
                    .start(ticket, (host, None), thread, (lines, false), reply);
            }
            Request::Say { text, name } => {
                let name = name.unwrap_or_else(|| api::DEFAULT_SAY_NAME.to_string());
                reply.send(say(&mut server, &lobby, &mut chat, &name, text));
            }
            Request::BodyControl { .. }
            | Request::BodyGo { .. }
            | Request::BodyLook { .. }
            | Request::BodyBreak { .. }
            | Request::BodyPlace { .. }
            | Request::BodyStrike { .. }
            | Request::BodyUse { .. }
            | Request::BodyInventory { .. }
            | Request::BodySay { .. }
            | Request::BodyState { .. } => reply.send(error("taken above")),
            Request::Act { steps } => {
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

/// Does the request `request` about the bodies Claude plays (`body`), for the player `host`.
fn body_request(
    bridge: &mut AgentBridge,
    world_map: &mut ServerWorldMap,
    (server, lobby, chat): (&mut RenetServer, &ServerLobby, &mut ChatConversation),
    host: PlayerId,
    request: Request,
    reply: Reply,
) {
    let bodies = &mut bridge.bodies;
    if let Some((body, order)) = request.body_order() {
        reply.send(bodies.order(world_map, host, body, order));
        return;
    }
    match request {
        Request::BodyControl { body, action } => {
            let (answer, told) = bodies.control(world_map, host, body, action);
            if let Some(body::Told::Piloting(on)) = told {
                tell_news(server, host, ClaudeNews::Piloting(on));
            }
            reply.send(answer);
        }
        Request::BodyState { body, wait } => bodies.state(world_map, host, body, wait, reply),
        Request::BodySay { body, text } => {
            let answer = match (body, bodies.claude()) {
                (body::Body::Player, _) => error("the player speaks for themselves"),
                (body::Body::Claude, None) => {
                    error("there is no Claude player: spawn it first with `body_control` `spawn`")
                }
                (body::Body::Claude, Some(id)) => {
                    let name = world_map
                        .players
                        .get(&id)
                        .map_or(claude::NAME.to_string(), |player| player.name.clone());
                    let now = shared::utils::unix_time_ms();
                    match record_chat_message(chat, &name, text, now) {
                        Some(line) => {
                            for &id in lobby.players.keys() {
                                let message = ServerToClientMessage::ChatMessage(line.clone());
                                server.send_game_message(id, message);
                            }
                            ok(json!({}))
                        }
                        None => error("the text is empty or too long for the chat"),
                    }
                }
            };
            reply.send(answer);
        }
        _ => reply.send(error("not about the bodies")),
    }
}

/// Sends the game of each player Claude plays the input of its pilot (`bots::Bots::pilot`)
/// made at this real-time tick, which it plays as its own (`ClaudeNews::Pilot`). Right after
/// the bots made their inputs.
pub fn pilot_frames_system(
    mut world_map: ResMut<ServerWorldMap>,
    server: Option<ResMut<RenetServer>>,
) {
    let frames = world_map.bots.take_pilot_frames();
    let Some(mut server) = server else {
        return;
    };
    for (id, input) in frames {
        tell_news(&mut server, id, ClaudeNews::Pilot(Box::new(input)));
    }
}

/// Orders `edit` as one edit of the player `host`, answered to `reply` once it ended with what
/// `told` says besides: the edit of a thread of `/claude` is laid layer by layer, from the bottom
/// up, or from the top down when it digs, each layer told as it is laid.
fn order_edit(
    bridge: &mut AgentBridge,
    world_map: &mut ServerWorldMap,
    (host, thread): (PlayerId, Option<ThreadId>),
    reply: Reply,
    (edit, told): (CellEdit, Value),
) {
    if edit.is_empty() {
        let mut answer = json!({ "changed": 0 });
        if let (Some(answer), Value::Object(told)) = (answer.as_object_mut(), told) {
            answer.extend(told);
        }
        reply.send(ok(answer));
        return;
    }
    let ticket = bridge.ticket();
    bridge.edits.insert(ticket, (reply, told));
    let edit = match thread {
        Some(id) => {
            let area = edit.area().map(|area| (area.min, area.max));
            bridge.building.insert(ticket, (id, area));
            edit.layered()
        }
        None => edit,
    };
    world_map
        .world_edit
        .order_cells(host, edit, Origin::Agent(ticket));
}

/// The answer to `look`: the picture the game drew, which the MCP endpoint gives as an image.
fn picture(jpeg: Option<Vec<u8>>) -> Value {
    match jpeg {
        Some(jpeg) if jpeg.len() <= PICTURE_BYTES => {
            use base64::Engine;
            let text = base64::engine::general_purpose::STANDARD.encode(jpeg);
            let mut answer = json!({});
            answer[mcp::JPEG] = text.into();
            ok(answer)
        }
        _ => error("the game of the player could not draw the picture"),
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
                .tell_agent(agent, &message, None, &link.desk(player, world))
                .map(|()| json!({})),
            None => Err("the bridge is closed".to_string()),
        },
        Request::Remember {
            section,
            key,
            text,
            at,
            forget,
        } => match bridge.link.as_ref() {
            Some(link) => bridge.threads.remember(
                (section, &key),
                (text.as_deref(), at),
                forget,
                &link.desk(player, world),
            ),
            None => Err("the bridge is closed".to_string()),
        },
        _ => Err("not about the agents".to_string()),
    };
    done.map_or_else(error, ok)
}

/// Where the player `id` stands and looks, and what `here` tells, for the work it asks for.
fn anchor_of(
    world_map: &ServerWorldMap,
    id: PlayerId,
    lobby: &ServerLobby,
    time: u64,
    sky: SkyOver,
) -> Option<Anchor> {
    let player = world_map.players.get(&id)?;
    let pose = Pose {
        position: player.position,
        camera: player.camera_transform,
    };
    let here = here_fields(world_map, id, lobby, time, sky)?;
    Some(Anchor { pose, here })
}

/// Puts the body and the eyes of the player `id` at `pose`, for a command of a thread to run from
/// where the player was as they asked for its work: `~` and what is ahead are taken from there.
/// Returns where they were, which `stand_back` puts them again.
pub fn stand_at(world_map: &mut ServerWorldMap, id: PlayerId, pose: Pose) -> Option<Pose> {
    let player = world_map.players.get_mut(&id)?;
    let was = Pose {
        position: player.position,
        camera: player.camera_transform,
    };
    player.position = pose.position;
    player.camera_transform = pose.camera;
    Some(was)
}

/// Puts the player `id` back where it `was` once the command ran from `pose`, unless the command
/// moved it.
pub fn stand_back(world_map: &mut ServerWorldMap, id: PlayerId, pose: Pose, was: Pose) {
    let Some(player) = world_map.players.get_mut(&id) else {
        return;
    };
    if player.position == pose.position {
        player.position = was.position;
    }
    if player.camera_transform == pose.camera {
        player.camera_transform = was.camera;
    }
}

/// What `here` tells: the view of the player the agent acts as, its health and its effects, the
/// hour, the weather, the biome, the other players, the mobs near it. None when the player is not
/// in the world.
fn here_fields(
    world_map: &ServerWorldMap,
    host: PlayerId,
    lobby: &ServerLobby,
    time: u64,
    sky: SkyOver,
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
    let biome = sky
        .terrain
        .zip(sky.generation)
        .map(|(terrain, generation)| {
            let at = player.position.floor().as_ivec3();
            let biome = terrain.column_shape(at.x, at.z).biome;
            generation.biomes.get(biome).key.clone()
        });
    let hour = hour_at(world_map.day_tick(time));
    if let Some(map) = view.as_object_mut() {
        map.insert("health".into(), json!(player.health));
        map.insert("food".into(), json!(player.food));
        map.insert("effects".into(), survey::effects_of(player));
        map.insert("time".into(), json!(time));
        map.insert("hour".into(), json!((hour * 10.0).round() / 10.0));
        map.insert("weather".into(), json!(sky.weather.map(WeatherKind::name)));
        map.insert("biome".into(), json!(biome));
        map.insert("difficulty".into(), json!(world_map.difficulty.name()));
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

/// Answers the agent's builds, undos and redos whose edits ended in the tick, its `act`s done or
/// given up, its waits over and the pictures that never came.
pub fn agent_replies_system(
    mut bridge: ResMut<AgentBridge>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    // the orders of the bodies Claude plays, for their pilots' next inputs
    let host = bridge.host();
    bridge.bodies.tick(&mut world_map, host);
    for (ticket, layer, area) in std::mem::take(&mut world_map.world_edit.agent_layers) {
        if let Some(&(id, _)) = bridge.building.get(&ticket) {
            let place = activity::Place {
                kind: ActivityKind::Build,
                at: activity::middle_of(layer.min, layer.max),
                area: Some((area.min, area.max)),
            };
            bridge.threads.activity(id, place);
        }
    }
    for (ticket, news) in std::mem::take(&mut world_map.world_edit.agent_news) {
        if let Some((id, area)) = bridge.building.remove(&ticket) {
            if let EditNews::Done { changed, .. } = &news {
                bridge.threads.built(id, area, *changed);
            }
        }
        match bridge.edits.remove(&ticket) {
            Some((reply, told)) => reply.send(api::edit_answer(&news, told)),
            None => {
                let outcome = chat_answer(&news).unwrap_or_default();
                bridge.errands.edited(ticket, outcome);
            }
        }
    }
    for (reply, ticks) in std::mem::take(&mut bridge.waits) {
        match ticks.checked_sub(1) {
            Some(left) => bridge.waits.push((reply, left)),
            None => reply.send(ok(json!({}))),
        }
    }
    let late = bridge
        .looks
        .iter()
        .filter(|(_, (_, since))| since.elapsed() > PICTURE_TIME);
    let late: Vec<u32> = late.map(|(ticket, _)| *ticket).collect();
    for ticket in late {
        if let Some((reply, _)) = bridge.looks.remove(&ticket) {
            reply.send(error(
                "the game of the player drew no picture in time: is its window hidden?",
            ));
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
