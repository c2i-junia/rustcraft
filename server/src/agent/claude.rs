//! Claude Code, the `claude` program the player installed and signed in to on their computer, run
//! by the server of their solo world, which runs in the game: a conversation (`Talk`) is a process
//! `claude --print` with the bridge as its only tools (the MCP endpoint, `super::mcp`: no shell,
//! no file, none of the player's settings). The messages go in on its input and what it says
//! comes out on its output, as JSON lines, so that a message sent while it works is read on the
//! way, between two calls of its tools. A conversation goes on from a process to the next
//! (`--resume`). The threads of `/claude` (`super::threads`) are such conversations.
//!
//! What a conversation does, the tools it calls and their answers, makes the lines of its thread
//! (`shared::claude`), the details made short (`call_detail`, `answer_detail`).

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use serde_json::{json, Value};
use shared::messages::{LangText, CHAT_MAX_MESSAGE_LENGTH};

use super::mcp::SERVER_NAME;

/// The name Claude's lines are written under.
pub const NAME: &str = "Claude";

/// What a conversation tells, from its output.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// The conversation it runs, which its next process continues.
    Session(String),
    /// It read messages sent to it: their text, one per line when it read several at once.
    Read(String),
    /// Text it wrote.
    Text(String),
    /// It called a tool of the bridge: its name (`here`, `command`...) and its arguments.
    Called { tool: String, input: Value },
    /// The answer of the tool called last: whether it did it, and its text.
    Answered { ok: bool, text: String },
    /// It ended its answer, after `ms` milliseconds and `turns` turns, with these last words.
    Ended { ms: u64, turns: u32, words: String },
    /// It failed without a word: its errors tell why, once its process ended.
    Failing,
    /// Why it could not answer.
    Failed(Failure),
}

/// Why Claude Code could not answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// There is no `claude` program on the computer.
    NotInstalled,
    /// No account is signed in to it on the computer.
    NotSignedIn,
    /// It does not know an option the game runs it with: the error it gave.
    Outdated(String),
    /// Anything else, as it told it: out of its limits, a failure of the network, of its own.
    Other(String),
}

impl Failure {
    /// The line of the language files that tells it, and its arguments.
    pub fn lang(&self) -> LangText {
        let (key, args) = match self {
            Self::NotInstalled => ("claude.missing", vec![]),
            Self::NotSignedIn => ("claude.not_signed_in", vec![]),
            Self::Outdated(why) => ("claude.outdated", vec![why.clone()]),
            Self::Other(why) => ("claude.failed", vec![why.clone()]),
        };
        LangText {
            key: key.to_string(),
            args,
        }
    }
}

impl From<io::Error> for Failure {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::NotFound => Self::NotInstalled,
            _ => Self::Other(err.to_string()),
        }
    }
}

/// How the processes of a conversation are run.
pub struct Launch {
    /// The program run instead of the `claude` of the computer: a stand-in, in the tests.
    pub program: Option<PathBuf>,
    /// The folder it runs in.
    pub dir: PathBuf,
    /// The configuration of its MCP servers: the bridge.
    pub mcp_config: PathBuf,
    /// Its system prompt.
    pub system: String,
    /// Whether its process stays once it answered, for the next message to be read at once,
    /// rather than end and give its memory back (about 150 MB).
    pub stays: bool,
    /// The conversation its first process resumes, kept from an earlier session of the world.
    pub session: Option<String>,
    /// The model it runs with (`--model`), none for the default of the CLI.
    pub model: Option<String>,
}

/// A conversation with Claude Code, and its process under way.
pub struct Talk {
    launch: Launch,
    run: Option<Run>,
    /// The conversation the next process continues.
    session: Option<String>,
    /// The messages that came while the process was ending: the next one takes them.
    waiting: Vec<String>,
}

