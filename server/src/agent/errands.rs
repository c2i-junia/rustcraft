//! The commands the agent bridge runs for its agents: one or several lines in a request, run one
//! after the other by the dispatcher as the player typed them, each once the one before ended.
//! A line that edits the world ends with its edit, and a `/locate` once its search found, so
//! that the agent is told the outcome of every line, which would go to the chat of the player.

use std::collections::VecDeque;

use bevy::platform::collections::HashMap;
use serde_json::{json, Value};
use shared::claude::ThreadId;
use shared::messages::PlayerId;

use super::api::{error, ok};
use super::http::Reply;
use super::threads::Pose;

/// The most lines of a request.
pub const MOST_LINES: usize = 64;

/// The lines of a request.
struct Errand {
    player: PlayerId,
    /// Where the player stands for them: where they asked for the work of the thread.
    pose: Option<Pose>,
    /// The thread that asked for them.
    thread: Option<ThreadId>,
    reply: Reply,
    /// The line that runs, and those after it.
    lines: VecDeque<String>,
    /// What each line run answered.
    answers: Vec<String>,
    /// Whether the request gave a list of lines, answered by a list.
    listed: bool,
}

/// The requests of commands under way, by ticket.
#[derive(Default)]
pub struct Errands {
    errands: HashMap<u32, Errand>,
    /// Those whose next line the dispatcher runs.
    ready: VecDeque<u32>,
    /// Those that wait for the search of a `/locate`, the oldest first.
    locating: VecDeque<u32>,
}

impl Errands {
    /// Runs `lines`, at least one, as `player` typed them standing at `pose` (where it is, when
    /// none), for the thread `thread`; `listed` when the request gave a list of them.
    pub fn start(
        &mut self,
        ticket: u32,
        (player, pose): (PlayerId, Option<Pose>),
        thread: Option<ThreadId>,
        (lines, listed): (Vec<String>, bool),
        reply: Reply,
    ) {
        let errand = Errand {
            player,
            pose,
            thread,
            reply,
            lines: lines.into(),
            answers: Vec::new(),
            listed,
        };
        self.errands.insert(ticket, errand);
        self.ready.push_back(ticket);
    }

    /// The next line to run: the ticket of its request, its player, itself and where the player
    /// stands for it. It ended with `ran`, `edited` or `located`.
    pub fn next_line(&mut self) -> Option<(u32, PlayerId, String, Option<Pose>)> {
        loop {
            let ticket = self.ready.pop_front()?;
            // none once its thread was stopped
            if let Some(errand) = self.errands.get(&ticket) {
                let line = errand.lines.front().cloned()?;
                return Some((ticket, errand.player, line, errand.pose));
            }
        }
    }

    /// The line of `ticket` ran, with what the server answered, or did not run at all. It ends
    /// later when it ordered an edit (`edits`), or a search.
    pub fn ran(&mut self, ticket: u32, answer: Option<String>, edits: bool) {
        let Some(answer) = answer else {
            if let Some(errand) = self.errands.remove(&ticket) {
                let why = "the command did not run: the player is not in the world";
                errand.reply.send(error(why));
            }
            return;
        };
        let locates = self.errands.get(&ticket).is_some_and(|errand| {
            let line = errand.lines.front();
            line.is_some_and(|line| command_of(line) == "locate")
        });
        if edits {
            return;
        }
        if answer.is_empty() && locates {
            self.locating.push_back(ticket);
            return;
        }
        self.end_line(ticket, answer);
    }

    /// The edit of the line of `ticket` ended with `outcome`. Whether there is such a line.
    pub fn edited(&mut self, ticket: u32, outcome: String) -> bool {
        let is_one = self.errands.contains_key(&ticket);
        self.end_line(ticket, outcome);
        is_one
    }

    /// The search of a `/locate` of `player` ended with `outcome`. Whether a line waited for it,
    /// rather than the player.
    pub fn located(&mut self, player: PlayerId, outcome: &str) -> bool {
        let errands = &self.errands;
        // those whose thread was stopped no longer wait
        self.locating.retain(|ticket| errands.contains_key(ticket));
        let waiting = self.locating.iter().position(|ticket| {
            let errand = errands.get(ticket);
            errand.is_some_and(|errand| errand.player == player)
        });
        let Some(ticket) = waiting.and_then(|at| self.locating.remove(at)) else {
            return false;
        };
        self.end_line(ticket, outcome.to_string());
        true
    }

    /// Ends the line of `ticket` that runs: the next one is to run, or the request is answered.
    fn end_line(&mut self, ticket: u32, answer: String) {
        let Some(errand) = self.errands.get_mut(&ticket) else {
            return;
        };
        errand.lines.pop_front();
        errand.answers.push(answer);
        if !errand.lines.is_empty() {
            self.ready.push_back(ticket);
            return;
        }
        if let Some(mut errand) = self.errands.remove(&ticket) {
            let answer: Value = match errand.listed {
                true => json!({ "answers": errand.answers }),
                false => json!({ "answer": errand.answers.pop() }),
            };
            errand.reply.send(ok(answer));
        }
    }

    /// Gives up the lines the thread `id` still had to run: it was stopped.
    pub fn forget(&mut self, id: ThreadId) {
        self.errands.retain(|_, errand| errand.thread != Some(id));
    }
}

/// The name of the command of `line`, typed with or without its `/`.
pub fn command_of(line: &str) -> &str {
    let line = line.trim_start().trim_start_matches('/');
    line.split_whitespace().next().unwrap_or_default()
}

/// `line` as the player types it, its `/` before its name.
pub fn typed(line: &str) -> String {
    format!("/{}", line.trim().trim_start_matches('/').trim_start())
}
