//! `/claude <message>`: the player of a solo world talks to Claude from the chat of the game.
//! The server of a solo world runs in the game, on the player's computer: it hands the message to
//! Claude Code, the `claude` program the player installed and signed in to there, run as
//! `claude -p` with the bridge as its only tools (the MCP endpoint, `super::mcp`: no shell, no
//! file, none of the player's settings), and writes what Claude answers in the chat of every
//! player, under its name. The conversation goes on from one message to the next until the world
//! closes; `/agent off`, which closes the bridge, stops Claude.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use serde_json::Value;
use shared::messages::CHAT_MAX_MESSAGE_LENGTH;
use shared::world::world_edit::may_put;
use shared::world::{BlockData, BlockDirection, BlockId, ItemId};

use super::mcp::SERVER_NAME;

/// The name Claude's lines are written under.
pub const NAME: &str = "Claude";

/// What a run of Claude Code tells, from its output.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// The conversation it runs, which the next message continues.
    Session(String),
    /// Text Claude wrote for the players.
    Text(String),
    /// Why it could not answer.
    Failed(Failure),
}

/// Why Claude Code could not answer.
#[derive(Debug, PartialEq)]
pub enum Failure {
    /// No account is signed in to it on the computer.
    NotSignedIn,
    /// It does not know an option the game runs it with: the error it gave.
    Outdated(String),
    /// Anything else, as it told it: out of its limits, a failure of the network, of its own.
    Other(String),
}

/// Why `/claude` could not start Claude Code.
#[derive(Debug, PartialEq)]
pub enum StartError {
    /// There is no `claude` program on the computer.
    NotInstalled,
    /// It could not be run: why.
    Failed(String),
}

/// The conversation with Claude of a world, and the run of Claude Code under way.
#[derive(Default)]
pub struct ClaudeChat {
    run: Option<Run>,
    /// The conversation the next message continues.
    session: Option<String>,
    /// The program run instead of the `claude` of the computer: a stand-in, in the tests.
    pub program: Option<PathBuf>,
}

/// A run of Claude Code: the process, killed when the run is dropped, and what its output tells.
struct Run {
    child: Child,
    /// Behind a lock for the resource to be `Sync`: only the world's systems read it.
    events: Mutex<Receiver<Event>>,
    /// Whether it told its conversation.
    told_session: bool,
    /// Whether it told a failure.
    failed: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        // nothing when it already ended; the wait reaps it
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl ClaudeChat {
    /// Whether Claude is answering a message.
    pub fn is_running(&self) -> bool {
        self.run.is_some()
    }

    /// Stops Claude where it is; the conversation goes on with the next message.
    pub fn stop(&mut self) {
        self.run = None;
    }

    /// Runs Claude Code on `message`, in the folder `dir`, with the MCP servers of `mcp_config`
    /// and `system` as its system prompt, continuing the conversation of the world.
    pub fn ask(
        &mut self,
        message: &str,
        dir: &Path,
        mcp_config: &Path,
        system: &str,
    ) -> Result<(), StartError> {
        let program = self.program.clone().unwrap_or_else(find_claude);
        let arguments = arguments(mcp_config, system, self.session.as_deref());
        let run =
            Run::start(&program, dir, &arguments, message).map_err(|err| match err.kind() {
                io::ErrorKind::NotFound => StartError::NotInstalled,
                _ => StartError::Failed(err.to_string()),
            })?;
        self.run = Some(run);
        Ok(())
    }

    /// What the run told since the last call. The run is over once its output ended; when it
    /// failed or never told its conversation, the next message starts a new one.
    pub fn events(&mut self) -> Vec<Event> {
        let Some(run) = self.run.as_mut() else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let ended = match run.events.lock() {
            Ok(receiver) => loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break false,
                    Err(TryRecvError::Disconnected) => break true,
                }
            },
            Err(_) => true,
        };
        for event in &events {
            match event {
                Event::Session(id) => {
                    self.session = Some(id.clone());
                    run.told_session = true;
                }
                Event::Failed(_) => run.failed = true,
                Event::Text(_) => {}
            }
        }
        if ended {
            if run.failed || !run.told_session {
                self.session = None;
            }
            self.run = None;
        }
        events
    }
}