/// A process of Claude Code, killed when the run is dropped, and what its output tells.
struct Run {
    child: Child,
    /// Where its messages go; none once it was told that no more come.
    input: Option<ChildStdin>,
    /// Behind a lock for the resource to be `Sync`: only the world's systems read it.
    events: Mutex<Receiver<Event>>,
    /// The messages sent that it has not read yet, the oldest first.
    unread: VecDeque<String>,
    /// Whether it has messages to answer.
    busy: bool,
    /// Whether it told its conversation.
    told_session: bool,
    /// Whether it was started to resume a conversation.
    resumed: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        // nothing when it already ended; the wait reaps it
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Talk {
    pub fn new(mut launch: Launch) -> Self {
        Self {
            session: launch.session.take(),
            launch,
            run: None,
            waiting: Vec::new(),
        }
    }

    /// Whether it has messages to answer.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || self.run.as_ref().is_some_and(|run| run.busy)
    }

    /// Sends `message`: at once to its process under way, which reads it between two calls of
    /// its tools, else to a new one, which continues the conversation.
    pub fn say(&mut self, message: String) -> Result<(), Failure> {
        match self.run.as_mut() {
            Some(run) => {
                if !run.send(&message) {
                    self.waiting.push(message);
                }
                Ok(())
            }
            None => self.start(vec![message]),
        }
    }

    /// Stops it where it is; the conversation goes on with the next message. Returns the
    /// messages it had not read.
    pub fn stop(&mut self) -> Vec<String> {
        let unread = self
            .run
            .take()
            .map(|mut run| std::mem::take(&mut run.unread));
        let waiting = std::mem::take(&mut self.waiting);
        unread.into_iter().flatten().chain(waiting).collect()
    }

    fn start(&mut self, messages: Vec<String>) -> Result<(), Failure> {
        let program = self.launch.program.clone().unwrap_or_else(find_claude);
        let arguments = arguments(
            &self.launch.mcp_config,
            &self.launch.system,
            self.session.as_deref(),
            self.launch.model.as_deref(),
        );
        let mut run = Run::start(&program, &self.launch.dir, &arguments)?;
        run.resumed = self.session.is_some();
        for message in &messages {
            // a program that ended at once tells why on its errors
            run.send(message);
        }
        run.busy = true;
        self.run = Some(run);
        Ok(())
    }

    /// What it told since the last call. It is busy no longer once it answered the last message
    /// sent, or failed. A conversation that never started (`--resume` of one that is gone) is
    /// forgotten: its messages start another at once, and its failure is not told.
    pub fn events(&mut self) -> Vec<Event> {
        let Some(run) = self.run.as_mut() else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut ended = match run.events.lock() {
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
                Event::Read(text) => run.has_read(text),
                // a message it has not read gets an answer of its own
                Event::Ended { .. } => run.busy = !run.unread.is_empty(),
                // no more messages: it ends
                Event::Failing => run.input = None,
                Event::Failed(_) => {
                    run.busy = false;
                    ended = true;
                }
                _ => {}
            }
        }
        if !run.busy && !self.launch.stays {
            // told that no message comes, it ends
            run.input = None;
        }
        if ended {
            let mut waiting = Vec::new();
            if !run.told_session {
                self.session = None;
                if run.resumed {
                    // gone on the side of the CLI: a new conversation takes what it never read
                    waiting.extend(std::mem::take(&mut run.unread));
                    events.retain(|event| !matches!(event, Event::Failed(_) | Event::Failing));
                }
            }
            self.run = None;
            waiting.append(&mut self.waiting);
            if !waiting.is_empty() {
                if let Err(failure) = self.start(waiting) {
                    events.push(Event::Failed(failure));
                }
            }
        }
        events
    }
}

