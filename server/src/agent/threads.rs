//! The threads of `/claude` in a world: the conversation of the player with Claude
//! (`MAIN_THREAD`), and the agents Claude starts (`start_agent`), each a conversation of its own
//! with Claude Code (`super::claude::Talk`) that does a task in the world. Claude directs: it
//! hands the work over and ends its answer at once, so that the player can always talk to it,
//! and is told the report of each agent as it ends.
//!
//! What each thread does is told to the game as the lines of `shared::claude` (`take_news`).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use serde_json::{json, Value};
use shared::claude::{
    Activity, ClaudeNews, ThreadHead, ThreadId, ThreadLine, ThreadState, MAIN_THREAD,
};

use super::activity::Place;
use super::claude::{answer_detail, call_detail, Event, Failure, Launch, Talk, NAME};
use super::memory::{self, Section, Store};
use super::roles::{Role, Settings};
use super::{guide, http};

/// The most agents at work at once.
pub const MAX_AGENTS: usize = 4;
/// The longest title of an agent, in characters.
const TITLE_CHARS: usize = 40;
/// How the message that tells Claude the report of an agent starts.
const REPORT: &str = "[Agent ";
/// The longest report of an agent Claude is told, in characters.
const REPORT_CHARS: usize = 4000;
/// The rounds of corrections an inspector may send its agent.
pub const MAX_CORRECTIONS: u32 = 2;

/// Where the threads run and for whom: what starting one takes.
pub struct Desk<'a> {
    /// The player they act as, and the world.
    pub player: &'a str,
    pub world: &'a str,
    /// The folder of the bridge (`super::AGENT_DIR`), which they run in.
    pub dir: &'a Path,
    /// Where the bridge listens, and its token.
    pub url: &'a str,
    pub token: &'a str,
    /// What Claude remembers of the world, kept in its folder: none for a world with no folder.
    pub memory: Option<&'a Store>,
}

/// Where the player's body and eyes were, and where they looked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The centre of its body, as `Player::position`.
    pub position: Vec3,
    pub camera: Transform,
}

/// Where the player stood and looked as they wrote a message: what the work of a thread is placed
/// from, whatever the player does after (`~` in its commands, `here`, `look`).
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub pose: Pose,
    /// What `here` told then (`super::here_fields`).
    pub here: Value,
}

/// The fields of `here` an anchor keeps for `asked`: where the player stood, looked and aimed.
const ASKED_FIELDS: [&str; 6] = ["feet", "block", "eyes", "look", "facing", "target"];

impl Anchor {
    /// Where the player stood, looked and aimed then, for the answer of `here`.
    pub fn asked(&self) -> Value {
        let fields = ASKED_FIELDS
            .iter()
            .filter_map(|field| Some((field.to_string(), self.here.get(*field)?.clone())));
        Value::Object(fields.collect())
    }
}

/// The folder of the MCP configurations of the threads, in that of the bridge.
pub const THREADS_DIR: &str = "threads";

/// The configuration of the MCP server of the thread `id`, in the folder `dir` of the bridge:
/// the bridge, at a path that tells it which thread calls.
pub fn mcp_config_of(dir: &Path, id: ThreadId) -> PathBuf {
    dir.join(THREADS_DIR).join(format!("{id}.json"))
}

impl Desk<'_> {
    fn write_mcp_config(&self, id: ThreadId, role: Role) -> std::io::Result<()> {
        let part = match role {
            Role::Inspector => http::INSPECTOR_PATH,
            Role::Claude | Role::Agent => "",
        };
        let url = format!("{}{}/{id}{part}", self.url, http::MCP_PATH);
        let config = super::mcp_config(&url, self.token).to_string();
        super::write_private(&mcp_config_of(self.dir, id), &config)
    }
}

/// The threads of the world, in the order of their ids.
#[derive(Default)]
pub struct Threads {
    threads: Vec<Thread>,
    /// What the player did past Claude, told to it with the player's next message.
    notes: Vec<String>,
    news: Vec<ClaudeNews>,
    /// The program run instead of the `claude` of the computer: a stand-in, in the tests.
    pub program: Option<PathBuf>,
    /// The agents that ended, stopped or not, whose line the journal of the memory is to get.
    journal: Vec<ThreadId>,
}