/// The arguments of `claude`: print mode, its output as JSON lines, the bridge's tools only,
/// none of the player's settings, hooks or plugins, `system` as its system prompt, and the
/// conversation of `session` continued. The message comes on its input.
fn arguments(mcp_config: &Path, system: &str, session: Option<&str>) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = [
        "--print",
        "--output-format",
        "stream-json",
        "--verbose",
        "--restricted",
        "--tools",
        "",
        "--strict-mcp-config",
        "--allowedTools",
        &format!("mcp__{SERVER_NAME}"),
        "--disable-slash-commands",
        "--system-prompt",
        system,
        "--mcp-config",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    arguments.push(mcp_config.into());
    if let Some(session) = session {
        arguments.extend(["--resume".into(), session.into()]);
    }
    arguments
}

/// The `claude` of the computer: on the PATH, else where its installer puts it, which a game
/// started from the desktop may not have on its PATH.
fn find_claude() -> PathBuf {
    let name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let installed = home.into_iter().flat_map(|home| {
        let home = PathBuf::from(home);
        [
            home.join(".local").join("bin"),
            home.join(".claude").join("local"),
        ]
    });
    std::env::split_paths(&path)
        .chain(installed)
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

impl Run {
    fn start(
        program: &Path,
        dir: &Path,
        arguments: &[OsString],
        message: &str,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (sender, events) = mpsc::channel();
        // killed if what follows fails
        let run = Self {
            child,
            events: Mutex::new(events),
            told_session: false,
            failed: false,
        };
        let (Some(mut stdin), Some(stdout), Some(mut stderr)) = (stdin, stdout, stderr) else {
            return Err(io::Error::other("no pipes to Claude Code"));
        };
        // a program that ended at once tells why on its errors
        let _ = stdin.write_all(message.as_bytes());
        drop(stdin);
        let errors = thread::Builder::new()
            .name("claude errors".into())
            .spawn(move || {
                let mut text = String::new();
                let _ = stderr.read_to_string(&mut text);
                text
            })?;
        thread::Builder::new()
            .name("claude".into())
            .spawn(move || read_output(stdout, errors, sender))?;
        Ok(run)
    }
}

/// Reads the output of a run until it ends, and tells what it says; why it failed when it ended
/// without a result.
fn read_output(stdout: ChildStdout, errors: JoinHandle<String>, events: Sender<Event>) {
    let mut reading = Reading::default();
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else {
            break;
        };
        for event in reading.events_of(&line) {
            if events.send(event).is_err() {
                // the run was stopped
                return;
            }
        }
    }
    let errors = errors.join().unwrap_or_default();
    if let Some(failure) = reading.end(&errors) {
        let _ = events.send(Event::Failed(failure));
    }
}

/// What the output of a run told so far.
#[derive(Default)]
pub struct Reading {
    /// It gave its result.
    answered: bool,
    /// It told a failure.
    failed: bool,
    /// Its result was an error with no text, which its errors may tell: the kind of the error.
    unexplained: Option<String>,
}

impl Reading {
    /// What a line of the output (`--output-format stream-json`) tells: the conversation, the
    /// texts Claude wrote, or a failure, told once.
    pub fn events_of(&mut self, line: &str) -> Vec<Event> {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        match message["type"].as_str() {
            Some("system") if message["subtype"] == "init" => message["session_id"]
                .as_str()
                .map(|id| Event::Session(id.to_string()))
                .into_iter()
                .collect(),
            Some("assistant") => {
                let texts = message["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|block| block["type"] == "text")
                    .filter_map(|block| block["text"].as_str())
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_string);
                match message["error"].as_str() {
                    // the text tells the error, such as "Not logged in · Please run /login"
                    Some(kind) => {
                        let text: Vec<String> = texts.collect();
                        self.fail(match kind {
                            "authentication_failed" => Failure::NotSignedIn,
                            _ => Failure::Other(text.join(" ")),
                        })
                    }
                    None => texts.map(Event::Text).collect(),
                }
            }
            Some("result") => {
                self.answered = true;
                if message["is_error"] != true {
                    return Vec::new();
                }
                match message["result"].as_str() {
                    Some(why) => self.fail(Failure::Other(why.to_string())),
                    // such as a conversation it could not resume, told on its errors
                    None => {
                        let kind = message["subtype"].as_str().unwrap_or("Claude Code failed");
                        self.unexplained = Some(kind.to_string());
                        Vec::new()
                    }
                }
            }
            _ => Vec::new(),
        }
    }