/// The arguments of `claude`: print mode, its input and its output as JSON lines, the messages
/// it reads told back (`--replay-user-messages`), the bridge's tools only, none of the player's
/// settings, hooks or plugins, `system` as its system prompt, and the conversation of `session`
/// continued.
fn arguments(
    mcp_config: &Path,
    system: &str,
    session: Option<&str>,
    model: Option<&str>,
) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = [
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--replay-user-messages",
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
    if let Some(model) = model {
        arguments.extend(["--model".into(), model.into()]);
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
    fn start(program: &Path, dir: &Path, arguments: &[OsString]) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (input, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (sender, events) = mpsc::channel();
        // killed if what follows fails
        let run = Self {
            child,
            input,
            events: Mutex::new(events),
            unread: VecDeque::new(),
            busy: false,
            told_session: false,
            resumed: false,
        };
        let (Some(stdout), Some(mut stderr)) = (stdout, stderr) else {
            return Err(io::Error::other("no pipes to Claude Code"));
        };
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

    /// Sends `message`, unless the process takes no more.
    fn send(&mut self, message: &str) -> bool {
        let Some(input) = self.input.as_mut() else {
            return false;
        };
        let line = json!({
            "type": "user",
            "message": { "role": "user", "content": message },
        });
        let sent = writeln!(input, "{line}").and_then(|()| input.flush());
        if sent.is_err() {
            self.input = None;
            return false;
        }
        self.unread.push_back(message.to_string());
        self.busy = true;
        true
    }

    /// Takes the messages whose text `text` holds, one after the other, off those not read.
    fn has_read(&mut self, text: &str) {
        let mut rest = text.trim_start();
        let before = self.unread.len();
        while let Some(after) = self
            .unread
            .front()
            .and_then(|message| rest.strip_prefix(message.trim()))
        {
            rest = after.trim_start();
            self.unread.pop_front();
        }
        // told back in other words: it read one at least
        if self.unread.len() == before {
            self.unread.pop_front();
        }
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
    /// It gave the result of the answer under way.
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
            // told at the start of each answer
            Some("system") if message["subtype"] == "init" => {
                self.answered = false;
                message["session_id"]
                    .as_str()
                    .map(|id| Event::Session(id.to_string()))
                    .into_iter()
                    .collect()
            }
            Some("assistant") => {
                let blocks = message["message"]["content"].as_array();
                let blocks = blocks.into_iter().flatten();
                if let Some(kind) = message["error"].as_str() {
                    // the text tells the error, such as "Not logged in · Please run /login"
                    let text: Vec<&str> = blocks
                        .filter(|block| block["type"] == "text")
                        .filter_map(|block| block["text"].as_str())
                        .map(str::trim)
                        .collect();
                    return self.fail(match kind {
                        "authentication_failed" => Failure::NotSignedIn,
                        _ => Failure::Other(text.join(" ")),
                    });
                }
                blocks
                    .filter_map(|block| match block["type"].as_str()? {
                        "text" => {
                            let text = block["text"].as_str()?.trim();
                            (!text.is_empty()).then(|| Event::Text(text.to_string()))
                        }
                        "tool_use" => {
                            let name = block["name"].as_str()?;
                            let prefix = format!("mcp__{SERVER_NAME}__");
                            Some(Event::Called {
                                tool: name.strip_prefix(&prefix).unwrap_or(name).to_string(),
                                input: block["input"].clone(),
                            })
                        }
                        _ => None,
                    })
                    .collect()
            }
            // the messages it was sent, told back once it read them
            Some("user") if message["isReplay"] == true => {
                vec![Event::Read(result_text(&message["message"]["content"]))]
            }
            // the answers of the tools come back to it as the user's
            Some("user") => message["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|block| block["type"] == "tool_result")
                .map(|block| Event::Answered {
                    ok: block["is_error"] != true,
                    text: result_text(&block["content"]),
                })
                .collect(),
            Some("result") => {
                self.answered = true;
                if message["is_error"] != true {
                    return vec![Event::Ended {
                        ms: message["duration_ms"].as_u64().unwrap_or_default(),
                        turns: message["num_turns"].as_u64().unwrap_or_default() as u32,
                        words: message["result"].as_str().unwrap_or_default().into(),
                    }];
                }
                match message["result"].as_str() {
                    Some(why) => self.fail(Failure::Other(why.to_string())),
                    // such as a conversation it could not resume, told on its errors
                    None => {
                        let kind = message["subtype"].as_str().unwrap_or("Claude Code failed");
                        self.unexplained = Some(kind.to_string());
                        vec![Event::Failing]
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

/// The text of the content of a message or of a tool's result: a string, or text blocks.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The most characters of the detail of a line of the thread.
pub const DETAIL_CHARS: usize = 240;
/// The most values of an array an answer shows: past them, their count.
const SHOWN_VALUES: usize = 12;

/// `text` cut at `DETAIL_CHARS` characters.
fn short(text: &str) -> String {
    match text.char_indices().nth(DETAIL_CHARS) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// The texts of the array `values`.
fn texts(values: &Value) -> Vec<&str> {
    let values = values.as_array().into_iter().flatten();
    values.filter_map(Value::as_str).collect()
}

/// What a call of `tool` with `input` asked, made short for the thread: the lines of a command,
/// what a build draws and of which blocks, the corners of a read, the arguments of the others.
pub fn call_detail(tool: &str, input: &Value) -> String {
    let detail = match tool {
        "command" => {
            let lines = input["line"].as_str().into_iter();
            let lines: Vec<&str> = lines.chain(texts(&input["lines"])).collect();
            lines.join("  ")
        }
        "build" => {
            let shapes = input["shapes"].as_array().map_or(&[][..], Vec::as_slice);
            let cells = input["cells"].as_array().map_or(0, Vec::len) / 4;
            let mut blocks: Vec<&str> = Vec::new();
            let drawn = shapes.iter().filter_map(|shape| shape["block"].as_str());
            for block in drawn.chain(texts(&input["palette"])) {
                if !blocks.contains(&block) {
                    blocks.push(block);
                }
            }
            let parts = [(shapes.len(), "shapes"), (cells, "cells")];
            let parts = parts.iter().filter(|(count, _)| *count > 0);
            let parts: Vec<String> = parts.map(|(count, of)| format!("{count} {of}")).collect();
            format!("{}: {}", parts.join(", "), blocks.join(", "))
        }
        "blocks" | "terrain" => format!("{} → {}", input["min"], input["max"]),
        "inspect" => input["at"].to_string(),
        "recipe" => input["item"].as_str().unwrap_or_default().to_string(),
        "look" => match (&input["from"], &input["at"]) {
            (Value::Null, Value::Null) => String::new(),
            (Value::Null, at) => format!("→ {at}"),
            (from, at) => format!("{from} → {at}"),
        },
        "plan" => {
            let steps = input["steps"].as_array().into_iter().flatten();
            let steps: Vec<&str> = steps.filter_map(|step| step["text"].as_str()).collect();
            steps.join(" · ")
        }
        // the whole task is the first line of the agent's thread
        "start_agent" => input["title"].as_str().unwrap_or_default().to_string(),
        _ => match input {
            Value::Object(fields) if fields.is_empty() => String::new(),
            Value::Null => String::new(),
            input => input.to_string(),
        },
    };
    short(&detail)
}

/// What the answer `text` of a tool said, made short for the thread: its error, or its fields
/// but `ok`, the long arrays (the cells of a read) as their count.
pub fn answer_detail(text: &str) -> String {
    let Ok(mut answer) = serde_json::from_str::<Value>(text) else {
        return short(text.trim());
    };
    if let Some(why) = answer["error"].as_str() {
        return short(why);
    }
    fn shorten(value: &mut Value) {
        match value {
            Value::Array(values) if values.len() > SHOWN_VALUES => {
                *value = Value::String(format!("{} values", values.len()));
            }
            Value::Array(values) => values.iter_mut().for_each(shorten),
            Value::Object(fields) => fields.values_mut().for_each(shorten),
            _ => {}
        }
    }
    if let Some(fields) = answer.as_object_mut() {
        fields.remove("ok");
        // the answer of a command is the server's text alone
        if let (1, Some(said)) = (fields.len(), fields.get("answer").and_then(Value::as_str)) {
            return short(said);
        }
        if fields.is_empty() {
            return String::new();
        }
    }
    shorten(&mut answer);
    short(&answer.to_string())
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