struct Thread {
    head: ThreadHead,
    talk: Talk,
    /// When it last started to work.
    since: Instant,
    /// What it does: the tool it called last, or the text it wrote last.
    doing: String,
    /// The last messages the player wrote to it, `ASKED_KEPT` at most: what they asked for.
    asked: VecDeque<String>,
    /// Where the player was as they asked for its work: as they wrote to Claude for Claude and
    /// the agents it starts then, as they wrote to the agent itself since.
    anchor: Option<Anchor>,
    /// What its edits laid in the world.
    built: Built,
    /// The part it plays.
    role: Role,
    /// The task it was given, for an agent.
    task: String,
    /// For an agent: the inspector of its work, once one started.
    inspector: Option<ThreadId>,
    /// For an agent: the rounds of corrections its inspector sent it.
    corrections: u32,
    /// For an agent: whether its inspector looks again once it ends.
    recheck: bool,
    /// For an inspector: the agent whose work it looks at.
    inspects: Option<ThreadId>,
    /// For an inspector: whether it sent corrections in the answer under way, its verdict
    /// waiting for them.
    corrected: bool,
}

/// What the edits of a thread laid in the world.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Built {
    /// The edits that ended.
    pub edits: u32,
    /// The blocks they changed.
    pub blocks: u64,
    /// The box around them, both corners included.
    pub area: Option<(IVec3, IVec3)>,
}

impl Built {
    fn add(&mut self, area: Option<(IVec3, IVec3)>, blocks: u64) {
        self.edits += 1;
        self.blocks += blocks;
        if let Some((a, b)) = area {
            self.area = Some(match self.area {
                Some((min, max)) => (min.min(a), max.max(b)),
                None => (a, b),
            });
        }
    }
}

/// How many of the player's messages a thread keeps.
const ASKED_KEPT: usize = 4;