    /// The failure, unless one was told.
    fn fail(&mut self, failure: Failure) -> Vec<Event> {
        let first = !std::mem::replace(&mut self.failed, true);
        first
            .then_some(Event::Failed(failure))
            .into_iter()
            .collect()
    }

    /// Why the run failed, when its output ended with no failure told, but with no result or an
    /// error with no text: the last line of its `errors`.
    pub fn end(&self, errors: &str) -> Option<Failure> {
        if self.failed || (self.answered && self.unexplained.is_none()) {
            return None;
        }
        let last = errors
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .or(self.unexplained.as_deref())
            .unwrap_or("Claude Code stopped")
            .to_string();
        Some(match last.contains("unknown option") {
            true => Failure::Outdated(last),
            false => Failure::Other(last),
        })
    }
}

/// `text` as lines of the chat: a line for each of its lines, those too long for the chat cut
/// between words.
pub fn chat_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let mut current = String::new();
        for word in line.split_whitespace() {
            for piece in pieces(word) {
                let length = current.chars().count();
                if length > 0 && length + 1 + piece.chars().count() > CHAT_MAX_MESSAGE_LENGTH {
                    lines.push(std::mem::take(&mut current));
                }
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(piece);
            }
        }
        lines.push(current);
    }
    lines
}

/// `word` cut in pieces that fit a line of the chat.
fn pieces(word: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = word;
    while rest.chars().count() > CHAT_MAX_MESSAGE_LENGTH {
        let (cut, _) = rest
            .char_indices()
            .nth(CHAT_MAX_MESSAGE_LENGTH)
            .expect("a char past the length");
        pieces.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    pieces.push(rest);
    pieces
}

/// The system prompt of Claude in the world `world` of `player`: its part, how it answers, how it
/// acts, and the commands, blocks and spawn eggs of the game.
pub fn guide(player: &str, world: &str) -> String {
    let commands: Vec<String> = shared::commands::COMMANDS
        .iter()
        .filter(|command| command.name != "claude")
        .map(|command| command.usage())
        .collect();
    let blocks: Vec<&str> = BlockId::all()
        .filter(|id| may_put(&BlockData::new(*id, BlockDirection::Front)))
        .filter_map(BlockId::name)
        .collect();
    let eggs: Vec<&str> = ItemId::all()
        .filter_map(ItemId::content_name)
        .filter(|name| name.ends_with("_spawn_egg"))
        .collect();
    format!(
        "You are Claude, in the Rustcraft world \"{world}\" of the player {player}. Rustcraft is \
a voxel sandbox game. {player} writes to you from the chat of the game with /claude, and what you \
write is shown in that chat, under the name Claude, to every player of the world.

Write every line in the language of the player's message, your notes on the way included. Be \
brief: one or two short sentences of plain text, under 200 characters, with no Markdown, no list \
and no code. Before a long piece of work, say in a few words what you start; once done, say what \
you did.

You act in the world through the {SERVER_NAME} tools only, as {player}, who is an operator:
- Call `here` first: where the player stands (`feet`), looks (`facing`) and aims (`target`).
- Coordinates are whole blocks: x east, y up, z south (north is -z). A block is 1 m, the player \
2 blocks tall.
- Build beside the player or where they aim, never in the cells they stand in. Read the ground \
with `blocks` (small boxes) when it matters.
- For floors, walls, roofs and volumes, run /fill, one box per command: solid fills it, hollow \
makes a closed room, walls the sides only, air digs. Use `build` for the details: stairs, glass, \
torches, blocks facing a way (`oak_stairs@east`).
- Each build and each /fill is one step of the player's undo: `undo` takes the last one back.
- No command makes mobs appear: give the player spawn eggs (/give sheep_spawn_egg 3) and tell \
them to place the eggs.
- Leave the commands about other players (ban, kick, op, whitelist, transfer) unless asked.

Commands, run with the `command` tool:
{}

Blocks: {}

Spawn eggs: {}",
        commands.join("\n"),
        blocks.join(", "),
        eggs.join(", "),
    )
}