/// The words of `text`, in lower case, for a quote of it to be found whatever its spaces.
fn words(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

impl Thread {
    fn is_agent(&self) -> bool {
        self.role == Role::Agent
    }

    /// Keeps `message`, which the player wrote to it.
    fn keep_asked(&mut self, message: &str) {
        if self.asked.len() == ASKED_KEPT {
            self.asked.pop_front();
        }
        self.asked.push_back(words(message));
    }
}

/// `text` cut at `chars` characters.
fn cut(text: &str, chars: usize) -> String {
    text.trim().chars().take(chars).collect()
}

/// The line of a thread of an event of its conversation, if it has one.
fn line_of(event: &Event) -> Option<ThreadLine> {
    Some(match event {
        Event::Session(_) | Event::Read(_) | Event::Failing => return None,
        Event::Text(text) => ThreadLine::Said(text.clone()),
        Event::Called { tool, input } => ThreadLine::Called {
            tool: tool.clone(),
            detail: call_detail(tool, input),
        },
        Event::Answered { ok, text } => ThreadLine::Answered {
            ok: *ok,
            detail: answer_detail(text),
        },
        Event::Ended { ms, turns, .. } => ThreadLine::Ended {
            ms: *ms,
            turns: *turns,
        },
        Event::Failed(failure) => ThreadLine::Failed(failure.lang()),
    })
}

impl Threads {
    fn get(&self, id: ThreadId) -> Option<&Thread> {
        self.threads.get(id as usize)
    }

    /// Whether the thread `id` is at work.
    pub fn is_working(&self, id: ThreadId) -> bool {
        self.get(id).is_some_and(|thread| thread.talk.is_busy())
    }

    /// Where the player was as they asked the thread `id` for its work, if it is known.
    pub fn anchor(&self, id: ThreadId) -> Option<&Anchor> {
        self.get(id)?.anchor.as_ref()
    }

    /// Whether a thread is at work.
    pub fn any_working(&self) -> bool {
        self.threads.iter().any(|thread| thread.talk.is_busy())
    }

    /// Whether the player wrote `quote` to the thread `id` in their last messages.
    pub fn was_asked(&self, id: ThreadId, quote: &str) -> bool {
        let quote = words(quote);
        !quote.is_empty()
            && self
                .get(id)
                .is_some_and(|thread| thread.asked.iter().any(|asked| asked.contains(&quote)))
    }

    /// Whether an agent is at work, but the thread `but`.
    pub fn another_agent_works(&self, but: Option<ThreadId>) -> bool {
        self.threads
            .iter()
            .any(|thread| thread.is_agent() && Some(thread.head.id) != but && thread.talk.is_busy())
    }

    /// What the game is to be told of the threads since the last call.
    pub fn take_news(&mut self) -> Vec<ClaudeNews> {
        std::mem::take(&mut self.news)
    }

    /// Tells the game that the thread `id` works at `place`.
    pub fn activity(&mut self, id: ThreadId, place: Place) {
        self.news.push(ClaudeNews::Activity(Activity {
            thread: id,
            kind: place.kind,
            at: place.at.to_array(),
            area: place.area.map(|(a, b)| (a.to_array(), b.to_array())),
        }));
    }

    fn tell(&mut self, id: ThreadId, line: ThreadLine) {
        self.news.push(ClaudeNews::Line { thread: id, line });
    }

    fn set_state(&mut self, id: ThreadId, state: ThreadState) {
        let Some(thread) = self.threads.get_mut(id as usize) else {
            return;
        };
        if thread.head.state != state {
            thread.head.state = state;
            if state == ThreadState::Working {
                thread.since = Instant::now();
                thread.doing.clear();
            }
            self.news.push(ClaudeNews::Thread(thread.head.clone()));
        }
    }

    fn add(
        &mut self,
        (title, role): (String, Role),
        system: String,
        session: Option<String>,
        desk: &Desk,
    ) -> ThreadId {
        let id = self.threads.len() as ThreadId;
        let head = ThreadHead {
            id,
            title,
            state: ThreadState::Working,
        };
        self.news.push(ClaudeNews::Thread(head.clone()));
        self.threads.push(Thread {
            head,
            talk: Talk::new(Launch {
                program: self.program.clone(),
                dir: desk.dir.to_path_buf(),
                mcp_config: mcp_config_of(desk.dir, id),
                system,
                // Claude answers at once; the agents that ended give their memory back
                stays: id == MAIN_THREAD,
                session,
                model: Settings::load(desk.dir).model(role),
            }),
            since: Instant::now(),
            doing: String::new(),
            asked: VecDeque::new(),
            anchor: None,
            built: Built::default(),
            role,
            task: String::new(),
            inspector: None,
            corrections: 0,
            recheck: false,
            inspects: None,
            corrected: false,
        });
        id
    }

    /// Sends `message` to the thread `id`, which then works. A failure to start is a line of
    /// the thread too.
    fn send(&mut self, id: ThreadId, message: String, desk: &Desk) -> Result<(), Failure> {
        let Some(thread) = self.threads.get_mut(id as usize) else {
            return Ok(());
        };
        let sent = desk
            .write_mcp_config(id, thread.role)
            .map_err(Failure::from)
            .and_then(|()| thread.talk.say(message));
        match &sent {
            Ok(()) => self.set_state(id, ThreadState::Working),
            Err(failure) => {
                self.tell(id, ThreadLine::Failed(failure.lang()));
                self.set_state(id, ThreadState::Failed);
            }
        }
        sent
    }

    /// Hands Claude the message `message` of the player, who is where `anchor` tells, with what
    /// the agents do.
    pub fn ask(
        &mut self,
        message: &str,
        anchor: Option<Anchor>,
        desk: &Desk,
    ) -> Result<(), Failure> {
        if self.threads.is_empty() {
            // what Claude remembers of the world, and the conversation it had in it
            let mut system = guide::claude(desk.player, desk.world);
            let remembered = desk.memory.map(Store::load).unwrap_or_default();
            if !remembered.is_empty() {
                system.push_str(&format!(
                    "\n\nWhat you remember of this world (its file, which the player may edit \
                     too; change it with `remember`):\n{}",
                    remembered.for_claude()
                ));
            }
            let session = desk.memory.and_then(Store::session);
            if session.is_some() || !remembered.is_empty() {
                self.notes.push(
                    "[The world was opened again since you last talked: if it helps the player, \
                     recall in one sentence where things stand, from your memory]"
                        .to_string(),
                );
            }
            self.add((NAME.to_string(), Role::Claude), system, session, desk);
        }
        self.tell(MAIN_THREAD, ThreadLine::Asked(message.to_string()));
        self.threads[MAIN_THREAD as usize].keep_asked(message);
        let mut text = String::new();
        for note in self.notes.drain(..) {
            text.push_str(&note);
            text.push('\n');
        }
        let here = anchor.as_ref().map(|anchor| anchor.here.clone());
        let game = json!({ "here": here.unwrap_or_default(), "agents": self.agents() });
        text.push_str(&format!("{message}\n[Game: {game}]"));
        self.threads[MAIN_THREAD as usize].anchor = anchor;
        self.send(MAIN_THREAD, text, desk)
    }

    /// Tells Claude what happened in the game (`text`, between brackets), if it talks with the
    /// player: it reads it between two calls of its tools, or answers it at once.
    pub fn tell_claude(&mut self, text: &str, desk: &Desk) -> Result<(), Failure> {
        if self.threads.is_empty() {
            return Ok(());
        }
        self.send(MAIN_THREAD, text.to_string(), desk)
    }

    /// The agents, for Claude: what each does, or how it ended.
    fn agents(&self) -> Vec<Value> {
        self.threads
            .iter()
            .filter(|thread| thread.is_agent())
            .map(|thread| {
                let mut view = json!({
                    "agent": thread.head.id,
                    "title": thread.head.title,
                    "state": state_name(thread.head.state),
                });
                if thread.head.state == ThreadState::Working {
                    view["seconds"] = json!(thread.since.elapsed().as_secs());
                    view["doing"] = json!(thread.doing);
                }
                view
            })
            .collect()
    }

    /// Shows the player Claude's plan `steps` (`super::plan`).
    pub fn plan(&mut self, steps: &[super::plan::Step]) -> Result<Value, String> {
        let agents: Vec<(ThreadId, &str)> = self
            .threads
            .iter()
            .filter(|thread| thread.is_agent())
            .map(|thread| (thread.head.id, thread.head.title.as_str()))
            .collect();
        let news = super::plan::news(steps, &agents)?;
        self.news.push(news);
        Ok(json!({}))
    }

    /// Why no more agent can start or go on, if it cannot.
    fn full(&self) -> Option<String> {
        let agents = self.threads.iter().filter(|thread| thread.is_agent());
        let working = agents.filter(|thread| thread.talk.is_busy()).count();
        (working >= MAX_AGENTS).then(|| {
            format!("{working} agents work already, the most at once: wait for one to end")
        })
    }

    /// Starts an agent on `task`, named `title`: its id.
    pub fn start_agent(
        &mut self,
        title: &str,
        task: &str,
        desk: &Desk,
    ) -> Result<ThreadId, String> {
        let (title, task) = (cut(title, TITLE_CHARS), task.trim());
        if title.is_empty() || task.is_empty() {
            return Err("an agent takes a title and a task".into());
        }
        if let Some(full) = self.full() {
            return Err(full);
        }
        // the agent works from where the player was as they wrote to Claude
        let anchor = self.anchor(MAIN_THREAD).cloned();
        let system = guide::agent(desk.player, desk.world);
        let id = self.add((title, Role::Agent), system, None, desk);
        self.threads[id as usize].task = task.to_string();
        self.tell(id, ThreadLine::Asked(task.to_string()));
        let here = anchor.as_ref().map(|anchor| anchor.here.clone());
        let mut game = json!({ "here": here.unwrap_or_default() });
        // the places the player named and their tastes
        let remembered = desk.memory.map(Store::load).unwrap_or_default();
        if let Some(memory) = remembered.for_agents() {
            game["memory"] = memory;
        }
        let text = format!("{task}\n[Game: {game}]");
        self.threads[id as usize].anchor = anchor;
        match self.send(id, text, desk) {
            Ok(()) => Ok(id),
            Err(failure) => Err(format!("the agent could not start: {failure:?}")),
        }
    }

    /// Writes `message` to the agent `id`, at work or done; `by_player` when the player does, past
    /// Claude, which is told with the player's next message, from where they are then: the
    /// agent's work is placed from there since, the message telling it (`[Game: ...]`).
    pub fn tell_agent(
        &mut self,
        id: ThreadId,
        message: &str,
        by_player: Option<Option<Anchor>>,
        desk: &Desk,
    ) -> Result<(), String> {
        let message = message.trim();
        let title = match self.get(id) {
            Some(thread) if thread.is_agent() => thread.head.title.clone(),
            _ => return Err(format!("no agent {id}")),
        };
        if message.is_empty() {
            return Err("the message is empty".into());
        }
        if let Some(full) = self.full().filter(|_| !self.is_working(id)) {
            return Err(full);
        }
        self.tell(id, ThreadLine::Asked(message.to_string()));
        let mut text = message.to_string();
        if let Some(anchor) = by_player {
            let thread = &mut self.threads[id as usize];
            thread.keep_asked(message);
            if let Some(anchor) = anchor {
                let game = json!({ "here": anchor.here });
                text.push_str(&format!("\n[Game: {game}]"));
                thread.anchor = Some(anchor);
            }
            self.notes.push(format!(
                "[The player wrote to agent {id} \"{title}\": {message}]"
            ));
        }
        self.send(id, text, desk)
            .map_err(|failure| format!("the agent could not go on: {failure:?}"))
    }

    /// Stops the thread `id` where it is, if it is at work; `by_player` as for `tell_agent`.
    pub fn stop(&mut self, id: ThreadId, by_player: bool) -> bool {
        let Some(thread) = self.threads.get_mut(id as usize) else {
            return false;
        };
        if !thread.talk.is_busy() {
            return false;
        }
        let unread = thread.talk.stop();
        if thread.is_agent() {
            if by_player {
                let title = &thread.head.title;
                let note = format!("[The player stopped agent {id} \"{title}\"]");
                self.notes.push(note);
            }
            self.journal.push(id);
        } else {
            // what the player asked is stopped, not the reports of the agents that ended
            let reports = unread.into_iter().filter(|text| text.starts_with(REPORT));
            self.notes.extend(reports);
        }
        self.tell(id, ThreadLine::Stopped);
        self.set_state(id, ThreadState::Stopped);
        true
    }

    /// Stops every thread, and the process of Claude that waits for a message.
    pub fn stop_all(&mut self) {
        for id in 0..self.threads.len() {
            if !self.stop(id as ThreadId, true) {
                self.threads[id].talk.stop();
            }
        }
    }

    /// Takes what the threads did since the last call, and tells Claude the reports of the
    /// agents that ended. Returns what Claude did itself, for the chat.
    pub fn poll(&mut self, desk: &Desk) -> Vec<Event> {
        let mut claude = Vec::new();
        let mut reports = Vec::new();
        for index in 0..self.threads.len() {
            let thread = &mut self.threads[index];
            let (id, role) = (thread.head.id, thread.role);
            let was_busy = thread.talk.is_busy();
            let events = thread.talk.events();
            let ended = was_busy && !thread.talk.is_busy();
            let mut failure = None;
            let mut words = String::new();
            for event in &events {
                match event {
                    Event::Session(session) if id == MAIN_THREAD => {
                        if let Some(store) = desk.memory {
                            if let Err(err) = store.keep_session(session) {
                                bevy::log::warn!("Claude's conversation is not kept: {err}");
                            }
                        }
                    }
                    Event::Text(text) => thread.doing.clone_from(text),
                    Event::Called { tool, input } => {
                        thread.doing = format!("{tool} {}", call_detail(tool, input));
                    }
                    Event::Ended { words: last, .. } => words.clone_from(last),
                    Event::Failed(why) => failure = Some(why.clone()),
                    _ => {}
                }
            }
            for line in events.iter().filter_map(line_of) {
                self.tell(id, line);
            }
            if ended {
                let state = match failure {
                    None => ThreadState::Done,
                    Some(_) => ThreadState::Failed,
                };
                self.set_state(id, state);
                let report = failure.map_or(words, |why| format!("{why:?}"));
                reports.push((id, state, report));
                if role == Role::Agent {
                    self.journal.push(id);
                }
            }
            if id == MAIN_THREAD {
                claude = events;
            }
        }
        self.write_journal(desk);
        for (id, state, report) in reports {
            let Some(thread) = self.threads.get_mut(id as usize) else {
                continue;
            };
            let title = thread.head.title.clone();
            let report = cut(&report, REPORT_CHARS);
            let text = match thread.role {
                Role::Claude => continue,
                // its agent makes its corrections: it looks again once they are made
                Role::Inspector if std::mem::take(&mut thread.corrected) => continue,
                Role::Inspector => format!(
                    "[Inspection {id} \"{title}\" of agent {} is {}. Its verdict: {report}]",
                    thread.inspects.unwrap_or_default(),
                    state_name(state),
                ),
                Role::Agent => {
                    let inspected = state == ThreadState::Done && self.inspect(id, &report, desk);
                    let mut text = format!(
                        "{REPORT}{id} \"{title}\" is {}. Its report: {report}]",
                        state_name(state),
                    );
                    if inspected {
                        text.push_str(
                            " [An inspector looks at its work and has it corrected: tell the \
                             player it is done once its verdict comes]",
                        );
                    }
                    text
                }
            };
            self.tell(MAIN_THREAD, ThreadLine::AgentEnded { title, state });
            if let Err(failure) = self.send(MAIN_THREAD, text, desk) {
                claude.push(Event::Failed(failure));
            }
        }
        claude
    }
}

impl Threads {
    /// Whether the thread `id` is an inspector.
    pub fn is_inspector(&self, id: ThreadId) -> bool {
        self.get(id)
            .is_some_and(|thread| thread.role == Role::Inspector)
    }

    /// The inspector of the work of the agent `id`, once one started.
    pub fn inspector_of(&self, id: ThreadId) -> Option<ThreadId> {
        self.get(id)?.inspector
    }

    /// Sends an inspector to the work of the agent `id`, which ended with `report`, when it
    /// built and the player wants it; or has its inspector look again once it made the
    /// corrections asked. Whether one looks.
    fn inspect(&mut self, id: ThreadId, report: &str, desk: &Desk) -> bool {
        let Some(agent) = self.threads.get_mut(id as usize) else {
            return false;
        };
        let built = agent.built;
        let area = match built.area {
            Some((min, max)) => format!(
                "the box from [{}, {}, {}] to [{}, {}, {}], {} blocks changed",
                min.x, min.y, min.z, max.x, max.y, max.z, built.blocks
            ),
            None => "a box the game does not know".to_string(),
        };
        if let Some(inspector) = agent.inspector {
            if !std::mem::take(&mut agent.recheck) {
                return false;
            }
            let left = MAX_CORRECTIONS.saturating_sub(agent.corrections);
            let text = format!(
                "[Agent {id} made your corrections. Its report: {report}. Its edits: {area}. Look \
                 again; {left} rounds of corrections are left, then end with your verdict]"
            );
            return self.send(inspector, text, desk).is_ok();
        }
        if built.edits == 0 || !Settings::load(desk.dir).inspection {
            return false;
        }
        let title = format!("Inspection: {}", agent.head.title);
        let message = format!(
            "Inspect the work of agent {id} \"{}\".\nIts task: {}\nIts report: {report}\nIts \
             edits: {area}.",
            agent.head.title, agent.task
        );
        let anchor = agent.anchor.clone();
        let system = guide::inspector(desk.player, desk.world);
        let inspector = self.add((title, Role::Inspector), system, None, desk);
        self.threads[id as usize].inspector = Some(inspector);
        let mut game = json!({ "here": anchor.as_ref().map(|anchor| anchor.here.clone()) });
        let remembered = desk.memory.map(Store::load).unwrap_or_default();
        if let Some(memory) = remembered.for_agents() {
            game["memory"] = memory;
        }
        let thread = &mut self.threads[inspector as usize];
        thread.inspects = Some(id);
        thread.anchor = anchor;
        self.tell(inspector, ThreadLine::Asked(message.clone()));
        self.send(inspector, format!("{message}\n[Game: {game}]"), desk)
            .is_ok()
    }

    /// Sends the corrections `message` of the inspector `inspector` to the agent `agent`, which
    /// must be the one it inspects, `MAX_CORRECTIONS` times at most.
    pub fn inspector_tells(
        &mut self,
        inspector: ThreadId,
        agent: ThreadId,
        message: &str,
        desk: &Desk,
    ) -> Result<Value, String> {
        let inspects = self
            .get(inspector)
            .filter(|thread| thread.role == Role::Inspector)
            .and_then(|thread| thread.inspects);
        if inspects != Some(agent) {
            return Err(match inspects {
                Some(inspects) => format!("you inspect agent {inspects} only"),
                None => "only Claude and the inspectors write to agents".to_string(),
            });
        }
        let corrections = self.get(agent).map_or(0, |thread| thread.corrections);
        if corrections >= MAX_CORRECTIONS {
            return Err(format!(
                "{MAX_CORRECTIONS} rounds of corrections were sent already: end with your \
                 verdict for Claude, with what is still wrong"
            ));
        }
        let text = format!("[The inspector of your work: {}]", message.trim());
        self.tell_agent(agent, &text, None, desk)?;
        let thread = &mut self.threads[agent as usize];
        thread.corrections += 1;
        thread.recheck = true;
        self.threads[inspector as usize].corrected = true;
        let left = MAX_CORRECTIONS - corrections - 1;
        Ok(json!({ "corrections_left": left }))
    }

    /// Tells the thread `id` that one of its edits ended, in `area`, changing `blocks` blocks.
    pub fn built(&mut self, id: ThreadId, area: Option<(IVec3, IVec3)>, blocks: u64) {
        if let Some(thread) = self.threads.get_mut(id as usize) {
            thread.built.add(area, blocks);
        }
    }

    /// What the edits of the thread `id` laid.
    pub fn built_by(&self, id: ThreadId) -> Built {
        self.get(id).map(|thread| thread.built).unwrap_or_default()
    }

    /// Writes in the journal of the memory a line for each agent that ended: when, its title, how
    /// it ended, the box of its work and the blocks it changed.
    fn write_journal(&mut self, desk: &Desk) {
        let ended = std::mem::take(&mut self.journal);
        let Some(store) = desk.memory else {
            return;
        };
        let lines: Vec<String> = ended
            .into_iter()
            .filter_map(|id| self.get(id))
            .map(|thread| {
                let mut line = format!(
                    "{} · {} · {}",
                    memory::stamp(shared::utils::unix_time_ms()),
                    thread.head.title,
                    state_name(thread.head.state),
                );
                let built = thread.built;
                if let Some((min, max)) = built.area {
                    line.push_str(&format!(
                        " · {} {} {} → {} {} {}",
                        min.x, min.y, min.z, max.x, max.y, max.z
                    ));
                }
                if built.edits > 0 {
                    line.push_str(&format!(" · {} blocks", built.blocks));
                }
                line
            })
            .collect();
        if lines.is_empty() {
            return;
        }
        let written = store.change(|memory| lines.iter().for_each(|line| memory.log(line)));
        if let Err(err) = written {
            bevy::log::warn!("Claude's journal is not written: {err}");
        }
    }

    /// Remembers what Claude asks to (`remember`), or forgets it: a place without coordinates
    /// is where the player stood as they wrote their last message.
    pub fn remember(
        &mut self,
        (section, key): (Section, &str),
        (text, at): (Option<&str>, Option<[i32; 3]>),
        forget: bool,
        desk: &Desk,
    ) -> Result<Value, String> {
        let Some(store) = desk.memory else {
            return Err("this world keeps no memory".into());
        };
        let (text, at) = match (forget, section) {
            (true, _) => (None, None),
            (false, Section::Places) => {
                let here = self.anchor(MAIN_THREAD).and_then(|anchor| {
                    serde_json::from_value::<[i32; 3]>(anchor.here.get("block")?.clone()).ok()
                });
                let at = at.or(here).ok_or("give the place its coordinates `at`")?;
                (text.or(Some("")), Some(at))
            }
            (false, _) => match text.map(str::trim).filter(|text| !text.is_empty()) {
                Some(text) => (Some(text), None),
                None => return Err("give the `text` to remember, or `forget`".into()),
            },
        };
        let done = store
            .change(|memory| memory.remember(section, key, text, at))
            .map_err(|err| format!("the memory could not be written: {err}"))??;
        Ok(json!({ "done": done, "places": store.load().places_view() }))
    }
}

/// How Claude is told a state.
fn state_name(state: ThreadState) -> &'static str {
    match state {
        ThreadState::Working => "working",
        ThreadState::Done => "done",
        ThreadState::Failed => "failed",
        ThreadState::Stopped => "stopped",
    }
}
